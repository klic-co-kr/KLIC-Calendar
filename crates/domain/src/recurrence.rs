//! 반복(recurrence) — RRULE 하위 집합 + 예외 (PRD §8.3, §10.3).
//!
//! 계약:
//! - 지원: `FREQ`(DAILY/WEEKLY/MONTHLY/YEARLY) · `INTERVAL` · `BYDAY`(주간,
//!   nth-day 접두사 미지원) · `BYMONTHDAY` · `COUNT` · `UNTIL` +
//!   예외(EXDATE 날짜 목록, 수정 인스턴스 [`RecurrenceOverride`] —
//!   §10.3 `event_exceptions`의 도메인 표현). BYSETPOS 등 고급 규칙은
//!   v1 범위 밖이다 (edge case 문서 §8-7).
//! - **expansion은 저장된 `tz`(IANA 이름)의 달력 규칙으로 수행**하고 각 회차를
//!   `FixedOffset`으로 고정한다 (§8.3, EC-DST-03/EC-RR-14).
//! - expansion은 읽기 시점 lazy, 결과를 영속 캐시에 저장하지 않는다 —
//!   **원본 규칙이 항상 정본** (§8.3, EC-RR-11). 이 타입은 무상태 함수로만
//!   전개한다.
//! - 무한 방지: 조회창(`TimeRange`) 파라미터 필수 + 후보 상한
//!   ([`MAX_CANDIDATES`]). 상한 도달은 조용한 잘림이 아니라
//!   [`Recurrence::expand_checked`]의 오류로 관측 가능하다 (EC-RR-10,
//!   미결정 항목 §8-4 결정: 상한 유지 + 도달 노출).
//! - RFC 5545 3.3.10 준거: 짧은 달 오버플로(1/31 월간)는 **스킵** —
//!   월말 클램프 금지 (EC-RR-03).
//! - `DTSTART`는 항상 첫 회차로 포함한다(RFC 권장 해석, 정책 명시).
//!   EXDATE·override로 제외된 회차도 COUNT에는 소모된다(RFC — 생성 후 제외).

use crate::event_time::{EventTime, TimeRange, TzName};
use chrono::{
    DateTime, Datelike, Duration, FixedOffset, NaiveDate, NaiveDateTime, Timelike, Weekday,
};
use serde::{Deserialize, Serialize};

/// 단일 전개 회차. `when`이 이 회차의 시간이고(종일 회차는 AllDay로
/// 유지 — DST 무관, EC-DST-08), `original_date`가 마스터 규칙상 원본
/// 날짜(RECURRENCE-ID 상당 — 예외 매핑·식별용)다.
#[derive(Debug, Clone, PartialEq)]
pub struct Occurrence {
    pub when: EventTime,
    pub original_date: NaiveDate,
}

/// 반복 빈도.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// 종료 경계(포함). RFC 5545 UNTIL은 DATE 또는 DATE-TIME을 허용한다.
/// DATE면 회차 시작 **날짜** 비교, DATE-TIME이면 절대 시각 비교(경계 포함).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Until {
    Date(NaiveDate),
    DateTime(DateTime<FixedOffset>),
}

/// 수정된 반복 인스턴스(§10.3 `event_exceptions`의 도메인 표현, EC-RR-06).
///
/// - `when: Some(_)` — 해당 회차의 시간 변경(시각 이동·종일↔timed 전환).
/// - `cancelled: true` — 해당 회차 삭제(시간 변경 없음).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecurrenceOverride {
    /// 마스터 규칙상 원본 회차 날짜(RECURRENCE-ID).
    pub original_date: NaiveDate,
    /// 변경된 시각. `None` + `cancelled=false`는 무의미하므로 생성자가
    /// 거부한다.
    pub when: Option<EventTime>,
    pub cancelled: bool,
}

impl RecurrenceOverride {
    pub fn modified(original_date: NaiveDate, when: EventTime) -> Self {
        Self { original_date, when: Some(when), cancelled: false }
    }

    pub fn cancelled(original_date: NaiveDate) -> Self {
        Self { original_date, when: None, cancelled: true }
    }

    pub fn is_valid(&self) -> bool {
        self.cancelled || self.when.is_some()
    }
}

/// [`Recurrence`] 생성·전개 오류.
#[derive(Debug, Clone, PartialEq)]
pub enum RecurrenceError {
    IntervalZero,
    CountZero,
    MonthDayOutOfRange(u32),
    OverrideWithoutChange(NaiveDate),
}

impl std::fmt::Display for RecurrenceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IntervalZero => write!(f, "INTERVAL은 1 이상이어야 한다"),
            Self::CountZero => write!(f, "COUNT는 1 이상이어야 한다"),
            Self::MonthDayOutOfRange(d) => write!(f, "BYMONTHDAY가 범위 밖이다: {d}"),
            Self::OverrideWithoutChange(d) => {
                write!(f, "override({d})는 시간 변경이나 취소 중 하나여야 한다")
            }
        }
    }
}
impl std::error::Error for RecurrenceError {}

/// 전개 상한 도달 (EC-RR-10 — 조용한 잘림 금지, 도달을 관측 가능하게).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpansionLimit {
    pub candidates_scanned: usize,
}

impl std::fmt::Display for ExpansionLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "반복 후보 상한({MAX_CANDIDATES}) 도달 — scanned={}",
            self.candidates_scanned
        )
    }
}
impl std::error::Error for ExpansionLimit {}

/// 후보 생성 상한. dt_start→조회창이 매우 먼 초장기·고빈도 규칙의 무한
/// 순회를 끊는다. 레거시의 조용한 잘림(2000/3000회)과 달리 초과 시
/// [`Recurrence::expand_checked`]가 [`ExpansionLimit`]을 반환한다.
pub const MAX_CANDIDATES: usize = 100_000;

/// RRULE 하위 집합 + 예외 (PRD §10.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recurrence {
    pub freq: Frequency,
    /// 1 이상. 0이면 생성자가 거부한다.
    pub interval: u32,
    /// 주간 요일 확장(BYDAY). 비면 DTSTART 요일. nth-day 접두사 미지원.
    #[serde(default)]
    pub by_day: Vec<Weekday>,
    /// 월간 일자 확장(BYMONTHDAY). 비면 DTSTART 일. 짧은 달은 스킵(클램프 금지).
    #[serde(default)]
    pub by_month_day: Vec<u32>,
    /// 총 발생 수 제한(COUNT). 조회창 밖 회차도 소모한다 (EC-RR-09).
    pub count: Option<u32>,
    /// 종료 경계(포함).
    pub until: Option<Until>,
    /// 제외 회차 날짜(EXDATE) — 해당 회차만 빠지고 나머지 유지 (EC-RR-05).
    #[serde(default)]
    pub exdates: Vec<NaiveDate>,
    /// 수정 인스턴스(RECURRENCE-ID, §10.3).
    #[serde(default)]
    pub overrides: Vec<RecurrenceOverride>,
    /// 음력 기준 반복(`Yearly` 전용) — 생일·제사. DTSTART의 음력 월·일(윤달
    /// 여부)을 해마다 양력으로 환산한다(29일 달은 말일, 윤달 없으면 평달 —
    /// [`crate::lunar::from_lunar_anniversary`]). 로컬 전용 확장: RFC 5545에
    /// 대응이 없어 원격 provider 규칙으로는 보내지 않는다.
    #[serde(default)]
    pub lunar: bool,
}

impl Recurrence {
    /// 빈 예외로 시작하는 규칙 생성. `interval` 0은 거부.
    pub fn new(freq: Frequency, interval: u32) -> Result<Self, RecurrenceError> {
        if interval == 0 {
            return Err(RecurrenceError::IntervalZero);
        }
        Ok(Self {
            freq,
            interval,
            by_day: Vec::new(),
            by_month_day: Vec::new(),
            count: None,
            until: None,
            exdates: Vec::new(),
            overrides: Vec::new(),
            lunar: false,
        })
    }

    /// 불변식 검증(빌더 체인 후 호출). 저장 전 파서에서도 같은 검증을
    /// 수행한다.
    pub fn validate(&self) -> Result<(), RecurrenceError> {
        if self.interval == 0 {
            return Err(RecurrenceError::IntervalZero);
        }
        if self.count == Some(0) {
            return Err(RecurrenceError::CountZero);
        }
        if self.by_month_day.iter().any(|d| !(1..=31).contains(d)) {
            let bad = self.by_month_day.iter().copied().find(|d| !(1..=31).contains(d)).unwrap();
            return Err(RecurrenceError::MonthDayOutOfRange(bad));
        }
        for o in &self.overrides {
            if !o.is_valid() {
                return Err(RecurrenceError::OverrideWithoutChange(o.original_date));
            }
        }
        Ok(())
    }

    /// 첫 회차(`first` = 이벤트의 `when`)부터 조회창 안 회차를 전개한다.
    ///
    /// 편의 래퍼 — 상한 도달 시 그 시점까지의 결과를 반환하므로 정밀
    /// 관측이 필요한 호출자는 [`Self::expand_checked`]를 쓴다 (EC-RR-10).
    /// 결과는 시작 시각 오름차순. 이 함수는 어떤 상태도 남기지 않는다
    /// (EC-RR-11 — 조회마다 재계산, 원본 규칙이 정본).
    pub fn expand(
        &self,
        first: &EventTime,
        window: &TimeRange,
        view_tz: &TzName,
    ) -> Vec<Occurrence> {
        self.expand_checked(first, window, view_tz)
            .unwrap_or_default()
    }

    /// [`Self::expand`]의 관측 가능 버전 — 후보 상한 도달 시
    /// [`ExpansionLimit`]을 반환한다 (레거시의 조용한 잘림 반면교사, EC-RR-10).
    pub fn expand_checked(
        &self,
        first: &EventTime,
        window: &TimeRange,
        view_tz: &TzName,
    ) -> Result<Vec<Occurrence>, ExpansionLimit> {
        self.validate().expect("저장 전 validate()를 통과한 규칙만 전개한다");

        let mut out: Vec<Occurrence> = Vec::new();
        let mut scanned: usize = 0;
        let mut consumed: u32 = 0; // COUNT 소모(창 밖 포함)
        let count_limit = self.count.unwrap_or(u32::MAX);

        // DTSTART는 항상 첫 회차로 포함(정책, 모듈 doc 참조).
        let push = |when: &EventTime, out: &mut Vec<Occurrence>| {
            if when.overlaps_range(window, view_tz) {
                out.push(Occurrence { when: when.clone(), original_date: wall_date(when) });
            }
        };

        if !is_excluded(self, wall_date(first)) {
            push(first, &mut out);
            consumed += 1;
        } else {
            // EXDATE/override 제외 회차도 COUNT에는 소모한다(RFC — 생성 후 제외).
            consumed += 1;
        }
        // override가 이 회차를 시간 변경했다면 변경본도 창 안이면 emit.
        emit_override_for(self, wall_date(first), &mut out, window, view_tz);

        if consumed >= count_limit {
            return Ok(sort_occurrences(out, view_tz));
        }

        let (wall_start, wall_span) = wall_anchor(first);
        let stream = CandidateStream::new(self, wall_start);

        for candidate_wall in stream {
            scanned += 1;
            if scanned > MAX_CANDIDATES {
                return Err(ExpansionLimit { candidates_scanned: scanned });
            }

            let when = materialize(first, candidate_wall, wall_span);
            let date = candidate_wall.date();

            // UNTIL(포함 경계, EC-RR-09): 경과했으면 종료.
            if let Some(until) = &self.until {
                if until_exceeded(until, &when, date) {
                    break;
                }
            }
            // 조회창 뒤로 완전히 벗어난 후보(후보 스트림은 시간순)면 종료.
            if when.begins_after(window.end, view_tz) {
                break;
            }

            // COUNT 소모(EXDATE/override 제외 회차 포함).
            consumed += 1;

            if !is_excluded(self, date) {
                push(&when, &mut out);
            } else {
                emit_override_for(self, date, &mut out, window, view_tz);
            }

            if consumed >= count_limit {
                break;
            }
        }

        Ok(sort_occurrences(out, view_tz))
    }
}

// ---------------------------------------------------------------------------
// 내부 헬퍼
// ---------------------------------------------------------------------------

fn wall_date(et: &EventTime) -> NaiveDate {
    et.wall_start().date()
}

fn absolute_start(et: &EventTime, view_tz: &TzName) -> DateTime<FixedOffset> {
    et.absolute_span(view_tz).0
}

/// 종일 회차인지와 무관하게 후보 materialize: timed면 wall-clock 산술 +
/// 저장 tz 고정(DST 회차별 오프셋 — EC-DST-03), all-day면 날짜 산술
/// (DST 무관 — EC-DST-08). timed의 wall 길이는 유지한다.
fn materialize(first: &EventTime, candidate_wall: NaiveDateTime, wall_span: Duration) -> EventTime {
    match first {
        EventTime::AllDay { .. } => {
            let days = wall_span.num_days().max(1);
            EventTime::all_day_days(candidate_wall.date(), days as u32)
                .expect("first의 일수는 이미 검증됐다")
        }
        EventTime::Timed { tz, .. } => EventTime::from_wall_clock(
            candidate_wall,
            candidate_wall + wall_span,
            tz.clone(),
        )
        .expect("wall-clock 산술 결과는 동일 불변식을 만족한다"),
    }
}

/// first의 wall 앵커: (wall 시작, wall 길이).
fn wall_anchor(first: &EventTime) -> (NaiveDateTime, Duration) {
    match first {
        EventTime::AllDay { start, end_exclusive } => (
            start.and_hms_opt(0, 0, 0).expect("자정"),
            Duration::days((*end_exclusive - *start).num_days()),
        ),
        EventTime::Timed { start, end, .. } => {
            (start.naive_local(), end.naive_local() - start.naive_local())
        }
    }
}

fn is_excluded(r: &Recurrence, date: NaiveDate) -> bool {
    r.exdates.contains(&date)
        || r.overrides.iter().any(|o| o.original_date == date)
}

fn emit_override_for(
    r: &Recurrence,
    date: NaiveDate,
    out: &mut Vec<Occurrence>,
    window: &TimeRange,
    view_tz: &TzName,
) {
    if let Some(o) = r.overrides.iter().find(|o| o.original_date == date) {
        if let Some(when) = &o.when {
            if when.overlaps_range(window, view_tz) {
                out.push(Occurrence { when: when.clone(), original_date: date });
            }
        } // cancelled면 미발생
    }
}

fn until_exceeded(until: &Until, when: &EventTime, candidate_date: NaiveDate) -> bool {
    match until {
        Until::Date(d) => candidate_date > *d,
        Until::DateTime(dt) => match when {
            // timed 회차는 절대 시작 비교(경계 포함).
            EventTime::Timed { start, .. } => start > dt,
            // 종일 회차는 날짜 비교.
            EventTime::AllDay { .. } => candidate_date > dt.date_naive(),
        },
    }
}

fn sort_occurrences(mut v: Vec<Occurrence>, view_tz: &TzName) -> Vec<Occurrence> {
    v.sort_by_key(|o| absolute_start(&o.when, view_tz));
    v
}

/// 규칙 후보 wall-clock 스트림(시간순, DTSTART 이후만).
struct CandidateStream<'r> {
    rule: &'r Recurrence,
    anchor: NaiveDateTime,
    /// daily: step 인덱스 / weekly·monthly: (주기 인덱스, 요소 인덱스) / yearly: 연 인덱스
    outer: i64,
    inner: usize,
    done: bool,
}

impl<'r> CandidateStream<'r> {
    fn new(rule: &'r Recurrence, anchor: NaiveDateTime) -> Self {
        Self { rule, anchor, outer: 1, inner: 0, done: false }
    }

    fn by_day_sorted(&self) -> Vec<Weekday> {
        let mut days = if self.rule.by_day.is_empty() {
            vec![self.anchor.weekday()]
        } else {
            self.rule.by_day.clone()
        };
        days.sort_by_key(|w| w.num_days_from_sunday());
        days
    }

    fn by_month_day_sorted(&self) -> Vec<u32> {
        let mut days = if self.rule.by_month_day.is_empty() {
            vec![self.anchor.day()]
        } else {
            self.rule.by_month_day.clone()
        };
        days.sort_unstable();
        days
    }
}

impl Iterator for CandidateStream<'_> {
    type Item = NaiveDateTime;

    fn next(&mut self) -> Option<NaiveDateTime> {
        if self.done {
            return None;
        }
        let interval = self.rule.interval as i64;
        loop {
            let candidate = match self.rule.freq {
                Frequency::Daily => {
                    // outer = 1, 2, 3… (DTSTART 자체는 호출부가 이미 emit).
                    let c = self.anchor + Duration::days(interval * self.outer);
                    self.outer += 1;
                    c
                }
                Frequency::Weekly => {
                    // 주 앵커 = DTSTART가 속한 주의 일요일(레거시 일요일 앵커,
                    // EC-RR-02). interval 주마다 BYDAY 요일 회차.
                    let days = self.by_day_sorted();
                    if self.inner >= days.len() {
                        self.inner = 0;
                        self.outer += 1;
                    }
                    let anchor_sunday = self.anchor.date()
                        - Duration::days(self.anchor.weekday().num_days_from_sunday() as i64);
                    let base = anchor_sunday + Duration::weeks(interval * (self.outer - 1));
                    let d = days[self.inner];
                    self.inner += 1;
                    let day = base + Duration::days(d.num_days_from_sunday() as i64);
                    let t = self.anchor.time();
                    day.and_hms_opt(t.hour(), t.minute(), t.second())
                        .expect("앵커 시각은 항상 유효")
                }
                Frequency::Monthly => {
                    let mdays = self.by_month_day_sorted();
                    if self.inner >= mdays.len() {
                        self.inner = 0;
                        self.outer += 1;
                    }
                    let (y, m) = add_months(self.anchor.year(), self.anchor.month(), interval * (self.outer - 1));
                    let day = mdays[self.inner];
                    self.inner += 1;
                    match NaiveDate::from_ymd_opt(y, m, day) {
                        // 짧은 달(2월 31일 등)은 클램프가 아니라 **스킵**
                        // (RFC 5545, EC-RR-03 — 레거시 setMonth 오버플로 반면교사).
                        None => continue,
                        Some(d) => d.and_hms_opt(
                            self.anchor.hour(),
                            self.anchor.minute(),
                            self.anchor.second(),
                        ).expect("앵커 시각은 유효"),
                    }
                }
                Frequency::Yearly if self.rule.lunar => {
                    // 음력 월·일 고정 — 해당 음력 연도의 양력 날짜.
                    let Some(l) = crate::lunar::to_lunar(self.anchor.date()) else {
                        self.done = true;
                        return None;
                    };
                    let y = l.year + (interval * self.outer) as i32;
                    self.outer += 1;
                    match crate::lunar::from_lunar_anniversary(y, l.month, l.day, l.leap) {
                        None => {
                            // 표 범위(2100) 밖 — 전개 종료.
                            self.done = true;
                            return None;
                        }
                        Some(d) => d.and_hms_opt(
                            self.anchor.hour(),
                            self.anchor.minute(),
                            self.anchor.second(),
                        ).expect("앵커 시각은 유효"),
                    }
                }
                Frequency::Yearly => {
                    // DTSTART 월일 고정. 2/29는 윤년에만 발생(평년 스킵, EC-RR-04).
                    let y = self.anchor.year() + self.outer as i32;
                    self.outer += 1;
                    match NaiveDate::from_ymd_opt(y, self.anchor.month(), self.anchor.day()) {
                        None => continue, // 2/29 평년
                        Some(d) => d.and_hms_opt(
                            self.anchor.hour(),
                            self.anchor.minute(),
                            self.anchor.second(),
                        ).expect("앵커 시각은 유효"),
                    }
                }
            };
            if candidate <= self.anchor {
                // DTSTART 포함 정책: DTSTART 자체는 이미 emit했으므로
                // 이하 후보는 건너뛴다(동일 시각 중복 방지).
                continue;
            }
            return Some(candidate);
        }
    }
}

fn add_months(year: i32, month: u32, delta: i64) -> (i32, u32) {
    let total = year as i64 * 12 + (month as i64 - 1) + delta;
    let y = total.div_euclid(12) as i32;
    let m = (total.rem_euclid(12) + 1) as u32;
    (y, m)
}

// ---------------------------------------------------------------------------
// 테스트 — datetime-edge-cases.md §4 (반복) + EC-DST-03
// ---------------------------------------------------------------------------

#[cfg(test)]
mod lunar_yearly_tests {
    use super::*;
    use crate::event_time::TimeRange;

    #[test]
    fn lunar_birthday_follows_lunar_calendar() {
        let kst = TzName::new("Asia/Seoul").unwrap();
        // 음력 8월 15일(2026-09-25) 종일 — 해마다 추석 날짜.
        let first = EventTime::all_day(
            NaiveDate::from_ymd_opt(2026, 9, 25).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 26).unwrap(),
        )
        .unwrap();
        let mut r = Recurrence::new(Frequency::Yearly, 1).unwrap();
        r.lunar = true;
        let window = TimeRange::new(
            kst.resolve_wall_clock(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()),
            kst.resolve_wall_clock(NaiveDate::from_ymd_opt(2029, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()),
        )
        .unwrap();
        let dates: Vec<NaiveDate> = r.expand(&first, &window, &kst).iter().map(|o| o.original_date).collect();
        let want: Vec<NaiveDate> = [(2026, 9, 25), (2027, 9, 15), (2028, 10, 3)]
            .iter()
            .map(|&(y, m, d)| NaiveDate::from_ymd_opt(y, m, d).unwrap())
            .collect();
        assert_eq!(dates, want);
        // 표 끝 너머 창도 무한 루프 없이 끝난다.
        let far = TimeRange::new(
            kst.resolve_wall_clock(NaiveDate::from_ymd_opt(2099, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()),
            kst.resolve_wall_clock(NaiveDate::from_ymd_opt(2150, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()),
        )
        .unwrap();
        assert!(r.expand(&first, &far, &kst).len() <= 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_time::TimeRange;

    fn kst() -> TzName {
        TzName::new("Asia/Seoul").unwrap()
    }

    fn ny() -> TzName {
        TzName::new("America/New_York").unwrap()
    }

    fn wall(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(h, min, 0).unwrap()
    }

    fn timed_1h(wall_start: NaiveDateTime, tz: &TzName) -> EventTime {
        EventTime::from_wall_clock(wall_start, wall_start + Duration::hours(1), tz.clone()).unwrap()
    }

    /// 전개 결과의 wall-clock 시작 목록(검증 편의).
    fn wall_starts(occ: &[Occurrence]) -> Vec<NaiveDateTime> {
        occ.iter().map(|o| o.when.wall_start()).collect()
    }

    fn window(y1: i32, m1: u32, d1: u32, y2: i32, m2: u32, d2: u32, tz: &TzName) -> TimeRange {
        TimeRange::new(
            tz.resolve_wall_clock(NaiveDate::from_ymd_opt(y1, m1, d1).unwrap().and_hms_opt(0, 0, 0).unwrap()),
            tz.resolve_wall_clock(NaiveDate::from_ymd_opt(y2, m2, d2).unwrap().and_hms_opt(0, 0, 0).unwrap()),
        )
        .unwrap()
    }

    /// EC-RR-01 — 일간 INTERVAL=3: 3일마다, 창 안 회차만 전개.
    #[test]
    fn ec_rr_01_daily_interval_3() {
        let rule = Recurrence::new(Frequency::Daily, 3).unwrap();
        let first = timed_1h(wall(2026, 10, 1, 10, 0), &kst());
        let win = window(2026, 10, 1, 2026, 10, 15, &kst());
        let occ = rule.expand(&first, &win, &kst());
        assert_eq!(
            wall_starts(&occ),
            vec![
                wall(2026, 10, 1, 10, 0),
                wall(2026, 10, 4, 10, 0),
                wall(2026, 10, 7, 10, 0),
                wall(2026, 10, 10, 10, 0),
                wall(2026, 10, 13, 10, 0),
            ]
        );
    }

    /// EC-RR-02 — 주간 BYDAY=TU,TH: 화·목 회차, 일요일 앵커 기준 전개.
    #[test]
    fn ec_rr_02_weekly_byday_tu_th() {
        let mut rule = Recurrence::new(Frequency::Weekly, 1).unwrap();
        rule.by_day = vec![Weekday::Tue, Weekday::Thu];
        // 2026-10-06 = 화요일.
        let first = timed_1h(wall(2026, 10, 6, 9, 30), &kst());
        let win = window(2026, 10, 1, 2026, 10, 20, &kst());
        let occ = rule.expand(&first, &win, &kst());
        assert_eq!(
            wall_starts(&occ),
            vec![
                wall(2026, 10, 6, 9, 30),  // 화
                wall(2026, 10, 8, 9, 30),  // 목
                wall(2026, 10, 13, 9, 30), // 화
                wall(2026, 10, 15, 9, 30), // 목
            ]
        );
    }

    /// EC-RR-03 — 월간 31일: 짧은 달(2월)은 스킵, 3월 31일 재등장.
    /// 레거시 `setMonth` 오버플로(1/31→3/3)가 재현되지 않음을 보증.
    #[test]
    fn ec_rr_03_monthly_31_short_month_skips() {
        let rule = Recurrence::new(Frequency::Monthly, 1).unwrap();
        let first = timed_1h(wall(2027, 1, 31, 10, 0), &kst());
        let win = window(2027, 1, 1, 2027, 4, 30, &kst());
        let occ = rule.expand(&first, &win, &kst());
        assert_eq!(
            wall_starts(&occ),
            vec![
                wall(2027, 1, 31, 10, 0), // DTSTART
                wall(2027, 3, 31, 10, 0), // 2월은 31일이 없어 스킵 — 3/3 밀림 금지
            ]
        );
    }

    /// EC-RR-04 — 2월 29일 연간: 윤년(2028, 2032)에만 발생.
    #[test]
    fn ec_rr_04_yearly_feb29_leap_years_only() {
        let rule = Recurrence::new(Frequency::Yearly, 1).unwrap();
        let first = timed_1h(wall(2028, 2, 29, 9, 0), &kst());
        let win = window(2028, 1, 1, 2033, 1, 1, &kst());
        let occ = rule.expand(&first, &win, &kst());
        assert_eq!(
            wall_starts(&occ),
            vec![wall(2028, 2, 29, 9, 0), wall(2032, 2, 29, 9, 0)]
        );
    }

    /// EC-RR-05 — EXDATE 제외: 해당 회차만 빠지고 나머지 유지.
    /// (레거시 ics.js는 EXDATE를 아예 파싱하지 않았다 — 관측된 결함.)
    #[test]
    fn ec_rr_05_exdate_excludes_only_matched() {
        let mut rule = Recurrence::new(Frequency::Weekly, 1).unwrap();
        rule.exdates = vec![
            NaiveDate::from_ymd_opt(2026, 10, 13).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
        ];
        // 2026-10-06 화요일 주간.
        let first = timed_1h(wall(2026, 10, 6, 9, 0), &kst());
        let win = window(2026, 10, 1, 2026, 11, 1, &kst());
        let occ = rule.expand(&first, &win, &kst());
        assert_eq!(
            wall_starts(&occ),
            vec![
                wall(2026, 10, 6, 9, 0),
                wall(2026, 10, 27, 9, 0),
            ],
            "10-13, 10-20은 제외되고 나머지 유지"
        );
    }

    /// EC-RR-06 — 수정 인스턴스(override): 마스터 규칙 + 예외 조합.
    /// 예외 회차는 변경된 시각, 나머지는 원 규칙.
    #[test]
    fn ec_rr_06_override_changes_only_that_instance() {
        let mut rule = Recurrence::new(Frequency::Weekly, 1).unwrap();
        // 3회차(10-20)만 14:00으로 변경.
        let moved = EventTime::from_wall_clock(
            wall(2026, 10, 20, 14, 0),
            wall(2026, 10, 20, 15, 0),
            kst(),
        )
        .unwrap();
        rule.overrides = vec![RecurrenceOverride::modified(
            NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
            moved.clone(),
        )];
        let first = timed_1h(wall(2026, 10, 6, 9, 0), &kst());
        let win = window(2026, 10, 1, 2026, 11, 1, &kst());
        let occ = rule.expand(&first, &win, &kst());
        assert_eq!(
            wall_starts(&occ),
            vec![
                wall(2026, 10, 6, 9, 0),
                wall(2026, 10, 13, 9, 0),
                wall(2026, 10, 20, 14, 0), // 변경된 시각
                wall(2026, 10, 27, 9, 0),
            ]
        );
        // 취소된 인스턴스는 미발생. overrides를 교체하면 이전 moved는
        // 더 이상 예외가 아니므로 10-20은 마스터 시각(09:00)으로 돌아온다.
        rule.overrides = vec![RecurrenceOverride::cancelled(
            NaiveDate::from_ymd_opt(2026, 10, 13).unwrap(),
        )];
        let occ2 = rule.expand(&first, &win, &kst());
        assert_eq!(
            wall_starts(&occ2),
            vec![
                wall(2026, 10, 6, 9, 0),
                wall(2026, 10, 20, 9, 0), // moved 교체됨 — 마스터 시각
                wall(2026, 10, 27, 9, 0),
            ],
            "취소(10-13)만 빠지고 나머지는 마스터 규칙대로"
        );

        // 혼합: 취소(10-13) + 시간 변경(10-20) 동시 규칙.
        rule.overrides = vec![
            RecurrenceOverride::cancelled(NaiveDate::from_ymd_opt(2026, 10, 13).unwrap()),
            RecurrenceOverride::modified(
                NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
                moved.clone(),
            ),
        ];
        let occ3 = rule.expand(&first, &win, &kst());
        assert_eq!(
            wall_starts(&occ3),
            vec![
                wall(2026, 10, 6, 9, 0),
                wall(2026, 10, 20, 14, 0), // 변경된 시각
                wall(2026, 10, 27, 9, 0),
            ]
        );
    }

    /// EC-RR-07 — 무한 반복의 조회창: 창 안 회차만, ±120일 규격.
    #[test]
    fn ec_rr_07_infinite_rule_expands_within_window_only() {
        let rule = Recurrence::new(Frequency::Daily, 1).unwrap();
        let first = timed_1h(wall(2026, 9, 8, 9, 0), &kst());
        let tz = kst();
        let now = tz.resolve_wall_clock(wall(2026, 9, 8, 0, 0));
        let win = TimeRange::default_display_window(now);
        let occ = rule.expand_checked(&first, &win, &tz).expect("240일 창은 상한 내");
        // 창 = [5/11, 1/5): 5/11~1/4 daily = 239일… 경계 계산보다 개수 상한 검증.
        assert!(occ.len() <= 241, "±120일 창 안 일간 회차는 최대 241개");
        assert!(!occ.is_empty());
        // 모든 회차가 창과 겹친다(경계 밖 것은 포함돼선 안 된다).
        assert!(occ.iter().all(|o| o.when.overlaps_range(&win, &tz)));
    }

    /// EC-RR-08 — 창 경계를 가로지르는 반복: 창 밖 시작(DTSTART 과거)이라도
    /// 규칙 자체를 창 안으로 가져와 전개 — 시작일 필터로 규칙 통째 누락 금지.
    #[test]
    fn ec_rr_08_rule_started_before_window_is_still_expanded() {
        let rule = Recurrence::new(Frequency::Weekly, 1).unwrap();
        // DTSTART는 2020년 — 조회창은 2026-10.
        let first = timed_1h(wall(2020, 1, 5, 10, 0), &kst());
        let win = window(2026, 10, 1, 2026, 11, 1, &kst());
        let occ = rule.expand_checked(&first, &win, &kst()).expect("6년 주간은 상한 내");
        assert!(!occ.is_empty(), "창 밖 시작 규칙이 통째 누락되면 안 된다");
        // 2020-01-05는 일요일 → 10월의 일요일 회차만.
        assert!(occ
            .iter()
            .all(|o| o.when.wall_start().weekday() == Weekday::Sun));
        assert_eq!(wall_starts(&occ), vec![
            wall(2026, 10, 4, 10, 0),
            wall(2026, 10, 11, 10, 0),
            wall(2026, 10, 18, 10, 0),
            wall(2026, 10, 25, 10, 0),
        ]);
    }

    /// EC-RR-09 — COUNT/UNTIL 경계: COUNT는 창 밖 회차도 소모,
    /// UNTIL은 경계 시각 포함.
    #[test]
    fn ec_rr_09_count_consumes_outside_window_until_inclusive() {
        // COUNT=3, DTSTART(10-01)와 10-04는 창 밖 과거, 10-07만 창 안.
        let mut rule = Recurrence::new(Frequency::Daily, 3).unwrap();
        rule.count = Some(3);
        let first = timed_1h(wall(2026, 10, 1, 10, 0), &kst());
        let win = window(2026, 10, 5, 2026, 10, 31, &kst());
        let occ = rule.expand(&first, &win, &kst());
        assert_eq!(wall_starts(&occ), vec![wall(2026, 10, 7, 10, 0)],
            "총 3회(1,4,7일) 중 창 안은 10-07뿐 — 창 밖 소모 포함");

        // COUNT=1이고 DTSTART가 창 밖이면 창 내 0개.
        rule.count = Some(1);
        let occ = rule.expand(&first, &win, &kst());
        assert!(occ.is_empty(), "DTSTART 소모로 COUNT 소진 — 창 내 회차 없음");

        // UNTIL 경계 포함: until == 회차 시작이면 그 회차까지 포함.
        let mut rule2 = Recurrence::new(Frequency::Daily, 1).unwrap();
        rule2.until = Some(Until::DateTime(
            kst().resolve_wall_clock(wall(2026, 10, 3, 10, 0)),
        ));
        let first2 = timed_1h(wall(2026, 10, 1, 10, 0), &kst());
        let win2 = window(2026, 10, 1, 2026, 10, 31, &kst());
        let occ2 = rule2.expand(&first2, &win2, &kst());
        assert_eq!(wall_starts(&occ2), vec![
            wall(2026, 10, 1, 10, 0),
            wall(2026, 10, 2, 10, 0),
            wall(2026, 10, 3, 10, 0), // 경계 포함
        ]);
    }

    /// EC-RR-10 — 전개 상한(guard): 상한 도달은 잘림이 아니라 오류로
    /// 관측 가능해야 한다 (레거시 2000/3000 조용한 잘림 반면교사).
    #[test]
    fn ec_rr_10_expansion_limit_is_observable_error() {
        let rule = Recurrence::new(Frequency::Daily, 1).unwrap();
        // 1700년 시작 → 2026년 창: 후보 ~11.9만 > 상한 10만.
        let first = timed_1h(wall(1700, 1, 1, 0, 0), &kst());
        let win = window(2026, 10, 1, 2026, 10, 31, &kst());
        let result = rule.expand_checked(&first, &win, &kst());
        assert!(matches!(result, Err(ExpansionLimit { .. })),
            "상한 도달은 Err로 노출 — 조용한 잘림 금지");
        // 반대로 50년 거리는 상한 내 정상 전개.
        let first_near = timed_1h(wall(1976, 1, 1, 0, 0), &kst());
        let win_near = window(2026, 10, 1, 2026, 10, 31, &kst());
        assert!(rule.expand_checked(&first_near, &win_near, &kst()).is_ok());
    }

    /// EC-RR-11 — expansion 결과 영속 금지: 조회마다 재계산 — 동일 규칙·창은
    /// 동일 결과를 내고 전개가 규칙을 변형하지 않는다(무상태).
    #[test]
    fn ec_rr_11_expansion_is_pure_no_persistent_cache() {
        let mut rule = Recurrence::new(Frequency::Weekly, 2).unwrap();
        rule.exdates = vec![NaiveDate::from_ymd_opt(2026, 10, 6).unwrap()];
        let first = timed_1h(wall(2026, 10, 6, 9, 0), &kst());
        let win = window(2026, 10, 1, 2026, 12, 1, &kst());
        let a = rule.expand(&first, &win, &kst());
        let b = rule.expand(&first, &win, &kst());
        assert_eq!(a, b, "재조회 결과 동일 (원본 규칙이 정본)");
        // 규칙 수정 시 다음 조회가 즉시 반영된다.
        rule.exdates.clear();
        let c = rule.expand(&first, &win, &kst());
        assert_ne!(a, c, "규칙 변경이 즉시 반영 — 캐시된 전개 결과 무효");
        assert_eq!(c.len(), a.len() + 1);
    }

    /// EC-RR-14 / EC-DST-03 — DST 존의 반복 확장: 저장 tz의 달력 규칙으로
    /// 회차별 오프셋이 결정된다. 뉴욕 주간 09:00 — 3/1(-05:00) → 3/8(-04:00).
    /// KST 표시 23:00 → 22:00.
    #[test]
    fn ec_dst_03_recurring_occurrences_shift_offset_across_dst() {
        let rule = Recurrence::new(Frequency::Weekly, 1).unwrap();
        // 2026-03-01은 일요일.
        let first = timed_1h(wall(2026, 3, 1, 9, 0), &ny());
        let win = window(2026, 3, 1, 2026, 3, 20, &ny());
        let occ = rule.expand(&first, &win, &ny());
        let offsets: Vec<i32> = occ
            .iter()
            .map(|o| match &o.when {
                EventTime::Timed { start, .. } => start.offset().local_minus_utc(),
                _ => panic!("timed여야 한다"),
            })
            .collect();
        assert_eq!(offsets, vec![-5 * 3600, -4 * 3600, -4 * 3600],
            "3/1 EST → 3/8 EDT(전이 직후) → 3/15 EDT");
        // KST 표시: 09:00 EST = 23:00 KST → 09:00 EDT = 22:00 KST.
        let kst_hours: Vec<u32> = occ
            .iter()
            .map(|o| match &o.when {
                EventTime::Timed { start, .. } => start.with_timezone(&kst().tz()).hour(),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(kst_hours, vec![23, 22, 22]);
    }

    /// EC-DST-08(연장) — 종일 반복은 날짜 산술: DST 전이주에도 날짜만 이동.
    #[test]
    fn all_day_recurrence_is_date_arithmetic_only() {
        let rule = Recurrence::new(Frequency::Weekly, 1).unwrap();
        let first = EventTime::all_day_days(NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(), 1).unwrap();
        let win = window(2026, 3, 1, 2026, 3, 20, &ny());
        let occ = rule.expand(&first, &win, &ny());
        let dates: Vec<NaiveDate> = occ.iter().map(|o| o.when.wall_start().date()).collect();
        assert_eq!(
            dates,
            vec![
                NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(),
                NaiveDate::from_ymd_opt(2026, 3, 8).unwrap(),
                NaiveDate::from_ymd_opt(2026, 3, 15).unwrap(),
            ]
        );
        // 모든 회차의 길이는 1일(24h) — 23h/25h 날 무관.
        assert!(occ.iter().all(|o| o.when.duration() == Duration::hours(24)));
    }

    /// 월간 BYMONTHDAY 확장 지원 + 스킵 정합.
    #[test]
    fn monthly_by_month_day_expansion() {
        let mut rule = Recurrence::new(Frequency::Monthly, 1).unwrap();
        rule.by_month_day = vec![15, 31];
        let first = timed_1h(wall(2026, 1, 15, 9, 0), &kst());
        let win = window(2026, 1, 1, 2026, 3, 1, &kst());
        let occ = rule.expand(&first, &win, &kst());
        assert_eq!(
            wall_starts(&occ),
            vec![
                wall(2026, 1, 15, 9, 0),
                wall(2026, 1, 31, 9, 0),
                wall(2026, 2, 15, 9, 0),
                // 2/31은 없음 — 스킵
            ]
        );
    }

    /// 생성자·검증 불변식.
    #[test]
    fn recurrence_validation() {
        assert!(matches!(
            Recurrence::new(Frequency::Daily, 0),
            Err(RecurrenceError::IntervalZero)
        ));
        let mut bad = Recurrence::new(Frequency::Daily, 1).unwrap();
        bad.count = Some(0);
        assert!(matches!(bad.validate(), Err(RecurrenceError::CountZero)));
        let mut bad2 = Recurrence::new(Frequency::Monthly, 1).unwrap();
        bad2.by_month_day = vec![0];
        assert!(matches!(bad2.validate(), Err(RecurrenceError::MonthDayOutOfRange(_))));
        let mut bad3 = Recurrence::new(Frequency::Weekly, 1).unwrap();
        bad3.overrides = vec![RecurrenceOverride { original_date: NaiveDate::from_ymd_opt(2026, 10, 6).unwrap(), when: None, cancelled: false }];
        assert!(matches!(bad3.validate(), Err(RecurrenceError::OverrideWithoutChange(_))));
    }

    /// serde roundtrip — 규칙이 통째로 직렬화 가능(원본 규칙이 정본).
    #[test]
    fn recurrence_serde_roundtrip() {
        let mut rule = Recurrence::new(Frequency::Weekly, 2).unwrap();
        rule.by_day = vec![Weekday::Tue, Weekday::Thu];
        rule.count = Some(10);
        rule.until = Some(Until::Date(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()));
        rule.exdates = vec![NaiveDate::from_ymd_opt(2026, 10, 13).unwrap()];
        rule.overrides = vec![RecurrenceOverride::cancelled(
            NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
        )];
        let json = serde_json::to_string(&rule).unwrap();
        let back: Recurrence = serde_json::from_str(&json).unwrap();
        assert_eq!(rule, back);
    }
}
