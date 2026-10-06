//! 시간 모델 (PRD §8, §8.3) — 이 crate의 정확도 심장부.
//!
//! 계약 요약:
//! - All-day event의 끝은 **exclusive**로 통일한다.
//! - Timed event는 `DateTime<FixedOffset>` 절대 시각 + IANA 타임존 이름
//!   (`TzName`)을 값에 함께 가진다. 단순 local datetime string을 canonical
//!   state로 저장하지 않는다. chrono의 `Tz`는 제공되는 타입 별칭이 아니며
//!   `TimeZone`은 trait이므로 `DateTime<Tz>`는 컴파일되지 않는다(E0782/E0412,
//!   PRD §8) — 제네릭 `Tz: TimeZone`도 도메인 필드로 쓰지 않는다.
//! - 직렬화: Timed는 RFC 3339 오프셋 포함 문자열 + `tz` IANA 이름 별도
//!   컬럼/필드 (§8.3 — 오프셋만 저장하면 DST 이후 재계산이 불가능).
//! - DST 전이대 해석 정책(미결정 항목 §8-1/§8-6의 이 구현의 결정):
//!   봄 gap은 **클리핑**(Google 방식, 원본 wall-clock 보존은 provider가
//!   담당), 가을 ambiguity는 **첫 해석**(이른 offset) 채택 + 오프셋을 값에
//!   고정해 재해석을 방지 (EC-DST-01/02).

use chrono::{
    DateTime, Duration, FixedOffset, LocalResult, NaiveDate, NaiveDateTime, Offset, TimeZone,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

// ---------------------------------------------------------------------------
// TzName
// ---------------------------------------------------------------------------

/// IANA 타임존 이름 newtype. 예: `"Asia/Seoul"` (PRD §8).
///
/// 생성 시 유효성 검사를 수행한다 — 무효 이름이 canonical 상태로 스며드는
/// 것을 생성자에서 차단한다. DST 재계산에는 이 이름의 달력 규칙을 쓴다.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TzName(String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidTimeZone(pub String);

impl std::fmt::Display for InvalidTimeZone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "유효하지 않은 IANA 타임존 이름: {:?}", self.0)
    }
}
impl std::error::Error for InvalidTimeZone {}

impl TzName {
    /// IANA 이름 검증 생성자. `chrono-tz` 이름표와 대조한다.
    pub fn new(name: &str) -> Result<Self, InvalidTimeZone> {
        use std::str::FromStr;
        chrono_tz::Tz::from_str(name)
            .map_err(|_| InvalidTimeZone(name.to_string()))?;
        Ok(Self(name.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// 달력 규칙 조회용 `chrono-tz` 값. 이름 파싱은 이진 탐색이라 저렴하고,
    /// 결과를 캐시하지 않는다(도메인은 무상태).
    pub fn tz(&self) -> chrono_tz::Tz {
        use std::str::FromStr;
        chrono_tz::Tz::from_str(&self.0).expect("생성 시 검증했으므로 항상 유효")
    }

    /// wall-clock이 이 존에서 **존재하지 않는** 시각(gap)인가 (봄 전이).
    pub fn is_gap(&self, wall: NaiveDateTime) -> bool {
        matches!(self.tz().from_local_datetime(&wall), LocalResult::None)
    }

    /// wall-clock이 이 존에서 **두 번 존재하는** 시각(ambiguous)인가 (가을 전이).
    pub fn is_ambiguous(&self, wall: NaiveDateTime) -> bool {
        matches!(
            self.tz().from_local_datetime(&wall),
            LocalResult::Ambiguous(_, _)
        )
    }

    /// wall-clock(`NaiveDateTime`)을 이 존의 달력 규칙으로 절대 시각에 고정한다.
    ///
    /// 정책 (미결정 항목 §8-1 채택 — EC-DST-01):
    /// - Single → 그대로.
    /// - Ambiguous → **첫 해석**(절대 시각이 이른 쪽, 통상 DST offset) 채택.
    ///   사용자가 두 번째 해석을 명시 선택하는 것은 v1 범위 밖이다 (EC-DST-02).
    /// - Gap(봄, 존재하지 않는 시각) → **클리핑**(Google 방식). 하루 전·후
    ///   오프셋 차이만큼 앞으로 밀어 다음 유효 시각으로 정규화한다.
    ///   예: America/New_York 2026-03-08 02:30 → 03:30 EDT.
    pub fn resolve_wall_clock(&self, wall: NaiveDateTime) -> DateTime<FixedOffset> {
        let tz = self.tz();
        match tz.from_local_datetime(&wall) {
            LocalResult::Single(dt) => dt.fixed_offset(),
            LocalResult::Ambiguous(earliest, _) => earliest.fixed_offset(),
            LocalResult::None => {
                let before = tz
                    .from_local_datetime(&(wall - Duration::days(1)))
                    .single()
                    .expect("하루 전 시각은 항상 유효");
                let after = tz
                    .from_local_datetime(&(wall + Duration::days(1)))
                    .single()
                    .expect("하루 후 시각은 항상 유효");
                let shift_secs = after.offset().fix().local_minus_utc()
                    - before.offset().fix().local_minus_utc();
                let clipped = wall + Duration::seconds(shift_secs as i64);
                tz.from_local_datetime(&clipped)
                    .single()
                    .map(|dt| dt.fixed_offset())
                    .unwrap_or_else(|| after.fixed_offset())
            }
        }
    }
}

impl Serialize for TzName {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TzName {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(d)?;
        TzName::new(&raw).map_err(serde::de::Error::custom)
    }
}

// ---------------------------------------------------------------------------
// EventTime
// ---------------------------------------------------------------------------

/// [`EventTime`] 불변식 위반 오류.
#[derive(Debug, Clone, PartialEq)]
pub enum EventTimeError {
    /// All-day end가 start 이하 (EC-AD-10 — 거부 정책 채택).
    AllDayEndNotAfterStart { start: NaiveDate, end_exclusive: NaiveDate },
    /// Timed end가 start보다 이전. (end == start의 0길이는 허용한다 —
    /// provider의 0길이 폴백 정규화는 provider 계층 책임.)
    TimedEndBeforeStart {
        start: DateTime<FixedOffset>,
        end: DateTime<FixedOffset>,
    },
    AllDayZeroDays,
    /// 조회창 start >= end (빈 창).
    EmptyRange {
        start: DateTime<FixedOffset>,
        end: DateTime<FixedOffset>,
    },
}

impl std::fmt::Display for EventTimeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AllDayEndNotAfterStart { start, end_exclusive } => write!(
                f,
                "종일 이벤트의 end_exclusive({end_exclusive})는 start({start})보다 \
                 이후여야 한다 — end ≤ start 입력은 거부한다 (EC-AD-10)"
            ),
            Self::TimedEndBeforeStart { start, end } => write!(
                f,
                "timed 이벤트의 end({end})가 start({start})보다 이전이다"
            ),
            Self::AllDayZeroDays => write!(f, "종일 이벤트는 최소 1일이어야 한다"),
            Self::EmptyRange { start, end } => {
                write!(f, "조회창 end({end})가 start({start})보다 이후여야 한다")
            }
        }
    }
}
impl std::error::Error for EventTimeError {}

/// 이벤트 시간 표현 (PRD §8).
///
/// - `AllDay` — 날짜 전용, **floating**(존 독립, EC-AD-05). end는 배타적.
/// - `Timed` — 고정 오프셋 절대 시각 + 원본 존 이름. DST 회차 계산은
///   `tz`의 달력 규칙을 따른다 (§8.3).
///
/// 불변식(생성자·역직렬화 파서에서 거부):
/// - `AllDay`: `end_exclusive > start` (EC-AD-10 — 거부 정책).
/// - `Timed`: `end >= start`.
#[derive(Debug, Clone, PartialEq)]
pub enum EventTime {
    AllDay {
        start: NaiveDate,
        end_exclusive: NaiveDate,
    },
    Timed {
        start: DateTime<FixedOffset>,
        end: DateTime<FixedOffset>,
        tz: TzName,
    },
}

impl EventTime {
    /// 종일 이벤트 (end 배타적 지정). `end_exclusive <= start`는 거부한다.
    pub fn all_day(start: NaiveDate, end_exclusive: NaiveDate) -> Result<Self, EventTimeError> {
        if end_exclusive <= start {
            return Err(EventTimeError::AllDayEndNotAfterStart { start, end_exclusive });
        }
        Ok(Self::AllDay { start, end_exclusive })
    }

    /// 종일 이벤트 (일수 지정, 최소 1일). EC-AD-01: 1일 = start 다음날 end.
    pub fn all_day_days(start: NaiveDate, days: u32) -> Result<Self, EventTimeError> {
        if days == 0 {
            return Err(EventTimeError::AllDayZeroDays);
        }
        let end_exclusive = start + Duration::days(days as i64);
        Self::all_day(start, end_exclusive)
    }

    /// timed 이벤트 — 절대 시각 + 원본 존. `end < start`는 거부한다.
    pub fn timed(
        start: DateTime<FixedOffset>,
        end: DateTime<FixedOffset>,
        tz: TzName,
    ) -> Result<Self, EventTimeError> {
        if end < start {
            return Err(EventTimeError::TimedEndBeforeStart { start, end });
        }
        Ok(Self::Timed { start, end, tz })
    }

    /// provider가 오프셋 없는 **로컬 네이티브 문자열**(MS Graph `Prefer`
    /// 헤더 응답 — 계약 문서 §3.4, Notion 로컬 네이티브 — §6.5)을 줄 때의
    /// canonical 흡수 경로. wall-clock을 `tz` 규칙으로 고정한다(gap 클리핑·
    /// ambiguity 첫 해석 정책 포함). naive 문자열이 canonical state로
    /// 저장되는 일은 이 경로 외에 없다.
    pub fn from_wall_clock(
        wall_start: NaiveDateTime,
        wall_end: NaiveDateTime,
        tz: TzName,
    ) -> Result<Self, EventTimeError> {
        Self::timed(
            tz.resolve_wall_clock(wall_start),
            tz.resolve_wall_clock(wall_end),
            tz,
        )
    }

    pub fn is_all_day(&self) -> bool {
        matches!(self, EventTime::AllDay { .. })
    }

    /// wall-clock 시작 (timed는 원본 로컬 표기, all-day는 시작일 자정).
    pub fn wall_start(&self) -> NaiveDateTime {
        match self {
            EventTime::AllDay { start, .. } => start.and_hms_opt(0, 0, 0).expect("자정"),
            EventTime::Timed { start, .. } => start.naive_local(),
        }
    }

    /// 저장 존 (all-day는 floating이므로 없다 — `None`).
    pub fn tz(&self) -> Option<&TzName> {
        match self {
            EventTime::AllDay { .. } => None,
            EventTime::Timed { tz, .. } => Some(tz),
        }
    }

    /// 길이. Timed는 **절대 시각 차이**(DST 전이대 관통 시 3h/1h 실측 —
    /// EC-DST-04/05), AllDay는 일수×24h(달력 길이 — DST 무관, EC-DST-08).
    pub fn duration(&self) -> Duration {
        match self {
            EventTime::AllDay { start, end_exclusive } => {
                Duration::days((*end_exclusive - *start).num_days())
            }
            EventTime::Timed { start, end, .. } => *end - *start,
        }
    }

    /// 조회창 비교용 절대 구간. Timed는 저장값 그대로, AllDay는 `view_tz`
    /// 기준 자정 스팬으로 절대화한다 (floating date를 특정 뷰에서 배치하려면
    /// 해석 존이 필요하다 — EC-AD-05의 "표시만 변환" 원칙과 동일).
    pub fn absolute_span(
        &self,
        view_tz: &TzName,
    ) -> (DateTime<FixedOffset>, DateTime<FixedOffset>) {
        match self {
            EventTime::AllDay { start, end_exclusive } => {
                let s = view_tz.resolve_wall_clock(start.and_hms_opt(0, 0, 0).expect("자정"));
                let e = view_tz
                    .resolve_wall_clock(end_exclusive.and_hms_opt(0, 0, 0).expect("자정"));
                (s, e)
            }
            EventTime::Timed { start, end, .. } => (*start, *end),
        }
    }

    /// 이 이벤트가 `instant`보다 **이전에 끝나는가** (range 질의 헬퍼,
    /// §10.4 ±120일 조회창 대비). 경계(끝 == instant)는 "이전에 끝남".
    pub fn ends_before(&self, instant: DateTime<FixedOffset>, view_tz: &TzName) -> bool {
        let (_, end) = self.absolute_span(view_tz);
        end <= instant
    }

    /// 이 이벤트가 `instant`보다 **이후에 시작하는가**.
    /// 경계(시작 == instant)는 "이후에 시작" 아님.
    pub fn begins_after(&self, instant: DateTime<FixedOffset>, view_tz: &TzName) -> bool {
        let (start, _) = self.absolute_span(view_tz);
        start > instant
    }

    /// 절대 시각 조회창과 겹치는가 (경계 접촉은 겹침 아님 — EC-LG-06).
    pub fn overlaps_range(&self, range: &TimeRange, view_tz: &TzName) -> bool {
        let (s, e) = self.absolute_span(view_tz);
        s < range.end && range.start < e
    }

    /// 두 이벤트 시간의 겹침 판정 (EC-LG-06). 경계 접촉(종료=시작)은 겹침이
    /// 아니다. 종일 ↔ timed 비교는 `view_tz`에서 종일을 절대화해 판정한다.
    pub fn overlaps(&self, other: &EventTime, view_tz: &TzName) -> bool {
        let (as_, ae) = self.absolute_span(view_tz);
        let (bs, be) = other.absolute_span(view_tz);
        as_ < be && bs < ae
    }
}

// --------------------------- serde ---------------------------

/// 직렬화 형태 (§8.3): Timed는 RFC 3339 오프셋 포함 + `tz` IANA 이름 별도.
/// 역직렬화 시 불변식을 재검증한다 — "생성자/파서에서 거부"의 파서 쪽.
#[derive(Serialize, Deserialize)]
enum EventTimeRepr {
    AllDay {
        start: NaiveDate,
        end_exclusive: NaiveDate,
    },
    Timed {
        start: DateTime<FixedOffset>,
        end: DateTime<FixedOffset>,
        tz: TzName,
    },
}

impl From<EventTime> for EventTimeRepr {
    fn from(v: EventTime) -> Self {
        match v {
            EventTime::AllDay { start, end_exclusive } => {
                Self::AllDay { start, end_exclusive }
            }
            EventTime::Timed { start, end, tz } => Self::Timed { start, end, tz },
        }
    }
}

impl Serialize for EventTime {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        EventTimeRepr::from(self.clone()).serialize(s)
    }
}

impl<'de> Deserialize<'de> for EventTime {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let repr = EventTimeRepr::deserialize(d)?;
        match repr {
            EventTimeRepr::AllDay { start, end_exclusive } => {
                EventTime::all_day(start, end_exclusive).map_err(serde::de::Error::custom)
            }
            EventTimeRepr::Timed { start, end, tz } => {
                EventTime::timed(start, end, tz).map_err(serde::de::Error::custom)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// TimeRange
// ---------------------------------------------------------------------------

/// 절대 시각 조회창 (§10.4 — 부팅·주기 동기화 `[now−120일, now+120일]`,
/// end는 배타적).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeRange {
    pub start: DateTime<FixedOffset>,
    pub end: DateTime<FixedOffset>,
}

impl TimeRange {
    /// end <= start인 창은 무의미하므로 거부한다.
    pub fn new(
        start: DateTime<FixedOffset>,
        end: DateTime<FixedOffset>,
    ) -> Result<Self, EventTimeError> {
        if end <= start {
            return Err(EventTimeError::EmptyRange { start, end });
        }
        Ok(Self { start, end })
    }

    /// PRD §10.4 기본 표시 창: `[now − 120일, now + 120일]`.
    pub fn default_display_window(now: DateTime<FixedOffset>) -> Self {
        Self {
            start: now - Duration::days(120),
            end: now + Duration::days(120),
        }
    }

    /// 창 길이(절대).
    pub fn duration(&self) -> Duration {
        self.end - self.start
    }

    /// 이 창과 절대 구간의 겹침(경계 접촽 제외).
    pub fn overlaps(
        &self,
        start: DateTime<FixedOffset>,
        end: DateTime<FixedOffset>,
    ) -> bool {
        start < self.end && self.start < end
    }
}

/// PRD §10.4 기본 표시 창 폭(일) — 레거시 ±120일 준거.
pub const DEFAULT_DISPLAY_WINDOW_DAYS: i64 = 120;

// ---------------------------------------------------------------------------
// 테스트 — docs/phase0/datetime-edge-cases.md EC-ID 전수 (도메인 검증 가능분)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Timelike;

    fn ny_2026(m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap()
    }

    fn kst() -> TzName {
        TzName::new("Asia/Seoul").unwrap()
    }

    fn ny() -> TzName {
        TzName::new("America/New_York").unwrap()
    }

    fn berlin() -> TzName {
        TzName::new("Europe/Berlin").unwrap()
    }

    // ---------------- KST ----------------

    /// EC-KST-01 — KST timed 생성·저장: RFC 3339 `+09:00` + tz=Asia/Seoul,
    /// UTC와 1:1 상호변환.
    #[test]
    fn ec_kst_01_kst_timed_stored_as_rfc3339_with_tz() {
        let et = EventTime::from_wall_clock(ny_2026(10, 1, 10, 0), ny_2026(10, 1, 11, 0), kst()).unwrap();
        match &et {
            EventTime::Timed { start, end, tz } => {
                assert_eq!(start.to_rfc3339(), "2026-10-01T10:00:00+09:00");
                assert_eq!(end.to_rfc3339(), "2026-10-01T11:00:00+09:00");
                assert_eq!(tz.as_str(), "Asia/Seoul");
                // UTC 상호변환 1:1
                assert_eq!(start.with_timezone(&chrono::Utc).to_rfc3339(), "2026-10-01T01:00:00+00:00");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }
    }

    /// EC-KST-02 — 타 존 이벤트를 KST에서 표시: 원본 오프셋·tz 보존,
    /// 표시만 변환.
    #[test]
    fn ec_kst_02_ny_event_displayed_in_kst_23_00() {
        let start = DateTime::parse_from_rfc3339("2026-10-01T10:00:00-04:00").unwrap();
        let et = EventTime::timed(
            start,
            start + Duration::hours(1),
            ny(),
        )
        .unwrap();
        match &et {
            EventTime::Timed { start, tz, .. } => {
                let shown = start.with_timezone(&kst().tz());
                assert_eq!((shown.date_naive(), shown.hour()), (NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(), 23));
                // 원본 보존
                assert_eq!(start.offset().local_minus_utc(), -4 * 3600);
                assert_eq!(tz.as_str(), "America/New_York");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }
    }

    /// EC-KST-03 — UTC(Z 접미) 이벤트 표시: KST 10-02 00:00, 날짜 하루 넘어감.
    #[test]
    fn ec_kst_03_utc_z_suffix_crosses_kst_midnight() {
        let start = DateTime::parse_from_rfc3339("2026-10-01T15:00:00Z").unwrap();
        let shown = start.with_timezone(&kst().tz());
        assert_eq!(shown.date_naive(), NaiveDate::from_ymd_opt(2026, 10, 2).unwrap());
        assert_eq!((shown.hour(), shown.minute()), (0, 0));
    }

    /// EC-KST-04 — KST는 DST 없음: 3월/11월 오프셋 연중 고정 +09:00.
    #[test]
    fn ec_kst_04_kst_has_no_dst() {
        for (m, d) in [(3, 8), (3, 29), (11, 1), (11, 15)] {
            let wall = NaiveDate::from_ymd_opt(2026, m, d)
                .unwrap()
                .and_hms_opt(12, 0, 0)
                .unwrap();
            assert!(!kst().is_gap(wall), "KST에 gap이 있으면 안 된다 ({m}-{d})");
            assert!(!kst().is_ambiguous(wall), "KST에 ambiguous가 있으면 안 된다 ({m}-{d})");
            let resolved = kst().resolve_wall_clock(wall);
            assert_eq!(resolved.offset().local_minus_utc(), 9 * 3600);
        }
    }

    /// EC-KST-05 — 동률: 같은 날 00:30 KST와 전날 15:30Z는 동일 절대 시각.
    /// tie-break 규칙(절대 시작 → ULID id)은 event.rs에서 검증한다.
    #[test]
    fn ec_kst_05_equal_instants_across_representations() {
        let a = kst().resolve_wall_clock(ny_2026(10, 1, 0, 30));
        let b = DateTime::parse_from_rfc3339("2026-09-30T15:30:00Z").unwrap();
        assert_eq!(a, b, "00:30 KST == 전날 15:30Z (같은 절대 시각)");
    }

    // ---------------- DST ----------------

    /// EC-DST-01 — 봄 gap(존재하지 않는 시각): 클리핑 정책(권고 채택).
    /// NY 2026-03-08 02:30 → 03:30 EDT(-04:00).
    #[test]
    fn ec_dst_01_spring_gap_clipped_forward() {
        let wall = ny_2026(3, 8, 2, 30);
        assert!(ny().is_gap(wall), "2026-03-08 02:30 NY는 gap이어야 한다");
        let resolved = ny().resolve_wall_clock(wall);
        assert_eq!(resolved.to_rfc3339(), "2026-03-08T03:30:00-04:00");
    }

    /// EC-DST-02 — 가을 ambiguity: 첫 해석(EDT) 채택 + 오프셋 고정.
    #[test]
    fn ec_dst_02_fall_ambiguity_first_interpretation() {
        let wall = ny_2026(11, 1, 1, 30);
        assert!(ny().is_ambiguous(wall), "2026-11-01 01:30 NY는 ambiguous여야 한다");
        let resolved = ny().resolve_wall_clock(wall);
        assert_eq!(resolved.offset().local_minus_utc(), -4 * 3600, "첫 해석 = EDT");
        assert_eq!(resolved.to_rfc3339(), "2026-11-01T01:30:00-04:00");
    }

    /// EC-DST-04 — DST 전이대 관통 단일 이벤트: 실제 길이 3시간.
    #[test]
    fn ec_dst_04_fall_back_event_lasts_3_hours() {
        let et = EventTime::from_wall_clock(
            ny_2026(11, 1, 0, 30),
            ny_2026(11, 1, 2, 30),
            ny(),
        )
        .unwrap();
        assert_eq!(et.duration(), Duration::hours(3), "wall-clock 차 2h가 아니라 절대 차 3h");
    }

    /// EC-DST-05 — 봄 gap 통과 단일 이벤트: 실제 길이 2시간.
    #[test]
    fn ec_dst_05_spring_gap_event_lasts_2_hours() {
        let et = EventTime::from_wall_clock(
            ny_2026(3, 8, 1, 30),
            ny_2026(3, 8, 4, 30),
            ny(),
        )
        .unwrap();
        assert_eq!(et.duration(), Duration::hours(2), "02:00–03:00 소실 구간");
    }

    /// EC-DST-06 — 유럽·미국 전이일 불일치: 2026-03-08은 NY만 전이.
    #[test]
    fn ec_dst_06_us_eu_transition_dates_differ() {
        let wall = ny_2026(3, 8, 9, 0);
        let ny_off = ny().resolve_wall_clock(wall).offset().local_minus_utc();
        let be_off = berlin().resolve_wall_clock(wall).offset().local_minus_utc();
        assert_eq!(ny_off, -4 * 3600, "미국 전이일 — EDT");
        assert_eq!(be_off, 1 * 3600, "베를린은 아직 CET (+01:00)");
        // 유럽 전이일(2026-03-29)에는 반전
        let wall2 = ny_2026(3, 29, 9, 0);
        assert_eq!(berlin().resolve_wall_clock(wall2).offset().local_minus_utc(), 2 * 3600);
    }

    /// EC-DST-07 — 반면교사: 오프셋만 저장하면 DST 후 재계산 불가.
    /// TzName을 함께 저장하므로 3월/11월 회차 오프셋을 결정할 수 있다.
    /// (스토리지 NOT NULL 강제는 Phase 2 이관.)
    #[test]
    fn ec_dst_07_tz_name_enables_post_dst_recalculation() {
        // 저장 규칙에 따라 wall-clock 09:00 + TzName만 있으면:
        let mar_before = ny().resolve_wall_clock(ny_2026(3, 1, 9, 0));
        let mar_after = ny().resolve_wall_clock(ny_2026(3, 15, 9, 0));
        let nov = ny().resolve_wall_clock(ny_2026(11, 15, 9, 0));
        assert_eq!(mar_before.offset().local_minus_utc(), -5 * 3600);
        assert_eq!(mar_after.offset().local_minus_utc(), -4 * 3600);
        assert_eq!(nov.offset().local_minus_utc(), -5 * 3600);
        // 오프셋(-05:00) 단독 저장 시 3/15 09:00을 -05:00로 고정하는 모순은
        // tz 이름이 없으면 **결정 불가능**하다 — 스키마가 tz를 강제하는 이유.
    }

    /// EC-DST-08 — 종일(date-only)은 DST 영향 없음: 1일은 항상 1일.
    #[test]
    fn ec_dst_08_all_day_immune_to_dst() {
        // 뉴욕 전이일을 하루 종일 이벤트로 잡아도 달력 길이는 1일.
        let et = EventTime::all_day_days(NaiveDate::from_ymd_opt(2026, 3, 8).unwrap(), 1).unwrap();
        assert_eq!(et.duration(), Duration::hours(24));
        // 복수일도 일수×24h — 23h/25h 날과 무관.
        let et3 = EventTime::all_day_days(NaiveDate::from_ymd_opt(2026, 3, 8).unwrap(), 3).unwrap();
        assert_eq!(et3.duration(), Duration::hours(72));
    }

    /// EC-DST-09 — 자정 직후 전이 존(America/Santiago)의 00:30 처리.
    /// 전이일을 하드코딩하지 않고 2026년을 스캔해 gap을 찾은 뒤 클리핑
    /// 정책이 뉴욕과 동일하게 적용됨을 검증 (미결정 항목 §8-6 결정:
    /// chrono-tz 동작 = gap 클리핑으로 흡수).
    #[test]
    fn ec_dst_09_santiago_midnight_transition_policy() {
        let santiago = TzName::new("America/Santiago").unwrap();
        let mut gap_found: Option<(NaiveDate, u32)> = None;
        let mut d = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        while d <= end && gap_found.is_none() {
            for h in 0..=3u32 {
                let wall = d.and_hms_opt(h, 30, 0).unwrap();
                if santiago.is_gap(wall) {
                    gap_found = Some((d, h));
                    break;
                }
            }
            d += Duration::days(1);
        }
        let (day, hour) = gap_found.expect("Santiago 2026에는 자정 근처 gap이 존재해야 한다");
        // gap 회차도 클리핑으로 절대 시각이 결정된다 (skip이 아님).
        let wall = day.and_hms_opt(hour, 30, 0).unwrap();
        let resolved = santiago.resolve_wall_clock(wall);
        assert!(resolved.naive_local() > wall, "클리핑은 항상 앞(이른 시각 방향 회차)으로 민다");
        let _ = resolved; // 날짜 specifics는 tzdb에 위임 — 정책 일관성이 계약
    }

    // ---------------- All-day ----------------

    /// EC-AD-01 — 종일 1일: end = start + 1일(배타적), 표시일은 하루.
    #[test]
    fn ec_ad_01_single_day_exclusive_end() {
        let et = EventTime::all_day_days(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(), 1).unwrap();
        match et {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start, NaiveDate::from_ymd_opt(2026, 10, 1).unwrap());
                assert_eq!(end_exclusive, NaiveDate::from_ymd_opt(2026, 10, 2).unwrap());
            }
            other => panic!("AllDay여야 한다: {other:?}"),
        }
    }

    /// EC-AD-02 — 종일 복수일: 마지막 렌더링 날 = end − 1일.
    #[test]
    fn ec_ad_02_multi_day_last_rendered_day() {
        let et = EventTime::all_day(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(), NaiveDate::from_ymd_opt(2026, 10, 4).unwrap()).unwrap();
        match et {
            EventTime::AllDay { end_exclusive, .. } => {
                let last = end_exclusive - Duration::days(1);
                assert_eq!(last, NaiveDate::from_ymd_opt(2026, 10, 3).unwrap());
            }
            other => panic!("AllDay여야 한다: {other:?}"),
        }
    }

    /// EC-AD-05 — 종일은 존 독립(floating): 어느 뷰 존에서 조회해도
    /// 같은 날짜에 배치된다.
    #[test]
    fn ec_ad_05_all_day_is_zone_independent() {
        let et = EventTime::all_day_days(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(), 1).unwrap();
        // KST 뷰와 NY 뷰 어느 쪽 조회창에서도 10-01 하루에만 겹친다.
        for view in [&kst(), &ny()] {
            let day_window = |y: i32, m: u32, d: u32| {
                let midnight = NaiveDate::from_ymd_opt(y, m, d)
                    .unwrap()
                    .and_hms_opt(0, 0, 0)
                    .unwrap();
                TimeRange::new(
                    view.resolve_wall_clock(midnight),
                    view.resolve_wall_clock(midnight + Duration::days(1)),
                )
                .unwrap()
            };
            assert!(et.overlaps_range(&day_window(2026, 10, 1), view), "10-01 창에는 겹쳐야 한다");
            assert!(!et.overlaps_range(&day_window(2026, 10, 2), view), "10-02 창에는 겹치면 안 된다");
            assert!(!et.overlaps_range(&day_window(2026, 9, 30), view), "09-30 창에도 겹치면 안 된다");
        }
    }

    /// EC-AD-06 — 자정 경과 timed(cross-midnight): 양쪽 날짜에 모두 표시.
    #[test]
    fn ec_ad_06_cross_midnight_appears_on_both_days() {
        let et = EventTime::from_wall_clock(
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(23, 0, 0).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 2).unwrap().and_hms_opt(1, 0, 0).unwrap(),
            kst(),
        )
        .unwrap();
        let tz = kst();
        let day = |m: u32, d: u32| {
            TimeRange::new(
                tz.resolve_wall_clock(NaiveDate::from_ymd_opt(2026, m, d).unwrap().and_hms_opt(0, 0, 0).unwrap()),
                tz.resolve_wall_clock(NaiveDate::from_ymd_opt(2026, m, d).unwrap().and_hms_opt(23, 59, 59).unwrap()),
            )
            .unwrap()
        };
        assert!(et.overlaps_range(&day(10, 1), &tz), "10-01에 표시");
        assert!(et.overlaps_range(&day(10, 2), &tz), "10-02에도 표시 (이어짐)");
        assert!(!et.is_all_day(), "종일로 오인하면 안 된다");
    }

    /// EC-AD-07 — 00:00 시작 timed는 종일이 아니다. 판정은 시각 값이 아니라
    /// 표현(필드 부재)으로 한다 — canonical 타입에서는 variant 분리 자체가
    /// 판정이다 (provider의 필드 기반 판별은 Phase 3).
    #[test]
    fn ec_ad_07_midnight_timed_is_not_all_day() {
        let midnight_timed = EventTime::from_wall_clock(
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(0, 0, 0).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(1, 0, 0).unwrap(),
            kst(),
        )
        .unwrap();
        assert!(!midnight_timed.is_all_day(), "T00:00 시작이라도 Timed는 종일이 아니다");
    }

    /// EC-AD-10 — 종일 end ≤ start 방어: 거부 정책(미결정 항목 §8-3 채택).
    #[test]
    fn ec_ad_10_rejects_end_not_after_start() {
        let d = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        assert!(matches!(
            EventTime::all_day(d, d),
            Err(EventTimeError::AllDayEndNotAfterStart { .. })
        ));
        let d2 = NaiveDate::from_ymd_opt(2026, 9, 30).unwrap();
        assert!(matches!(
            EventTime::all_day(d, d2),
            Err(EventTimeError::AllDayEndNotAfterStart { .. })
        ));
        assert!(matches!(
            EventTime::all_day_days(d, 0),
            Err(EventTimeError::AllDayZeroDays)
        ));
    }

    /// Timed end < start 거부 (end == start 0길이는 허용 — provider 폴백 책임 분리).
    #[test]
    fn timed_rejects_end_before_start() {
        let tz = kst();
        let s = tz.resolve_wall_clock(ny_2026(10, 1, 10, 0));
        let e = tz.resolve_wall_clock(ny_2026(10, 1, 9, 0));
        assert!(matches!(
            EventTime::timed(s, e, tz.clone()),
            Err(EventTimeError::TimedEndBeforeStart { .. })
        ));
        assert!(EventTime::timed(s, s, tz).is_ok());
    }

    // ---------------- overlap (EC-LG-06) ----------------

    /// EC-LG-06 — 경계 접촉(종료=시작)은 겹침 아님; 종일↔timed는 날짜
    /// 범위 교집합으로 판정.
    #[test]
    fn ec_lg_06_boundary_touch_is_not_overlap() {
        let tz = kst();
        let a = EventTime::from_wall_clock(ny_2026(10, 1, 10, 0), ny_2026(10, 1, 11, 0), tz.clone()).unwrap();
        let b = EventTime::from_wall_clock(ny_2026(10, 1, 11, 0), ny_2026(10, 1, 12, 0), tz.clone()).unwrap();
        assert!(!a.overlaps(&b, &tz), "10–11 vs 11–12 경계 접촉 = 겹침 아님");
        let c = EventTime::from_wall_clock(ny_2026(10, 1, 10, 30), ny_2026(10, 1, 11, 30), tz.clone()).unwrap();
        assert!(a.overlaps(&c, &tz));

        // 종일(10-01 하루) vs timed(10-01 23:00–10-02 01:00) — 겹침(교집합).
        let allday = EventTime::all_day_days(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(), 1).unwrap();
        let timed = EventTime::from_wall_clock(
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(23, 0, 0).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 2).unwrap().and_hms_opt(1, 0, 0).unwrap(),
            tz.clone(),
        )
        .unwrap();
        assert!(allday.overlaps(&timed, &tz), "종일 vs timed 날짜 교집합");
        // 다음날 종일과는 겹침.
        let allday2 = EventTime::all_day_days(NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(), 1).unwrap();
        assert!(!timed.overlaps(&allday2, &tz));
    }

    // ---------------- TZ ----------------

    /// EC-TZ-01 — 기기 존 변경(KST→NY): timed는 절대 시각 유지,
    /// 종일 날짜는 변하지 않는다.
    #[test]
    fn ec_tz_01_device_zone_change_preserves_absolute_time() {
        let tz = kst();
        let et = EventTime::from_wall_clock(ny_2026(10, 1, 10, 0), ny_2026(10, 1, 11, 0), tz.clone()).unwrap();
        let (s_before, _) = et.absolute_span(&kst());
        let (s_after, _) = et.absolute_span(&ny());
        assert_eq!(s_before, s_after, "뷰 존이 바껴도 절대 시각 불변");
        // 뉴욕 표시는 20:00/21:00 (10월 = EDT).
        let shown = s_before.with_timezone(&ny().tz());
        assert_eq!(shown.hour(), 21);

        let ad = EventTime::all_day_days(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(), 1).unwrap();
        // 종일 날짜 표현은 뷰 존과 무관하게 동일한 날짜 스팬을 만든다
        // (floating) — 10-01 하루.
        let (ks, ke) = ad.absolute_span(&kst());
        let (ns, ne) = ad.absolute_span(&ny());
        assert_eq!(
            (ks.date_naive(), (ke - Duration::days(1)).date_naive()),
            (ns.date_naive(), (ne - Duration::days(1)).date_naive())
        );
        assert_eq!(ks.date_naive(), NaiveDate::from_ymd_opt(2026, 10, 1).unwrap());
    }

    /// EC-TZ-02 — 이벤트 값에 TzName을 명시 저장: 이후 OS 존이 바껴도
    /// 원본 존이 보존된다.
    #[test]
    fn ec_tz_02_stored_tz_survives_os_zone_change() {
        let et = EventTime::from_wall_clock(ny_2026(10, 1, 9, 0), ny_2026(10, 1, 10, 0), ny()).unwrap();
        // "기기 존이 KST로 바뀌어도" 값의 tz는 America/New_York 그대로.
        assert_eq!(et.tz().map(TzName::as_str), Some("America/New_York"));
        match &et {
            EventTime::Timed { start, .. } => {
                assert_eq!(start.offset().local_minus_utc(), -4 * 3600, "원본 존 오프셋 보존");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }
    }

    /// EC-TZ-06 — 로케일 독립: 동일 데이터·연산은 환경과 무관하게 동일 결과
    /// (Rust chrono는 프로세스 로케일을 참조하지 않는다 — 결정성 단언).
    #[test]
    fn ec_tz_06_locale_independent_determinism() {
        for _ in 0..3 {
            let a = ny().resolve_wall_clock(ny_2026(3, 8, 2, 30));
            let b = ny().resolve_wall_clock(ny_2026(3, 8, 2, 30));
            assert_eq!(a, b);
            assert_eq!(a.to_rfc3339(), "2026-03-08T03:30:00-04:00");
        }
    }

    // ---------------- provider 변형 흡수 (계약 문서 §3.4/§6.5) ----------------

    /// MS Graph `Prefer` 헤더 응답(오프셋 없는 로컬 네이티브 문자열)을
    /// canonical Timed로 흡수 — naive 문자열이 그대로 저장되지 않는다.
    #[test]
    fn ms_graph_native_local_string_absorbed_to_timed() {
        // Graph 응답: "2026-11-01T01:30:00" (오프셋 없음) + timeZone 필드.
        let et = EventTime::from_wall_clock(ny_2026(11, 1, 1, 30), ny_2026(11, 1, 2, 30), ny()).unwrap();
        match et {
            EventTime::Timed { start, tz, .. } => {
                assert_eq!(start.to_rfc3339(), "2026-11-01T01:30:00-04:00", "naive가 아닌 절대 시각+오프셋");
                assert_eq!(tz.as_str(), "America/New_York");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }
    }

    /// Notion 종일(inclusive end) → 배타적 변환은 provider 몫이지만,
    /// canonical AllDay의 end는 항상 배타적임이 타입 수준 계약이다.
    #[test]
    fn all_day_end_always_exclusive_in_canonical() {
        let et = EventTime::all_day(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(), NaiveDate::from_ymd_opt(2026, 10, 2).unwrap()).unwrap();
        match et {
            EventTime::AllDay { start, end_exclusive } => {
                assert!(end_exclusive > start);
                assert_eq!((end_exclusive - start).num_days(), 1);
            }
            other => panic!("AllDay여야 한다: {other:?}"),
        }
    }

    // ---------------- serde ----------------

    #[test]
    fn timed_serializes_rfc3339_with_separate_tz_field() {
        let et = EventTime::from_wall_clock(ny_2026(10, 1, 10, 0), ny_2026(10, 1, 11, 0), kst()).unwrap();
        let json = serde_json::to_string(&et).unwrap();
        assert!(json.contains("\"start\":\"2026-10-01T10:00:00+09:00\""), "RFC 3339 오프셋 포함: {json}");
        assert!(json.contains("\"tz\":\"Asia/Seoul\""), "IANA 이름 별도 필드: {json}");
        let back: EventTime = serde_json::from_str(&json).unwrap();
        assert_eq!(back, et);
    }

    #[test]
    fn serde_parser_rejects_invariant_violation() {
        // 파서(역직렬화)에서도 불변식 위반은 거부된다 (EC-AD-10 파서 쪽).
        let bad = r#"{"AllDay":{"start":"2026-10-01","end_exclusive":"2026-10-01"}}"#;
        assert!(serde_json::from_str::<EventTime>(bad).is_err());
        let bad2 = r#"{"Timed":{"start":"2026-10-01T09:00:00+09:00","end":"2026-10-01T08:00:00+09:00","tz":"Asia/Seoul"}}"#;
        assert!(serde_json::from_str::<EventTime>(bad2).is_err());
        // 무효 tz 이름도 거부.
        let bad3 = r#"{"Timed":{"start":"2026-10-01T09:00:00+09:00","end":"2026-10-01T10:00:00+09:00","tz":"Not/AZone"}}"#;
        assert!(serde_json::from_str::<EventTime>(bad3).is_err());
    }

    // ---------------- range 헬퍼 ----------------

    #[test]
    fn default_display_window_is_plus_minus_120_days() {
        let now = kst().resolve_wall_clock(ny_2026(9, 8, 0, 0));
        let w = TimeRange::default_display_window(now);
        assert_eq!((w.end - w.start).num_days(), 240);
        assert_eq!(w.start, now - Duration::days(DEFAULT_DISPLAY_WINDOW_DAYS));
        assert_eq!(w.end, now + Duration::days(DEFAULT_DISPLAY_WINDOW_DAYS));
    }

    #[test]
    fn range_helpers_ends_before_and_begins_after() {
        let tz = kst();
        let et = EventTime::from_wall_clock(ny_2026(10, 1, 10, 0), ny_2026(10, 1, 11, 0), tz.clone()).unwrap();
        let at = |m: u32, d: u32, h: u32| tz.resolve_wall_clock(ny_2026(m, d, h, 0));
        assert!(et.ends_before(at(10, 1, 11), &tz), "종료 경계 포함 = 이전에 끝남");
        assert!(!et.ends_before(at(10, 1, 10), &tz));
        assert!(et.begins_after(at(10, 1, 9), &tz));
        assert!(!et.begins_after(at(10, 1, 10), &tz), "시작 경계는 begins_after 아님");
    }

    #[test]
    fn tz_name_rejects_invalid_iana_names() {
        assert!(TzName::new("Asia/Seoul").is_ok());
        assert!(TzName::new("UTC").is_ok());
        assert!(TzName::new("Asia/서울").is_err());
        assert!(TzName::new("Not/AZone").is_err());
        assert!(TzName::new("").is_err());
    }
}
