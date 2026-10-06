//! UI ViewModel — application 읽기 모델([`OccurrenceItem`])을 화면 배치용
//! 값(셀·라벨·색)으로 바꾸는 순수 변환 계층 (PRD §11).
//!
//! 경계 준수 (§11.2): recurrence 전개는 하지 않는다 — application
//! `LoadRange` 유스케이스가 반환한 회차(`OccurrenceItem`)만 소비한다.
//! 이 계층이 하는 것은 표시 날짜 배치(뷰 존 해석), 시간 라벨 포맷, 칩
//! 색 결정뿐이다. 시간 표시는 모두 표시 존(`view_tz`)으로 변환한다
//! (§8.3 "표시만 변환").

use std::collections::BTreeMap;

use application::chrono::{Datelike, Duration, Months, Timelike};
use application::{
    Calendar, CalendarId, Event, EventColor, EventId, EventTime, NaiveDate, Occurrence,
    OccurrenceItem, OverlayMode, OverlayPlacement, SourceRef, TzName,
};
// application 루트 재수출에 TimeRange가 없어(`DateRange` 별칭만 존재) domain에서
// 직접 가져온다 — app은 domain 의존이 고정돼 있다.
use domain::TimeRange;
use domain::calendar::DEFAULT_CALENDAR_BACKGROUND;
use domain::{elapsed_days, is_overdue};

use crate::state::ViewKind;

/// 아젠다 뷰 펼침 일수 — shell 뼈대 가칭 30일(레거시는 위젯 2주; 설정
/// 확정은 Phase 5).
pub const AGENDA_DAYS: i64 = 30;


const WEEKDAY_KO: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

// ---------------------------------------------------------------------------
// 오늘·앵커 산술
// ---------------------------------------------------------------------------

/// 표시 존 기준 오늘.
pub fn today(view_tz: &TzName) -> NaiveDate {
    application::chrono::Utc::now()
        .with_timezone(&view_tz.tz())
        .date_naive()
}

/// 주 시작(월요일) — 주 시작 설정(월/일)은 Phase 5 설정 과제. 한국 기본
/// 월요일을 shell 기본으로 채택한다(판정 기록).
pub fn week_start(anchor: NaiveDate) -> NaiveDate {
    anchor - Duration::days(anchor.weekday().num_days_from_monday() as i64)
}

/// 월 1일.
pub fn month_first(anchor: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(anchor.year(), anchor.month(), 1).expect("매달 1일은 존재한다")
}

/// 월 그리드 셀 — 레거시 parity 6주 고정 그리드(§3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayCell {
    pub date: NaiveDate,
    pub in_month: bool,
    pub is_today: bool,
}

/// 6주(42일) 그리드 — weekMon 회전 반영(판정 갱신: U1 일요일 고정 패리티
/// 폐기 — 이관 weekMon 설정 소비. week_mon=false가 기존 레이아웃과 동일).
pub fn month_grid(anchor: NaiveDate, view_tz: &TzName, week_mon: bool) -> Vec<DayCell> {
    let first = month_first(anchor);
    let start = week_start_on(first, week_mon);
    let today = today(view_tz);
    (0..42)
        .map(|i| {
            let date = start + Duration::days(i);
            DayCell { date, in_month: date.month() == first.month(), is_today: date == today }
        })
        .collect()
}

/// 월 보기 주 수(Killendar "Month zooms from one to six visible weeks") — 6은 달력
/// 월(기존), 2~5는 앵커가 든 주부터 N주 연속(두 달에 걸쳐도 흐림 없음).
pub const MONTH_WEEK_OPTIONS: [u32; 5] = [6, 5, 4, 3, 2];

pub fn clamp_month_weeks(n: u32) -> usize {
    n.clamp(2, 6) as usize
}

/// N주 그리드 — `weeks >= 6`이면 [`month_grid`] 그대로.
pub fn month_grid_weeks(anchor: NaiveDate, view_tz: &TzName, week_mon: bool, weeks: usize) -> Vec<DayCell> {
    if weeks >= 6 {
        return month_grid(anchor, view_tz, week_mon);
    }
    let start = week_start_on(anchor, week_mon);
    let today = today(view_tz);
    (0..(weeks * 7) as i64)
        .map(|i| {
            let date = start + Duration::days(i);
            DayCell { date, in_month: true, is_today: date == today }
        })
        .collect()
}

/// 미니 달력에 표시할 "지금 본 화면" 범위(RSI 16 — Google·Fantastical 미니 달력 관례).
/// 주·일·N주 월 보기만(달력 월·연·분기·아젠다는 미니 전체와 같거나 넓어 표시 안 함).
pub fn visible_span(view: ViewKind, anchor: NaiveDate, week_mon: bool, month_weeks: usize) -> Option<(NaiveDate, NaiveDate)> {
    match view {
        ViewKind::Week => {
            let s = week_start_on(anchor, week_mon);
            Some((s, s + Duration::days(7)))
        }
        ViewKind::Day => Some((anchor, anchor + Duration::days(1))),
        ViewKind::Month if month_weeks < 6 => {
            let s = week_start_on(anchor, week_mon);
            Some((s, s + Duration::days(7 * month_weeks as i64)))
        }
        _ => None,
    }
}

/// N주 월 보기 제목 — "2026년 9월 28일 – 10월 25일"(연도가 바뀌면 끝에도 연도).
pub fn weeks_title(start: NaiveDate, weeks: usize) -> String {
    let end = start + Duration::days(weeks as i64 * 7 - 1);
    if end.year() != start.year() {
        format!("{}년 {}월 {}일 – {}년 {}월 {}일", start.year(), start.month(), start.day(), end.year(), end.month(), end.day())
    } else {
        format!("{}년 {}월 {}일 – {}월 {}일", start.year(), start.month(), start.day(), end.month(), end.day())
    }
}

/// 보이는 요일 열 — 월0 인덱스(0=월..6=일)를 표시 순서로. show_weekend
/// =false면 토(5)·일(6) 제외. 렌더는 헤더·셀을 같은 결과로 걸러 정렬을
/// 보장한다.
pub fn month_columns(week_mon: bool, show_weekend: bool) -> Vec<usize> {
    let order: [usize; 7] = if week_mon { [0, 1, 2, 3, 4, 5, 6] } else { [6, 0, 1, 2, 3, 4, 5] };
    order.into_iter().filter(|d| show_weekend || !matches!(d, 5 | 6)).collect()
}

/// 상태바 "다음 일정" — 진행 중이거나 앞으로 시작할 timed 회차 중 가장 이른 것.
/// 진행 중(시작 ≤ now < 끝)이 있으면 그중 먼저 끝나는 것을 우선한다(지금
/// 무엇을 하고 있는지가 다음 일정보다 중요 — 회의 중 알림 앱 관례).
/// 종일 일정은 카운트다운 대상이 아니다.
#[derive(Debug, Clone, PartialEq)]
pub struct NextUp {
    pub item: OccurrenceItem,
    /// true면 진행 중(분 = 남은 시간), false면 예정(분 = 시작까지).
    pub ongoing: bool,
    pub minutes: i64,
    /// 시작 시각(표시 존 wall-clock) — "내일 09:00" 등 라벨용.
    pub start_local: application::chrono::NaiveDateTime,
}

pub fn next_up(
    items: &[OccurrenceItem],
    now: application::chrono::DateTime<application::chrono::Utc>,
    view_tz: &TzName,
) -> Option<NextUp> {
    let mut ongoing: Option<(i64, &OccurrenceItem, application::chrono::NaiveDateTime)> = None;
    let mut upcoming: Option<(i64, &OccurrenceItem, application::chrono::NaiveDateTime)> = None;
    for it in items {
        let EventTime::Timed { start, end, .. } = &it.occurrence.when else { continue };
        let (s, e) = (start.with_timezone(&application::chrono::Utc), end.with_timezone(&application::chrono::Utc));
        let local = start.with_timezone(&view_tz.tz()).naive_local();
        if s <= now && now < e {
            let left = (e - now).num_seconds();
            if ongoing.map_or(true, |(l, _, _)| left < l) {
                ongoing = Some((left, it, local));
            }
        } else if s > now {
            let until = (s - now).num_seconds();
            if upcoming.map_or(true, |(u, _, _)| until < u) {
                upcoming = Some((until, it, local));
            }
        }
    }
    let ceil_min = |secs: i64| (secs + 59) / 60;
    if let Some((left, it, local)) = ongoing {
        return Some(NextUp { item: it.clone(), ongoing: true, minutes: ceil_min(left), start_local: local });
    }
    upcoming.map(|(until, it, local)| NextUp {
        item: it.clone(),
        ongoing: false,
        minutes: ceil_min(until),
        start_local: local,
    })
}

/// 오늘 걸친 종일 일정(상태바 폴백) — 시간 일정이 없을 때 "오늘 종일 · 제목".
/// 여러 개면 가장 짧은 것(구체적인 쪽), 다일이면 "N/M일째"를 붙인다.
pub fn today_allday(items: &[OccurrenceItem], today: NaiveDate) -> Option<(String, OccurrenceItem)> {
    items
        .iter()
        .filter_map(|it| match &it.occurrence.when {
            EventTime::AllDay { start, end_exclusive } if *start <= today && today < *end_exclusive => {
                Some(((*end_exclusive - *start).num_days(), it))
            }
            _ => None,
        })
        .min_by_key(|(len, it)| (*len, it.event.title.clone()))
        .map(|(_, it)| {
            let mut label = format!("오늘 종일 · {}", it.event.title);
            if let Some((_, p)) = allday_progress(&it.occurrence.when, today, today, today) {
                label.push_str(&format!(" ({p})"));
            }
            (label, it.clone())
        })
}

/// 카운트다운 라벨 — "진행 중 · 20분 남음" / "12분 후" / "1시간 5분 후" /
/// 하루 넘으면 "내일 09:00"·"10/02(금) 09:00"(날짜 기준, 표시 존).
pub fn countdown_label(n: &NextUp, today: NaiveDate) -> String {
    let hm = |m: i64| {
        if m < 60 {
            format!("{m}분")
        } else if m % 60 == 0 {
            format!("{}시간", m / 60)
        } else {
            format!("{}시간 {}분", m / 60, m % 60)
        }
    };
    if n.ongoing {
        return format!("진행 중 · {} 남음", hm(n.minutes));
    }
    let day = n.start_local.date();
    let clock = format!("{:02}:{:02}", n.start_local.hour(), n.start_local.minute());
    if n.minutes <= 12 * 60 && day == today {
        format!("{} 후", hm(n.minutes))
    } else if day == today {
        format!("오늘 {clock}")
    } else if day == today + Duration::days(1) {
        format!("내일 {clock}")
    } else {
        format!("{} {clock}", day_label(day))
    }
}

/// 창 크기 기준 UI 배율 — 설계 기준 창(1280×820 논리 px)을 100%로 두고
/// 가로·세로 중 빡빡한 쪽 비율을 따른다. 85~135%로 제한하고 5% 단위로
/// 반올림한다(리사이즈 중 미세 떨림·잦은 재배치 방지).
pub const UI_BASE_SIZE: (f64, f64) = (1280.0, 820.0);
pub const UI_SCALE_RANGE: (f64, f64) = (0.85, 1.35);
pub fn ui_scale(logical_w: f64, logical_h: f64) -> f64 {
    if !(logical_w > 0.0 && logical_h > 0.0) {
        return 1.0;
    }
    let raw = (logical_w / UI_BASE_SIZE.0).min(logical_h / UI_BASE_SIZE.1);
    let stepped = (raw * 20.0).round() / 20.0;
    stepped.clamp(UI_SCALE_RANGE.0, UI_SCALE_RANGE.1)
}

/// 월 셀 lane 수 — CSS 높이에서 크롬(타이틀바·툴바·요일행·상태바·여백 ≈ 162px)을
/// 빼고 6행으로 나눈 행 높이에 daynum(28)+여백(4)을 뺀 만큼 20px lane을
/// 채운다. 2~8. 창이 크면 더 많은 일정을, 작으면 "+N"으로 접는다.
pub fn month_lanes_for(css_height: f64) -> usize {
    month_lanes_for_rows(css_height, 6)
}

/// 행 수가 6보다 적으면(N주 보기) 행이 높아져 lane을 더 쓴다(최대 12).
pub fn month_lanes_for_rows(css_height: f64, rows: usize) -> usize {
    let row = (css_height - 162.0) / rows.max(1) as f64;
    let max = if rows >= 6 { 8 } else { 12 };
    (((row - 32.0) / 20.0).floor() as i64).clamp(2, max) as usize
}

/// 월 행 최소 높이(px) — daynum 28 + lane N×20 + 여백 4. 생활 칩(R8)은 lane
/// 행들 뒤 추가 행에 놓이므로 칩이 보이는 달은 칩 행 수(하루 최대 칩 수 —
/// 같은 날 여러 항목은 세로 스택)만큼 20px를 더 적립한다.
pub fn month_row_min_px(lanes: usize, chip_rows: usize) -> usize {
    28 + (lanes + chip_rows) * 20 + 4
}

/// 사용자 배율 단계(Ctrl+= / Ctrl+- / 상태바 −·+).
pub const ZOOM_STEPS: [f64; 7] = [0.8, 0.9, 1.0, 1.1, 1.2, 1.35, 1.5];

/// 저장값을 가장 가까운 단계로(손으로 고친 설정·구버전 값 방어).
pub fn snap_zoom(z: f64) -> f64 {
    if !z.is_finite() {
        return 1.0;
    }
    ZOOM_STEPS
        .iter()
        .copied()
        .min_by(|a, b| (a - z).abs().partial_cmp(&(b - z).abs()).expect("유한값"))
        .expect("비어 있지 않음")
}

/// 한 단계 확대(+1)·축소(-1)·초기화(0).
pub fn zoom_step(current: f64, dir: i32) -> f64 {
    if dir == 0 {
        return 1.0;
    }
    let i = ZOOM_STEPS.iter().position(|z| (z - snap_zoom(current)).abs() < 1e-9).unwrap_or(2) as i32;
    ZOOM_STEPS[(i + dir).clamp(0, ZOOM_STEPS.len() as i32 - 1) as usize]
}

/// 최종 웹뷰 배율 = 창 크기 자동 배율 × 사용자 배율, 0.7~1.8·5% 단위.
pub fn effective_scale(auto: f64, user: f64) -> f64 {
    (((auto * user) * 20.0).round() / 20.0).clamp(0.7, 1.8)
}

/// 좁은 레이아웃 임계(CSS px = 논리 px / 배율) — 이하면 사이드바가 서랍이 된다.
pub const NARROW_CSS_WIDTH: f64 = 960.0;

/// 요일 헤더 — 표시 순서(계획 legacy-migration-wiring Task 1 계약).
/// `week_mon`이면 월~일, 아니면 일~토. 주말 제외는 [`month_columns`] 몫.
pub fn dow_headers(week_mon: bool) -> [&'static str; 7] {
    if week_mon {
        ["월", "화", "수", "목", "금", "토", "일"]
    } else {
        ["일", "월", "화", "수", "목", "금", "토"]
    }
}

/// 월0 인덱스(0=월..6=일) → 요일명. [`month_columns`] 결과를 라벨로 바꿀 때 쓴다.
pub fn dow_name_mon0(w: usize) -> &'static str {
    dow_headers(true)[w % 7]
}

/// ISO 주 번호 라벨 — "W37" 포맷(ISO 8601 — 주 시작 설정과 무관).
pub fn iso_week_label(date: NaiveDate) -> String {
    format!("W{}", date.iso_week().week())
}

/// 주간 7열 — 월요일 시작.
pub fn week_days(anchor: NaiveDate) -> Vec<NaiveDate> {
    let start = week_start(anchor);
    (0..7).map(|i| start + Duration::days(i)).collect()
}

/// 보기 단위 앵커 이동 — ←/→.
pub fn shift_anchor(view: ViewKind, anchor: NaiveDate, dir: i64) -> NaiveDate {
    match view {
        ViewKind::Month | ViewKind::Agenda | ViewKind::Board => {
            let months = Months::new(dir.unsigned_abs() as u32);
            if dir >= 0 {
                anchor.checked_add_months(months).unwrap_or(anchor)
            } else {
                anchor.checked_sub_months(months).unwrap_or(anchor)
            }
        }
        ViewKind::Week => anchor + Duration::days(7 * dir),
        ViewKind::Day => anchor + Duration::days(dir),
        ViewKind::Quarter => {
            let months = Months::new(3 * dir.unsigned_abs() as u32);
            if dir >= 0 {
                anchor.checked_add_months(months).unwrap_or(anchor)
            } else {
                anchor.checked_sub_months(months).unwrap_or(anchor)
            }
        }
        ViewKind::Year => {
            let months = Months::new(12 * dir.unsigned_abs() as u32);
            if dir >= 0 {
                anchor.checked_add_months(months).unwrap_or(anchor)
            } else {
                anchor.checked_sub_months(months).unwrap_or(anchor)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// LoadRange 창 계산
// ---------------------------------------------------------------------------

/// `start` 자정부터 `days`일 — 표시 존으로 절대화한 조회창.
fn date_window(start: NaiveDate, days: i64, view_tz: &TzName) -> TimeRange {
    let start_at = view_tz.resolve_wall_clock(start.and_hms_opt(0, 0, 0).expect("자정"));
    let end_at =
        view_tz.resolve_wall_clock((start + Duration::days(days)).and_hms_opt(0, 0, 0).expect("자정"));
    TimeRange { start: start_at, end: end_at }
}

/// 보기·앵커 → LoadRange 창(U1 개정 — 보존 제약 5: Month·Week만 변경).
/// - Month: 6주 그리드 전체(§3.1) — **그리드 시작(weekMon 회전 정렬)부터**
///   42일. 이전 산출(1일부터 42일)은 그리드 첫 주 선반월 미커버·말미 초과
///   결함이었고, 일요일 고정은 weekMon 회전 그리드 꼬리 미커버 결함이었다.
/// - Week: [`week_start_on`] 기반(weekMon 설정 — 기존 월요일 고정은 문서화
///   결함, F2 해소).
/// - Day·Agenda: 불변.
pub fn window_for(
    view: ViewKind,
    anchor: NaiveDate,
    week_mon: bool,
    view_tz: &TzName,
) -> TimeRange {
    window_for_weeks(view, anchor, week_mon, 6, view_tz)
}

/// [`window_for`] + 월 보기 주 수(6 미만이면 앵커 주부터 N주).
pub fn window_for_weeks(
    view: ViewKind,
    anchor: NaiveDate,
    week_mon: bool,
    month_weeks: usize,
    view_tz: &TzName,
) -> TimeRange {
    match view {
        ViewKind::Month if month_weeks < 6 => {
            date_window(week_start_on(anchor, week_mon), month_weeks as i64 * 7, view_tz)
        }
        ViewKind::Month => date_window(week_start_on(month_first(anchor), week_mon), 42, view_tz),
        ViewKind::Week => date_window(week_start_on(anchor, week_mon), 7, view_tz),
        ViewKind::Day => date_window(anchor, 1, view_tz),
        // 보드는 일정을 쓰지 않지만 상태 표시줄·위젯 집계를 위해 아젠다 창을 유지.
        ViewKind::Agenda | ViewKind::Board => date_window(anchor, AGENDA_DAYS, view_tz),
        ViewKind::Quarter => {
            let q = quarter_first(anchor);
            let start = week_start_on(q, week_mon);
            let end = q.checked_add_months(Months::new(3)).expect("분기 끝");
            date_window(start, (end - start).num_days() + 7, view_tz)
        }
        ViewKind::Year => {
            let jan1 = NaiveDate::from_ymd_opt(anchor.year(), 1, 1).expect("1월 1일");
            let next = NaiveDate::from_ymd_opt(anchor.year() + 1, 1, 1).expect("1월 1일");
            date_window(jan1, (next - jan1).num_days(), view_tz)
        }
    }
}

// ---------------------------------------------------------------------------
// 회차 → 날짜 배치
// ---------------------------------------------------------------------------

/// 회차가 표시되는 날짜들 — 뷰 존 해석.
///
/// - 종일: floating `start..end_exclusive`(EC-AD-05 — 존과 무관하게 같은
///   날짜에 배치된다. 값의 날짜를 그대로 쓴다).
/// - timed: 뷰 존 local 날짜 `start..=end`(자정 경과는 양쪽 날에 표시 —
///   EC-AD-06).
pub fn occurrence_dates(occurrence: &Occurrence, view_tz: &TzName) -> Vec<NaiveDate> {
    match &occurrence.when {
        EventTime::AllDay { start, end_exclusive } => {
            let mut dates = Vec::new();
            let mut d = *start;
            while d < *end_exclusive {
                dates.push(d);
                d += Duration::days(1);
            }
            dates
        }
        EventTime::Timed { start, end, .. } => {
            let first = start.with_timezone(&view_tz.tz()).date_naive();
            let last = end.with_timezone(&view_tz.tz()).date_naive();
            let mut dates = Vec::new();
            let mut d = first;
            while d <= last {
                dates.push(d);
                d += Duration::days(1);
            }
            dates
        }
    }
}

/// 회차를 날짜별 버킷으로 — 셀 렌더 입력.
///
/// 버킷 내부 순서는 보존한다: `LoadRange`가 절대 시작 → id tie-break
/// (EC-KST-05)으로 정렬해 주며, 종일(뷰 존 자정)은 같은 날 timed보다
/// 앞에 온다(레거시 종일밴드 위 parity).
pub fn bucket_by_date(
    items: &[OccurrenceItem],
    view_tz: &TzName,
) -> BTreeMap<NaiveDate, Vec<OccurrenceItem>> {
    let mut map: BTreeMap<NaiveDate, Vec<OccurrenceItem>> = BTreeMap::new();
    for item in items {
        for date in occurrence_dates(&item.occurrence, view_tz) {
            map.entry(date).or_default().push(item.clone());
        }
    }
    map
}

/// 단일일 회차만 날짜 버킷으로(U1) — 다일 회차는 셀 칩이 아니라
/// [`week_row_segments`] 바 몫이라 중복 표기를 피한다. 버킷 내부 순서
/// 규약은 [`bucket_by_date`]와 동일(LoadRange 정렬 보존).
pub fn single_day_buckets(
    items: &[OccurrenceItem],
    view_tz: &TzName,
) -> BTreeMap<NaiveDate, Vec<OccurrenceItem>> {
    let mut map: BTreeMap<NaiveDate, Vec<OccurrenceItem>> = BTreeMap::new();
    for item in items {
        let dates = occurrence_dates(&item.occurrence, view_tz);
        if dates.len() == 1 {
            map.entry(dates[0]).or_default().push(item.clone());
        }
    }
    map
}

/// 다일 바 1구간 — 월 그리드 주 행 안의 연속 표시 범위(계획 §1 MonthView
/// "여러 날 바 — 시작/중간/끝 cap"). cap은 렌더가 continues_* 조합으로
/// 클래스를 정한다(행 경계 연속 구간은 해당 방향 cap 없음).
#[derive(Debug, Clone)]
pub struct WeekRowSegment {
    pub item: OccurrenceItem,
    /// 그리드 기준 주 행(0..6).
    pub row: usize,
    /// 행 내 시작 열(0..6, 포함).
    pub start_col: usize,
    /// 행 내 끝 열(0..6, 포함).
    pub end_col: usize,
    /// 회차 첫날이 이 구간보다 앞이다(주 경계 연속 — 시작 cap 없음).
    pub continues_before: bool,
    /// 회차 마지막 날이 이 구간보다 뒤다(끝 cap 없음).
    pub continues_after: bool,
}

/// 다일(2일 이상) 회차를 주 행별 구간으로(U1, 순수). 그리드 밖 날짜는
/// 잘라내고(이때 잘린 방향 continues_* = true), 하나의 회차가 여러 주에
/// 걸치면 주마다 1구간씩 산출한다. 그리드 시작은 [`month_grid`][0]의
/// 날짜(일요일 정렬)와 동일해야 한다. 입력 순서(LoadRange 정렬)를 보존.
pub fn week_row_segments(
    items: &[OccurrenceItem],
    grid_start: NaiveDate,
    view_tz: &TzName,
) -> Vec<WeekRowSegment> {
    let grid_end = grid_start + Duration::days(42);
    let mut out = Vec::new();
    for item in items {
        let dates = occurrence_dates(&item.occurrence, view_tz);
        if dates.len() < 2 {
            continue;
        }
        let occ_first = dates[0];
        let occ_last = *dates.last().expect("dates 비어있지 않음");
        // 그리드로 클리핑(회차 날짜는 연속일이므로 잘린 뒤에도 연속).
        let clipped: Vec<NaiveDate> =
            dates.iter().copied().filter(|&d| d >= grid_start && d < grid_end).collect();
        let mut i = 0;
        while i < clipped.len() {
            let row = ((clipped[i] - grid_start).num_days() / 7) as usize;
            let mut j = i;
            while j < clipped.len()
                && ((clipped[j] - grid_start).num_days() / 7) as usize == row
            {
                j += 1;
            }
            let (seg_first, seg_last) = (clipped[i], clipped[j - 1]);
            let offset = |d: NaiveDate| (d - grid_start).num_days() as usize;
            out.push(WeekRowSegment {
                item: item.clone(),
                row,
                start_col: offset(seg_first) - row * 7,
                end_col: offset(seg_last) - row * 7,
                continues_before: seg_first != occ_first,
                continues_after: seg_last != occ_last,
            });
            i = j;
        }
    }
    out
}

/// 월 셀 하나에 보이는 최대 lane 수(daynum 아래). 넘치면 마지막 lane이
/// "+N개 더"가 된다 — 행 높이 CSS(`.mrow` min-height)와 짝.
pub const MONTH_VISIBLE_LANES: usize = 4;

/// 월 주 행 안의 배치 항목 1개 — 다일 바 또는 단일일 칩.
#[derive(Debug, Clone)]
pub struct MonthPlaced {
    pub item: OccurrenceItem,
    /// 행 내 시작/끝 열(그리드 기준 0..6, 포함).
    pub start_col: usize,
    pub end_col: usize,
    /// 0부터의 lane(세로 슬롯).
    pub lane: usize,
    /// 다일 바(true) / 단일일 칩(false).
    pub is_bar: bool,
    pub continues_before: bool,
    pub continues_after: bool,
}

/// 월 주 행 배치 결과 — 보이는 항목과 열별 숨김 수.
#[derive(Debug, Clone, Default)]
pub struct MonthRowLayout {
    pub visible: Vec<MonthPlaced>,
    /// 그리드 열(0..6)별 숨김 항목 수 — >0이면 "+N" lane 표시.
    pub hidden: [usize; 7],
    /// 이 행에서 실제 쓰는 lane 수(보이는 것 + "+N" lane 포함).
    pub lanes_used: usize,
}

/// 월 그리드 6개 주 행의 통합 lane 배치(순수).
///
/// 다일 바와 단일일 칩을 한 lane 공간에 greedy 배치한다(시작 열 → 긴 구간
/// → 입력 순). 겹치지 않는 바는 같은 lane을 공유한다. `max_lanes` 초과는
/// 규칙: lane < max-1은 항상 보임, lane == max-1은 덮는 모든 열에 더 깊은
/// lane 항목이 없을 때만 보임, 그 외 숨김. 숨김이 있는 열의 max-1 lane은
/// "+N" 자리다(보이는 max-1 항목과 충돌하지 않음이 위 규칙으로 보장).
pub fn month_row_layouts(
    items: &[OccurrenceItem],
    grid_start: NaiveDate,
    view_tz: &TzName,
    max_lanes: usize,
) -> Vec<MonthRowLayout> {
    month_row_layouts_rows(items, grid_start, view_tz, max_lanes, 6)
}

/// [`month_row_layouts`] — 행 수 지정(N주 보기).
pub fn month_row_layouts_rows(
    items: &[OccurrenceItem],
    grid_start: NaiveDate,
    view_tz: &TzName,
    max_lanes: usize,
    rows: usize,
) -> Vec<MonthRowLayout> {
    let max_lanes = max_lanes.max(1);
    let mut per_row: Vec<Vec<MonthPlaced>> = vec![Vec::new(); rows];
    for seg in week_row_segments(items, grid_start, view_tz) {
        if seg.row < rows {
            per_row[seg.row].push(MonthPlaced {
                item: seg.item,
                start_col: seg.start_col,
                end_col: seg.end_col,
                lane: 0,
                is_bar: true,
                continues_before: seg.continues_before,
                continues_after: seg.continues_after,
            });
        }
    }
    for (date, list) in single_day_buckets(items, view_tz) {
        let off = (date - grid_start).num_days();
        if !(0..(rows as i64 * 7)).contains(&off) {
            continue;
        }
        let (row, col) = ((off / 7) as usize, (off % 7) as usize);
        for item in list {
            per_row[row].push(MonthPlaced {
                item,
                start_col: col,
                end_col: col,
                lane: 0,
                is_bar: false,
                continues_before: false,
                continues_after: false,
            });
        }
    }
    per_row
        .into_iter()
        .map(|mut placed| {
            // 정렬: 시작 열 → 바 우선·긴 구간 우선 → 입력 순(stable).
            placed.sort_by(|a, b| {
                a.start_col
                    .cmp(&b.start_col)
                    .then(b.is_bar.cmp(&a.is_bar))
                    .then((b.end_col - b.start_col).cmp(&(a.end_col - a.start_col)))
            });
            // greedy lane — lane별 열 점유표.
            let mut occupied: Vec<[bool; 7]> = Vec::new();
            for p in placed.iter_mut() {
                let lane = (0..)
                    .find(|&l| {
                        l >= occupied.len()
                            || (p.start_col..=p.end_col).all(|c| !occupied[l][c])
                    })
                    .expect("무한 반복자");
                if lane == occupied.len() {
                    occupied.push([false; 7]);
                }
                for c in p.start_col..=p.end_col {
                    occupied[lane][c] = true;
                }
                p.lane = lane;
            }
            // 열별 가장 깊은 lane 점유 여부(max-1 초과 = 깊은 lane).
            let last = max_lanes - 1;
            let mut deep = [false; 7];
            for p in &placed {
                if p.lane > last {
                    for c in p.start_col..=p.end_col {
                        deep[c] = true;
                    }
                }
            }
            let mut layout = MonthRowLayout::default();
            for p in placed {
                let show = p.lane < last
                    || (p.lane == last && (p.start_col..=p.end_col).all(|c| !deep[c]));
                if show {
                    layout.lanes_used = layout.lanes_used.max(p.lane + 1);
                    layout.visible.push(p);
                } else {
                    for c in p.start_col..=p.end_col {
                        layout.hidden[c] += 1;
                    }
                }
            }
            if layout.hidden.iter().any(|&n| n > 0) {
                layout.lanes_used = max_lanes;
            }
            layout
        })
        .collect()
}

/// U3 — 날짜별 밀도(이벤트 수) — 미니 월력 점 표기. 로드 창 스냅샷
/// 재사용(별도 발행 없음).
pub fn density_counts(
    items: &[OccurrenceItem],
    view_tz: &TzName,
) -> BTreeMap<NaiveDate, usize> {
    bucket_by_date(items, view_tz)
        .into_iter()
        .map(|(d, v)| (d, v.len()))
        .collect()
}

/// U3 — 캘린더별 로드 창 이벤트 수(사이드바 카운트 배지).
pub fn calendar_counts(items: &[OccurrenceItem]) -> BTreeMap<String, usize> {
    let mut map: BTreeMap<String, usize> = BTreeMap::new();
    for item in items {
        *map.entry(item.event.calendar_id.to_string()).or_insert(0) += 1;
    }
    map
}

/// 카테고리 필터(렌더 게이트 — 계획 2026-10-04). 빈 집합은 전체 통과.
/// 비었지 않은 집합에서 미배정(`None`) 일정은 제외된다.
pub fn filter_by_category(
    items: Vec<OccurrenceItem>,
    filter: &std::collections::HashSet<application::CategoryId>,
) -> Vec<OccurrenceItem> {
    if filter.is_empty() {
        return items;
    }
    items
        .into_iter()
        .filter(|i| i.event.category_id.is_some_and(|c| filter.contains(&c)))
        .collect()
}

/// 이벤트의 카테고리 조회(없으면 None). 렌더 3곳(월/주 칩·아젠다 행·상세
/// 배지)이 공유한다. 목록에 없는 id(삭제된 카테고리·미로딩)도 None —
/// 호출부가 기존 색 점으로 폴백한다.
pub fn category_of<'a>(
    cats: &'a [application::Category],
    id: Option<application::CategoryId>,
) -> Option<&'a application::Category> {
    let cid = id?;
    cats.iter().find(|c| c.id == cid)
}

// ---------------------------------------------------------------------------
// 커맨드 팔레트(계획 2026-09-09-command-palette) — 순수 필터, 실행은 UI 몫
// ---------------------------------------------------------------------------

/// 팔레트 명령 id — 실행부(search_box run_command)가 match로 분기한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteCommand {
    ViewMonth,
    ViewWeek,
    ViewDay,
    ViewAgenda,
    ViewYear,
    ViewQuarter,
    GoToday,
    OpenSettings,
    ToggleSidebar,
    ThemeKlic,
    ThemeDefault,
    /// 이번 주 빈 시간 → 클립보드(Vimcal Free Time Finder).
    CopyFreeTime,
    /// 보이는 캘린더 → .ics 파일(Obsidian Full Calendar ICS Export).
    ExportIcs,
    /// .ics 파일 → 기본 로컬 캘린더(calcurse import — 네이버 내보내기 경로).
    ImportIcs,
    /// 보이는 캘린더 회차 → Outlook CSV(Killendar).
    ExportCsv,
    /// 현재 달 → 인쇄용 HTML(Killendar 인쇄 스타일시트 웹 페이지).
    ExportMonthHtml,
    /// 집중 타이머 시작(포모도로 25·50분 — eventpomo·RustCal·Bubo).
    Focus25,
    Focus50,
    /// 진행 중 일정이 끝날 때까지 집중(eventpomo "select today's event").
    FocusCurrentEvent,
    FocusStop,
    /// 라이트↔다크 전환(Compass 키보드 동등성 — 설정 없이 즉시).
    ToggleDark,
    ThemeToss,
    ThemeNotion,
    /// 이번 주 겹침·쉬는 틈 없는 연속 회의 점검(calendar-conflict-resolver·meeting-buffer-app).
    CheckWeek,
    /// 캘린더 세트(Fantastical calendar sets) — 지금 표시 상태 저장·적용(⌃1~⌃3).
    SaveSet(u8),
    ApplySet(u8),
    /// 보고 있는 주의 주간보고 초안(노트).
    WeeklyReport,
    /// 보고 있는 날짜의 업무일지(노트).
    DailyNote,
}

/// 명령의 키보드 단축키 힌트(팔레트 우측) — 없으면 빈 문자열.
pub fn palette_command_key(cmd: &PaletteCommand) -> &'static str {
    match cmd {
        PaletteCommand::ViewMonth => "M",
        PaletteCommand::ViewWeek => "W",
        PaletteCommand::ViewDay => "D",
        PaletteCommand::ViewAgenda => "A",
        PaletteCommand::ViewYear => "Y",
        PaletteCommand::ViewQuarter => "Q",
        PaletteCommand::GoToday => "T",
        PaletteCommand::WeeklyReport => "R",
        PaletteCommand::DailyNote => "L",
        PaletteCommand::ApplySet(1) => "Ctrl 1",
        PaletteCommand::ApplySet(2) => "Ctrl 2",
        PaletteCommand::ApplySet(_) => "Ctrl 3",
        _ => "",
    }
}

/// 명령 라벨·검색 alias(한글+영문) — 필터와 렌더가 함께 쓴다.
pub fn palette_command_label(cmd: &PaletteCommand) -> (&'static str, &'static [&'static str]) {
    match cmd {
        PaletteCommand::ViewMonth => ("월 보기", &["month", "월"]),
        PaletteCommand::ViewWeek => ("주 보기", &["week", "주간", "주"]),
        PaletteCommand::ViewDay => ("일 보기", &["day", "일"]),
        PaletteCommand::ViewAgenda => ("아젠다 보기", &["agenda", "아젠다"]),
        PaletteCommand::ViewYear => ("연 보기", &["year", "연간", "연"]),
        PaletteCommand::ViewQuarter => ("분기 보기 (3개월)", &["quarter", "분기", "3개월"]),
        PaletteCommand::GoToday => ("오늘로 이동", &["today", "오늘"]),
        PaletteCommand::OpenSettings => ("설정 열기", &["settings", "설정"]),
        PaletteCommand::ToggleSidebar => ("사이드바 표시/숨김", &["sidebar", "사이드바"]),
        PaletteCommand::ThemeKlic => ("테마: KLIC", &["theme klic", "테마"]),
        PaletteCommand::ThemeDefault => ("테마: Default", &["theme default", "테마"]),
        PaletteCommand::CopyFreeTime => ("빈 시간 복사 (이번 주 근무 시간)", &["free time", "availability", "빈 시간", "가능 시간"]),
        PaletteCommand::ExportIcs => ("ICS 파일로 내보내기 (보이는 캘린더)", &["export", "ics", "내보내기", "백업"]),
        PaletteCommand::ImportIcs => ("ICS 파일 가져오기 (네이버·구글 내보내기 파일)", &["import", "ics", "가져오기", "네이버"]),
        PaletteCommand::ExportCsv => ("CSV로 내보내기 (Outlook·엑셀)", &["export", "csv", "excel", "outlook", "엑셀", "내보내기"]),
        PaletteCommand::ExportMonthHtml => ("이번 달 인쇄용 페이지 만들기", &["print", "html", "pdf", "인쇄", "출력", "내보내기"]),
        PaletteCommand::Focus25 => ("집중 25분 시작 (포모도로)", &["focus", "pomodoro", "timer", "집중", "타이머", "뽀모도로"]),
        PaletteCommand::Focus50 => ("집중 50분 시작", &["focus", "timer", "집중", "타이머"]),
        PaletteCommand::FocusCurrentEvent => ("진행 중 일정이 끝날 때까지 집중", &["focus", "집중", "타이머", "지금"]),
        PaletteCommand::FocusStop => ("집중 타이머 멈추기", &["focus stop", "집중", "타이머", "중지", "멈춤"]),
        PaletteCommand::ToggleDark => ("라이트/다크 모드 전환", &["dark", "light", "theme", "다크", "라이트", "모드"]),
        PaletteCommand::ThemeToss => ("테마: Toss", &["theme toss", "테마", "토스"]),
        PaletteCommand::ThemeNotion => ("테마: Notion", &["theme notion", "테마", "노션"]),
        PaletteCommand::CheckWeek => ("이번 주 일정 점검 (겹침·연속 회의)", &["conflict", "overlap", "check", "점검", "겹침", "충돌", "연속"]),
        PaletteCommand::SaveSet(1) => ("지금 표시를 캘린더 세트 1로 저장", &["set", "세트", "저장", "캘린더"]),
        PaletteCommand::SaveSet(2) => ("지금 표시를 캘린더 세트 2로 저장", &["set", "세트", "저장", "캘린더"]),
        PaletteCommand::SaveSet(_) => ("지금 표시를 캘린더 세트 3으로 저장", &["set", "세트", "저장", "캘린더"]),
        PaletteCommand::ApplySet(1) => ("캘린더 세트 1 적용", &["set", "세트", "적용", "캘린더"]),
        PaletteCommand::ApplySet(2) => ("캘린더 세트 2 적용", &["set", "세트", "적용", "캘린더"]),
        PaletteCommand::ApplySet(_) => ("캘린더 세트 3 적용", &["set", "세트", "적용", "캘린더"]),
        PaletteCommand::WeeklyReport => ("주간보고 초안 (이번 주)", &["weekly", "report", "주간보고", "보고", "주간"]),
        PaletteCommand::DailyNote => ("업무일지 열기", &["daily", "note", "업무일지", "일지", "노트"]),
    }
}

/// 명령 묶음(팔레트 섹션 머리) — 목록이 길어져 훑기 어렵지 않게(RSI 15).
pub fn palette_command_group(cmd: &PaletteCommand) -> &'static str {
    use PaletteCommand as P;
    match cmd {
        P::ViewMonth | P::ViewWeek | P::ViewDay | P::ViewAgenda | P::ViewYear | P::ViewQuarter | P::GoToday => "보기·이동",
        P::Focus25 | P::Focus50 | P::FocusCurrentEvent | P::FocusStop | P::CheckWeek | P::CopyFreeTime => "집중·점검",
        P::ExportIcs | P::ImportIcs | P::ExportCsv | P::ExportMonthHtml => "내보내기·가져오기",
        P::ThemeKlic | P::ThemeDefault | P::ThemeToss | P::ThemeNotion | P::ToggleDark => "테마",
        P::OpenSettings | P::ToggleSidebar => "창",
        P::SaveSet(_) | P::ApplySet(_) => "캘린더 세트",
        P::WeeklyReport | P::DailyNote => "노트",
    }
}

/// 쿼리에 맞는 명령 후보 — 대소문자 무시 부분일치(search_filter와 같은
/// 규칙). 빈 쿼리는 전체(팔레트 오픈 즉시 목록 노출).
pub fn palette_commands(query: &str) -> Vec<PaletteCommand> {
    const ALL: [PaletteCommand; 32] = [
        PaletteCommand::ViewMonth,
        PaletteCommand::ViewWeek,
        PaletteCommand::ViewDay,
        PaletteCommand::ViewAgenda,
        PaletteCommand::ViewYear,
        PaletteCommand::ViewQuarter,
        PaletteCommand::GoToday,
        PaletteCommand::Focus25,
        PaletteCommand::Focus50,
        PaletteCommand::FocusCurrentEvent,
        PaletteCommand::FocusStop,
        PaletteCommand::CheckWeek,
        PaletteCommand::CopyFreeTime,
        PaletteCommand::ExportIcs,
        PaletteCommand::ImportIcs,
        PaletteCommand::ExportCsv,
        PaletteCommand::ExportMonthHtml,
        PaletteCommand::ToggleDark,
        PaletteCommand::ThemeKlic,
        PaletteCommand::ThemeDefault,
        PaletteCommand::ThemeToss,
        PaletteCommand::ThemeNotion,
        PaletteCommand::OpenSettings,
        PaletteCommand::ToggleSidebar,
        PaletteCommand::ApplySet(1),
        PaletteCommand::ApplySet(2),
        PaletteCommand::ApplySet(3),
        PaletteCommand::SaveSet(1),
        PaletteCommand::SaveSet(2),
        PaletteCommand::SaveSet(3),
        PaletteCommand::WeeklyReport,
        PaletteCommand::DailyNote,
    ];
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return ALL.to_vec();
    }
    ALL.into_iter()
        .filter(|c| {
            let (label, alias) = palette_command_label(c);
            label.to_lowercase().contains(&q)
                || alias.iter().any(|a| a.to_lowercase().contains(&q))
        })
        .collect()
}

/// 타임블로킹 드롭 시각 산출(계획 time-blocking Task 1) — 그리드 세로
/// 비율(0.0=top .. 1.0=bottom)을 1440분으로 환산해 `snap_min` 단위로
/// 내림 스냅. 판정: 스냅 30분(15분은 후속). 상단 클램프(마지막 슬롯).
pub fn minute_at_fraction(fraction: f64, snap_min: u32) -> u32 {
    let snap = snap_min.max(1) as f64;
    let raw = fraction.clamp(0.0, 1.0) * 1440.0;
    let snapped = ((raw / snap).floor() * snap) as u32;
    snapped.min(1440 - snap_min.max(1))
}

// ---------------------------------------------------------------------------
// 자연어 일정 입력(계획 2026-09-09-natural-input) — 한국어 토큰 스캔 순수 함수.
// 문법 v1(계획 판정): 오늘/내일/모레 · 요일 · "M월 D일" · "M/D" ·
// 오전/오후 N시(반·M분) · "N:MM" · "~N시" · "N시간(반)" · "종일".
// 활성 조건: 날짜/시간/종일 토큰 ≥1 — 없으면 None(검색 전용 쿼리).
// ---------------------------------------------------------------------------

/// 음력 토큰 해석 — (양력 날짜, 소비 토큰 수). 오늘 이전이면 다음 음력 해.
fn parse_lunar_tokens(rest: &[&str], today: NaiveDate) -> Option<(NaiveDate, usize)> {
    let digits = |s: &str| -> Option<u32> {
        let t = s.trim_end_matches(|c: char| !c.is_ascii_digit());
        (!t.is_empty() && t.chars().all(|c| c.is_ascii_digit())).then(|| t.parse().ok()).flatten()
    };
    let first = *rest.first()?;
    let (leap, first) = match first.strip_prefix("윤") {
        Some(r) => (true, r),
        None => (false, first),
    };
    let (m, d, used) = if let Some((m, tail)) = first.split_once('월') {
        if tail.is_empty() {
            let d = digits(rest.get(1)?.split_once('일')?.0)?;
            (digits(m)?, d, 2)
        } else {
            (digits(m)?, digits(tail.split_once('일')?.0)?, 1)
        }
    } else if let Some((m, dd)) = first.split_once('/') {
        (digits(m)?, digits(dd)?, 1)
    } else {
        return None;
    };
    if !(1..=12).contains(&m) || !(1..=30).contains(&d) {
        return None;
    }
    let ly = domain::lunar::to_lunar(today)?.year;
    for y in [ly, ly + 1] {
        if let Some(date) = domain::lunar::from_lunar_anniversary(y, m as u8, d as u8, leap) {
            if date >= today {
                return Some((date, used));
            }
        }
    }
    None
}

/// 자연어 파싱 결과 — EventDraft 프리필 원료(순수 데이터).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedDraft {
    pub date: NaiveDate,
    /// 시작 분(0..1440).
    pub start_min: u32,
    /// 끝 분(초과).
    pub end_min: u32,
    pub all_day: bool,
    /// 소비한 토큰을 제거한 나머지 제목.
    pub title: String,
}

/// 요일 토큰 — 월=0..일=6. 조사("에")는 starts_with 매칭으로 흡수.
fn weekday_token(word: &str) -> Option<u32> {
    const NAMES: [(&str, u32); 7] = [
        ("월요일", 0),
        ("화요일", 1),
        ("수요일", 2),
        ("목요일", 3),
        ("금요일", 4),
        ("토요일", 5),
        ("일요일", 6),
    ];
    NAMES.iter().find(|(n, _)| word.starts_with(n)).map(|(_, d)| *d)
}

/// 시각 토큰 1개의 해석.
enum TimeTok {
    /// 시각(시, 가산분).
    At(u32, u32),
    /// 길이(분) — "N시간"·"N시간반".
    Hours(u32),
}

/// "3시"·"3시반"·"3시30분"·"3시간"·"3시간반" → 해석. 접미 조사("에") 제거.
fn time_token(word: &str) -> Option<TimeTok> {
    let w = word.trim_end_matches('에');
    let (h, rest) = w.split_once('시')?;
    let h: u32 = h.parse().ok()?;
    if h == 0 || h > 12 {
        return None;
    }
    match rest {
        "" => Some(TimeTok::At(h, 0)),
        "반" => Some(TimeTok::At(h, 30)),
        "간" => Some(TimeTok::Hours(h * 60)),
        "간반" => Some(TimeTok::Hours(h * 60 + 30)),
        rest if rest.ends_with('분') => {
            let m: u32 = rest.strip_suffix('분')?.parse().ok()?;
            if m < 60 {
                Some(TimeTok::At(h, m))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// 오전/오후 접두 분리.
fn ampm_split(word: &str) -> Option<(bool, &str)> {
    if let Some(rest) = word.strip_prefix("오전") {
        Some((true, rest))
    } else if let Some(rest) = word.strip_prefix("오후") {
        Some((false, rest))
    } else {
        None
    }
}

/// 시(1..12)·오전오후 → 24h 분. 오전 12=0시, 오후 12=12시.
fn to_minutes(hour: u32, extra: u32, is_am: bool) -> u32 {
    let h24 = if is_am {
        if hour == 12 { 0 } else { hour }
    } else if hour == 12 {
        12
    } else {
        hour + 12
    };
    h24 * 60 + extra
}

/// 숫자 파싱 공용.
fn num(s: &str) -> Option<u32> {
    s.parse().ok()
}

/// 월 표기 날짜 — 표기월이 오늘보다 과거면 내년(간단 연도 넘김 판정).
fn resolve_date(year: i32, month: u32, day: u32, today: NaiveDate) -> Option<NaiveDate> {
    let base = NaiveDate::from_ymd_opt(year, month, day)?;
    if month < today.month() {
        NaiveDate::from_ymd_opt(year + 1, month, day)
    } else {
        Some(base)
    }
}

/// 한국어 자연어 → 일정 초안(순수, 1패스 스캔).
/// 자연어 `/캘린더` 토큰(Fantastical 관례, oss-insights #3) — 입력에서 `/접두`
/// 단어를 찾아 이름이 그 접두로 시작하는(대소문자 무시) 첫 캘린더를 고른다.
/// 일치하면 토큰을 뺀 나머지 문장과 (id, 제목)을, 없으면 원문 그대로와 None.
/// `/`만 있거나 `M/D`처럼 숫자로 시작하는 단어는 토큰이 아니다.
pub fn split_calendar_token(text: &str, calendars: &[Calendar]) -> (String, Option<(CalendarId, String)>) {
    let mut picked: Option<(CalendarId, String)> = None;
    let mut rest: Vec<&str> = Vec::new();
    for w in text.split_whitespace() {
        if picked.is_none() {
            if let Some(prefix) = w.strip_prefix('/') {
                if !prefix.is_empty() {
                    let needle = prefix.to_lowercase();
                    let hit = calendars
                        .iter()
                        .find(|c| c.title.to_lowercase().starts_with(&needle))
                        .or_else(|| calendars.iter().find(|c| c.title.to_lowercase().contains(&needle)));
                    if let Some(c) = hit {
                        picked = Some((c.id, c.title.clone()));
                        continue;
                    }
                }
            }
        }
        rest.push(w);
    }
    if picked.is_none() {
        return (text.to_string(), None);
    }
    (rest.join(" "), picked)
}

/// 자연어 반복 토큰(Fantastical "every Monday" · natural-language-calendar) — 입력에서
/// 반복어와 `…까지` 종료일을 떼어 낸다. 반환: (나머지 문장, 반복, 종료일).
/// `매주 월요일 10시 스탠드업 12월까지` → ("월요일 10시 스탠드업", Weekly, 12월 31일).
/// 종료일이 월까지만이면 그 달 마지막 날, 과거 달이면 내년으로 본다.
pub fn split_repeat_tokens(
    text: &str,
    today: NaiveDate,
) -> (String, crate::state::RepeatChoice, Option<NaiveDate>) {
    use crate::state::RepeatChoice as C;
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut repeat = C::None;
    let mut until: Option<NaiveDate> = None;
    let mut rest: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        let lw = w.to_lowercase();
        let rep = match lw.as_str() {
            "매일" | "날마다" | "daily" => Some(C::Daily),
            "평일" | "평일마다" | "주중" | "weekdays" => Some(C::Weekdays),
            "매주" | "주마다" | "weekly" => Some(C::Weekly),
            "매월" | "매달" | "달마다" | "monthly" => Some(C::Monthly),
            "매년" | "매해" | "해마다" | "yearly" | "annually" => Some(C::Yearly),
            _ => None,
        };
        if let (Some(r), C::None) = (rep, repeat) {
            repeat = r;
            i += 1;
            continue;
        }
        // "every day|week|month|year|weekday" 두 단어.
        if repeat == C::None && lw == "every" {
            if let Some(n) = words.get(i + 1).map(|x| x.to_lowercase()) {
                let r = match n.as_str() {
                    "day" => Some(C::Daily),
                    "weekday" | "weekdays" => Some(C::Weekdays),
                    "week" => Some(C::Weekly),
                    "month" => Some(C::Monthly),
                    "year" => Some(C::Yearly),
                    _ => None,
                };
                if let Some(r) = r {
                    repeat = r;
                    i += 2;
                    continue;
                }
            }
        }
        // 종료일 — "12월까지" · "12/31까지" · "12월 31일까지" · "2027-01-31까지".
        if let Some(head) = w.strip_suffix("까지") {
            // 앞 단어 중 "2026년"·"9월"을 최대 2개까지 붙인다("2026년 9월 1일까지").
            let mut take = 0;
            while take < 2 && rest.len() > take {
                let p = rest[rest.len() - 1 - take];
                let ok = p.chars().next().is_some_and(|c| c.is_ascii_digit()) && (p.ends_with('월') || p.ends_with('년'));
                if !ok {
                    break;
                }
                take += 1;
            }
            let phrase = rest[rest.len() - take..].iter().copied().chain([head]).collect::<Vec<_>>().join(" ");
            if let Some(d) = crate::export::parse_goto_date(&phrase, today) {
                // 연도가 적혀 있는가("2027년 3월" · "2027-03") / 월까지만인가("12월" · "2027-03").
                let nums: Vec<&str> = phrase.split(['-', '.', '/']).collect();
                let has_year = phrase.contains('년') || nums.first().is_some_and(|y| y.len() == 4 && nums.len() > 1);
                let month_only = phrase.trim_end().ends_with('월') || (has_year && nums.len() == 2);
                let mut d = d;
                if month_only {
                    d = d
                        .checked_add_months(Months::new(1))
                        .and_then(|n| n.checked_sub_signed(Duration::days(1)))
                        .unwrap_or(d);
                }
                if d < today && !has_year {
                    d = d.checked_add_months(Months::new(12)).unwrap_or(d);
                }
                rest.truncate(rest.len() - take);
                until = Some(d);
                i += 1;
                continue;
            }
        }
        rest.push(w);
        i += 1;
    }
    if repeat == C::None {
        // 종료일만 있고 반복이 없으면 의미가 없다 — 원문 그대로.
        return (text.to_string(), C::None, None);
    }
    (rest.join(" "), repeat, until)
}

pub fn parse_natural_input(text: &str, today: NaiveDate) -> Option<ParsedDraft> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut date: Option<NaiveDate> = None;
    let mut all_day = false;
    let mut start: Option<u32> = None;
    let mut end: Option<u32> = None;
    let mut duration: Option<u32> = None;
    let mut title_words: Vec<&str> = Vec::new();

    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        let next = words.get(i + 1).copied();
        // ── 종일 ──
        if w == "종일" {
            all_day = true;
            i += 1;
            continue;
        }
        // ── 날짜(미확정 시만) ──
        if date.is_none() {
            let d = match w {
                "오늘" => Some(today),
                "내일" => today.checked_add_signed(Duration::days(1)),
                "모레" => today.checked_add_signed(Duration::days(2)),
                _ => None,
            };
            if d.is_some() {
                date = d;
                i += 1;
                continue;
            }
            // 요일 — "금요일"·"금" 단축("금 2시 반")·조사 접미.
            let wd = weekday_token(w).or_else(|| {
                const SHORT: [(&str, u32); 7] = [
                    ("월", 0), ("화", 1), ("수", 2), ("목", 3), ("금", 4), ("토", 5), ("일", 6),
                ];
                // 단축은 뒷말("금 2시")과만 결합하고 단독("일")은 오해 위험 —
                // 다음 토큰이 있을 때만 인정한다.
                if next.is_some() && w.len() == 3 {
                    SHORT.iter().find(|(n, _)| *n == w).map(|(_, d)| *d)
                } else {
                    None
                }
            });
            if let Some(wd) = wd {
                // 오늘 제외 다음 등장(판정) — 오늘이 해당 요일이면 다음 주.
                let diff = (wd as i64 - today.weekday().num_days_from_monday() as i64).rem_euclid(7);
                let diff = if diff == 0 { 7 } else { diff };
                date = today.checked_add_signed(Duration::days(diff));
                i += 1;
                continue;
            }
            // "음력 M월 D일"·"음력 M월D일"·"음력 M/D"·"음력 윤M월 D일" — 올해(음력)
            // 날짜가 지났으면 다음 음력 해. 1~2 토큰을 더 소비한다.
            if w == "음력" || w == "음" {
                if let Some((d, used)) = parse_lunar_tokens(&words[i + 1..], today) {
                    date = Some(d);
                    i += 1 + used;
                    continue;
                }
            }
            // "M월" + 다음 토큰 "D일" — 공백 분리 대응.
            if let Some((m, "")) = w.split_once('월') {
                if let (Some(m), Some(next)) = (num(m), next) {
                    if let Some((d_raw, _)) = next.split_once('일') {
                        if let Some(d) = num(d_raw) {
                            if (1..=12).contains(&m) && (1..=31).contains(&d) {
                                date = resolve_date(today.year(), m, d, today);
                                if date.is_some() {
                                    i += 2;
                                    continue;
                                }
                            }
                        }
                    }
                }
            }
            // 붙은 형태 "M월D일"·"M/D".
            if let Some((m, rest)) = w.split_once('월') {
                if let Some((d_raw, _)) = rest.split_once('일') {
                    if let (Some(m), Some(d)) = (num(m), num(d_raw)) {
                        if (1..=12).contains(&m) && (1..=31).contains(&d) {
                            date = resolve_date(today.year(), m, d, today);
                            if date.is_some() {
                                i += 1;
                                continue;
                            }
                        }
                    }
                }
            }
            if let Some((m, rest)) = w.split_once('/') {
                let d_raw = rest.trim_end_matches(|c: char| !c.is_ascii_digit());
                if let (Some(m), Some(d)) = (num(m), num(d_raw)) {
                    if (1..=12).contains(&m) && (1..=31).contains(&d) {
                        date = resolve_date(today.year(), m, d, today);
                        if date.is_some() {
                            i += 1;
                            continue;
                        }
                    }
                }
            }
        }
        // ── 시간 ──
        // "오전/오후" 단독 + 다음 "N시" — 공백 분리 대응.
        if let Some(is_am) = w.strip_prefix("오전").map(|_| true).or_else(|| w.strip_prefix("오후").map(|_| false)) {
            if w == "오전" || w == "오후" {
                if let Some(n) = next {
                    if let Some(TimeTok::At(h, extra)) = time_token(n) {
                        start = start.or(Some(to_minutes(h, extra, is_am)));
                        i += 2;
                        continue;
                    }
                }
            }
        }
        if let Some((is_am, rest)) = ampm_split(w) {
            if let Some(TimeTok::At(h, extra)) = time_token(rest) {
                start = start.or(Some(to_minutes(h, extra, is_am)));
                i += 1;
                continue;
            }
        }
        if start.is_none() {
            if let Some(TimeTok::At(h, extra)) = time_token(w) {
                // 접두 없는 N시 — 1~7은 오후(한국 관행 판정).
                let is_am = !(1..=7).contains(&h);
                start = Some(to_minutes(h, extra, is_am));
                i += 1;
                continue;
            }
            if let Some((h, rest)) = w.split_once(':') {
                let m_raw = rest.trim_end_matches(|c: char| !c.is_ascii_digit());
                if let (Some(h), Some(m)) = (num(h), num(m_raw)) {
                    if h <= 23 && m < 60 {
                        start = Some(h * 60 + m);
                        i += 1;
                        continue;
                    }
                }
            }
        } else {
            // 시작 이후 — 종료(~N시)·길이(N시간·N시간반).
            if let Some(rest) = w.strip_prefix('~') {
                if let Some(TimeTok::At(h, extra)) = time_token(rest) {
                    let is_am = !(1..=7).contains(&h);
                    end = end.or(Some(to_minutes(h, extra, is_am)));
                    i += 1;
                    continue;
                }
            }
            // 단독 "반" — 직전 시간 토큰에 +30분(길이 우선, 없으면 종료).
            if w == "반" {
                if let Some(d) = duration {
                    duration = Some(d + 30);
                    i += 1;
                    continue;
                }
                if let Some(e) = end {
                    end = Some(e + 30);
                    i += 1;
                    continue;
                }
                // 길이·종료 없으면 시작에 붙는다 — "2시 반" = 2:30.
                if let Some(s0) = start {
                    start = Some(s0 + 30);
                    i += 1;
                    continue;
                }
            }
            match time_token(w) {
                Some(TimeTok::Hours(min)) => {
                    duration = Some(min);
                    i += 1;
                    continue;
                }
                Some(TimeTok::At(h, extra)) => {
                    let is_am = !(1..=7).contains(&h);
                    end = end.or(Some(to_minutes(h, extra, is_am)));
                    i += 1;
                    continue;
                }
                None => {}
            }
        }
        title_words.push(w);
        i += 1;
    }

    // 활성 조건 — 시간·날짜·종일 토큰 없으면 검색 쿼리.
    if date.is_none() && start.is_none() && !all_day {
        return None;
    }
    let date = date.unwrap_or(today);
    let all_day_final = all_day && start.is_none() && end.is_none();
    let start_min = if all_day_final { 0 } else { start.unwrap_or(9 * 60) };
    let end_min = if all_day_final {
        1440
    } else if let Some(e) = end.filter(|e| *e > start_min) {
        e
    } else if let Some(d) = duration {
        (start_min + d).min(1440)
    } else {
        (start_min + 60).min(1440)
    };
    let title = title_words.join(" ");
    Some(ParsedDraft { date, start_min, end_min, all_day: all_day_final, title })
}

// ---------------------------------------------------------------------------
// 쓰기 조립 — EventDraft → Event (B-II, 순수 — dispatch 경계 이전)
// ---------------------------------------------------------------------------

/// 팝오버 폼 값을 domain `Event`로 조립한다(B-II). 순수 함수 — 저장은
/// 컴포넌트가 `dispatch_write`로 하고, 이 계층은 domain 생성자
/// (`Event::new` + `EventTime::all_day`/`from_wall_clock`) 호출만 한다.
///
/// - 신규: `Event::new`(ULID 발급, `SourceRef::local` — calendar의 소유
///   계정을 따른다. 로컬 캘린더는 provider가 없어 outbox에 들지 않는다,
///   §9.2 Local 행).
/// - 편집: `target` 복제 후 제목·시간·캘린더만 대체 — id·source·개정
///   (`Revision`, §8.2 사전조건)은 원본 값을 보존한다.
/// - 종료 time 편집의 심야 스냅(B-II 재리뷰 MEDIUM A)은 폼 계층(event_editor
///   end time oninput)이 `end_date`에 적용한다: 입력 시각이 시작일 당일 기준
///   start보다 늦으면 `end_date`를 시작일로 스냅(당일 축소 의도 존중),
///   start 이전·같은 시각이면 심야 base `end_date` 유지. date 자체 변경
///   (delta 이동)은 스냅 대상이 아니다. 이 조립 함수는 그 결과 `end_date`를
///   그대로 소비한다.
///
/// 실패는 AppError 승격 전의 UI 문구로, errorbar가 유일한 오류 창구다(§27).
pub fn build_event(
    draft: &crate::state::EventDraft,
    calendar: Option<&Calendar>,
    view_tz: &TzName,
) -> Result<Event, String> {
    let title = draft.title.trim();
    if title.is_empty() {
        return Err("제목을 입력해 주세요".to_string());
    }
    let when = (if draft.all_day {
        // v1 팝오버 기본은 단일일 종일 — end는 배타적 다음날(EC-AD-01).
        // 범위 드래그(B5) 프리필과 편집(범위 보존 — B-II 리뷰 HIGH)은
        // `end_date`(포함)로 다일 종일을 만든다. 단일일로 조용히 단축하지
        // 않는다. `end_date < date`는 폼 규약(delta 동반 이동) 위반 — 도메인
        // 생성자 거부(EC-AD-10)가 errorbar 문구로 노출된다.
        let last = draft.end_date.unwrap_or(draft.date);
        EventTime::all_day(draft.date, last + Duration::days(1))
    } else {
        let (sh, sm) = parse_hhmm(&draft.start)
            .ok_or_else(|| "시작 시각은 HH:MM 형식이어야 합니다".to_string())?;
        let (eh, em) = parse_hhmm(&draft.end)
            .ok_or_else(|| "종료 시각은 HH:MM 형식이어야 합니다".to_string())?;
        let start = draft
            .date
            .and_hms_opt(sh, sm, 0)
            .ok_or_else(|| "시작 시각이 유효하지 않습니다".to_string())?;
        // 종료 날짜도 `end_date`에서 — 심야 timed는 종료가 시작과 다른 날이다.
        // 이 축이 없으면 사용자가 종료 시각만 고쳐도 base의 end 날짜를 잃어
        // `end < start` 도메인 거부로 이어진다(B-II 리뷰 HIGH).
        let end_day = draft.end_date.unwrap_or(draft.date);
        let end = end_day
            .and_hms_opt(eh, em, 0)
            .ok_or_else(|| "종료 시각이 유효하지 않습니다".to_string())?;
        // DST 클리핑·ambiguity 첫 해석은 TzName 정책이 흡수한다(EC-DST-01/02).
        EventTime::from_wall_clock(start, end, view_tz.clone())
    })
    .map_err(|e| e.to_string())?;
    let loc = draft.location.trim();
    let location = (!loc.is_empty()).then(|| domain::Location::new(loc));
    let recurrence = recurrence_for_draft(draft)?;
    let memo = draft.description.trim_end();
    let description = (!memo.trim().is_empty()).then(|| memo.to_string());
    match &draft.target {
        Some(base) => {
            let mut event = base.clone();
            event.title = title.to_string();
            event.when = when;
            event.location = location;
            event.recurrence = recurrence;
            event.color = draft.color.clone();
            // 메모를 지운 편집은 Some("") — provider patch가 원격 본문도 비운다
            // (None은 "건드리지 않음"). 원래 없던 메모는 None 유지.
            event.description = match (description, base.description.is_some()) {
                (Some(d), _) => Some(d),
                (None, true) => Some(String::new()),
                (None, false) => None,
            };
            if let Some(cal) = calendar {
                event.calendar_id = cal.id;
            }
            Ok(event)
        }
        None => {
            let cal = calendar.ok_or_else(|| "캘린더를 선택해 주세요".to_string())?;
            let mut event = Event::new(
                EventId::generate(),
                SourceRef::local(cal.source.account_id),
                cal.id,
                title,
                when,
            );
            event.location = location;
            event.description = description;
            event.recurrence = recurrence;
            event.color = draft.color.clone();
            Ok(event)
        }
    }
}

/// 외부 모듈용 `HH:MM` 파서.
pub fn parse_hhmm_pub(s: &str) -> Option<(u32, u32)> {
    parse_hhmm(s)
}

/// `HH:MM` 파싱 — 팝오버 시각 입력(input type=time 값) 전용. 종료 time
/// 편집의 심야 스냅 판정(event_editor 규약)에서도 재사용한다.
pub(crate) fn parse_hhmm(s: &str) -> Option<(u32, u32)> {
    let (h, m) = s.trim().split_once(':')?;
    let h: u32 = h.trim().parse().ok()?;
    let m: u32 = m.trim().parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    Some((h, m))
}

// ---------------------------------------------------------------------------
// 라벨·색
// ---------------------------------------------------------------------------

/// 칩 좌측 시간 라벨 — 종일은 "종일"(복수일은 일수), timed는 시작 HH:MM.
pub fn time_label(item: &OccurrenceItem, view_tz: &TzName) -> String {
    match &item.occurrence.when {
        EventTime::AllDay { start, end_exclusive } => {
            let days = (*end_exclusive - *start).num_days();
            if days > 1 {
                format!("종일·{days}일")
            } else {
                "종일".to_string()
            }
        }
        EventTime::Timed { start, .. } => {
            let local = start.with_timezone(&view_tz.tz());
            format!("{:02}:{:02}", local.hour(), local.minute())
        }
    }
}

/// 아젠다 시간 열(RSI 4) — 시간 일정은 "10:00–11:00", 자정을 넘기면 끝에
/// "+1", 종일은 [`time_label`]과 같다.
pub fn agenda_time_label(item: &OccurrenceItem, view_tz: &TzName) -> String {
    match &item.occurrence.when {
        EventTime::Timed { start, end, .. } => {
            let s = start.with_timezone(&view_tz.tz());
            let e = end.with_timezone(&view_tz.tz());
            let plus = (e.date_naive() - s.date_naive()).num_days();
            let tail = if plus > 0 { format!("+{plus}") } else { String::new() };
            format!("{:02}:{:02}–{:02}:{:02}{tail}", s.hour(), s.minute(), e.hour(), e.minute())
        }
        _ => time_label(item, view_tz),
    }
}

/// 호버 카드용 읽기 쉬운 범위(RSI 2) — "9월 16일 (수) · 10:00 – 11:00 · 1시간".
/// 다일은 "9월 17일 (목) – 9월 19일 (토) · 종일 3일".
pub fn friendly_range(item: &OccurrenceItem, view_tz: &TzName) -> String {
    const WD: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
    let day = |d: NaiveDate| format!("{}월 {}일 ({})", d.month(), d.day(), WD[d.weekday().num_days_from_monday() as usize]);
    let dur = |min: i64| match (min / 60, min % 60) {
        (0, m) => format!("{m}분"),
        (h, 0) => format!("{h}시간"),
        (h, m) => format!("{h}시간 {m}분"),
    };
    match &item.occurrence.when {
        EventTime::AllDay { start, end_exclusive } => {
            let last = *end_exclusive - Duration::days(1);
            let n = (*end_exclusive - *start).num_days();
            if last > *start {
                format!("{} – {} · 종일 {n}일", day(*start), day(last))
            } else {
                format!("{} · 종일", day(*start))
            }
        }
        EventTime::Timed { start, end, .. } => {
            let s = start.with_timezone(&view_tz.tz());
            let e = end.with_timezone(&view_tz.tz());
            let len = dur((e - s).num_minutes());
            if s.date_naive() == e.date_naive() {
                format!("{} · {:02}:{:02} – {:02}:{:02} · {len}", day(s.date_naive()), s.hour(), s.minute(), e.hour(), e.minute())
            } else {
                format!("{} {:02}:{:02} – {} {:02}:{:02} · {len}", day(s.date_naive()), s.hour(), s.minute(), day(e.date_naive()), e.hour(), e.minute())
            }
        }
    }
}

/// 상세 팝오버의 기간 라벨 — 표시 존 wall-clock.
pub fn range_label(item: &OccurrenceItem, view_tz: &TzName) -> String {
    match &item.occurrence.when {
        EventTime::AllDay { start, end_exclusive } => {
            let last = *end_exclusive - Duration::days(1);
            if last > *start {
                format!(
                    "{} ~ {} 종일",
                    start.format("%Y-%m-%d"),
                    last.format("%Y-%m-%d")
                )
            } else {
                format!("{} 종일", start.format("%Y-%m-%d"))
            }
        }
        EventTime::Timed { start, end, .. } => {
            let s = start.with_timezone(&view_tz.tz());
            let e = end.with_timezone(&view_tz.tz());
            if s.date_naive() == e.date_naive() {
                format!(
                    "{} {:02}:{:02} ~ {:02}:{:02}",
                    s.format("%Y-%m-%d"),
                    s.hour(),
                    s.minute(),
                    e.hour(),
                    e.minute()
                )
            } else {
                format!(
                    "{} {:02}:{:02} ~ {} {:02}:{:02}",
                    s.format("%Y-%m-%d"),
                    s.hour(),
                    s.minute(),
                    e.format("%Y-%m-%d"),
                    e.hour(),
                    e.minute()
                )
            }
        }
    }
}

/// 날짜 헤더 — `09/07(월)`.
/// "2026-09-14" → "월"(주 헤더 요일). 해석 실패는 빈 문자열.
pub fn weekday_ko(key: &str) -> &'static str {
    NaiveDate::parse_from_str(key, "%Y-%m-%d")
        .map(|d| WEEKDAY_KO[d.weekday().num_days_from_monday() as usize])
        .unwrap_or("")
}

/// "2026-09-14" → "14"(주 헤더 날짜). 1일은 "10/1"로 달을 알린다.
pub fn day_num(key: &str) -> String {
    match NaiveDate::parse_from_str(key, "%Y-%m-%d") {
        Ok(d) if d.day() == 1 => format!("{}/1", d.month()),
        Ok(d) => d.day().to_string(),
        Err(_) => String::new(),
    }
}

pub fn day_label(date: NaiveDate) -> String {
    let dow = WEEKDAY_KO[date.weekday().num_days_from_monday() as usize];
    format!("{}({})", date.format("%m/%d"), dow)
}

/// 한국 달력 주석 옵션 — settings `showLunar`·`showSolarTerms`·`showHolidaysKr`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KrCalOpts {
    pub lunar: bool,
    pub solar_terms: bool,
    pub holidays: bool,
}

/// 하루 주석 — 음력 짧은 표기·절기명·공휴일명.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DayAnnot {
    /// 음력 짧은 표기(`"15"`, 초하루 `"8.1"`). 월 셀은 초하루·보름·말일만 쓴다.
    pub lunar: Option<String>,
    /// 음력 전체 표기(툴팁·일 뷰 헤더).
    pub lunar_full: Option<String>,
    pub term: Option<&'static str>,
    pub holiday: Option<String>,
}

impl DayAnnot {
    pub fn is_holiday(&self) -> bool {
        self.holiday.is_some()
    }
    /// 셀 한 줄 요약 — 공휴일 > 절기 > 음력 우선, 2개까지 " · " 연결.
    pub fn compact(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(h) = &self.holiday {
            parts.push(h.clone());
        }
        if let Some(t) = self.term {
            parts.push(t.to_string());
        }
        if let Some(l) = &self.lunar {
            parts.push(l.clone());
        }
        parts.truncate(2);
        parts.join(" · ")
    }
}

// ---------------------------------------------------------------------------
// 유료 캘린더 인사이트 #7·#8·#9 (docs/plans/2026-09-30-paid-calendar-insights.md)
// ---------------------------------------------------------------------------

/// 화상회의 링크 — (서비스 표기, URL).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetingLink {
    pub service: &'static str,
    pub url: String,
}

/// 알려진 화상회의 호스트 → 표기. 하위 도메인 포함 일치(`us02web.zoom.us`).
const MEETING_HOSTS: [(&str, &str); 8] = [
    ("zoom.us", "Zoom"),
    ("meet.google.com", "Google Meet"),
    ("teams.microsoft.com", "Teams"),
    ("teams.live.com", "Teams"),
    ("webex.com", "Webex"),
    ("whereby.com", "Whereby"),
    ("meet.jit.si", "Jitsi"),
    ("works.do", "네이버웍스"),
];

/// 문자열에서 첫 화상회의 URL 추출(순수). http(s)만 — 다른 스킴은 열지 않는다
/// (`open` 인자 주입 방어: 공백·따옴표·제어문자에서 끊는다).
pub fn find_meeting_link(text: &str) -> Option<MeetingLink> {
    let mut rest = text;
    while let Some(i) = rest.find("http") {
        let cand = &rest[i..];
        let end = cand
            .find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | ')' | ']'))
            .unwrap_or(cand.len());
        let url = cand[..end].trim_end_matches(['.', ',', ';']);
        let after = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
        if let Some(after) = after {
            let host = after.split(['/', '?', '#', ':']).next().unwrap_or("").to_ascii_lowercase();
            for (h, name) in MEETING_HOSTS {
                if host == h || host.ends_with(&format!(".{h}")) {
                    return Some(MeetingLink { service: name, url: url.to_string() });
                }
            }
        }
        rest = &cand[4.min(cand.len())..];
    }
    None
}

/// 일정의 회의 링크 — 장소 우선, 없으면 제목.
pub fn meeting_link(event: &Event) -> Option<MeetingLink> {
    event
        .location
        .as_ref()
        .and_then(|l| find_meeting_link(&l.display_name))
        .or_else(|| find_meeting_link(&event.title))
}

/// 상태바 "참가" 버튼 노출 — 진행 중이거나 시작 15분 이내.
pub fn show_join(n: &NextUp) -> bool {
    n.ongoing || n.minutes <= 15
}

/// 빈 시간 한 칸 — 표시 존 날짜와 분 범위 `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreeSlot {
    pub date: NaiveDate,
    pub start_min: u32,
    pub end_min: u32,
}

/// 근무 시간(`work_start..work_end` 분) 안의 빈 시간(순수). 시간 일정만 막고
/// 종일 일정은 막지 않는다(Google freebusy 관례 — 종일은 기본 "한가함").
/// `now`가 주어지면 그 이전 시간은 제외(오늘 지난 시간 제안 금지).
pub fn free_slots(
    items: &[OccurrenceItem],
    dates: &[NaiveDate],
    view_tz: &TzName,
    work: (u32, u32),
    min_len: u32,
    now: Option<application::chrono::DateTime<application::chrono::Utc>>,
) -> Vec<FreeSlot> {
    let tz = view_tz.tz();
    let mut out = Vec::new();
    for &date in dates {
        let mut busy: Vec<(u32, u32)> = Vec::new();
        for it in items {
            let EventTime::Timed { start, end, .. } = &it.occurrence.when else { continue };
            let (s, e) = (start.with_timezone(&tz), end.with_timezone(&tz));
            if e.date_naive() < date || s.date_naive() > date {
                continue;
            }
            let sm = if s.date_naive() < date { 0 } else { s.hour() * 60 + s.minute() };
            let em = if e.date_naive() > date { 1440 } else { e.hour() * 60 + e.minute() };
            if em > sm {
                busy.push((sm, em));
            }
        }
        let mut lo = work.0;
        if let Some(n) = now {
            let n = n.with_timezone(&tz);
            if n.date_naive() > date {
                continue;
            }
            if n.date_naive() == date {
                // 다음 15분 경계로 올림.
                let m = n.hour() * 60 + n.minute();
                lo = lo.max(m.div_ceil(15) * 15);
            }
        }
        busy.sort();
        let mut cur = lo;
        for (bs, be) in busy {
            if bs > cur && bs.min(work.1) > cur {
                let end = bs.min(work.1);
                if end - cur >= min_len {
                    out.push(FreeSlot { date, start_min: cur, end_min: end });
                }
            }
            cur = cur.max(be);
            if cur >= work.1 {
                break;
            }
        }
        if cur < work.1 && work.1 - cur >= min_len {
            out.push(FreeSlot { date, start_min: cur, end_min: work.1 });
        }
    }
    out
}

/// 가져오기 중복 판정 키 — 제목 + 시간(같은 파일을 두 번 가져와도 1벌).
pub fn import_key(e: &Event) -> String {
    let when = match &e.when {
        EventTime::AllDay { start, end_exclusive } => format!("D{start}/{end_exclusive}"),
        EventTime::Timed { start, end, .. } => format!("T{}/{}", start.timestamp(), end.timestamp()),
    };
    format!("{}|{when}", e.title.trim())
}

/// 기간 회차 → 고유 원본 이벤트(반복은 1건, 보이는 캘린더만) — 내보내기 입력.
pub fn unique_events(items: &[OccurrenceItem], calendars: &[Calendar]) -> Vec<Event> {
    let mut seen = std::collections::HashSet::new();
    filter_visible_calendars(items.to_vec(), calendars)
        .into_iter()
        .filter(|i| seen.insert(i.event.id))
        .map(|i| i.event)
        .collect()
}

/// 빈 시간 → 메일 붙여넣기용 텍스트("9월 16일 (수) 11:30 – 18:00").
/// 보조 시간대가 있으면 괄호로 병기한다.
pub fn format_free_slots(slots: &[FreeSlot], view_tz: &TzName, secondary: Option<&TzName>) -> String {
    let fmt = |m: u32| format!("{:02}:{:02}", m / 60, m % 60);
    let mut lines = Vec::new();
    for s in slots {
        let dow = WEEKDAY_KO[s.date.weekday().num_days_from_monday() as usize];
        let mut line = format!("{}월 {}일 ({}) {} – {}", s.date.month(), s.date.day(), dow, fmt(s.start_min), fmt(s.end_min));
        if let Some(sec) = secondary {
            let conv = |m: u32| {
                let wall = s.date.and_hms_opt(0, 0, 0).expect("자정") + Duration::minutes(m as i64);
                view_tz.resolve_wall_clock(wall).with_timezone(&sec.tz())
            };
            let (a, b) = (conv(s.start_min), conv(s.end_min));
            // 보조 존에서 날짜가 넘어가면 끝에 (+1) — "20:00 – 05:00" 모호성 제거.
            let next = if b.date_naive() > a.date_naive() { "(+1)" } else { "" };
            line.push_str(&format!(" ({} {} – {}{next})", a.format("%Z"), a.format("%H:%M"), b.format("%H:%M")));
        }
        lines.push(line);
    }
    if lines.is_empty() {
        "근무 시간 중 빈 시간이 없습니다.".to_string()
    } else {
        lines.join("\n")
    }
}

/// 보조 시간대 선택지 — (IANA, 표기). 빈 문자열 = 끔.
pub const SECONDARY_TZ_OPTIONS: [(&str, &str); 10] = [
    ("", "사용 안 함"),
    ("UTC", "UTC"),
    ("America/Los_Angeles", "샌프란시스코 (PT)"),
    ("America/New_York", "뉴욕 (ET)"),
    ("Europe/London", "런던"),
    ("Europe/Paris", "파리·베를린 (CET)"),
    ("Asia/Tokyo", "도쿄"),
    ("Asia/Shanghai", "베이징·상하이"),
    ("Asia/Singapore", "싱가포르"),
    ("Australia/Sydney", "시드니"),
];

/// 설정값 → 보조 시간대(빈 값·표시 존과 같음·잘못된 이름은 None).
pub fn secondary_tz(name: &str, view_tz: &TzName) -> Option<TzName> {
    let n = name.trim();
    if n.is_empty() || n == view_tz.as_str() {
        return None;
    }
    TzName::new(n).ok()
}

/// 보조 시간대 거터 라벨 24개(순수) — 그 날짜 표시 존 h시를 보조 존 시각으로.
/// 날짜가 달라지면 "+1"/"-1" 접미. DST 전환 날도 시각별로 정확히 변환한다.
pub fn secondary_hour_labels(date: NaiveDate, view_tz: &TzName, sec: &TzName, t24: bool) -> Vec<String> {
    (0..24)
        .map(|h| {
            let wall = date.and_hms_opt(h, 0, 0).expect("정시");
            let t = view_tz.resolve_wall_clock(wall).with_timezone(&sec.tz());
            let dd = (t.date_naive() - date).num_days();
            let suffix = match dd {
                0 => String::new(),
                d if d > 0 => format!(" +{d}"),
                d => format!(" {d}"),
            };
            let hm = if t.minute() == 0 {
                if t24 { format!("{:02}", t.hour()) } else { twelve_h(t.hour()) }
            } else {
                format!("{:02}:{:02}", t.hour(), t.minute())
            };
            format!("{hm}{suffix}")
        })
        .collect()
}

fn twelve_h(h: u32) -> String {
    match h {
        0 => "오전 12".into(),
        12 => "오후 12".into(),
        h if h < 12 => format!("오전 {h}"),
        h => format!("오후 {}", h - 12),
    }
}

/// 거터 헤드용 시간대 약어(해당 날짜 정오 기준 — "KST"/"PDT").
pub fn tz_abbrev(date: NaiveDate, tz: &TzName) -> String {
    let wall = date.and_hms_opt(12, 0, 0).expect("정오");
    tz.resolve_wall_clock(wall).with_timezone(&tz.tz()).format("%Z").to_string()
}

// ---------------------------------------------------------------------------
// 반복 프리셋(GitHub 조사 2차 #1 — calendar-widget 편집기)
// ---------------------------------------------------------------------------

const WEEKDAYS_MON_FRI: [application::chrono::Weekday; 5] = [
    application::chrono::Weekday::Mon,
    application::chrono::Weekday::Tue,
    application::chrono::Weekday::Wed,
    application::chrono::Weekday::Thu,
    application::chrono::Weekday::Fri,
];

/// 기존 규칙 → 편집기 프리셋. 간격 1·단순 확장만 프리셋, 그 외는 Custom.
pub fn repeat_choice_of(r: Option<&domain::Recurrence>) -> crate::state::RepeatChoice {
    use crate::state::RepeatChoice as C;
    use domain::Frequency as F;
    let Some(r) = r else { return C::None };
    if r.interval != 1 || r.count.is_some() || !r.by_month_day.is_empty() || (r.lunar && r.freq != F::Yearly) {
        return C::Custom;
    }
    match (r.freq, r.by_day.as_slice()) {
        (F::Daily, []) => C::Daily,
        (F::Weekly, []) => C::Weekly,
        (F::Weekly, days) if days.len() == 5 && WEEKDAYS_MON_FRI.iter().all(|w| days.contains(w)) => C::Weekdays,
        (F::Monthly, []) => C::Monthly,
        (F::Yearly, []) if r.lunar => C::LunarYearly,
        (F::Yearly, []) => C::Yearly,
        _ => C::Custom,
    }
}

/// 프리셋 표기.
pub fn repeat_label(c: crate::state::RepeatChoice) -> &'static str {
    use crate::state::RepeatChoice as C;
    match c {
        C::None => "반복 안 함",
        C::Daily => "매일",
        C::Weekdays => "평일(월~금)",
        C::Weekly => "매주",
        C::Monthly => "매월",
        C::Yearly => "매년",
        C::LunarYearly => "매년 (음력)",
        C::Custom => "사용자 지정(유지)",
    }
}

/// 음력 반복 옵션 라벨 — "매년 음력 8월 15일"(윤달 표기 포함). 범위 밖이면 기본 라벨.
pub fn lunar_yearly_label(date: NaiveDate) -> String {
    match domain::lunar::to_lunar(date) {
        Some(l) => format!("매년 음력 {}{}월 {}일", if l.leap { "윤" } else { "" }, l.month, l.day),
        None => "매년 (음력)".to_string(),
    }
}

/// 일정 반복 요약("매주 · 10월 31일까지") — 호버 카드.
pub fn recurrence_summary(r: &domain::Recurrence) -> String {
    let c = repeat_choice_of(Some(r));
    let base = match c {
        crate::state::RepeatChoice::Custom => {
            let unit = match r.freq {
                domain::Frequency::Daily => "일",
                domain::Frequency::Weekly => "주",
                domain::Frequency::Monthly => "개월",
                domain::Frequency::Yearly => "년",
            };
            format!("{}{unit}마다", r.interval)
        }
        crate::state::RepeatChoice::LunarYearly => "매년 음력".to_string(),
        _ => repeat_label(c).to_string(),
    };
    match (r.until, r.count) {
        (Some(domain::Until::Date(d)), _) => format!("{base} · {}월 {}일까지", d.month(), d.day()),
        (Some(domain::Until::DateTime(t)), _) => format!("{base} · {}월 {}일까지", t.month(), t.day()),
        (None, Some(n)) => format!("{base} · {n}회"),
        _ => base,
    }
}

/// 편집 결과 규칙(순수). 프리셋·종료일이 원본과 같으면 원본(예외 포함)을
/// 그대로 둔다 — 제목만 고친 저장이 EXDATE·수정 회차를 날리지 않게.
fn recurrence_for_draft(draft: &crate::state::EventDraft) -> Result<Option<domain::Recurrence>, String> {
    use crate::state::RepeatChoice as C;
    use domain::{Frequency as F, Recurrence};
    let base = draft.target.as_ref().and_then(|e| e.recurrence.clone());
    let base_choice = repeat_choice_of(base.as_ref());
    let base_until = base.as_ref().and_then(|r| match r.until {
        Some(domain::Until::Date(d)) => Some(d),
        Some(domain::Until::DateTime(t)) => Some(t.date_naive()),
        None => None,
    });
    if draft.repeat == C::Custom || (draft.repeat == base_choice && draft.repeat_until == base_until) {
        return Ok(base);
    }
    if let Some(u) = draft.repeat_until {
        if u < draft.date {
            return Err("반복 종료일이 시작일보다 빠릅니다".to_string());
        }
    }
    let (freq, by_day) = match draft.repeat {
        C::None => return Ok(None),
        C::Daily => (F::Daily, vec![]),
        C::Weekdays => (F::Weekly, WEEKDAYS_MON_FRI.to_vec()),
        C::Weekly => (F::Weekly, vec![]),
        C::Monthly => (F::Monthly, vec![]),
        C::Yearly | C::LunarYearly => (F::Yearly, vec![]),
        C::Custom => unreachable!(),
    };
    let mut r = Recurrence::new(freq, 1).map_err(|e| e.to_string())?;
    r.by_day = by_day;
    if draft.repeat == C::LunarYearly {
        if domain::lunar::to_lunar(draft.date).is_none() {
            return Err("음력 변환 범위(1912~2100) 밖의 날짜입니다".to_string());
        }
        r.lunar = true;
    }
    r.until = draft.repeat_until.map(domain::Until::Date);
    Ok(Some(r))
}

// ---------------------------------------------------------------------------
// 할 일 이월·마감 라벨(GitHub 조사 2차 #4 — Deskcal "roll over unfinished")
// ---------------------------------------------------------------------------

/// 미완료이면서 마감이 오늘 이전인 할 일.
pub fn overdue_tasks(tasks: &[application::Task], today: NaiveDate) -> Vec<application::Task> {
    tasks
        .iter()
        .filter(|t| t.status != domain::TaskStatus::Completed && t.due.is_some_and(|d| d < today))
        .cloned()
        .collect()
}

/// 마감 표기 — (라벨, 지남 여부). 어제/오늘/내일은 말로, 그 외 MM/DD.
pub fn due_label(due: NaiveDate, today: NaiveDate, done: bool) -> (String, bool) {
    let diff = (due - today).num_days();
    let label = match diff {
        0 => "오늘".to_string(),
        1 => "내일".to_string(),
        -1 => "어제".to_string(),
        _ => due.format("%m/%d").to_string(),
    };
    (label, !done && diff < 0)
}

/// 날짜별 미완료 할 일 제목(월 셀 배지).
pub fn open_tasks_by_date(tasks: &[application::Task]) -> BTreeMap<NaiveDate, Vec<String>> {
    let mut m: BTreeMap<NaiveDate, Vec<String>> = BTreeMap::new();
    for t in tasks {
        if t.status == domain::TaskStatus::Completed {
            continue;
        }
        if let Some(d) = t.due {
            m.entry(d).or_default().push(t.title.clone());
        }
    }
    m
}

// ---------------------------------------------------------------------------
// 겹침 경고(GitHub 조사 3차 — Fantastical·Vimcal 충돌 표시)
// ---------------------------------------------------------------------------

/// 초안 시간과 겹치는 시간 일정(자기 자신·종일 제외) — (제목, "10:00–11:00").
/// 경계 접촉(끝=시작)은 겹침이 아니다. 초안이 종일이거나 시각이 잘못되면 빈 목록.
pub fn draft_conflicts(
    draft: &crate::state::EventDraft,
    items: &[OccurrenceItem],
    view_tz: &TzName,
) -> Vec<(String, String)> {
    if draft.all_day {
        return Vec::new();
    }
    let (Some((sh, sm)), Some((eh, em))) = (parse_hhmm(&draft.start), parse_hhmm(&draft.end)) else {
        return Vec::new();
    };
    let (Some(s), Some(e)) = (
        draft.date.and_hms_opt(sh, sm, 0),
        draft.end_date.unwrap_or(draft.date).and_hms_opt(eh, em, 0),
    ) else {
        return Vec::new();
    };
    let (s, e) = (view_tz.resolve_wall_clock(s), view_tz.resolve_wall_clock(e));
    if e <= s {
        return Vec::new();
    }
    let self_id = draft.target.as_ref().map(|t| t.id);
    let mut seen = std::collections::HashSet::new();
    let tz = view_tz.tz();
    items
        .iter()
        .filter(|i| Some(i.event.id) != self_id)
        .filter_map(|i| match &i.occurrence.when {
            EventTime::Timed { start, end, .. } if *start < e && *end > s => {
                let (a, b) = (start.with_timezone(&tz), end.with_timezone(&tz));
                Some((i.event.title.clone(), format!("{:02}:{:02}–{:02}:{:02}", a.hour(), a.minute(), b.hour(), b.minute())))
            }
            _ => None,
        })
        .filter(|c| seen.insert(c.clone()))
        .collect()
}

// ---------------------------------------------------------------------------
// D-day(한국 D-Day 앱 관례 — 카운트다운 D-N, 당일 D-Day, 지난 날 D+N)
// ---------------------------------------------------------------------------

/// D-day 라벨(순수).
pub fn dday_label(target: NaiveDate, today: NaiveDate) -> String {
    let n = (target - today).num_days();
    match n {
        0 => "D-Day".to_string(),
        n if n > 0 => format!("D-{n}"),
        n => format!("D+{}", -n),
    }
}

/// D-day 항목 — 태그된 일정마다 오늘 이후 가장 가까운 회차(없으면 가장 최근
/// 지난 회차 — 카운트업). 가까운 순 정렬(미래 우선, 그다음 지난 것).
#[derive(Debug, Clone, PartialEq)]
pub struct DdayItem {
    pub id: String,
    pub title: String,
    pub date: NaiveDate,
    pub label: String,
    pub item: OccurrenceItem,
}

pub fn dday_items(tagged: &[String], items: &[OccurrenceItem], today: NaiveDate, view_tz: &TzName) -> Vec<DdayItem> {
    let mut out: Vec<DdayItem> = Vec::new();
    for id in tagged {
        let occs: Vec<(NaiveDate, &OccurrenceItem)> = items
            .iter()
            .filter(|i| i.event.id.to_string() == *id)
            .filter_map(|i| occurrence_dates(&i.occurrence, view_tz).first().copied().map(|d| (d, i)))
            .collect();
        let next = occs.iter().filter(|(d, _)| *d >= today).min_by_key(|(d, _)| *d);
        let past = occs.iter().filter(|(d, _)| *d < today).max_by_key(|(d, _)| *d);
        if let Some((d, it)) = next.or(past) {
            out.push(DdayItem { id: id.clone(), title: it.event.title.clone(), date: *d, label: dday_label(*d, today), item: (*it).clone() });
        }
    }
    out.sort_by_key(|x| {
        let n = (x.date - today).num_days();
        if n >= 0 { (0, n) } else { (1, -n) }
    });
    out
}

/// 근무 시간(분) — 잘못되거나 끝≤시작이면 09:00–18:00.
pub fn work_hours(s: &crate::state::SettingsValues) -> (u32, u32) {
    match (parse_hhmm(&s.work_start), parse_hhmm(&s.work_end)) {
        (Some((sh, sm)), Some((eh, em))) if eh * 60 + em > sh * 60 + sm => (sh * 60 + sm, eh * 60 + em),
        _ => (9 * 60, 18 * 60),
    }
}

/// 근무 외 음영 구간(%, top·height) — 주말은 전일, 평일은 앞·뒤 두 조각(순수).
pub fn offhours_bands(date: NaiveDate, work: (u32, u32)) -> Vec<(f64, f64)> {
    let pct = |m: u32| m as f64 / 1440.0 * 100.0;
    if matches!(date.weekday(), application::chrono::Weekday::Sat | application::chrono::Weekday::Sun) {
        return vec![(0.0, 100.0)];
    }
    let mut v = Vec::new();
    if work.0 > 0 {
        v.push((0.0, pct(work.0)));
    }
    if work.1 < 1440 {
        v.push((pct(work.1), 100.0 - pct(work.1)));
    }
    v
}

/// 공휴일도 전일 음영(한국 공휴일 설정 켬).
pub fn offhours_bands_kr(date: NaiveDate, work: (u32, u32), holidays: bool) -> Vec<(f64, f64)> {
    if holidays {
        let hs = domain::holidays_kr::korean_holidays(date.year());
        if domain::holidays_kr::holiday_label(date, &hs).is_some() {
            return vec![(0.0, 100.0)];
        }
    }
    offhours_bands(date, work)
}

/// 검색 결과 보조 줄 — 제목엔 없고 메모·장소에서 찾았을 때 앞뒤 12자 발췌.
pub fn search_snippet(e: &Event, query: &str) -> Option<String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() || e.title.to_lowercase().contains(&q) {
        return None;
    }
    let fields = [e.description.clone().unwrap_or_default(), e.location.as_ref().map(|l| l.display_name.clone()).unwrap_or_default()];
    for (i, f) in fields.iter().enumerate() {
        let flat = f.replace('\n', " ");
        let lower = flat.to_lowercase();
        if let Some(pos) = lower.find(&q) {
            let chars: Vec<char> = flat.chars().collect();
            let cpos = lower[..pos].chars().count();
            let a = cpos.saturating_sub(12);
            let b = (cpos + q.chars().count() + 12).min(chars.len());
            let body: String = chars[a..b].iter().collect();
            let pre = if a > 0 { "…" } else { "" };
            let post = if b < chars.len() { "…" } else { "" };
            return Some(format!("{}{pre}{body}{post}", if i == 0 { "📝 " } else { "📍 " }));
        }
    }
    None
}

/// 암묵 길이 초안의 끝 시각을 기본 길이로(순수). 자정 넘으면 23:59.
pub fn apply_default_duration(draft: &mut crate::state::EventDraft, minutes: u32) {
    if !draft.auto_len || draft.all_day || draft.target.is_some() {
        return;
    }
    if let Some((h, m)) = parse_hhmm(&draft.start) {
        let e = (h * 60 + m + minutes).min(23 * 60 + 59);
        draft.end = format!("{:02}:{:02}", e / 60, e % 60);
    }
}

/// 진행 중 다일 종일 바 — 이 조각(slice_first..=slice_last)의 경과 비율과
/// "N/M일째" 라벨(rust-calendar 다일 리본 진행 표시). 진행 중이 아니면 None.
pub fn allday_progress(
    when: &EventTime,
    slice_first: NaiveDate,
    slice_last: NaiveDate,
    today: NaiveDate,
) -> Option<(f64, String)> {
    let EventTime::AllDay { start, end_exclusive } = when else { return None };
    let total = (*end_exclusive - *start).num_days();
    if total < 2 || today < *start || today >= *end_exclusive {
        return None;
    }
    let n = (today - *start).num_days() + 1;
    let len = (slice_last - slice_first).num_days() + 1;
    let done = ((today - slice_first).num_days() + 1).clamp(0, len);
    Some((done as f64 / len as f64, format!("{n}/{total}일째")))
}

/// 더블클릭 판정(순수) — 같은 날짜·가까운 시각(±30분) 두 번째 클릭이
/// 450ms 안이면 true. 월 셀은 분을 0으로 넘긴다.
pub fn is_double_click(
    prev: Option<(NaiveDate, u32, std::time::Instant)>,
    date: NaiveDate,
    minute: u32,
    now: std::time::Instant,
) -> bool {
    prev.is_some_and(|(d, m, t)| {
        d == date && m.abs_diff(minute) <= 30 && now.saturating_duration_since(t) <= std::time::Duration::from_millis(450)
    })
}

/// 빈 칸 클릭 처리 결정 — 새 일정을 열지(true), 기록만 할지(false).
pub fn blank_click_opens(single: bool, is_double: bool) -> bool {
    single || is_double
}

/// 예시 템플릿 — 저장된 템플릿이 없을 때 보여 준다(사용자가 저장·삭제하면
/// 그때부터 사용자 목록이 정본).
pub fn default_templates() -> Vec<crate::state::EventTemplate> {
    let t = |title: &str, minutes: u32, all_day: bool, location: &str, description: &str, color: Option<&str>| {
        crate::state::EventTemplate {
            title: title.to_string(),
            minutes,
            all_day,
            location: location.to_string(),
            description: description.to_string(),
            color: color.map(str::to_string),
        }
    };
    vec![
        t("회의", 60, false, "", "안건:\n- \n결정 사항:\n- ", Some("#039BE5")),
        t("스탠드업", 15, false, "", "어제 한 일 / 오늘 할 일 / 막힌 점", Some("#7986CB")),
        t("1:1 미팅", 30, false, "", "", Some("#3F51B5")),
        t("집중 작업", 120, false, "", "방해 금지 — 알림 끄기", Some("#8E24AA")),
        t("점심", 60, false, "", "", Some("#F6BF26")),
        t("운동", 60, false, "", "", Some("#5AB98B")),
        t("병원 예약", 60, false, "", "준비물: 신분증·보험증", Some("#E67C73")),
        t("휴가", 0, true, "", "", Some("#F4511E")),
    ]
}

/// 실제로 쓸 템플릿 목록 — 저장본이 있으면 그것, 없으면 예시.
pub fn effective_templates(s: &crate::state::SettingsValues) -> Vec<crate::state::EventTemplate> {
    if s.templates_set {
        s.templates.clone()
    } else {
        default_templates()
    }
}

/// 빠른 추가 시각(순수) — 지금 이후 다음 30분 경계. 22:30 이후면 내일 09:00.
pub fn quick_add_slot(now: application::chrono::NaiveDateTime) -> (NaiveDate, u32) {
    let m = now.hour() * 60 + now.minute();
    let next = (m / 30 + 1) * 30;
    if next > 22 * 60 + 30 {
        (now.date() + Duration::days(1), 9 * 60)
    } else {
        (now.date(), next)
    }
}

/// 템플릿으로 새 초안(빠른 추가) — 날짜·시작은 [`quick_add_slot`].
pub fn quick_draft(t: Option<&crate::state::EventTemplate>, now: application::chrono::NaiveDateTime) -> crate::state::EventDraft {
    let (date, start) = quick_add_slot(now);
    let mut d = crate::state::EventDraft::new_event(date);
    d.start = format!("{:02}:{:02}", start / 60, start % 60);
    let e = (start + 60).min(23 * 60 + 59);
    d.end = format!("{:02}:{:02}", e / 60, e % 60);
    if let Some(t) = t {
        apply_template(&mut d, t);
    }
    d
}

/// 초안 → 템플릿(시각·날짜 제외). 길이는 시작~끝 분(자정 넘김은 +1일).
pub fn template_from_draft(d: &crate::state::EventDraft) -> Option<crate::state::EventTemplate> {
    let title = d.title.trim();
    if title.is_empty() {
        return None;
    }
    let minutes = match (parse_hhmm(&d.start), parse_hhmm(&d.end)) {
        (Some((sh, sm)), Some((eh, em))) => {
            let (a, b) = (sh * 60 + sm, eh * 60 + em);
            if b > a { b - a } else { b + 1440 - a }
        }
        _ => 60,
    };
    let color = match &d.color {
        Some(EventColor::Hex(h)) => Some(h.clone()),
        Some(EventColor::Preset(n)) => Some(preset_color(*n)),
        None => None,
    };
    Some(crate::state::EventTemplate {
        title: title.to_string(),
        minutes,
        all_day: d.all_day,
        location: d.location.trim().to_string(),
        description: d.description.trim_end().to_string(),
        color,
    })
}

/// 템플릿 적용 — 날짜·시작 시각·캘린더는 초안 것을 유지하고 나머지를 채운다.
pub fn apply_template(d: &mut crate::state::EventDraft, t: &crate::state::EventTemplate) {
    d.title = t.title.clone();
    d.all_day = t.all_day;
    d.location = t.location.clone();
    d.description = t.description.clone();
    d.color = t.color.clone().map(EventColor::Hex);
    if t.all_day {
        d.end_date = Some(d.date);
    } else if let Some((h, m)) = parse_hhmm(&d.start) {
        let e = (h * 60 + m + t.minutes.max(5)).min(23 * 60 + 59);
        d.end = format!("{:02}:{:02}", e / 60, e % 60);
    }
    d.auto_len = false;
}

/// 템플릿 목록 갱신(같은 제목은 교체, 최대 12개 — 최근 것이 앞).
pub fn upsert_template(list: &[crate::state::EventTemplate], t: crate::state::EventTemplate) -> Vec<crate::state::EventTemplate> {
    let mut v: Vec<_> = list.iter().filter(|x| x.title != t.title).cloned().collect();
    v.insert(0, t);
    v.truncate(12);
    v
}

/// 날짜 색 규칙(순수) — 모든 뷰 공통: 공휴일·일요일 = "red", 토요일 = "sat",
/// 그 외 "". 공휴일은 설정이 켜진 경우에만(`holidays` 비어 있으면 요일만).
pub fn day_tone(date: NaiveDate, holidays: &[domain::holidays_kr::Holiday]) -> &'static str {
    use application::chrono::Weekday;
    if domain::holidays_kr::holiday_label(date, holidays).is_some() || date.weekday() == Weekday::Sun {
        "red"
    } else if date.weekday() == Weekday::Sat {
        "sat"
    } else {
        ""
    }
}

/// 설정 → 주석 옵션.
pub fn kr_opts(s: &crate::state::SettingsValues) -> KrCalOpts {
    KrCalOpts { lunar: s.show_lunar, solar_terms: s.show_solar_terms, holidays: s.show_holidays_kr }
}

/// 날짜 범위 주석 계산(순수) — 연도별 공휴일 표는 한 번만 계산한다.
/// `lunar_every_day=false`면 음력 짧은 표기는 초하루·15일만 채운다(월 셀 밀도).
pub fn day_annotations(
    dates: &[NaiveDate],
    opts: KrCalOpts,
    lunar_every_day: bool,
) -> Vec<DayAnnot> {
    use domain::holidays_kr::{holiday_label, korean_holidays};
    use domain::lunar::{solar_term_on, to_lunar};
    let mut cache: BTreeMap<i32, Vec<domain::holidays_kr::Holiday>> = BTreeMap::new();
    dates
        .iter()
        .map(|d| {
            let mut a = DayAnnot::default();
            if opts.lunar {
                if let Some(l) = to_lunar(*d) {
                    // 주·일 헤더(매일)는 "음8.2", 월 셀은 초하루 "8.1"·보름 "음8.15"만.
                    let full = || format!("음{}{}.{}", if l.leap { "윤" } else { "" }, l.month, l.day);
                    if lunar_every_day {
                        a.lunar = Some(full());
                    } else if l.day == 1 {
                        a.lunar = Some(l.short_label());
                    } else if l.day == 15 {
                        a.lunar = Some(full());
                    }
                    a.lunar_full = Some(l.full_label());
                }
            }
            if opts.solar_terms {
                a.term = solar_term_on(*d).map(|t| t.name());
            }
            if opts.holidays {
                let hs = cache.entry(d.year()).or_insert_with(|| korean_holidays(d.year()));
                a.holiday = holiday_label(*d, hs);
            }
            a
        })
        .collect()
}

/// 연 뷰 히트 단계(0..=4) — 하루 일정 수를 GitHub 기여 그래프처럼 4단계로.
pub fn heat_level(count: usize) -> u8 {
    match count {
        0 => 0,
        1 => 1,
        2 => 2,
        3..=4 => 3,
        _ => 4,
    }
}

/// 연 뷰 한 달(미니 그리드) — 달 첫날과 42셀. 달 밖 셀은 in_month=false.
pub fn year_months(anchor: NaiveDate, view_tz: &TzName, week_mon: bool) -> Vec<(NaiveDate, Vec<DayCell>)> {
    (1..=12)
        .map(|m| {
            let first = NaiveDate::from_ymd_opt(anchor.year(), m, 1).expect("달 첫날");
            (first, month_grid(first, view_tz, week_mon))
        })
        .collect()
}

/// 분기 첫날(1·4·7·10월 1일).
pub fn quarter_first(anchor: NaiveDate) -> NaiveDate {
    let m = (anchor.month0() / 3) * 3 + 1;
    NaiveDate::from_ymd_opt(anchor.year(), m, 1).expect("분기 첫날")
}

/// 분기 3개월 그리드.
pub fn quarter_months(anchor: NaiveDate, view_tz: &TzName, week_mon: bool) -> Vec<(NaiveDate, Vec<DayCell>)> {
    let q = quarter_first(anchor);
    (0..3)
        .map(|i| {
            let first = q.checked_add_months(Months::new(i)).expect("달");
            (first, month_grid(first, view_tz, week_mon))
        })
        .collect()
}

/// 상단 제목 — 연 뷰는 `2026년`, 분기 뷰는 `2026년 3분기`.
pub fn view_title(view: ViewKind, anchor: NaiveDate) -> String {
    match view {
        ViewKind::Year => format!("{}년", anchor.year()),
        ViewKind::Quarter => format!("{}년 {}분기", anchor.year(), anchor.month0() / 3 + 1),
        ViewKind::Board => "할 일 보드".to_string(),
        _ => month_title(anchor),
    }
}

/// 상단 월 제목 — `2026년 9월`.
pub fn month_title(anchor: NaiveDate) -> String {
    format!("{}년 {}월", anchor.year(), anchor.month())
}

/// 칩 색 — 이벤트 색 우선, 없으면 기본 캘린더색(도메인 정본 상수).
/// 일정 표시색 — 일정 자체 색이 있으면 그 색, 없으면 소속 캘린더 색,
/// 둘 다 없으면 기본색. 칩·바·블록·아젠다 점이 모두 이 규칙을 쓴다
/// (캘린더별 색 구분·색상 필터와 화면 색이 일치해야 한다).
pub fn event_color(event: &Event, calendars: &[Calendar]) -> String {
    if event.color.is_some() {
        return chip_color(event);
    }
    calendars
        .iter()
        .find(|c| c.id == event.calendar_id)
        .map(|c| c.color.background.clone())
        .unwrap_or_else(|| chip_color(event))
}

/// 표시 캘린더만 — 숨긴(visible=false) 캘린더의 일정은 모든 뷰에서 뺀다.
/// 캘린더 목록이 비었으면(로딩 전) 그대로 둔다.
pub fn filter_visible_calendars(items: Vec<OccurrenceItem>, calendars: &[Calendar]) -> Vec<OccurrenceItem> {
    if calendars.is_empty() {
        return items;
    }
    let hidden: Vec<_> = calendars.iter().filter(|c| !c.visible).map(|c| c.id).collect();
    if hidden.is_empty() {
        return items;
    }
    items.into_iter().filter(|i| !hidden.contains(&i.event.calendar_id)).collect()
}

pub fn chip_color(event: &Event) -> String {
    match &event.color {
        Some(EventColor::Hex(hex)) => hex.clone(),
        Some(EventColor::Preset(n)) => preset_color(*n),
        None => DEFAULT_CALENDAR_BACKGROUND.to_string(),
    }
}

/// 이벤트 기본색 → (파스텔 배경, 강조 텍스트) 쌍 — 월 칩 패리티(타깃 UI).
/// 배경은 흰색과 85% 혼합, 텍스트는 같은 색상 계열의 62% 톤. hex 파싱
/// 실패 시 액센트 기본색 기준으로 계산한다(조용한 폴백).
/// 파서는 [`crate::theme::parse_hex_color`] 공유(적대검토 #4 — 세 번째
/// hex 사본 제거: 멀티바이트 슬라이스 panic·채널별 부분 폴백 같은 결함이
/// 한 곳에서만 고쳐지게), 폴백색은 FALLBACK_ACCENT 단일 출처다.
pub fn chip_tint(base: &str) -> (String, String) {
    let rgb = crate::theme::parse_hex_color(base).unwrap_or_else(|| {
        crate::theme::parse_hex_color(crate::theme::FALLBACK_ACCENT).expect("상수는 유효 hex")
    });
    let mix_white = |c: u8, t: f64| (c as f64 + (255.0 - c as f64) * t).round() as u8;
    let bg = format!(
        "#{:02X}{:02X}{:02X}",
        mix_white(rgb.0, 0.85),
        mix_white(rgb.1, 0.85),
        mix_white(rgb.2, 0.85)
    );
    let darken = |c: u8| (c as f64 * 0.62).round() as u8;
    let text = format!("#{:02X}{:02X}{:02X}", darken(rgb.0), darken(rgb.1), darken(rgb.2));
    (bg, text)
}

/// preset 인덱스 → hex 근사 팔레트.
///
/// 판정 기록: 인덱스→hex 매핑의 정본은 provider(서버 팔레트 — 계약 문서
/// §1.4/§3.4)다. Phase 4는 provider 미연결이므로 표시용 근사(레거시
/// Google 팔레트)를 쓰고, provider 연결 후 hex 값으로 대체한다. 1부터
/// 시작하는 인덱스(Google colorId)를 가정하며 범위 밖은 기본색 폴백.
pub fn preset_color(n: u8) -> String {
    const TABLE: [&str; 11] = [
        "#7986CB", "#33B679", "#8E24AA", "#E67C73", "#F4511E", "#039BE5", "#F6BF26", "#E4C441",
        "#0B8043", "#3F51B5", "#9E69AF",
    ];
    let idx = (n as usize).checked_sub(1).unwrap_or(usize::MAX);
    TABLE.get(idx)
        .map(|s| (*s).to_string())
        .unwrap_or_else(|| DEFAULT_CALENDAR_BACKGROUND.to_string())
}

/// overlay 모드 표기 — 상태바용(§11.1 Sync/Overlay state는 구독만).
pub fn overlay_label(mode: OverlayMode) -> &'static str {
    match mode {
        OverlayMode::Disabled => "위젯 꺼짐",
        OverlayMode::Widget => "위젯 켜짐",
        OverlayMode::DesktopLocked => "바탕화면(잠금)",
        OverlayMode::DesktopEditing => "바탕화면(편집)",
    }
}

/// 창 물리 rect(가상화면 절대 좌표) → `OverlayPlacement` 역번역(P4, 순수).
/// §13.4 — 저장 좌표는 모니터 원점 기준 물리 좌표이므로 모니터 원점만
/// 차감한다. platform `translate_monitor_relative_to_virtual`의 역연산이며
/// 클램프를 재적용하지 않는다 — 드래그가 끝난 창은 이미 화면 안에 있다.
/// WSL에서 테스트 가능하도록 application 중립 타입만 쓴다(플랫폼 타입 없음).
#[must_use]
pub fn placement_from_window_physical(
    display_id: &str,
    window_pos: (i32, i32),
    window_size: (u32, u32),
    monitor_origin: (i32, i32),
    scale_factor: f64,
    opacity: f32,
) -> OverlayPlacement {
    OverlayPlacement {
        display_id: display_id.to_string(),
        x: f64::from(window_pos.0 - monitor_origin.0),
        y: f64::from(window_pos.1 - monitor_origin.1),
        width: f64::from(window_size.0),
        height: f64::from(window_size.1),
        scale_factor,
        opacity,
    }
}

/// 설정 스냅샷(`ReadSettings`)의 `overlay.session` → UI 토글 기준 현재 모드
/// (P4, 순수). §26 복원 clamp(DesktopEditing→DesktopLocked)는
/// `application::restore_session` 단일 구현을 재사용하고, 저장 세션 부재·
/// 직렬화 불일치는 §26 기본값인 Disabled로 둔다.
pub fn overlay_mode_from_snapshot(
    snapshot: &[(String, Option<serde_json::Value>)],
) -> OverlayMode {
    let Some((_, Some(value))) = snapshot
        .iter()
        .find(|(key, _)| key == application::OVERLAY_SETTINGS_KEY)
    else {
        return OverlayMode::Disabled;
    };
    match serde_json::from_value::<application::OverlaySessionSnapshot>(value.clone()) {
        // restore_session은 루트 재수출이 없다 — overlay 모듈 경유.
        Ok(saved) => application::overlay::restore_session(Some(&saved)).mode,
        Err(_) => OverlayMode::Disabled,
    }
}

// ---------------------------------------------------------------------------
// 드래그 시프트 — 날짜 단위 이동 (B5, 순수 — dispatch 경계 이전)
// ---------------------------------------------------------------------------

/// 이벤트를 `from_date` 시작 회차에서 `to_date` 시작으로 옮긴다(B5 월 그리드
/// 드래그). 날짜 단위 — 절대 시각에 일수만 가산하고 구간 길이와 종일/시간형
/// 구분은 유지된다. 벽시계 보존은 계약이 아니다 — 무DST 표시 존(Seoul 등)에서만
/// 벽시계가 같아 보인다(B-III 리뷰 MEDIUM #3 문언 정정). 원본을 변형하지
/// 않는다(순수). `Revision` 보존은 `build_event` 편집 경로와 같다 — 이 함수는
/// `when`만 대체한다.
pub fn shift_event_time(event: &Event, from_date: NaiveDate, to_date: NaiveDate) -> Event {
    let delta = (to_date - from_date).num_days();
    let mut moved = event.clone();
    moved.when = match &event.when {
        EventTime::AllDay { start, end_exclusive } => EventTime::AllDay {
            start: *start + Duration::days(delta),
            end_exclusive: *end_exclusive + Duration::days(delta),
        },
        EventTime::Timed { start, end, tz } => EventTime::Timed {
            start: *start + Duration::days(delta),
            end: *end + Duration::days(delta),
            tz: tz.clone(),
        },
    };
    moved
}

// ---------------------------------------------------------------------------
// 시간 그리드 드래그(계획 2026-09-30-oss-calendar-insights #1·#2) — 순수 산술.
// 분은 열 자정 기준 0..=1440. 스냅 15분(Google·Fantastical 관례).
// ---------------------------------------------------------------------------

/// 그리드 드래그 스냅 단위(분).
pub const GRID_SNAP_MIN: u32 = 15;

fn snap_floor(min: u32) -> u32 {
    min / GRID_SNAP_MIN * GRID_SNAP_MIN
}

fn snap_ceil(min: u32) -> u32 {
    min.div_ceil(GRID_SNAP_MIN) * GRID_SNAP_MIN
}

/// 시간 칸 높이 선택지(px/시간) — Killendar "grid density" · Android-Week-View 확대.
pub const HOUR_HEIGHTS: [(u32, &str); 4] = [(32, "촘촘히"), (42, "기본"), (56, "넉넉히"), (72, "크게")];
pub const DEFAULT_HOUR_PX: u32 = 42;

/// 설정값 → 시간 칸 px(목록 밖은 기본).
pub fn hour_px(s: &crate::state::SettingsValues) -> f64 {
    let v = s.hour_height;
    if HOUR_HEIGHTS.iter().any(|(h, _)| *h == v) { v as f64 } else { DEFAULT_HOUR_PX as f64 }
}

/// 픽셀 y(그리드 높이 = 24 × hour_px) → 분(스냅 없음, 0..=1440).
pub fn grid_minute_at(y_px: f64, hour_px: f64) -> u32 {
    ((y_px / (24.0 * hour_px)).clamp(0.0, 1.0) * 1440.0) as u32
}

/// 블록이 한 줄 표기여야 하는가 — 블록 높이 32px 미만(시각·제목 두 줄이 잘림).
pub fn block_is_short(duration_min: u32, hour_px: f64) -> bool {
    (duration_min as f64) * hour_px / 60.0 < 31.5
}

/// 드래그 생성 범위. 이동이 스냅 한 칸 미만이면 클릭으로 보고 30분 스냅
/// 1시간 일정, 아니면 두 지점을 15분 칸으로 감싼 범위(역방향 드래그 허용).
/// 그리드 누름~놓음이 클릭인가(같은 15분 칸) — [`grid_create_range`]와 같은 기준.
pub fn is_grid_click(anchor_min: u32, cur_min: u32) -> bool {
    snap_floor(anchor_min.min(1440 - GRID_SNAP_MIN)) == snap_floor(cur_min.min(1440 - GRID_SNAP_MIN))
}

pub fn grid_create_range(anchor_min: u32, cur_min: u32) -> (u32, u32) {
    let a = snap_floor(anchor_min.min(1440 - GRID_SNAP_MIN));
    let c = snap_floor(cur_min.min(1440 - GRID_SNAP_MIN));
    if a == c {
        let start = (anchor_min.min(1439) / 30) * 30;
        return (start, (start + 60).min(1440));
    }
    let lo = a.min(c);
    let hi = (a.max(c) + GRID_SNAP_MIN).min(1440);
    (lo, hi)
}

/// 이동 중 블록의 새 시작 분 — 커서에서 잡은 오프셋을 빼고 15분 스냅.
/// 끝이 자정을 넘는 배치는 허용한다(다음 날로 이어지는 일정).
pub fn grid_move_start(cursor_min: u32, grab_min: u32) -> u32 {
    let raw = cursor_min.saturating_sub(grab_min);
    // 반올림 스냅 — 잡은 위치 그대로 따라오게.
    let snapped = (raw + GRID_SNAP_MIN / 2) / GRID_SNAP_MIN * GRID_SNAP_MIN;
    snapped.min(1440 - GRID_SNAP_MIN)
}

/// 리사이즈 중 새 끝 분 — 15분 올림 스냅, 최소 길이 15분, 자정 한계.
pub fn grid_resize_end(start_min: u32, cursor_min: u32) -> u32 {
    snap_ceil(cursor_min).max(start_min + GRID_SNAP_MIN).min(1440)
}

/// 드래그 가능 여부 — 반복 일정은 회차·시리즈 선택 UI가 없어 막는다.
pub fn grid_draggable(event: &Event) -> bool {
    event.recurrence.is_none() && matches!(event.when, EventTime::Timed { .. })
}

/// 분 → "HH:MM"(1440 = "24:00").
pub fn fmt_grid_min(min: u32) -> String {
    format!("{:02}:{:02}", min / 60, min % 60)
}

/// 블록 이동 확정 — 시작·끝을 같은 분만큼 민다(길이 보존, 원 tz 유지).
pub fn move_timed_event(
    event: &Event,
    from_date: NaiveDate,
    from_start_min: u32,
    to_date: NaiveDate,
    to_start_min: u32,
) -> Event {
    let delta = (to_date - from_date).num_minutes()
        + to_start_min as i64
        - from_start_min as i64;
    let mut moved = event.clone();
    if let EventTime::Timed { start, end, tz } = &event.when {
        moved.when = EventTime::Timed {
            start: *start + Duration::minutes(delta),
            end: *end + Duration::minutes(delta),
            tz: tz.clone(),
        };
    }
    moved
}

/// 리사이즈 확정 — 끝을 `date` 열 자정(표시 tz) + `end_min`으로 바꾼다.
/// 시작보다 15분 이상 뒤가 아니면 15분으로 끌어올린다. DST로 자정이
/// 모호하면 None.
pub fn resize_timed_event(
    event: &Event,
    date: NaiveDate,
    end_min: u32,
    view_tz: &TzName,
) -> Option<Event> {
    let EventTime::Timed { start, end, tz } = &event.when else {
        return None;
    };
    let midnight = date
        .and_hms_opt(0, 0, 0)?
        .and_local_timezone(view_tz.tz())
        .single()?;
    let wanted = (midnight + Duration::minutes(end_min as i64)).fixed_offset();
    let floor = *start + Duration::minutes(GRID_SNAP_MIN as i64);
    let new_end = wanted.max(floor).with_timezone(end.offset());
    let mut out = event.clone();
    out.when = EventTime::Timed { start: *start, end: new_end, tz: tz.clone() };
    Some(out)
}

/// 시간 블록의 시점 상태(oss-insights #4) — 지난 일정은 흐리게, 진행 중은
/// 진행률 막대. 반환: (지났는지, 진행 중이면 진행률 0..=1).
pub fn event_phase(occ_when: &EventTime, now: application::chrono::DateTime<application::chrono::Utc>) -> (bool, Option<f64>) {
    let EventTime::Timed { start, end, .. } = occ_when else {
        return (false, None);
    };
    let (s, e) = (start.with_timezone(&application::chrono::Utc), end.with_timezone(&application::chrono::Utc));
    if e <= now {
        return (true, None);
    }
    if s <= now {
        let total = (e - s).num_seconds().max(1) as f64;
        let done = (now - s).num_seconds() as f64;
        return (false, Some((done / total).clamp(0.0, 1.0)));
    }
    (false, None)
}

/// 할 일 표시 순서 — 미완료 먼저, 마감 이른 순(없음은 뒤), 제목, id.
/// 저장소 반환 순서가 실행마다 달라 목록이 뒤섞이던 문제(RSI 라운드 1).
// ---------------------------------------------------------------------------
// 할 일 보드(칸반 3칸)·하위 할 일(한 단계) — 순수 함수.
// ---------------------------------------------------------------------------

/// 보드 칸. 상태 정본은 `Task.status`(완료)와 `Task.in_progress`(진행 중).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoardCol {
    Todo,
    Doing,
    Done,
}

impl BoardCol {
    pub const ALL: [BoardCol; 3] = [BoardCol::Todo, BoardCol::Doing, BoardCol::Done];
    pub fn label(self) -> &'static str {
        match self {
            BoardCol::Todo => "할 일",
            BoardCol::Doing => "진행 중",
            BoardCol::Done => "완료",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            BoardCol::Todo => "todo",
            BoardCol::Doing => "doing",
            BoardCol::Done => "done",
        }
    }
}

pub fn board_col(t: &application::Task) -> BoardCol {
    if t.status == domain::TaskStatus::Completed {
        BoardCol::Done
    } else if t.in_progress {
        BoardCol::Doing
    } else {
        BoardCol::Todo
    }
}

/// 칸 이동 → 보낼 명령(순서대로). 같은 칸이면 빈 목록.
/// 완료 칸 = CompleteTask(진행 중 표식은 도메인이 끈다), 그 밖 = 필요하면 Reopen 후
/// in_progress만 바꾼 UpdateTask(Reopen은 status·completed_at만 건드린다).
pub fn board_move_commands(t: &application::Task, to: BoardCol) -> Vec<application::AppCommand> {
    use application::{AppCommand, UpdateTaskInput};
    let from = board_col(t);
    if from == to {
        return Vec::new();
    }
    if to == BoardCol::Done {
        return vec![AppCommand::CompleteTask(t.id)];
    }
    let mut out = Vec::new();
    let mut next = t.clone();
    if from == BoardCol::Done {
        out.push(AppCommand::ReopenTask(t.id));
        next.reopen();
    }
    let doing = to == BoardCol::Doing;
    if next.in_progress != doing {
        next.in_progress = doing;
        out.push(AppCommand::UpdateTask(UpdateTaskInput { task: next }));
    }
    out
}

/// 보드 카드 — 상위 할 일 1개 + 그 하위들.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardCard {
    pub task: application::Task,
    pub subs: Vec<application::Task>,
    pub sub_done: usize,
}

/// 하위 목록 — 입력 순서 유지.
fn children_of(tasks: &[application::Task], id: domain::TaskId) -> Vec<application::Task> {
    tasks.iter().filter(|t| t.parent == Some(id)).cloned().collect()
}

/// 상위로 취급할 행 — parent가 없거나 목록에 없는 상위를 가리키는 고아.
fn is_top(tasks: &[application::Task], t: &application::Task) -> bool {
    t.parent.map_or(true, |p| !tasks.iter().any(|x| x.id == p))
}

/// 3칸 보드 — 상위 할 일만 카드가 되고(입력 순서), 하위는 카드 안 목록.
pub fn board_columns(tasks: &[application::Task]) -> [Vec<BoardCard>; 3] {
    let mut cols: [Vec<BoardCard>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for t in tasks.iter().filter(|t| is_top(tasks, t)) {
        let subs = children_of(tasks, t.id);
        let sub_done = subs.iter().filter(|s| s.status == domain::TaskStatus::Completed).count();
        let i = BoardCol::ALL.iter().position(|c| *c == board_col(t)).unwrap_or(0);
        cols[i].push(BoardCard { task: t.clone(), subs, sub_done });
    }
    cols
}

/// 사이드바 트리 순서 — 상위(입력 순서) 바로 뒤에 그 하위들. `(할 일, 하위 여부)`.
pub fn task_tree(tasks: &[application::Task]) -> Vec<(application::Task, bool)> {
    let mut out = Vec::with_capacity(tasks.len());
    for t in tasks.iter().filter(|t| is_top(tasks, t)) {
        out.push((t.clone(), false));
        for c in children_of(tasks, t.id) {
            out.push((c, true));
        }
    }
    out
}

/// 시간 그리드에 할 일을 놓을 자리 — y(px)·시간 높이 → 30분 스냅 시작, 1시간 길이.
pub fn task_drop_slot(y: f64, hour_px: f64) -> (u32, u32) {
    let start = minute_at_fraction(y / (24.0 * hour_px), 30);
    (start, (start + 60).min(1440))
}

pub fn sort_tasks(tasks: &mut [application::Task]) {
    use domain::task::TaskStatus;
    tasks.sort_by(|a, b| {
        let done = |t: &application::Task| t.status == TaskStatus::Completed;
        done(a)
            .cmp(&done(b))
            .then_with(|| match (a.due, b.due) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            })
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.id.to_string().cmp(&b.id.to_string()))
    });
}

/// 종일 회차가 오늘(표시 존) 이전에 끝났는지 — 끝 배타일 ≤ 오늘.
pub fn all_day_past(occ_when: &EventTime, today: NaiveDate) -> bool {
    matches!(occ_when, EventTime::AllDay { end_exclusive, .. } if *end_exclusive <= today)
}

// ---------------------------------------------------------------------------
// 생활 대시보드 — 납기 카드 파생 (스펙 2026-10-04 §3·§6)
// ---------------------------------------------------------------------------

/// 납기 카드 파생값 — [`bill_cards`]가 만든다.
#[derive(Debug, Clone, PartialEq)]
pub struct BillCard {
    pub bill: domain::Bill,
    /// 오늘 기준 표시 due(당월 미납·아직 안 지났으면 당월, 지났거나 당월 완납이면 다음 달).
    pub due: NaiveDate,
    pub paid_this_month: bool,
    /// 최근 12개월 내 완납 없이 지난 달 수 — 당월 포함(기한 전 당월은
    /// `missed_months`의 조건 (b)가 걸러 낸다), 추적 시작일 이전 달 제외.
    pub missed: u32,
}

/// 최근 12개월 중 due가 지났는데 결제 기록이 없는 달 수 — 스펙 §6 "누적 미납
/// N"의 12개월 상한. `Bill::next_due`와 달리 완납 상태를 조합한다.
///
/// 창은 당월을 **포함한** 뒤쪽 12개월이다 — 당월은 조건 (b)가 기한 전에는
/// 자동으로 걸러 내고(아직 미납이 아님), 기한이 지나면 누적에 합류한다
/// (브리프 시나리오: 10/26 기준 9월+10월 = 2). 당월을 창에서 하드 제외하면
/// 롤오버 시점의 당월 밀림을 배지가 못 받는다.
///
/// 조건 (c) — `tracked_on`(v11) 이전 기간은 제외한다. 신규 납기는 존재
/// 이전 달이 전부 "미납"으로 세어지는 유령 누적("누적 미납 11" 클리어
/// 불가)을 막는다. None은 제한 없음(기존 동작).
pub fn missed_months(bill: &domain::Bill, payments: &[domain::BillPayment], today: NaiveDate) -> u32 {
    let first_of_month = NaiveDate::from_ymd_opt(today.year(), today.month(), 1);
    // 추적 시작 기간("YYYY-MM") — 문자열 비교가 곧 기간 순서다. 시작일이
    // 속한 달은 포함(그 달부터 납기가 존재), 그 이전 달만 제외.
    let tracked_from = bill.tracked_on.map(domain::bill::period_key);
    (0..12u32)
        .filter_map(|k| first_of_month.and_then(|f| f.checked_sub_months(Months::new(k))))
        .filter(|m| {
            // (c) 추적 시작 기간 이전 달은 유령 미납 — 제외.
            tracked_from.as_deref().is_none_or(|from| domain::bill::period_key(*m).as_str() >= from)
                // (b) 그 달의 due(클램프 적용)가 오늘보다 엄격히 이전이고
                && bill.due_in(m.year(), m.month()).is_some_and(|due| due < today)
                // (a) 그 기간의 완납 행이 없다.
                && !payments.iter().any(|p| p.bill_id == bill.id && p.period == domain::bill::period_key(*m))
        })
        .count() as u32
}

/// 파생 카드 목록 — 미납 우선, 같은 상태면 due 오름차순. `Bill::next_due`는
/// 순수 달력이라 카드에서 재정의한다: 당월 due가 지났고 미납이면 다음 달 due
/// 표시(롤오버), 당월 결제가 있으면 paid 체크 + 다음 달 due 표시.
pub fn bill_cards(life: &application::LoadLifeResult, today: NaiveDate) -> Vec<BillCard> {
    let (y, m) = (today.year(), today.month());
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    let cur_period = domain::bill::period_key(today);
    let mut cards: Vec<BillCard> = life
        .bills
        .iter()
        .filter(|b| !b.archived)
        .map(|b| {
            let paid = life
                .payments
                .iter()
                .any(|p| p.bill_id == b.id && p.period == cur_period);
            let cur = b.due_in(y, m);
            let next = b.due_in(ny, nm);
            // 완납이거나 당월 due가 지났으면 다음 달 — 유효한 납기라 항상 Some.
            let due = if paid || cur.map_or(true, |d| d < today) {
                next.or(cur).unwrap_or(today)
            } else {
                cur.unwrap_or(today)
            };
            BillCard {
                bill: b.clone(),
                due,
                paid_this_month: paid,
                missed: missed_months(b, &life.payments, today),
            }
        })
        .collect();
    cards.sort_by(|a, b| a.paid_this_month.cmp(&b.paid_this_month).then_with(|| a.due.cmp(&b.due)));
    cards
}

/// 납기 「이번달 생활비」 요약값 — [`monthly_bill_summary`]가 만든다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BillMonthSummary {
    /// 이번달 회차 예상 합 — 활성 납기의 `amount_hint` 합(힌트 없는 항목은
    /// 0으로 더한다 — `monthly_cost_items`의 "월 예상"과 같은 식).
    pub total: i64,
    /// 이번달 기간 완납 기록의 실납액 합 — 실납부액을 건너뛴 기록(`None`)은
    /// 합에서 0으로 더한다(기록 자체는 완납 사실이라 남는다).
    pub paid: i64,
    /// `total - paid` — 초과납부면 음수 그대로(클램프 없음). 0 이하의
    /// "완료" 처리는 표시 계층 몫이다.
    pub remaining: i64,
}

/// 납기 섹션 이번달 생활비 합계 — 보관되지 않은 납기 전부([`bill_cards`]·
/// [`upcoming_7d`]와 같은 대상 기준)의 이번달 회차 예상 합과, 이번달 기간
/// ("YYYY-MM", [`domain::bill::period_key`]) 완납 기록의 실납액을 분해한다.
/// 완납 기록은 대상 납기의 것만 더한다 — 보관된 납기의 기록은 요약 대상
/// 밖이다(섹션이 보여 주는 납기 집합과 기준을 맞춘다).
pub fn monthly_bill_summary(
    bills: &[domain::Bill],
    payments: &[domain::BillPayment],
    today: NaiveDate,
) -> BillMonthSummary {
    let period = domain::bill::period_key(today);
    let live: std::collections::HashSet<domain::BillId> =
        bills.iter().filter(|b| !b.archived).map(|b| b.id).collect();
    let total: i64 =
        bills.iter().filter(|b| !b.archived).filter_map(|b| b.amount_hint).sum();
    let paid: i64 = payments
        .iter()
        .filter(|p| p.period == period && live.contains(&p.bill_id))
        .filter_map(|p| p.amount)
        .sum();
    BillMonthSummary { total, paid, remaining: total - paid }
}

/// 구독 카드 파생값 — [`sub_cards`]가 만든다.
#[derive(Debug, Clone, PartialEq)]
pub struct SubCard {
    pub sub: domain::Subscription,
    /// Active만 Some(Paused/Cancelled None — 표시에서 제외, 스펙 §6).
    pub next_due: Option<NaiveDate>,
    /// 결제일 배지 파생 — 미결제 과거 회차가 있으면 그 회차(D+N·강조), 아니면
    /// 다음 회차(D-N). [`sub_due_badge`] 단일 출처. None은 배지 없음(비활성) —
    /// `next_due`와 같은 관문이다.
    pub due_badge: Option<SubDueBadge>,
}

/// 구독 결제일 배지 파생값 — [`sub_due_badge`]가 만든다. 납기(Bill) 행과 같은
/// 납기 언어로 맞추는 4종 통일(브리프 2026-10-06)의 파생 절반이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubDueBadge {
    /// 배지가 가리키는 회차일 — 미결제 과거면 그 회차, 아니면 다음 결제일.
    pub date: NaiveDate,
    /// 오늘 − 회차일. 미결제 과거는 양수(D+N), 다음 회차는 음수(D-N) —
    /// [`dday_label`]의 부호 관례를 그대로 옮긴 것(당일 0).
    pub days: i64,
    /// 과거 회차가 결제 기록 없이 지났는지 — true면 D+N 미결제 표기·정렬
    /// 최상단(납기의 미납 경과 상단과 같은 규약).
    pub unpaid_past: bool,
}

/// 앵커 회차 열의 k 인덱스 — `add_months(anchor, k·주기) > today`가 되는 최초
/// k. 도메인 [`domain::Subscription::next_due`]의 월좌표 근사 + 보정을 그대로
/// 역산한다 — 클램프 회차(1/31→2/28)를 거쳐도 앵커 일자가 보존된다. k−1이
/// 오늘 이하 최근 회차다(앵커가 미래면 0 — 회차 자체가 아직 없다).
fn sub_due_k(anchor: NaiveDate, step: u32, today: NaiveDate) -> u32 {
    let months_diff = (today.year() as i64 - anchor.year() as i64) * 12
        + today.month() as i64 - anchor.month() as i64;
    let mut k = (months_diff / step as i64).max(0) as u32;
    while domain::subscription::add_months(anchor, k * step) <= today {
        k += 1;
    }
    k
}

/// 구독 결제일 배지 — Active만. 과거 회차가 결제 기록 없이 지났으면 그 회차를
/// 미결제(D+N)로, 아니면 다음 결제일(D-N)을 돌려준다.
///
/// 회차 판정은 도메인 `next_due`의 역방향이다: `anchor_on + k·주기` 열에서
/// 오늘 이하 최근 회차를 찾고([`sub_due_k`]), 그 회차의 결제 커버는
/// `paid_on ∈ [회차, 다음 회차)`로 본다(같은 구독 기록만 — 스펙 §3 파생
/// 유지: 결제 기록은 next_due를 전진시키지 않는다). 가장 최근 미커버 회차
/// 하나만 본다 — 그 이전 적체는 배지 한 칸에 다 넣지 않는다. 앵커가 아직
/// 오지 않으면 회차가 없어 다음 결제일 통상 표시다. Paused·Cancelled는
/// None(배지 대신 상태 칩 — `next_due`와 같은 관문).
pub fn sub_due_badge(
    sub: &domain::Subscription,
    payments: &[domain::SubPayment],
    today: NaiveDate,
) -> Option<SubDueBadge> {
    let next_due = sub.next_due(today)?;
    let step = match sub.cycle {
        domain::SubCycle::Monthly => 1,
        domain::SubCycle::Yearly => 12,
    };
    let k = sub_due_k(sub.anchor_on, step, today);
    let (date, days, unpaid_past) = if k == 0 {
        // 앵커 미래(최초 회차가 오늘 이후) — 미결제 과거 회차가 없다.
        (next_due, -(next_due - today).num_days(), false)
    } else {
        let occ = domain::subscription::add_months(sub.anchor_on, (k - 1) * step);
        let next_occ = domain::subscription::add_months(sub.anchor_on, k * step);
        debug_assert_eq!(next_occ, next_due, "k 회차 == next_due(도메인 파생과 같은 열)");
        let covered = payments
            .iter()
            .any(|p| p.sub_id == sub.id && p.paid_on >= occ && p.paid_on < next_occ);
        if covered {
            (next_due, -(next_due - today).num_days(), false)
        } else {
            (occ, (today - occ).num_days(), true)
        }
    };
    Some(SubDueBadge { date, days, unpaid_past })
}

/// 구독 결제일 배지 표기 — (텍스트, 클래스). 납기 행과 같은 납기 언어:
/// 미결제 과거는 `D+N`(빨강·툴팁이 '미결제' 전달), 당일 회차는 `D-Day`, 임박(D-1~D-3)·당일도
/// 미납 경과와 같은 빨강 토큰(알림 D-3 임계·납기 빨강과 정렬 — 브리프 ②),
/// 그 외는 중립 배지. 날짜 ` · MM/DD` 병기는 언제나 붙는다 — D 수치만으로는
/// 회차일을 다시 계산해야 하는 부담을 없앤다(브리프 ④). 라벨 본문은
/// [`dday_label`] 단일 출처(미결제 D+N만 예외 — "미결제" 접미가 값이다).
pub fn sub_due_badge_label(b: &SubDueBadge, today: NaiveDate) -> (String, &'static str) {
    let class = if b.unpaid_past || b.days >= -3 { "life-badge overdue" } else { "life-badge" };
    let dday = if b.unpaid_past && b.days > 0 {
        format!("D+{}", b.days)
    } else {
        dday_label(b.date, today)
    };
    (format!("{dday} · {}", b.date.format("%m/%d")), class)
}

/// 상태·납기 순위 키 — (상태, 미결제 그룹, 회차일). Active 안에서 미결제
/// 과거 회차가 있는 행이 정시 행보다 위(납기의 미납 경과 상단과 같은 규약),
/// 같은 그룹 안은 회차일 오름차순 — 미결제는 가장 오래 적체된 회차 먼저다.
/// [`sub_cards`]·[`sub_cards_in`]의 결제임박순이 함께 쓰는 단일 출처다.
fn sub_rank(c: &SubCard) -> (u8, u8, Option<NaiveDate>) {
    match c.sub.status {
        domain::SubStatus::Active => match c.due_badge {
            Some(b) if b.unpaid_past => (0u8, 0u8, Some(b.date)),
            _ => (0u8, 1u8, c.next_due),
        },
        domain::SubStatus::Paused => (1u8, 0u8, None),
        domain::SubStatus::Cancelled => (2u8, 0u8, None),
    }
}

/// 파생 카드 목록 — Active(next_due 오름차순) → Paused → Cancelled(회색,
/// 최하단). D-day·월 합계 제외 규칙은 `next_due: None`과 도메인
/// `monthly_total`(Active만)이 나른다 — 카드는 배치만 정한다. 모드별 표시가
/// 필요한 파이프라인은 [`sub_cards_in`]을 쓴다(이 함수는 기본 규약 고정).
pub fn sub_cards(life: &application::LoadLifeResult, today: NaiveDate) -> Vec<SubCard> {
    let mut cards: Vec<SubCard> = life
        .subs
        .iter()
        .map(|s| SubCard {
            next_due: s.next_due(today),
            due_badge: sub_due_badge(s, &life.sub_payments, today),
            sub: s.clone(),
        })
        .collect();
    apply_sub_sort(&mut cards, SubSort::DueSoon);
    cards
}

/// 파생 카드 목록(모드별 정렬 포함) — 구독 섹션 파이프라인의 **단일 관문**.
/// 파생과 정렬을 한 함수에서 끝내는 이유는 이음새 결함 차단이다: 파생
/// ([`sub_cards`])가 언제나 상태 rank로 선 정렬한 뒤 모드를 적용하면
/// `Manual`의 스냅샷 순서(저장소 `sort_order, name`)가 파생 단계에서 이미
/// 파괴된다. 그래서 여기서만 원본 스냅샷 순서에서 출발해 모드별 키를
/// 적용한다 — `Manual`은 선 정렬 없이 그 순서 그대로다(위·아래 이동이
/// 바꾸고 전송하는 기준 순서이기도 하다).
pub fn sub_cards_in(
    life: &application::LoadLifeResult,
    today: NaiveDate,
    mode: SubSort,
) -> Vec<SubCard> {
    let mut cards: Vec<SubCard> = life
        .subs
        .iter()
        .map(|s| SubCard {
            next_due: s.next_due(today),
            due_badge: sub_due_badge(s, &life.sub_payments, today),
            sub: s.clone(),
        })
        .collect();
    apply_sub_sort(&mut cards, mode);
    cards
}

/// 정렬 키 적용 — 모드별 키 계산의 단일 출처. 입력 순서는 곧 `Manual`의
/// 결과 순서다(`Manual`은 정렬하지 않고 그대로 둔다 — 스냅샷 순서 보존이
/// 계약이라 호출자가 저장소 목록 순서 입력을 책임진다).
fn apply_sub_sort(cards: &mut [SubCard], mode: SubSort) {
    match mode {
        SubSort::DueSoon => cards.sort_by(|a, b| sub_rank(a).cmp(&sub_rank(b))),
        SubSort::CostDesc => cards.sort_by(|a, b| {
            domain::monthly_equivalent(&b.sub)
                .cmp(&domain::monthly_equivalent(&a.sub))
                .then_with(|| a.sub.name.cmp(&b.sub.name))
        }),
        SubSort::NameAsc => cards.sort_by(|a, b| a.sub.name.cmp(&b.sub.name)),
        SubSort::Manual => {}
    }
}

/// 구독 정렬 모드 — 섹션 도구 행의 토글 4종. 메모리 뷰 상태(비영속 — 재시작
/// 시 기본값 복귀)라 직렬화 대상이 아니다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubSort {
    /// 결제임박순(기본) — 미결제 과거 회차 행이 최상단(그 회차 오름차순),
    /// 이어 Active next_due 오름차순 → Paused → Cancelled. 납기의 미납 경과
    /// 상단 규약과 같은 납기 언어([`sub_rank`]).
    #[default]
    DueSoon,
    /// 금액순 — 월정규화 비용 내림차순(도메인 `monthly_equivalent`), 같으면
    /// 이름 오름차순(결정적).
    CostDesc,
    /// 이름순 — 이름 오름차순(같은 이름은 안정 정렬로 스냅샷 순서 유지).
    NameAsc,
    /// 사용자 지정 — 저장소 목록 순서(`sort_order`, 같으면 이름) 그대로.
    /// 위·아래 이동 버튼이 이 모드에서만 노출된다.
    Manual,
}

/// 구독 카테고리 필터 칩 후보 — 스냅샷의 고유 카테고리(NULL 제외 —
/// [`category_breakdown`]와 같은 합계 파생의 관례), 이름 오름차순. 「전체」
/// 칩은 UI가 얹는다.
pub fn subscription_categories(subs: &[domain::Subscription]) -> Vec<String> {
    let mut cats: Vec<String> = subs.iter().filter_map(|s| s.category.clone()).collect();
    cats.sort();
    cats.dedup();
    cats
}

/// 구독 카드 필터 — `Some(cat)`이면 그 카테고리 구독만 남긴다. None(전체)은
/// 그대로. 요약 카드·합계 칩 등 다른 파생은 이 필터를 거치지 않는다(필터는
/// 행 표시 전용 — 합계는 전체 기준 유지).
pub fn filter_sub_cards(cards: Vec<SubCard>, category: Option<&str>) -> Vec<SubCard> {
    match category {
        None => cards,
        Some(cat) => cards
            .into_iter()
            .filter(|c| c.sub.category.as_deref() == Some(cat))
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// 생활 대시보드 — 경조사(v13) 올해 합계 파생
// ---------------------------------------------------------------------------

/// 경조사 연도 요약 — (합계, 건수, 종류별 합계). `year` 행만 세고, `amount`
/// None은 **합계·종류별 맵 제외·건수 포함**이다(금액 미입력도 기록된
/// 경조사다). 종류 키는 관계 결합 라벨(`domain::display_label` — v17: 관계
/// 없으면 종류 표기, 있으면 "부모상"·"자녀 결혼") — 행 배지와 같은 라벨이
/// 차트 데이터의 키로도 간다. [`occasion_year_total`]의 확장형 단일 출처다.
pub fn occasion_year_summary(
    occasions: &[domain::Occasion],
    year: i32,
) -> (i64, usize, BTreeMap<String, i64>) {
    let mut total = 0i64;
    let mut count = 0usize;
    let mut by_kind: BTreeMap<String, i64> = BTreeMap::new();
    for o in occasions.iter().filter(|o| o.date.year() == year) {
        count += 1;
        if let Some(a) = o.amount {
            total += a;
            let label = domain::display_label(o.kind, o.relation.as_deref());
            *by_kind.entry(label).or_default() += a;
        }
    }
    (total, count, by_kind)
}

/// 경조사 올해 합계 — (합계, 건수). 올해(`today`의 연도) 행만 세고,
/// `amount` None은 **합계 제외·건수 포함**이다(금액 미입력도 기록된
/// 경조사다). 정렬은 저장소 규약(날짜 내림차순)을 그대로 쓴다 — 카드
/// 파생 목록은 필요 없다.
pub fn occasion_year_total(
    life: &application::LoadLifeResult,
    today: NaiveDate,
) -> (i64, usize) {
    let (sum, count, _) = occasion_year_summary(&life.occasions, today.year());
    (sum, count)
}

// ---------------------------------------------------------------------------
// 생활 캘린더 오버레이 — 합성 칩 전개 (스펙 2026-10-04 §7 — Task 12)
// ---------------------------------------------------------------------------

/// 캘린더 칩 종류 — 납기(월 반복 due)·구독(주기 회차)·생일(연 1회 다음 생일).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifeChipKind {
    Bill,
    Subscription,
    Birthday,
}

/// 캘린더 칩으로 쓰는 생활 항목 — events에 미저장하는 합성물(스펙 §7). 매
/// 렌더 [`life_chips`]로 다시 전개하며 저장소에는 절대 쓰지 않는다.
#[derive(Debug, Clone, PartialEq)]
pub struct LifeChip {
    pub date: NaiveDate,
    /// 납기명 또는 구독명.
    pub label: String,
    pub kind: LifeChipKind,
    /// bill/subscription id 문자열 — 클릭 점프(Life)용.
    pub id: String,
}

/// 표시 월 창(포함) 안의 생활 칩 전개 — 납기는 창 내 매달 due(`Bill::due_in`
/// 클램프), 단 그 기간의 완납 행이 있으면 그 달 칩을 숨긴다(완납 은닉).
/// 구독은 Active만 `next_due(today)`부터 주기 가산으로 창 끝까지 전개하고
/// 날짜가 창 안에 드는 회차만 낸다(과거 회차·창 밖 미전개). 생일은 생일을
/// 기입한 사람의 **다음 생일**(연 1회 — [`birthday_items`] 규약)이 창 안에
/// 들 때만 낸다. 결과는 날짜 오름차순 — 같은 날짜 안에선 납기→구독→생일
/// 순서다.
pub fn life_chips(
    life: &application::LoadLifeResult,
    today: NaiveDate,
    window: (i32, u32, i32, u32),
    bills_on: bool,
    subs_on: bool,
    birthdays_on: bool,
) -> Vec<LifeChip> {
    let (sy, sm, ey, em) = window;
    let month_pos = |y: i32, m: u32| y * 12 + m as i32 - 1;
    let (start, end) = (month_pos(sy, sm), month_pos(ey, em));
    if end < start {
        return Vec::new();
    }
    let in_window = |d: NaiveDate| {
        let p = month_pos(d.year(), d.month());
        start <= p && p <= end
    };
    let mut out = Vec::new();
    if bills_on {
        for bill in life.bills.iter().filter(|b| !b.archived) {
            for pos in start..=end {
                let (y, m) = (pos.div_euclid(12), pos.rem_euclid(12) as u32 + 1);
                // 완납 은닉 — 그 기간의 (bill_id, period) 행이 있으면 칩을
                // 내지 않는다(표기는 domain::bill::period_key 단일 출처).
                let first = NaiveDate::from_ymd_opt(y, m, 1).expect("월 초");
                let period = domain::bill::period_key(first);
                let paid =
                    life.payments.iter().any(|p| p.bill_id == bill.id && p.period == period);
                if let Some(due) = bill.due_in(y, m).filter(|_| !paid) {
                    out.push(LifeChip {
                        date: due,
                        label: bill.name.clone(),
                        kind: LifeChipKind::Bill,
                        id: bill.id.to_string(),
                    });
                }
            }
        }
    }
    if subs_on {
        for sub in life.subs.iter().filter(|s| s.status == domain::SubStatus::Active) {
            let step = match sub.cycle {
                domain::SubCycle::Monthly => 1u32,
                domain::SubCycle::Yearly => 12,
            };
            // next_due 회차(k)부터 **앵커-상대**로 전개한다 — 클램프 회차를
            // 거쳐도 앵커 일자가 보존된다는 게 domain::Subscription::next_due의
            // 계약이다("1/31 → 2/28 → 3/31"). next_due에서부터 반복 가산하면
            // 2/28의 다음이 3/28로 흘러 앵커 일자가 무너진다. 회차 탐색은
            // 도메인과 같은 월 좌표 근사 + 보정(상수 도달).
            let anchor = sub.anchor_on;
            let months_diff = (today.year() as i64 - anchor.year() as i64) * 12
                + today.month() as i64 - anchor.month() as i64;
            let mut k = (months_diff / step as i64).max(0) as u32;
            while domain::add_months(anchor, k * step) <= today {
                k += 1;
            }
            loop {
                let due = domain::add_months(anchor, k * step);
                if month_pos(due.year(), due.month()) > end {
                    break;
                }
                if in_window(due) {
                    out.push(LifeChip {
                        date: due,
                        label: sub.name.clone(),
                        kind: LifeChipKind::Subscription,
                        id: sub.id.to_string(),
                    });
                }
                k += 1;
            }
        }
    }
    if birthdays_on {
        // 생일 칩 — 다음 생일(연 1회)이 창 안에 드는 사람만. 사람 id가 칩
        // 식별자다(클릭 점프는 생활 모드 전환이라 id는 표식 역할).
        for item in birthday_items(life, today) {
            if in_window(item.date) {
                out.push(LifeChip {
                    date: item.date,
                    label: item.person.name.clone(),
                    kind: LifeChipKind::Birthday,
                    id: item.person.id.to_string(),
                });
            }
        }
    }
    out.sort_by_key(|c| c.date);
    out
}

/// [`life_chips`] 결과의 날짜 조회 맵 — 셀 렌더는 뷰당 1회 전개한 이 맵만
/// 본다(셀마다 재전개 없음).
pub fn chips_by_date(chips: Vec<LifeChip>) -> BTreeMap<NaiveDate, Vec<LifeChip>> {
    let mut map: BTreeMap<NaiveDate, Vec<LifeChip>> = BTreeMap::new();
    for c in chips {
        map.entry(c.date).or_default().push(c);
    }
    map
}

// ---------------------------------------------------------------------------
// 생활 대시보드 — 인간관계 카드 파생 (스펙 2026-10-04 §3·§6)
// ---------------------------------------------------------------------------

/// 인간관계 카드 파생값 — [`person_cards`]가 만든다.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonCard {
    pub person: domain::Person,
    /// 마지막 체크인 = MAX(checked_on). 기록 없으면 None.
    pub last: Option<NaiveDate>,
    /// 마지막 체크인 이후 경과일. 기록 없으면 None("기록 없음" 표시).
    pub elapsed: Option<u32>,
    /// 경과일 > 주기(엄격). 기록 없으면 항상 true.
    pub overdue: bool,
    /// 마감 임박(v16) — 경과일이 주기 3일 전에 들어왔다
    /// (`elapsed >= cycle_days − 3`). 기록 없음은 판정할 경과가 없어 false다
    /// — 그쪽은 [`PersonCard::overdue`](연체)가 담당한다. 연체(경과 ≥ 주기)에
    /// 들어간 뒤로도 true다 — 임박 배지는 연체 배지로 갈아타지 않아도 되는
    /// "이미 지난" 상태를 포함한다. 표기 배지는 W3 몫.
    pub due_soon: bool,
}

/// 파생 카드 목록 — 즐겨찾기 맨 앞(v16), 다음 연체군, 같은 군 안에선 경과 큰
/// 순. 기록 없음(None)은 "경과 무한대"로 치고 연체군 맨 위에 둔다(가장 만질
/// 필요가 순서대로). last는 체크인 로그에서 사람별 MAX(checked_on) 하나만
/// 본다 — append-only 로그의 파생은 전부 이 값 하나로 끝난다.
pub fn person_cards(life: &application::LoadLifeResult, today: NaiveDate) -> Vec<PersonCard> {
    let mut cards: Vec<PersonCard> = life
        .people
        .iter()
        .filter(|p| !p.archived)
        .map(|p| {
            let last = life
                .checkins
                .iter()
                .filter(|c| c.person_id == p.id)
                .map(|c| c.checked_on)
                .max();
            let elapsed = elapsed_days(last, today);
            PersonCard {
                person: p.clone(),
                last,
                elapsed,
                overdue: is_overdue(p.cycle_days, last, today),
                due_soon: elapsed
                    .is_some_and(|e| e as i64 >= p.cycle_days as i64 - 3),
            }
        })
        .collect();
    // 오름차순 랭크 — (즐겨찾기가 앞으로, 미연체가 뒤로, 경과 큰 게 앞으로).
    // 경과는 MAX에서 빼서 뒤집는다(None은 0으로 가장 앞).
    let rank = |c: &PersonCard| {
        (
            u8::from(!c.person.favorite),
            u8::from(!c.overdue),
            c.elapsed.map_or(0, |e| u32::MAX - e),
        )
    };
    cards.sort_by_key(rank);
    cards
}

/// 연락 주기 배지(v16) — (문구, 톤) — 톤은 기존 배지 규약("warn"/"overdue").
/// 기록 없음은 판정할 경과가 없어 None이다 — "기록 없음" 표기는 경과 배지
/// 몫(W2 문서: 기록 없음 = 과거 사용자와 같은 규칙). 임박 판정은
/// [`PersonCard::due_soon`]과 같은 식(경과 ≥ 주기−3)을 여기서 다시 계산해
/// 문구만 만든다 — 남은 일수가 값이라(「D-2 임박」) 문자열은 여기 몫이다.
/// 연체에 들어가도 due_soon은 true로 남는 W2 규약이지만, 배지는 강한 쪽
/// (「지연」) 하나만 보여 갈아타지 않는다.
pub fn contact_badge(card: &PersonCard) -> Option<(String, &'static str)> {
    let e = card.elapsed?;
    if card.overdue {
        return Some(("지연".to_string(), "overdue"));
    }
    let remain = card.person.cycle_days as i64 - e as i64;
    if remain > 3 {
        return None;
    }
    let d = if remain <= 0 { "D-Day".to_string() } else { format!("D-{remain}") };
    Some((format!("{d} 임박"), "warn"))
}

/// 인물 메모 렌더(v16) — 마크다운 원문을 노트와 같은 파이프라인으로 살균
/// HTML로([`crate::note_render::render`] 재사용 — pulldown-cmark + ammonia,
/// 인라인 HTML도 노트와 같은 살균 규약). 빈 메모·공백만은 None — 보기 블록째
/// 숨기고 빈 상태 문구를 낸다.
pub fn memo_html(memo: Option<&str>) -> Option<String> {
    let m = memo.map(str::trim).filter(|m| !m.is_empty())?;
    Some(crate::note_render::render(m))
}

// ---------------------------------------------------------------------------
// 생활 대시보드 — 7일 임박·월 비용·생일·절약·가격 변동 파생 (증분, v14)
// ---------------------------------------------------------------------------

/// 7일 임박 항목 — [`upcoming_7d`]가 만든다. 종류 구분은 캘린더 합성 칩
/// ([`LifeChipKind`])과 같다.
#[derive(Debug, Clone, PartialEq)]
pub struct UpcomingItem {
    pub date: NaiveDate,
    /// 납기명 또는 구독명.
    pub label: String,
    pub kind: LifeChipKind,
    /// 납기는 `amount_hint`, 구독은 **1회 결제액**(`amount` 그대로 — 매월·
    /// 연간 모두. 연간을 12로 나눈 월환산은 임박 목록에서 쓰지 않는다 —
    /// 실제로 나갈 돈은 회차 금액이므로).
    pub amount: Option<i64>,
}

/// 앞으로 7일(오늘 포함) 임박 항목 — 납기는 당월 due가 미완납일 때만(완납
/// 은닉 — [`life_chips`]와 같은 규약), 구독은 Active의 `next_due`만(Paused·
/// Cancelled는 회차 자체가 없다). 날짜 오름차순, 같은 날짜면 납기가 구독보다
/// 먼저다(칩과 같은 규약). 지평선만 다른 당월 확장은 [`upcoming_this_month`].
pub fn upcoming_7d(life: &application::LoadLifeResult, today: NaiveDate) -> Vec<UpcomingItem> {
    upcoming_within(life, today, today + Duration::days(7))
}

/// [`upcoming_7d`]의 공용 몸통 — 지평선(`horizon`, 포함)만 매개로 뽑아
/// 놓았다. 규약(완납 은닉·Active만·오름차순·같은 날짜 납기 먼저)은
/// [`upcoming_7d`] 문서 한 곳에 있다. `horizon`이 당월 밖이어도 납기는
/// 당월 due 하나만 보므로 그 이상 전개되지 않는다.
fn upcoming_within(
    life: &application::LoadLifeResult,
    today: NaiveDate,
    horizon: NaiveDate,
) -> Vec<UpcomingItem> {
    let mut out = Vec::new();
    let period = domain::bill::period_key(today);
    for bill in life.bills.iter().filter(|b| !b.archived) {
        let paid = life
            .payments
            .iter()
            .any(|p| p.bill_id == bill.id && p.period == period);
        if let Some(due) = bill
            .due_in(today.year(), today.month())
            .filter(|d| today <= *d && *d <= horizon && !paid)
        {
            out.push(UpcomingItem {
                date: due,
                label: bill.name.clone(),
                kind: LifeChipKind::Bill,
                amount: bill.amount_hint,
            });
        }
    }
    for sub in life.subs.iter().filter(|s| s.status == domain::SubStatus::Active) {
        if let Some(due) = sub.next_due(today).filter(|d| *d <= horizon) {
            out.push(UpcomingItem {
                date: due,
                label: sub.name.clone(),
                kind: LifeChipKind::Subscription,
                amount: Some(sub.amount),
            });
        }
    }
    // stable 정렬 — 납기를 먼저 쌓았으므로 같은 날짜는 납기가 먼저다.
    out.sort_by_key(|i| i.date);
    out
}

/// 월 비용 차트 한 조각 — 도메인당 한 항목(구독 세분화 없음).
#[derive(Debug, Clone, PartialEq)]
pub struct CostItem {
    /// "생활납기" / "구독" — 요약 카드(life_dashboard) 라벨과 같은 표기.
    pub label: &'static str,
    pub amount: i64,
    pub kind: LifeChipKind,
}

/// 이번 달 예상 비용 — 납기는 활성 bill의 `amount_hint` 합(힌트 없음은 0으로
/// 더한다 — 요약 카드의 "월 예상"과 같은 식), 구독은 월환산
/// (`domain::monthly_total` 시맨틱 — Active만, 연간 반올림). 행이 없는
/// 도메인은 항목째로 뺀다(0원 막대 대신 조각을 그리지 않는다).
pub fn monthly_cost_items(life: &application::LoadLifeResult, today: NaiveDate) -> Vec<CostItem> {
    let mut out = Vec::new();
    let bills: Vec<&domain::Bill> = life
        .bills
        .iter()
        .filter(|b| !b.archived && b.due_in(today.year(), today.month()).is_some())
        .collect();
    if !bills.is_empty() {
        out.push(CostItem {
            label: "생활납기",
            amount: bills.into_iter().filter_map(|b| b.amount_hint).sum(),
            kind: LifeChipKind::Bill,
        });
    }
    if life.subs.iter().any(|s| s.status == domain::SubStatus::Active) {
        out.push(CostItem {
            label: "구독",
            amount: domain::monthly_total(&life.subs),
            kind: LifeChipKind::Subscription,
        });
    }
    out
}

/// 월 비용 합계 — 차트 총액 라벨용.
pub fn monthly_cost_total(items: &[CostItem]) -> i64 {
    items.iter().map(|i| i.amount).sum()
}

/// 생일 D-day 항목 — [`birthday_items`]가 만든다.
#[derive(Debug, Clone, PartialEq)]
pub struct BirthdayItem {
    pub person: domain::Person,
    /// 다음 생일 — 항상 오늘 이상(당일 생일은 오늘).
    pub date: NaiveDate,
    /// "D-N"·당일 "D-Day" — [`dday_label`] 단일 출처. 생일은 과거로 가지
    /// 않으므로 D+는 나오지 않는다.
    pub dday_label: String,
}

/// 생일 D-day 목록 — 생일을 기입한(Some) 사람만, 다음 생일 빠른 순. 연
/// 반복·2/29 평년 클램프는 domain [`domain::person::next_birthday`]가 낸다
/// — 여기는 배치와 라벨만.
pub fn birthday_items(life: &application::LoadLifeResult, today: NaiveDate) -> Vec<BirthdayItem> {
    let mut out: Vec<BirthdayItem> = life
        .people
        .iter()
        .filter(|p| !p.archived)
        .filter_map(|p| {
            p.birthday.map(|b| {
                let date = domain::person::next_birthday(b, today);
                BirthdayItem { person: p.clone(), date, dday_label: dday_label(date, today) }
            })
        })
        .collect();
    out.sort_by_key(|i| i.date);
    out
}

/// 추가 기념일 D-day 항목(v16) — [`person_date_items`]가 만든다. 생일 칩
/// ([`BirthdayItem`])과 같은 계층의 생일 외 연 반복 기념일 한 줄이다.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonDateItem {
    /// 기념일 행 — 종류(`kind`)·원일(`date`) 정본. 라벨과 원일 표기의 출처.
    pub person_date: domain::PersonDate,
    /// 기념일 소유 인물 — 카드 라벨(이름)용.
    pub person: domain::Person,
    /// 다음 회차 — 항상 오늘 이상(당일 기념일은 오늘). 연 반복·2/29 평년
    /// 클램프는 domain [`domain::person::next_annual`]이 낸다.
    pub date: NaiveDate,
    /// "D-N"·당일 "D-Day" — [`dday_label`] 단일 출처([`BirthdayItem`]과 같다).
    pub dday_label: String,
}

/// 추가 기념일 D-day 목록 — 다음 회차 빠른 순. 인물별 배치는 저장소 규약을
/// 따르고, 보관된 인물의 기념일은 생일 목록과 같은 규약으로 뺀다(FK라
/// 고아 행은 생기지 않지만 스냅샷 두 목록의 정합은 여기서 방어한다).
pub fn person_date_items(
    life: &application::LoadLifeResult,
    today: NaiveDate,
) -> Vec<PersonDateItem> {
    let mut out: Vec<PersonDateItem> = life
        .person_dates
        .iter()
        .filter_map(|pd| {
            let person = life.people.iter().find(|p| p.id == pd.person_id)?;
            (!person.archived).then(|| {
                let date = domain::person::next_annual(pd.date, today);
                PersonDateItem {
                    person_date: pd.clone(),
                    person: person.clone(),
                    date,
                    dday_label: dday_label(date, today),
                }
            })
        })
        .collect();
    out.sort_by_key(|i| i.date);
    out
}

/// 미니 달력 기념일 도트 날짜 — 표시 달(연·월)에 다음 회차가 들어가는 추가
/// 기념일([`person_date_items`])의 날짜들(오름차순). 생일 도트([`life_chips`]의
/// `Birthday`)와 같은 "다음 회차가 창에 들어올 때만" 규약이라, 다음 회차가
/// 지난 달이면 이번 달 회차여도 점이 없다(월 전체 전개는 본 그리드 칩 몫).
/// 같은 날 둘 이상의 기념일은 한 날짜로 합친다 — 도트는 종류의 유무 표기라
/// 개수를 그리지 않는다(생일+기념일 같은 날은 종류가 다르므로 점 2개).
pub fn anniversary_dot_dates(
    life: &application::LoadLifeResult,
    today: NaiveDate,
    year: i32,
    month: u32,
) -> Vec<NaiveDate> {
    let mut out: Vec<NaiveDate> = person_date_items(life, today)
        .into_iter()
        .filter(|i| i.date.year() == year && i.date.month() == month)
        .map(|i| i.date)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// 인물별 선물 기록 — 최신순(날짜 내림차순, 같은 날 id 내림차순 —
/// [`checkins_for`]와 같은 결정적 규약). 아이디어(`is_idea`)행도 포함한
/// 전체다 — 아이디어 구분 배지는 표기 몫이다.
pub fn gifts_for(gifts: &[domain::Gift], person_id: domain::PersonId) -> Vec<&domain::Gift> {
    let mut out: Vec<&domain::Gift> =
        gifts.iter().filter(|g| g.person_id == person_id).collect();
    out.sort_by(|a, b| b.on_date.cmp(&a.on_date).then_with(|| b.id.cmp(&a.id)));
    out
}

/// 해지로 아낀 월 환산액 — Cancelled 구독만의 월환산 합계. 라운딩은 도메인
/// [`domain::monthly_equivalent`] 단일 출처(연간 `(amount + 6) / 12`).
/// Paused는 아직 쓰는 중(돌아올 수 있는 상태)이므로 제외다.
pub fn saved_monthly(subs: &[domain::Subscription]) -> i64 {
    subs.iter()
        .filter(|s| s.status == domain::SubStatus::Cancelled)
        .map(domain::monthly_equivalent)
        .sum()
}

/// 구독 정기금액 변동 — 마지막 결제의 실납부액이 현재 정기금액과 다르면
/// (마지막 실납부액, 현재 정기금액). 이력이 없거나 같으면 None("가격 변동"
/// 배지의 근거). 로그 전체를 받아 이 구독 행만 걸러 마지막(`paid_on` 최대)
/// 하나만 본다 — append-only 로그의 파생은 값 하나로 끝낸다
/// ([`person_cards`]의 MAX 규약).
pub fn payment_price_changed(
    sub: &domain::Subscription,
    history: &[domain::SubPayment],
) -> Option<(i64, i64)> {
    let last = history
        .iter()
        .filter(|p| p.sub_id == sub.id)
        .max_by_key(|p| p.paid_on)?;
    (last.amount != sub.amount).then_some((last.amount, sub.amount))
}

// ---------------------------------------------------------------------------
// 생활 파생 Wave 5 — 2차 파생 (체험 배지·카테고리·6개월 추이·월 리포트·
// 수수 순수·체크인 정렬·당월 임박·트레이 요약)
// ---------------------------------------------------------------------------

/// 체험 배지 (text, tone) — 도메인 [`domain::TrialState`] 판정의 표기
/// 피복. 임박·체험 중은 남은 일수를 라벨에 넣는다("체험 D-2 취소 요망"·
/// "체험 D-10" — 남은 일수가 값이라 정적 문자열이 아니다). tone은 대시보드
/// 배지 토큰("warn"/"info"/"muted"). 체험 없는 구독(`trial_end` None)은
/// 배지가 없다(None) — 판정 자체는 [`domain::Subscription::trial_state`]
/// 단일 출처.
pub fn trial_badge(
    sub: &domain::Subscription,
    today: NaiveDate,
) -> Option<(String, &'static str)> {
    match sub.trial_state(today) {
        Some(domain::TrialState::ExpiringSoon { days_left }) => {
            Some((format!("체험 D-{days_left} 취소 요망"), "warn"))
        }
        Some(domain::TrialState::Active { days_left }) => {
            Some((format!("체험 D-{days_left}"), "info"))
        }
        Some(domain::TrialState::Expired) => Some(("체험 종료".to_string(), "muted")),
        None => None,
    }
}

/// 카테고리별 월 환산 지출 조각 — Active이면서 카테고리를 기입한(`Some`)
/// 구독만. 월 환산은 도메인 [`domain::monthly_equivalent`] 단일 출처(연간
/// `(amount + 6) / 12` 반올림). 금액 내림차순, 같은 금액은 카테고리 이름
/// 오름차순(결정적 순서). 미분류(None)는 어느 조각에도 못 넣으므로 뺀다.
pub fn category_breakdown(subs: &[domain::Subscription]) -> Vec<(String, i64)> {
    let mut by_cat: BTreeMap<&str, i64> = BTreeMap::new();
    for s in subs.iter().filter(|s| s.status == domain::SubStatus::Active) {
        if let Some(cat) = s.category.as_deref() {
            *by_cat.entry(cat).or_default() += domain::monthly_equivalent(s);
        }
    }
    let mut out: Vec<(String, i64)> =
        by_cat.into_iter().map(|(c, a)| (c.to_string(), a)).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// [`category_breakdown`]의 총액 — 차트 총 라벨용.
pub fn category_total(breakdown: &[(String, i64)]) -> i64 {
    breakdown.iter().map(|(_, a)| *a).sum()
}

/// 구독 1개의 연간 환산액 — Monthly는 ×12, Yearly는 그대로. 월 환산
/// ([`domain::monthly_equivalent`])의 연간 판 단일 출처다(연간 구독은
/// 정확히 1회 금액이고 월간은 12회 — 역산 시 절삭 오차가 없다).
pub fn annual_equivalent(s: &domain::Subscription) -> i64 {
    match s.cycle {
        domain::SubCycle::Monthly => s.amount * 12,
        domain::SubCycle::Yearly => s.amount,
    }
}

/// 연간 전망 — Active 구독의 연 환산 총액과 월정규화액.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnualReport {
    /// 연간 총액 — Active만(Paused·Cancelled 제외 — [`domain::monthly_total`]
    /// 과 같은 제외 규약).
    pub total: i64,
    /// 월정규화 — 연간 총액 ÷ 12의 정수 나눗셈. 연간 환산을 먼저 하므로
    /// 월간 구독은 절삭 없이 정확히 돌아오고, 연간 구독만 월 평균 절삭을
    /// 받는다(월 합계 [`domain::monthly_total`]의 연간 반올림과는 절삭·
    /// 반올림이 다른 별개 표기다).
    pub monthly_normalized: i64,
}

/// 연간 전망 파생 — 월 합계와 같은 Active-only 규칙을 연 환산
/// ([`annual_equivalent`])으로 본다. 카테고리별 쪼개기는
/// [`annual_category_breakdown`].
pub fn annual_report(subs: &[domain::Subscription]) -> AnnualReport {
    let total: i64 = subs
        .iter()
        .filter(|s| s.status == domain::SubStatus::Active)
        .map(annual_equivalent)
        .sum();
    AnnualReport { total, monthly_normalized: total / 12 }
}

/// 카테고리별 연간 분포 조각 — Active 구독의 연 환산([`annual_equivalent`])
/// 합. 카테고리 미기입(None)은 "미분류"로 묶어 넣는다 —
/// [`category_breakdown`]이 미분류를 빼는 것과 다른 이유는 전망 총액과
/// 조각 합이 맞아야 한다는 것이다. 금액 내림차순, 같은 금액은 카테고리
/// 이름 오름차순(결정적 순서 — [`category_breakdown`]과 같다).
pub fn annual_category_breakdown(subs: &[domain::Subscription]) -> Vec<(String, i64)> {
    let mut by_cat: BTreeMap<String, i64> = BTreeMap::new();
    for s in subs.iter().filter(|s| s.status == domain::SubStatus::Active) {
        let cat = s.category.clone().unwrap_or_else(|| "미분류".to_string());
        *by_cat.entry(cat).or_default() += annual_equivalent(s);
    }
    let mut out: Vec<(String, i64)> = by_cat.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

// ---------------------------------------------------------------------------
// 생활 파생 Wave 3(3차) — 저축·경조사 UI 피복 (v16)
// ---------------------------------------------------------------------------

/// 저축 예상 완료일 라벨 — 「~ 12월 14일 완료 예정」. 도메인
/// [`domain::saving::saving_eta`](최근 90일 속도 외삽)의 표기 피복이다.
/// None(잔여 ≤ 0 완료·초과, 속도 ≤ 0 기여 없음·순인출)은 **미표시**다 —
/// 완료 상태 카드에 예상일이 붙지 않는다.
pub fn saving_eta_label(
    goal: &domain::SavingGoal,
    contributions: &[domain::SavingContribution],
    today: NaiveDate,
) -> Option<String> {
    let mine: Vec<domain::SavingContribution> =
        contributions.iter().filter(|c| c.saving_id == goal.id).cloned().collect();
    domain::saving::saving_eta(goal.target_amount, goal.current_amount, &mine, today)
        .map(|d| format!("~ {}월 {}일 완료 예정", d.month(), d.day()))
}

/// 저축 기여 이력 한 줄 — [`recent_contributions`]가 만든다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavingContribRow {
    pub id: domain::SavingContributionId,
    pub on_date: NaiveDate,
    /// 기여 금액 — 음수는 출금이다(표기에서 부호·색을 나눈다).
    pub amount: i64,
}

/// 저축 목표의 최근 기여 이력 — (최근 `n`건, 전체 개수). 최근순은 날짜
/// 내림차순, 같은 날짜는 id 내림차순(ULID 발급 순서 — 구독 이력 팝오버와
/// 같은 결정적 규약). 전체 개수는 잘라내기 전 기준이라 「최근 5건 · 총 N건」
/// 표기의 N이 된다.
pub fn recent_contributions(
    contributions: &[domain::SavingContribution],
    saving_id: domain::SavingGoalId,
    n: usize,
) -> (Vec<SavingContribRow>, usize) {
    let mut mine: Vec<&domain::SavingContribution> =
        contributions.iter().filter(|c| c.saving_id == saving_id).collect();
    mine.sort_by(|a, b| b.on_date.cmp(&a.on_date).then(b.id.cmp(&a.id)));
    let total = mine.len();
    let rows = mine
        .into_iter()
        .take(n)
        .map(|c| SavingContribRow { id: c.id, on_date: c.on_date, amount: c.amount })
        .collect();
    (rows, total)
}

/// 사전 알림 선택 키 → `remind_days`(직렬화 단일 출처) — "0"=없음(None),
/// "1"/"3"/"7"/"30"=D-n일 전. 범위 밖·숫자 아닌 키는 None(파싱 실패).
/// 추가·편집 폼이 같은 표를 쓴다(옵션 값 ↔ 도메인 값 왕복).
pub fn remind_days_from_key(key: &str) -> Option<Option<i32>> {
    match key {
        "0" => Some(None),
        k => k.parse::<i32>().ok().filter(|n| [1, 3, 7, 30].contains(n)).map(Some),
    }
}

/// 관계 선택 키 → `relation`(직렬화 단일 출처, v17) — ""(없음)=None, 그 외는
/// 관계어 그대로 Some("부모"). 셀렉트가 프리셋 옵션만 내므로 키 = 도메인 값이고
/// 공밄은 없음으로 접는다. 추가·편집 폼이 같은 표를 쓴다(OCCASION_RELATIONS).
pub fn relation_from_key(key: &str) -> Option<String> {
    let k = key.trim();
    (!k.is_empty()).then(|| k.to_string())
}

/// 6개월 월 지출 한 칸 — [`monthly_spend_6m`]이 만든다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthSpend {
    /// "YYYY-MM" — [`domain::bill::period_key`]와 같은 표기.
    pub month: String,
    /// 그 달의 납기 완납액 + 구독 결제액 합.
    pub total: i64,
}

/// 6개월 월 지출 추이 — 이번 달로 끝나는 6칸(오래된 순). 각 칸은 그 달에
/// **실납부**(`paid_on` 기준 — period가 아니라)한 납기 완납액과 구독
/// 결제액(`sub_payments.amount`)의 합이다. 완납 행의 `amount` None은 0으로
/// 더한다(금액 미기입 완납도 기록된 지출 행이지만 더할 값이 없다).
pub fn monthly_spend_6m(
    life: &application::LoadLifeResult,
    today: NaiveDate,
) -> Vec<MonthSpend> {
    let month_pos = |d: NaiveDate| d.year() as i64 * 12 + d.month0() as i64;
    let this = month_pos(today);
    let mut out = Vec::with_capacity(6);
    for pos in (this - 5)..=this {
        let first = NaiveDate::from_ymd_opt(
            pos.div_euclid(12) as i32,
            pos.rem_euclid(12) as u32 + 1,
            1,
        )
        .expect("월 초는 항상 유효");
        let total = life
            .payments
            .iter()
            .filter(|p| month_pos(p.paid_on) == pos)
            .map(|p| p.amount.unwrap_or(0))
            .sum::<i64>()
            + life
                .sub_payments
                .iter()
                .filter(|p| month_pos(p.paid_on) == pos)
                .map(|p| p.amount)
                .sum::<i64>();
        out.push(MonthSpend { month: domain::bill::period_key(first), total });
    }
    out
}

/// 월 리포트 — 지난달 대비 이번 달 지출. `delta_pct`는
/// (이번 − 지난) / 지난 × 100 반올림(정수 %). 지난달이 0이면 나눌 수
/// 없으므로 None(증감률 대신 금액만 표시한다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthReport {
    /// 지난달 지출.
    pub last: i64,
    /// 이번 달(지금까지) 지출.
    pub this: i64,
    /// 증감률(%) — 지난달 0이면 None.
    pub delta_pct: Option<i32>,
}

/// [`monthly_spend_6m`] 창의 마지막 두 칸(지난달·이번 달)만 본다.
pub fn month_report(life: &application::LoadLifeResult, today: NaiveDate) -> MonthReport {
    let rows = monthly_spend_6m(life, today);
    let (last, this) = match rows.as_slice() {
        [.., second_last, last_row] => (second_last.total, last_row.total),
        _ => (0, 0),
    };
    let delta_pct = (last > 0)
        .then(|| (((this - last) as f64) / (last as f64) * 100.0).round() as i32);
    MonthReport { last, this, delta_pct }
}

/// 경조사 수수 순수 — (보냄, 받음, 순수) 합계. `year` 행만 세고, 금액 None은
/// 양쪽 합계에서 제외한다(미입력은 합계 대상이 아니다 — [`occasion_year_summary`]
/// 규약). 순수 = 받음 − 보냄(보낸 돈이 많으면 음수).
pub fn occasion_net(occasions: &[domain::Occasion], year: i32) -> (i64, i64, i64) {
    let mut sent = 0i64;
    let mut received = 0i64;
    for o in occasions.iter().filter(|o| o.date.year() == year) {
        match (o.direction, o.amount) {
            (domain::OccasionDirection::Sent, Some(a)) => sent += a,
            (domain::OccasionDirection::Received, Some(a)) => received += a,
            _ => {}
        }
    }
    (sent, received, received - sent)
}

/// 사람별 체크인 로그 뷰 — 최신이 먼저(`checked_on` 내림차순, 같은 날짜는
/// id 내림차순 — ULID는 시간순 사전식 정렬이라 같은 날 안에선 id가 큰 쪽이
/// 늦게 찍힌 기록이다). append-only 로그의 읽기 전용 슬라이스다.
pub fn checkins_for(
    checkins: &[domain::Checkin],
    person_id: domain::PersonId,
) -> Vec<&domain::Checkin> {
    let mut out: Vec<&domain::Checkin> =
        checkins.iter().filter(|c| c.person_id == person_id).collect();
    out.sort_by(|a, b| b.checked_on.cmp(&a.checked_on).then_with(|| b.id.cmp(&a.id)));
    out
}

/// 당월 임박 항목 — [`upcoming_7d`]와 같은 규약(완납 은닉·Active만·날짜
/// 오름차순·같은 날짜 납기 먼저), 지평선만 이번 달 마지막 날로 넓힌다.
/// 납기는 당월 due 하나만 전개되므로 사실상 "당월 미완납 납기 전부"이고,
/// 구독은 회차가 당월 안에 드는 Active만 남는다(`next_due`가 다음 달 이후면
/// 제외).
pub fn upcoming_this_month(
    life: &application::LoadLifeResult,
    today: NaiveDate,
) -> Vec<UpcomingItem> {
    let end = NaiveDate::from_ymd_opt(today.year(), today.month(), 1)
        .expect("월 초")
        .num_days_in_month() as u32;
    let horizon =
        NaiveDate::from_ymd_opt(today.year(), today.month(), end).expect("월말은 항상 유효");
    upcoming_within(life, today, horizon)
}

/// 트레이 한 줄 요약 — [`upcoming_7d`] 건수(납기 N·구독 M)를 단일 문장으로.
/// 한쪽이 0건이면 그 절은 문장에서 뺀다("구독 0건"을 말하지 않는다). 둘 다
/// 0이면 "이번 주 마감 없음". 구분점 '·'만 쓰고 줄바꿈·em-dash는 넣지
/// 않는다(트레이 표시는 한 줄이라는 계약).
pub fn tray_summary(life: &application::LoadLifeResult, today: NaiveDate) -> String {
    let items = upcoming_7d(life, today);
    let bills = items.iter().filter(|i| i.kind == LifeChipKind::Bill).count();
    let subs = items.iter().filter(|i| i.kind == LifeChipKind::Subscription).count();
    match (bills, subs) {
        (0, 0) => "생활: 이번 주 마감 없음".to_string(),
        (0, s) => format!("생활: 구독 {s}건 마감 임박"),
        (b, 0) => format!("생활: 납기 {b}건 마감 임박"),
        (b, s) => format!("생활: 납기 {b}건·구독 {s}건 마감 임박"),
    }
}

#[cfg(test)]
mod phase_tests {
    use super::*;


    use application::chrono::{TimeZone, Utc};

    #[test]
    fn past_ongoing_future() {
        let tz = TzName::new("Asia/Seoul").unwrap();
        let s = Utc.with_ymd_and_hms(2026, 9, 30, 1, 0, 0).unwrap().fixed_offset();
        let e = Utc.with_ymd_and_hms(2026, 9, 30, 2, 0, 0).unwrap().fixed_offset();
        let w = EventTime::Timed { start: s, end: e, tz };
        assert_eq!(event_phase(&w, Utc.with_ymd_and_hms(2026, 9, 30, 0, 59, 0).unwrap()), (false, None));
        let (p, r) = event_phase(&w, Utc.with_ymd_and_hms(2026, 9, 30, 1, 15, 0).unwrap());
        assert!(!p && (r.unwrap() - 0.25).abs() < 1e-9);
        assert_eq!(event_phase(&w, Utc.with_ymd_and_hms(2026, 9, 30, 2, 0, 0).unwrap()), (true, None));
        let d = NaiveDate::from_ymd_opt(2026, 9, 1).unwrap();
        assert_eq!(event_phase(&EventTime::AllDay { start: d, end_exclusive: d }, Utc::now()), (false, None));
        let ad = EventTime::AllDay { start: d, end_exclusive: d + Duration::days(3) };
        assert!(!all_day_past(&ad, d + Duration::days(2)), "마지막 날 당일은 아직");
        assert!(all_day_past(&ad, d + Duration::days(3)));
    }
}

#[cfg(test)]
mod calendar_token_tests {
    use super::*;
    use application::AccountId;
    use domain::calendar::CalendarColor;

    fn cal(title: &str) -> Calendar {
        Calendar {
            id: CalendarId::generate(),
            source: SourceRef::local(AccountId::generate()),
            title: title.to_string(),
            color: CalendarColor::new("#5AB98B", None).unwrap(),
            visible: true,
        }
    }

    #[test]
    fn picks_prefix_and_strips_token() {
        let cals = vec![cal("기본"), cal("업무"), cal("Home")];
        let (rest, hit) = split_calendar_token("내일 3시 회의 /업", &cals);
        assert_eq!(rest, "내일 3시 회의");
        assert_eq!(hit.unwrap().1, "업무");
        let (rest, hit) = split_calendar_token("/h 저녁 7시 요리", &cals);
        assert_eq!(rest, "저녁 7시 요리");
        assert_eq!(hit.unwrap().1, "Home");
    }

    #[test]
    fn contains_fallback_and_no_match_keeps_text() {
        let cals = vec![cal("팀 업무")];
        assert_eq!(split_calendar_token("회의 /업무", &cals).1.unwrap().1, "팀 업무");
        let (rest, hit) = split_calendar_token("회의 /없음 10/12", &cals);
        assert!(hit.is_none());
        assert_eq!(rest, "회의 /없음 10/12");
        assert!(split_calendar_token("회의 /", &cals).1.is_none());
    }
}

#[cfg(test)]
mod grid_drag_tests {
    use super::*;
    use application::{AccountId, CalendarId, EventId};

    fn seoul() -> TzName {
        TzName::new("Asia/Seoul").unwrap()
    }

    fn timed(h0: u32, m0: u32, h1: u32, m1: u32) -> Event {
        let tz = seoul();
        let d = NaiveDate::from_ymd_opt(2026, 9, 16).unwrap();
        let s = d.and_hms_opt(h0, m0, 0).unwrap().and_local_timezone(tz.tz()).unwrap().fixed_offset();
        let e = d.and_hms_opt(h1, m1, 0).unwrap().and_local_timezone(tz.tz()).unwrap().fixed_offset();
        Event::new(
            EventId::generate(),
            SourceRef::local(AccountId::generate()),
            CalendarId::generate(),
            "드래그",
            EventTime::Timed { start: s, end: e, tz },
        )
    }

    fn hm(ev: &Event) -> (String, String) {
        let EventTime::Timed { start, end, .. } = &ev.when else { panic!() };
        (start.format("%m-%d %H:%M").to_string(), end.format("%m-%d %H:%M").to_string())
    }

    #[test]
    fn create_range_click_vs_drag() {
        // 제자리 = 30분 스냅 1시간.
        assert_eq!(grid_create_range(10 * 60 + 40, 10 * 60 + 44), (630, 690));
        // 아래로 끌기 — 10:05 → 11:20 = 10:00~11:30.
        assert_eq!(grid_create_range(605, 680), (600, 690));
        // 위로 끌기도 같은 범위.
        assert_eq!(grid_create_range(680, 605), (600, 690));
        // 자정 한계.
        assert_eq!(grid_create_range(1400, 1440), (1395, 1440));
        assert_eq!(grid_create_range(1439, 1439), (1410, 1440));
    }

    #[test]
    fn move_start_snaps_and_keeps_grab() {
        assert_eq!(grid_move_start(620, 20), 600);
        assert_eq!(grid_move_start(628, 20), 615);
        assert_eq!(grid_move_start(10, 30), 0);
        assert_eq!(grid_move_start(1440, 0), 1425);
    }

    #[test]
    fn resize_end_min_len() {
        assert_eq!(grid_resize_end(600, 601), 615);
        assert_eq!(grid_resize_end(600, 500), 615);
        assert_eq!(grid_resize_end(600, 700), 705);
        assert_eq!(grid_resize_end(600, 1500), 1440);
    }

    #[test]
    fn move_event_preserves_duration_across_days() {
        let ev = timed(10, 0, 11, 30);
        let d = NaiveDate::from_ymd_opt(2026, 9, 16).unwrap();
        let moved = move_timed_event(&ev, d, 600, d + Duration::days(2), 14 * 60 + 15);
        assert_eq!(hm(&moved), ("09-18 14:15".into(), "09-18 15:45".into()));
        assert_eq!(moved.id, ev.id);
    }

    #[test]
    fn resize_event_sets_end_and_floor() {
        let ev = timed(10, 0, 11, 0);
        let d = NaiveDate::from_ymd_opt(2026, 9, 16).unwrap();
        let r = resize_timed_event(&ev, d, 12 * 60 + 45, &seoul()).unwrap();
        assert_eq!(hm(&r), ("09-16 10:00".into(), "09-16 12:45".into()));
        let r = resize_timed_event(&ev, d, 9 * 60, &seoul()).unwrap();
        assert_eq!(hm(&r).1, "09-16 10:15");
    }

    #[test]
    fn draggable_rules() {
        assert!(grid_draggable(&timed(9, 0, 10, 0)));
        let mut rec = timed(9, 0, 10, 0);
        rec.recurrence = Some(domain::recurrence::Recurrence::new(domain::recurrence::Frequency::Weekly, 1).unwrap());
        assert!(!grid_draggable(&rec));
    }
}

#[cfg(test)]
mod build_event_tests {
    use super::*;
    use crate::state::EventDraft;
    use application::{AccountId, CalendarId, EventId};

    fn seoul_tz() -> TzName {
        TzName::new("Asia/Seoul").expect("고정 표시 존은 유효한 IANA 이름")
    }

    fn sample(when: EventTime) -> Event {
        Event::new(
            EventId::generate(),
            SourceRef::local(AccountId::generate()),
            CalendarId::generate(),
            "범위 보존 테스트",
            when,
        )
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("날짜")
    }

    /// from_event → build_event 왕복 — 3일 종일(10-01 ~ 10-03)의 범위가
    /// 조용한 단일일 단축 없이 보존된다(B-II 리뷰 HIGH).
    #[test]
    fn from_event_roundtrip_preserves_multi_day_allday_range() {
        let base = sample(
            EventTime::all_day(date(2026, 10, 1), date(2026, 10, 4))
                .expect("end_exclusive > start 불변식"),
        );
        let draft = EventDraft::from_event(&base);
        assert_eq!(draft.date, date(2026, 10, 1));
        assert_eq!(draft.end_date, Some(date(2026, 10, 3)), "포함형 마지막 날");
        let built = build_event(&draft, None, &seoul_tz()).expect("왕복 조립은 성공한다");
        assert!(
            built.id == base.id && built.source == base.source && built.revision == base.revision,
            "편집 왕복은 id·source·개정을 보존한다(§8.2 사전조건 — B-II 재리뷰 LOW B)"
        );
        match built.when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start, date(2026, 10, 1));
                assert_eq!(end_exclusive, date(2026, 10, 4), "3일 범위 보존");
            }
            other => panic!("종일형이 유지되어야 한다: {other:?}"),
        }
    }

    /// from_event → build_event 왕복 — 월·연 경계(10-31 시작 3일 종일,
    /// 11-02까지 걸침)가 배타적 `end_exclusive` 보존으로 그대로 왕복된다
    /// (B-II 재리뷰 LOW D).
    #[test]
    fn from_event_roundtrip_allday_crosses_month_year_boundary() {
        let base = sample(
            EventTime::all_day(date(2026, 10, 31), date(2026, 11, 3))
                .expect("end_exclusive > start 불변식"),
        );
        let draft = EventDraft::from_event(&base);
        assert_eq!(draft.date, date(2026, 10, 31));
        assert_eq!(draft.end_date, Some(date(2026, 11, 2)), "포함형 마지막 날은 11-02");
        let built = build_event(&draft, None, &seoul_tz()).expect("왕복 조립은 성공한다");
        assert!(
            built.id == base.id && built.source == base.source && built.revision == base.revision,
            "경계 왕복도 identity를 보존한다"
        );
        match built.when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start, date(2026, 10, 31));
                assert_eq!(end_exclusive, date(2026, 11, 3), "배타적 end_exclusive 보존");
                assert_eq!((end_exclusive - start).num_days(), 3, "3일 길이 보존");
            }
            other => panic!("종일형이 유지되어야 한다: {other:?}"),
        }
    }

    /// from_event → build_event 왕복 — 심야 timed(23:00 → 익일 01:00)가
    /// `end < start` 도메인 거부 없이 그대로 보존된다(B-II 리뷰 HIGH).
    #[test]
    fn from_event_roundtrip_preserves_overnight_timed_range() {
        let tz = seoul_tz();
        let base = sample(
            EventTime::from_wall_clock(
                date(2026, 10, 1).and_hms_opt(23, 0, 0).expect("시각"),
                date(2026, 10, 2).and_hms_opt(1, 0, 0).expect("시각"),
                tz.clone(),
            )
            .expect("심야 구간은 end > start"),
        );
        let draft = EventDraft::from_event(&base);
        assert_eq!(draft.end_date, Some(date(2026, 10, 2)), "종료 날짜 축");
        let built = build_event(&draft, None, &tz).expect("왕복 조립은 성공한다");
        match built.when {
            EventTime::Timed { start, end, .. } => {
                let s = start.with_timezone(&tz.tz());
                let e = end.with_timezone(&tz.tz());
                assert_eq!((s.date_naive(), (s.hour(), s.minute())), (date(2026, 10, 1), (23, 0)));
                assert_eq!((e.date_naive(), (e.hour(), e.minute())), (date(2026, 10, 2), (1, 0)));
            }
            other => panic!("시간형이 유지되어야 한다: {other:?}"),
        }
    }

    /// 심야 timed 편집에서 종료 시각만 고쳐도 base의 end 날짜를 잃지 않는다 —
    /// `end_date` 축이 없었다면 10-01 23:00~10-01 01:30으로 조립되어 도메인
    /// 거부(`end < start`)였다.
    #[test]
    fn overnight_timed_end_time_edit_keeps_base_end_date() {
        let tz = seoul_tz();
        let base = sample(
            EventTime::from_wall_clock(
                date(2026, 10, 1).and_hms_opt(23, 0, 0).expect("시각"),
                date(2026, 10, 2).and_hms_opt(1, 0, 0).expect("시각"),
                tz.clone(),
            )
            .expect("심야 구간은 end > start"),
        );
        let mut draft = EventDraft::from_event(&base);
        draft.end = "01:30".to_string();
        let built = build_event(&draft, None, &tz).expect("end 01:30은 여전히 start 이후다");
        match built.when {
            EventTime::Timed { end, .. } => {
                let e = end.with_timezone(&tz.tz());
                assert_eq!((e.date_naive(), (e.hour(), e.minute())), (date(2026, 10, 2), (1, 30)));
            }
            other => panic!("시간형이 유지되어야 한다: {other:?}"),
        }
    }

    /// build_event 종일 — `end_date`(포함)는 배타적 `end_exclusive`로
    /// 조립된다(EC-AD-01/10 — end는 항상 배타적).
    #[test]
    fn build_event_allday_end_is_exclusive() {
        let tz = seoul_tz();
        let mut draft = EventDraft::new_event(date(2026, 10, 1));
        draft.title = "종일 배타 end".to_string();
        draft.all_day = true;
        draft.end_date = Some(date(2026, 10, 3));
        // 신규 생성 경로(target None)는 캘린더가 필요하다 — 로컬 기본 캘린더.
        let cal = Calendar {
            id: CalendarId::generate(),
            source: SourceRef::local(AccountId::generate()),
            title: "기본".to_string(),
            color: domain::calendar::CalendarColor {
                background: "#5AB98B".to_string(),
                foreground: None,
            },
            visible: true,
        };
        let built = build_event(&draft, Some(&cal), &tz).expect("3일 종일은 유효하다");
        match built.when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start, date(2026, 10, 1));
                assert_eq!(end_exclusive, date(2026, 10, 4), "end_exclusive는 배타적");
            }
            other => panic!("종일형이어야 한다: {other:?}"),
        }
    }

    /// parse_hhmm 경계 — 23:59 수용, 24:00(시 24)·빈값·이상값은 거부.
    #[test]
    fn parse_hhmm_boundaries() {
        assert_eq!(parse_hhmm("00:00"), Some((0, 0)));
        assert_eq!(parse_hhmm("23:59"), Some((23, 59)));
        assert_eq!(parse_hhmm(" 09:05 "), Some((9, 5)), "input type=time 여백 흡수");
        assert_eq!(parse_hhmm("24:00"), None, "시 24는 HH:MM 범위 밖");
        assert_eq!(parse_hhmm("23:60"), None, "분 60은 범위 밖");
        assert_eq!(parse_hhmm(""), None);
        assert_eq!(parse_hhmm("abc"), None);
        assert_eq!(parse_hhmm("aa:bb"), None);
        assert_eq!(parse_hhmm("12"), None, "콜론 없는 입력 거부");
        assert_eq!(parse_hhmm("12:"), None);
    }
}

#[cfg(test)]
mod drag_shift_tests {
    use super::*;
    use application::{AccountId, CalendarId, EventId};

    fn sample(when: EventTime) -> Event {
        Event::new(
            EventId::generate(),
            SourceRef::local(AccountId::generate()),
            CalendarId::generate(),
            "드래그 이동 테스트",
            when,
        )
    }

    fn seoul_tz() -> TzName {
        TzName::new("Asia/Seoul").expect("고정 표시 존은 유효한 IANA 이름")
    }

    fn allday(start: NaiveDate, end_exclusive: NaiveDate) -> Event {
        sample(
            EventTime::all_day(start, end_exclusive)
                .expect("end_exclusive > start 불변식을 만족한다"),
        )
    }

    #[test]
    fn shift_same_day_is_identity() {
        let d = NaiveDate::from_ymd_opt(2026, 9, 8).expect("날짜");
        let event = allday(d, d + Duration::days(1));
        let moved = shift_event_time(&event, d, d);
        match moved.when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start, d);
                assert_eq!(end_exclusive, d + Duration::days(1));
            }
            _ => panic!("종일형이 유지되어야 한다"),
        }
    }

    #[test]
    fn shift_allday_crosses_month_boundary() {
        let from = NaiveDate::from_ymd_opt(2026, 9, 30).expect("날짜");
        let to = NaiveDate::from_ymd_opt(2026, 10, 2).expect("날짜");
        // 9/30~10/1 종일(2일).
        let event = allday(from, from + Duration::days(2));
        let moved = shift_event_time(&event, from, to);
        match moved.when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start.to_string(), "2026-10-02");
                assert_eq!(end_exclusive.to_string(), "2026-10-04");
                // 길이 보존 — 배타적 end 기준 2일.
                assert_eq!((end_exclusive - start).num_days(), 2);
            }
            _ => panic!("종일형이 유지되어야 한다"),
        }
    }

    #[test]
    fn shift_backward_crosses_month_boundary() {
        let from = NaiveDate::from_ymd_opt(2026, 10, 3).expect("날짜");
        let to = NaiveDate::from_ymd_opt(2026, 9, 29).expect("날짜");
        let event = allday(from, from + Duration::days(1));
        let moved = shift_event_time(&event, from, to);
        match moved.when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start.to_string(), "2026-09-29");
                assert_eq!(end_exclusive.to_string(), "2026-09-30");
            }
            _ => panic!("종일형이 유지되어야 한다"),
        }
    }

    /// 심야 timed 이동 — 실제 계약은 "절대 시각 보존(일수 가산)"이다.
    /// Seoul은 무DST 표시 존이라 벽시계가 동일하게 보일 뿐이다. 이전 테스트명
    /// `keeps_wall_clock`은 과잉 보장이어서 정정했다(B-III 리뷰 MEDIUM #3).
    /// DST 존 회귀는 아래 `shift_timed_across_dst_transition_preserves_absolute_time`
    /// 테스트가 담당한다.
    #[test]
    fn shift_timed_crossing_midnight_preserves_absolute_time_and_kind() {
        let from = NaiveDate::from_ymd_opt(2026, 9, 8).expect("날짜");
        let to = NaiveDate::from_ymd_opt(2026, 9, 12).expect("날짜");
        // 심야 23:00~익일 01:00.
        let event = sample(
            EventTime::from_wall_clock(
                from.and_hms_opt(23, 0, 0).expect("시각"),
                (from + Duration::days(1)).and_hms_opt(1, 0, 0).expect("시각"),
                seoul_tz(),
            )
            .expect("심야 구간은 end > start"),
        );
        let moved = shift_event_time(&event, from, to);
        match moved.when {
            EventTime::Timed { start, end, .. } => {
                let s = start.with_timezone(&seoul_tz().tz());
                let e = end.with_timezone(&seoul_tz().tz());
                assert_eq!(s.date_naive().to_string(), "2026-09-12");
                assert_eq!((s.hour(), s.minute()), (23, 0));
                assert_eq!(e.date_naive().to_string(), "2026-09-13");
                assert_eq!((e.hour(), e.minute()), (1, 0));
                assert_eq!(e - s, application::chrono::Duration::hours(2));
            }
            _ => panic!("시간형이 유지되어야 한다"),
        }
    }

    /// DST 존 회귀(B-III 리뷰 MEDIUM #3) — 미 동부 2026-03-08 전환일
    /// (02:00 → 03:00)을 걸친 이동에서 절대 시각(offset 포함)이 일수 가산
    /// 그대로 보존되고, 벽시계는 보존되지 않음을 단언한다. TzName→chrono Tz
    /// 변환은 `TzName::tz()`를 재사용한다.
    #[test]
    fn shift_timed_across_dst_transition_preserves_absolute_time() {
        let ny = TzName::new("America/New_York").expect("유효한 IANA 이름");
        let from = NaiveDate::from_ymd_opt(2026, 3, 7).expect("날짜");
        let to = NaiveDate::from_ymd_opt(2026, 3, 8).expect("날짜");
        let event = sample(
            EventTime::from_wall_clock(
                from.and_hms_opt(23, 0, 0).expect("시각"),
                to.and_hms_opt(1, 0, 0).expect("시각"),
                ny.clone(),
            )
            .expect("심야 구간은 end > start"),
        );
        let orig = match event.when {
            EventTime::Timed { start, end, .. } => (start, end),
            _ => panic!("시간형이어야 한다"),
        };
        let moved = shift_event_time(&event, from, to);
        match moved.when {
            EventTime::Timed { start, end, tz } => {
                assert_eq!(tz.tz(), ny.tz(), "존 필드 보존");
                assert_eq!(start, orig.0 + Duration::days(1), "절대 시작 보존");
                assert_eq!(end, orig.1 + Duration::days(1), "절대 종료 보존");
                // 벽시계는 보존되지 않는다 — 03-07 23:00(-05:00)에 +24h는
                // 전환일을 지나 03-09 00:00(-04:00)으로 표시된다.
                let s = orig.0.with_timezone(&ny.tz());
                let m = start.with_timezone(&ny.tz());
                assert_eq!(s.format("%Y-%m-%d %H:%M %z").to_string(), "2026-03-07 23:00 -0500");
                assert_eq!(m.format("%Y-%m-%d %H:%M %z").to_string(), "2026-03-09 00:00 -0400");
            }
            _ => panic!("시간형이 유지되어야 한다"),
        }
    }
}

// ---------------------------------------------------------------------------
// 주 시간 그리드 배치 · 주 시작 설정 · 설정 파싱 (C-1, 순수)
// ---------------------------------------------------------------------------

/// 주 시작 — `weekMon` 설정 반영(C-1). `true`면 월요일(기존
/// [`week_start`]와 동일), `false`면 일요일. 월 그리드([`month_grid`])와
/// LoadRange 창([`window_for`] Month·Week)도 같은 `week_mon`으로 회전한다
/// (U1 F2·F9 개정 — 표시 주와 로드 창이 항상 정렬된다).
pub fn week_start_on(anchor: NaiveDate, week_mon: bool) -> NaiveDate {
    if week_mon {
        week_start(anchor)
    } else {
        anchor - Duration::days(anchor.weekday().num_days_from_sunday() as i64)
    }
}

/// 주 시간 그리드 이벤트 블록 배치(C-1) — 한 날짜 열의 timed 회차를 분 단위로
/// 환산하고, 구간 겹침을 greedy lane으로 분할한 결과. 종일은 제외한다(종일
/// 밴드는 기존 `whead` 아래 렌더 유지). `date`는 블록을 얹는 열의 날짜 —
/// 자정을 넘긴 timed 회차(전날 시작·다음날 종료)는 이 열의 0..1440 분 창으로
/// 클리핑된다(EC-AD-06 양날 표시의 그리드 버전). 시각 환산은 표시 존
/// wall-clock(§8.3). `t24`는 블록 라벨 포맷만 정한다.
///
/// lane 배정: 시작 시각 순 정렬 후, 각 이벤트를 "끝이 자신의 시작 이전인
/// 첫 번째 lane"에 넣고 없으면 새 lane을 연다(greedy). `lane_count`는 겹침
/// 묶음(연결 요소) 단위 — 겹치지 않는 묶음끼리 lane 수를 공유하지 않는다.
/// 열폭/lane_count가 블록 폭이다(views 렌더 몫).
#[derive(Debug, Clone, PartialEq)]
pub struct WeekEventRender {
    pub item: OccurrenceItem,
    /// 열 자정부터의 시작 오프셋(분, 0..=1440).
    pub start_min: u32,
    /// 클리핑된 구간 길이(분, 1 이상).
    pub duration_min: u32,
    /// 배정 lane(0부터).
    pub lane: usize,
    /// 이 블록이 속한 겹침 묶음의 lane 수.
    pub lane_count: usize,
    /// 시간 라벨 — `t24` 반영(24시간 `HH:MM` / 12시간 `오전 h:MM`).
    pub label: String,
}

pub fn week_layout(
    date: NaiveDate,
    day_items: &[OccurrenceItem],
    view_tz: &TzName,
    t24: bool,
) -> Vec<WeekEventRender> {
    // timed만 — 종일은 밴드 몫이다. 각 회차를 열 창 [자정, 익일 자정)으로
    // 클리핑한 (시작 분, 끝 분)으로 환산한다.
    let mut spans: Vec<(OccurrenceItem, u32, u32)> = Vec::new();
    for item in day_items {
        let EventTime::Timed { start, end, .. } = &item.occurrence.when else {
            continue;
        };
        let s = start.with_timezone(&view_tz.tz());
        let e = end.with_timezone(&view_tz.tz());
        let day_start = date.and_hms_opt(0, 0, 0).expect("자정").and_local_timezone(view_tz.tz()).single();
        let day_end = (date + Duration::days(1))
            .and_hms_opt(0, 0, 0)
            .expect("자정")
            .and_local_timezone(view_tz.tz())
            .single();
        let (Some(day_start), Some(day_end)) = (day_start, day_end) else {
            // DST 자정 중복·공백 구간 — 열 창을 특정할 수 없으면 이 열에서
            // 생략한다(자정 경계 회차는 어차피 양날 배치가 근사다).
            continue;
        };
        let clip_start = s.max(day_start);
        let clip_end = e.min(day_end);
        if clip_end <= clip_start {
            continue;
        }
        let start_min =
            (clip_start - day_start).num_seconds().max(0) as u32 / 60;
        let end_min = (clip_end - day_start).num_seconds() as u32 / 60;
        spans.push((item.clone(), start_min, end_min.max(start_min + 1)));
    }

    // 시작(동률이면 길이 내림) 순 정렬 — greedy lane 배정의 결정성.
    spans.sort_by(|a, b| (a.1, u32::MAX - a.2).cmp(&(b.1, u32::MAX - b.2)));

    // greedy lane — "끝 ≤ 시작"인 첫 lane 재사용, 없으면 신설.
    let mut lane_ends: Vec<u32> = Vec::new();
    let mut assigned: Vec<(usize, u32, u32, usize)> = Vec::new(); // (idx, start, end, lane)
    for (i, (_, start, end)) in spans.iter().enumerate() {
        let lane = lane_ends
            .iter()
            .position(|end_prev| *end_prev <= *start)
            .unwrap_or_else(|| {
                lane_ends.push(0);
                lane_ends.len() - 1
            });
        lane_ends[lane] = *end;
        assigned.push((i, *start, *end, lane));
    }

    // 겹침 묶음(연결 요소)별 lane 수 — 묶음 경계는 "시작 ≥ 지금까지의 최대 끝".
    let mut renders: Vec<Option<WeekEventRender>> = vec![None; spans.len()];
    let mut cluster_end: u32 = 0;
    let mut cluster_lanes: usize = 0;
    let mut cluster: Vec<(usize, u32, u32, usize)> = Vec::new();
    for entry in &assigned {
        let (_, start, _, lane) = *entry;
        if !cluster.is_empty() && start >= cluster_end {
            flush_cluster(&mut renders, &spans, &cluster, cluster_lanes, t24);
            cluster.clear();
            cluster_end = 0;
            cluster_lanes = 0;
        }
        cluster_end = cluster_end.max(entry.2);
        cluster_lanes = cluster_lanes.max(lane + 1);
        cluster.push(*entry);
    }
    if !cluster.is_empty() {
        flush_cluster(&mut renders, &spans, &cluster, cluster_lanes, t24);
    }
    renders.into_iter().flatten().collect()
}

/// 긴 시간형 기준(분) — 이 이상인 시간형 일정은 주 시간 그리드 대신 상단 종일
/// 밴드에 바로 올린다. "08:00–22:00" 같은 하루 통째 블록이 열 전체를 lane 하나로
/// 점유해 다른 일정을 모두 좁게 만드는 것을 막는다.
pub const LONG_TIMED_MIN: i64 = 8 * 60;

/// 시간형이면서 [`LONG_TIMED_MIN`] 이상인 회차인가.
pub fn is_long_timed(item: &OccurrenceItem) -> bool {
    match &item.occurrence.when {
        EventTime::Timed { start, end, .. } => (*end - *start).num_minutes() >= LONG_TIMED_MIN,
        _ => false,
    }
}

/// 주 보기 한 열의 최대 lane — 넘치면 마지막 lane을 "+N" 묶음으로 바꾼다.
pub const WEEK_MAX_LANES: usize = 3;

/// "+N" 묶음 — 숨겨진 겹침 일정들의 합집합 구간.
#[derive(Debug, Clone, PartialEq)]
pub struct WeekOverflow {
    pub start_min: u32,
    pub duration_min: u32,
    pub lane: usize,
    pub lane_count: usize,
    /// 숨긴 일정 수.
    pub count: usize,
}

/// lane 상한 적용(순수) — `lane_count > max`인 묶음은 앞 `max-1` lane만 남기고,
/// 나머지를 겹치는 구간끼리 합쳐 마지막 lane의 "+N" 묶음으로 돌려준다.
pub fn cap_week_lanes(layout: Vec<WeekEventRender>, max: usize) -> (Vec<WeekEventRender>, Vec<WeekOverflow>) {
    let max = max.max(2);
    let mut shown = Vec::new();
    let mut hidden: Vec<(u32, u32)> = Vec::new();
    for mut r in layout {
        if r.lane_count <= max {
            shown.push(r);
        } else if r.lane < max - 1 {
            r.lane_count = max;
            shown.push(r);
        } else {
            hidden.push((r.start_min, r.start_min + r.duration_min));
        }
    }
    hidden.sort();
    let mut overflow: Vec<WeekOverflow> = Vec::new();
    for (s, e) in hidden {
        match overflow.last_mut() {
            Some(o) if s < o.start_min + o.duration_min => {
                let end = (o.start_min + o.duration_min).max(e);
                o.duration_min = end - o.start_min;
                o.count += 1;
            }
            _ => overflow.push(WeekOverflow { start_min: s, duration_min: (e - s).max(1), lane: max - 1, lane_count: max, count: 1 }),
        }
    }
    (shown, overflow)
}

/// 겹침 묶음을 `WeekEventRender`로 확정 — lane·lane_count·라벨 채움.
fn flush_cluster(
    renders: &mut Vec<Option<WeekEventRender>>,
    spans: &[(OccurrenceItem, u32, u32)],
    cluster: &[(usize, u32, u32, usize)],
    lane_count: usize,
    t24: bool,
) {
    for (idx, _, _, lane) in cluster {
        let (item, start_min, end_min) = &spans[*idx];
        renders[*idx] = Some(WeekEventRender {
            item: item.clone(),
            start_min: *start_min,
            duration_min: end_min.saturating_sub(*start_min).max(1),
            lane: *lane,
            lane_count,
            // 1시간 이상 블록은 범위(시작 – 끝) — 한눈에 길이가 읽힌다.
            // 겹침 lane(좁은 폭)에선 잘리므로 시작만.
            label: if end_min.saturating_sub(*start_min) >= 60 && lane_count == 1 {
                format!("{} – {}", hour_label(*start_min, t24), if *end_min >= 1440 && t24 { "24:00".to_string() } else { hour_label(*end_min, t24) })
            } else {
                hour_label(*start_min, t24)
            },
        });
    }
}

/// 분 오프셋 → 시간 라벨 — `t24` 반영(레거시 `t24` 표기 parity).
pub fn hour_label(minute_of_day: u32, t24: bool) -> String {
    let h = (minute_of_day / 60) % 24;
    let m = minute_of_day % 60;
    if t24 {
        format!("{h:02}:{m:02}")
    } else {
        let (ampm, h12) = if h < 12 { ("오전", h) } else { ("오후", h - 12) };
        let h12 = if h12 == 0 { 12 } else { h12 };
        format!("{ampm} {h12}:{m:02}")
    }
}

/// 집중 타이머 남은 시간(순수) — ("12:34", 진행률 0..1, 끝남).
pub fn focus_remaining(
    s: &crate::state::FocusSession,
    now: application::chrono::DateTime<application::chrono::Utc>,
) -> (String, f64, bool) {
    let total = (s.ends - s.started).num_seconds().max(1) as f64;
    let left = (s.ends - now).num_seconds();
    if left <= 0 {
        return ("0:00".into(), 1.0, true);
    }
    let label = if left >= 3600 {
        format!("{}:{:02}:{:02}", left / 3600, (left % 3600) / 60, left % 60)
    } else {
        format!("{}:{:02}", left / 60, left % 60)
    };
    (label, (1.0 - left as f64 / total).clamp(0.0, 1.0), false)
}

/// 진행 중 일정(시간 일정만) → 그 일정이 끝날 때까지의 집중 세션. 1분 미만 남았으면 None.
pub fn focus_for_ongoing(
    items: &[OccurrenceItem],
    now: application::chrono::DateTime<application::chrono::Utc>,
) -> Option<crate::state::FocusSession> {
    items
        .iter()
        .filter_map(|it| match &it.occurrence.when {
            EventTime::Timed { start, end, .. } => {
                let (s, e) = (start.with_timezone(&application::chrono::Utc), end.with_timezone(&application::chrono::Utc));
                (s <= now && now < e && (e - now).num_seconds() >= 60).then(|| (e, it.event.title.clone()))
            }
            _ => None,
        })
        .min_by_key(|(e, _)| *e)
        .map(|(ends, label)| crate::state::FocusSession { label, started: now, ends })
}

/// 단축키 도움말 표(그룹, [(키, 설명)]) — 도움말 오버레이의 단일 출처.
pub const SHORTCUTS: [(&str, &[(&str, &str)]); 4] = [
    ("이동", &[("←  →  ·  K  J  ·  PgUp PgDn", "이전 / 다음 기간"), ("T  ·  Home", "오늘로"), ("G", "날짜로 이동 (2026-12-25 · 10월 15일 · +7)")]),
    ("보기", &[("Y", "연"), ("Q", "분기"), ("M", "월"), ("W", "주"), ("D", "일"), ("A", "아젠다")]),
    (
        "기타",
        &[("C  ·  N", "새 일정"), ("L", "업무일지(보고 있는 날짜)"), ("R", "주간보고 초안(보고 있는 주)"), ("Delete  ·  Backspace", "열린 일정 삭제 (Ctrl + Z로 되돌리기)"), ("Ctrl + K  ·  /", "명령 · 일정 검색 · 빠른 추가"), ("Enter", "팔레트 첫 항목 실행"), ("Ctrl + 1 / 2 / 3", "캘린더 세트 적용 (팔레트에서 저장)"), ("Ctrl + Alt + Space", "어느 앱에서든 빠른 추가 (설정 > 일반 > 기능)"), ("Ctrl + Z  ·  Ctrl + Shift + Z", "실행 취소 / 다시 실행"), ("Ctrl + = / − / 0", "화면 확대 / 축소 / 원래대로"), ("?", "이 도움말"), ("Esc", "닫기(검색 → 도움말 → 설정 → 상세)")],
    ),
    (
        "팔레트 명령",
        &[("Ctrl + K", "집중 25분 · 50분 · 진행 중 일정까지 (상태바 칩 클릭으로 멈춤)"), ("Ctrl + K", "CSV로 내보내기 (Outlook·엑셀)"), ("Ctrl + K", "이번 달 인쇄용 페이지"), ("Ctrl + K", "ICS 내보내기 · 가져오기"), ("Ctrl + K", "빈 시간 복사"), ("Ctrl + K", "라이트/다크 전환 · 테마 바꾸기")],
    ),
];

/// 도움말 검색(순수) — 키·설명·그룹명 부분일치(대소문자 무시). 빈 쿼리는 전체.
pub fn help_rows(query: &str) -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    let q = query.trim().to_lowercase();
    SHORTCUTS
        .iter()
        .filter_map(|(g, rows)| {
            let hit: Vec<_> = rows
                .iter()
                .filter(|(k, d)| q.is_empty() || g.to_lowercase().contains(&q) || k.to_lowercase().contains(&q) || d.to_lowercase().contains(&q))
                .copied()
                .collect();
            (!hit.is_empty()).then_some((*g, hit))
        })
        .collect()
}

/// 일정 점검 결과(calendar-conflict-resolver · meeting-buffer-app) — 시간 일정만 본다.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScheduleChecks {
    /// 서로 겹치는 쌍(경계 접촉은 겹침 아님).
    pub overlaps: Vec<(OccurrenceItem, OccurrenceItem)>,
    /// 쉬는 틈(`gap_min` 이하) 없이 이어지는 3개 이상 연속 일정.
    pub chains: Vec<Vec<OccurrenceItem>>,
}

/// `[from, to)` 안에서 시작하는 시간 일정의 겹침·연속 회의를 찾는다(순수).
pub fn schedule_checks(
    items: &[OccurrenceItem],
    from: application::chrono::DateTime<application::chrono::Utc>,
    to: application::chrono::DateTime<application::chrono::Utc>,
    gap_min: i64,
) -> ScheduleChecks {
    use application::chrono::Utc;
    let mut timed: Vec<(application::chrono::DateTime<Utc>, application::chrono::DateTime<Utc>, &OccurrenceItem)> = items
        .iter()
        .filter_map(|it| match &it.occurrence.when {
            EventTime::Timed { start, end, .. } => {
                let (s, e) = (start.with_timezone(&Utc), end.with_timezone(&Utc));
                (s >= from && s < to && e > s).then_some((s, e, it))
            }
            _ => None,
        })
        .collect();
    timed.sort_by_key(|(s, e, it)| (*s, *e, it.event.id.to_string()));
    let mut out = ScheduleChecks::default();
    for i in 0..timed.len() {
        for j in i + 1..timed.len() {
            let (as_, ae, a) = timed[i];
            let (bs, be, b) = timed[j];
            if bs >= ae {
                break; // 정렬됨 — 이후는 모두 a가 끝난 뒤 시작
            }
            if as_ < be && a.event.id != b.event.id {
                out.overlaps.push((a.clone(), b.clone()));
            }
        }
    }
    // 연속 — 앞 일정 끝(겹침이면 더 늦은 끝)과 다음 시작 사이 틈이 gap_min 이하.
    let mut chain: Vec<&OccurrenceItem> = Vec::new();
    let mut chain_end: Option<application::chrono::DateTime<Utc>> = None;
    for (s, e, it) in &timed {
        match chain_end {
            Some(ce) if (*s - ce).num_minutes() <= gap_min => {
                chain.push(it);
                chain_end = Some(ce.max(*e));
            }
            _ => {
                if chain.len() >= 3 {
                    out.chains.push(chain.iter().map(|x| (*x).clone()).collect());
                }
                chain = vec![it];
                chain_end = Some(*e);
            }
        }
    }
    if chain.len() >= 3 {
        out.chains.push(chain.iter().map(|x| (*x).clone()).collect());
    }
    out
}

/// 점검 결과 한 줄 요약(순수) — 알림 바용.
pub fn schedule_checks_summary(c: &ScheduleChecks, view_tz: &TzName) -> String {
    if c.overlaps.is_empty() && c.chains.is_empty() {
        return "이번 주 일정 점검: 겹치는 일정도, 쉬는 틈 없는 연속 회의도 없습니다.".to_string();
    }
    let hm = |it: &OccurrenceItem| match &it.occurrence.when {
        EventTime::Timed { start, .. } => start.with_timezone(&view_tz.tz()).format("%-m/%-d %H:%M").to_string(),
        _ => String::new(),
    };
    let mut parts = Vec::new();
    if let Some((a, b)) = c.overlaps.first() {
        let more = if c.overlaps.len() > 1 { format!(" 외 {}건", c.overlaps.len() - 1) } else { String::new() };
        parts.push(format!("겹침 {}건 ({} '{}' × '{}'{more})", c.overlaps.len(), hm(a), a.event.title, b.event.title));
    }
    if let Some(ch) = c.chains.first() {
        let more = if c.chains.len() > 1 { format!(" 외 {}묶음", c.chains.len() - 1) } else { String::new() };
        parts.push(format!("쉬는 틈 없는 연속 {}묶음 ({}부터 {}개{more})", c.chains.len(), hm(&ch[0]), ch.len()));
    }
    format!("이번 주 일정 점검: {}", parts.join(" · "))
}

/// 반복 일정에서 한 회차만 빼기(Killendar "per-date exceptions" · RFC EXDATE) — 순수.
/// 반복이 아니면 None(호출 측이 전체 삭제로 처리). 이미 빠진 날짜면 그대로.
pub fn skip_occurrence(event: &application::Event, date: NaiveDate) -> Option<application::Event> {
    let mut e = event.clone();
    let r = e.recurrence.as_mut()?;
    if !r.exdates.contains(&date) {
        r.exdates.push(date);
        r.exdates.sort();
    }
    Some(e)
}

/// 집중 기록 추가(순수) — 1분 미만은 버리고, 최근 200건만 남긴다.
pub fn push_focus_log(log: &[(String, u32)], date: NaiveDate, minutes: u32) -> Vec<(String, u32)> {
    let mut v = log.to_vec();
    if minutes >= 1 {
        v.push((date.format("%Y-%m-%d").to_string(), minutes));
    }
    let n = v.len();
    if n > 200 {
        v.drain(0..n - 200);
    }
    v
}

/// 최근 `days`일(오늘 포함) 집중 합계(분)·횟수.
pub fn focus_total(log: &[(String, u32)], today: NaiveDate, days: u32) -> (u32, usize) {
    let from = today - Duration::days(days.max(1) as i64 - 1);
    log.iter()
        .filter_map(|(d, m)| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok().map(|d| (d, *m)))
        .filter(|(d, _)| *d >= from && *d <= today)
        .fold((0, 0), |(sum, n), (_, m)| (sum + m, n + 1))
}

/// "이것만 보기"(Google "Display this only" · Fantastical 캘린더 세트) — 바꿀 (순번, 표시)만.
/// 대상만 보이는 상태에서 다시 누르면 전부 표시로 되돌린다.
pub fn solo_plan(visible: &[bool], target: usize) -> Vec<(usize, bool)> {
    let already_solo = visible.iter().enumerate().all(|(i, v)| *v == (i == target));
    visible
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            let want = already_solo || i == target;
            (want != *v).then_some((i, want))
        })
        .collect()
}

/// 캘린더 세트 칸 수(⌃1~⌃3).
pub const CALENDAR_SET_SLOTS: usize = 3;

/// 세트 저장(순수) — `slot` 칸에 지금 보이는 캘린더 id들을 넣은 새 목록(칸 수는 3으로 맞춤).
pub fn save_calendar_set(sets: &[Vec<String>], slot: usize, visible_ids: Vec<String>) -> Vec<Vec<String>> {
    let mut v: Vec<Vec<String>> = sets.to_vec();
    v.resize(CALENDAR_SET_SLOTS, Vec::new());
    if slot < CALENDAR_SET_SLOTS {
        v[slot] = visible_ids;
    }
    v
}

/// 세트 적용 계획(순수) — (순번, 표시) 변경분. 세트에 없는 캘린더는 숨긴다. 빈 칸(미저장)은 None.
pub fn apply_calendar_set(sets: &[Vec<String>], slot: usize, cal_ids: &[String], visible: &[bool]) -> Option<Vec<(usize, bool)>> {
    let set = sets.get(slot).filter(|s| !s.is_empty())?;
    Some(
        cal_ids
            .iter()
            .zip(visible)
            .enumerate()
            .filter_map(|(i, (id, v))| {
                let want = set.contains(id);
                (want != *v).then_some((i, want))
            })
            .collect(),
    )
}

/// 위젯 일정 필터(네이버 캘린더 위젯 편집) — `selected`가 비면 본체 표시 캘린더,
/// 있으면 그 캘린더만. 결과는 시작 시각 순(종일 먼저).
pub fn widget_items(items: &[OccurrenceItem], calendars: &[Calendar], selected: &[String]) -> Vec<OccurrenceItem> {
    let mut v: Vec<OccurrenceItem> = if selected.is_empty() {
        filter_visible_calendars(items.to_vec(), calendars)
    } else {
        items.iter().filter(|i| selected.contains(&i.event.calendar_id.to_string())).cloned().collect()
    };
    v.sort_by_key(|i| (!i.event.is_all_day(), i.occurrence.when.wall_start()));
    v
}

/// 위젯 캘린더 선택 토글(순수) — 선택이 비어 있으면(본체 따름) 지금 보이는 캘린더에서
/// 출발한다. 결과가 비면 "하나도 안 보임"이 아니라 본체 따름(빈 값)으로 돌아간다.
pub fn toggle_widget_calendar(selected: &[String], visible_ids: &[String], id: &str) -> Vec<String> {
    let mut v: Vec<String> = if selected.is_empty() { visible_ids.to_vec() } else { selected.to_vec() };
    if let Some(i) = v.iter().position(|x| x == id) {
        v.remove(i);
    } else {
        v.push(id.to_string());
    }
    v
}

/// 알림 문구 정리(순수) — 홈 경로는 `~`로, 임시 폴더 경로는 파일 이름만 남긴다.
pub fn tidy_notice(msg: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    msg.split(' ')
        .map(|w| {
            if w.starts_with("/var/folders/") || w.starts_with("/tmp/") {
                w.rsplit('/').next().unwrap_or(w).to_string()
            } else if !home.is_empty() && w.starts_with(&home) {
                format!("~{}", &w[home.len()..])
            } else {
                w.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// 위젯 섹션 원명(widget.rs widget_sections와 같은 표 — 레거시 widgetOrder 준거).
const WIDGET_SECTION_TITLES: [(&str, &str); 3] = [("mini", "미니 달력"), ("cal", "일정"), ("todo", "할 일")];

/// `widgetOrder` 문자열 → 정규화된 (id, 표기) 순서. 모르는 토큰·중복은 버리고
/// 빠진 섹션은 뒤에 붙인다(widget_sections 규칙과 동일).
pub fn widget_order_ids(order: &str) -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> = Vec::new();
    for tok in order.split(',').map(|t| t.trim().to_ascii_lowercase()) {
        if let Some(e) = WIDGET_SECTION_TITLES.iter().find(|(i, _)| *i == tok) {
            if !out.iter().any(|(i, _)| i == &e.0) {
                out.push(*e);
            }
        }
    }
    for e in WIDGET_SECTION_TITLES {
        if !out.iter().any(|(i, _)| *i == e.0) {
            out.push(e);
        }
    }
    out
}

/// `index` 섹션을 `dir`(-1 위·+1 아래)로 한 칸 옮긴 `widgetOrder` 문자열. 범위 밖은 그대로.
pub fn move_widget_section(order: &str, index: usize, dir: i32) -> String {
    let mut ids: Vec<&str> = widget_order_ids(order).into_iter().map(|(i, _)| i).collect();
    let j = index as i64 + dir as i64;
    if index < ids.len() && j >= 0 && (j as usize) < ids.len() {
        ids.swap(index, j as usize);
    }
    ids.join(",")
}

/// 기본 알림 선택지(분) — 현재값이 목록 밖이면 그 값도 넣는다(손으로 고친 설정 보존).
pub fn alert_minute_options(current: u32) -> Vec<(u32, String)> {
    let mut v: Vec<u32> = vec![0, 5, 10, 15, 30, 60, 120, 1440];
    if !v.contains(&current) {
        v.push(current);
        v.sort_unstable();
    }
    v.into_iter()
        .map(|n| {
            let label = match n {
                0 => "일정 시작 시".to_string(),
                n if n % 1440 == 0 => format!("{}일 전", n / 1440),
                n if n % 60 == 0 => format!("{}시간 전", n / 60),
                n => format!("{n}분 전"),
            };
            (n, label)
        })
        .collect()
}

/// 설정 패널 탭(C-3) — 일반·테마·알림·계정·위젯·정보 순(테마는 KLIC-Todak 외관 탭 분리).
pub const SETTINGS_TABS: [&str; 8] = ["일반", "테마", "알림", "노트", "AI", "계정", "위젯", "정보"];

/// 설정 탭 목록(동적 — 계획 time-insights) — 통계 모듈이 켜져 있으면
/// "통계" 탭이 알림 뒤에 낀다. off면 숨김(모듈 토글 요구).
pub fn settings_tabs(insights: bool) -> Vec<&'static str> {
    if insights {
        vec!["일반", "테마", "알림", "노트", "AI", "통계", "계정", "위젯", "정보"]
    } else {
        SETTINGS_TABS.to_vec()
    }
}

/// 본체 창 알파 분배(순수) — (창 알파, 배경 알파). 호버 공개면 커서가 창 위일 때
/// 1.0. 배경만 모드(mac)는 창 1.0·배경만 투명.
pub fn app_alpha(s: &crate::state::SettingsValues, hovered: bool) -> (f64, f64) {
    let a = if s.app_hover_reveal && hovered { 1.0 } else { s.app_opacity };
    if s.app_bg_only && cfg!(target_os = "macos") {
        (1.0, a)
    } else {
        (a, 1.0)
    }
}

/// 위젯 불투명도 범위 — 0.2 미만은 사실상 안 보여 복귀 불가 위험(peekaboo
/// 고스트도 최소 가시성 유지)이라 하한을 둔다.
pub fn clamp_opacity(x: f64) -> f64 {
    if x.is_finite() {
        (x.clamp(0.2, 1.0) * 100.0).round() / 100.0
    } else {
        0.9
    }
}

/// 관용 불리언 파싱(C-3, C-1 리뷰 LOW 반영) — bool 외 0/1 숫자 부호화와
/// "true"/"false"/"1"/"0" 문자열도 받는다(레거시 스냅샷의 저장 편차 흡수).
/// 그 외 값은 형식 불일치로 기본값을 유지한다.
fn tolerant_bool(value: &serde_json::Value) -> Option<bool> {
    if let Some(b) = value.as_bool() {
        return Some(b);
    }
    match value.as_u64() {
        Some(0) => Some(false),
        Some(1) => Some(true),
        _ => match value.as_str() {
            Some("true") | Some("1") => Some(true),
            Some("false") | Some("0") => Some(false),
            _ => None,
        },
    }
}

/// 관용 숫자 파싱(C-3, C-1 리뷰 LOW 반영) — 숫자 외 문자열 숫자("84" → 84)
/// 도 받는다. 음수·비숫자는 형식 불일치로 기본값을 유지한다.
fn tolerant_u32(value: &serde_json::Value) -> Option<u32> {
    if let Some(n) = value.as_u64() {
        return Some(n.min(u32::MAX as u64) as u32);
    }
    value.as_str().and_then(|s| s.trim().parse::<u32>().ok())
}

/// `ReadSettings` 스냅샷 → UI 설정 표기(C-1, 순수). 레거시 키 화이트리스트
/// 명칭 그대로이며, 스냅샷에 없는 키·`None`(미존재)·타입 불일치는 기본값을
/// 유지한다 — 부분 스냅샷도 안전하다. C 단계 미소비 키는 무시한다(C-3 확장).
pub fn settings_from_snapshot(
    snapshot: Vec<(String, Option<serde_json::Value>)>,
) -> crate::state::SettingsValues {
    use crate::state::SettingsValues;
    let mut values = SettingsValues::default();
    for (key, value) in snapshot {
        let Some(value) = value else { continue };
        match key.as_str() {
            "weekMon" => {
                if let Some(b) = value.as_bool() {
                    values.week_mon = b;
                }
            }
            "t24" => {
                if let Some(b) = value.as_bool() {
                    values.t24 = b;
                }
            }
            "overlapThreshold" => {
                // 문자열 숫자도 관용 파싱(C-3 정규화 — C-1 리뷰 LOW 반영).
                if let Some(n) = tolerant_u32(&value) {
                    values.overlap_threshold = n;
                }
            }
            "theme" => {
                if let Some(s) = value.as_str() {
                    values.theme = s.to_string();
                }
            }
            "accent" => {
                if let Some(s) = value.as_str() {
                    values.accent = s.to_string();
                }
            }
            "colorTheme" => {
                if let Some(s) = value.as_str() {
                    values.color_theme = s.to_string();
                }
            }
            "font" => {
                if let Some(s) = value.as_str() {
                    values.font = s.to_string();
                }
            }
            "hourHeight" => {
                if let Some(n) = value.as_u64() {
                    values.hour_height = n as u32;
                }
            }
            "monthWeeks" => {
                if let Some(n) = value.as_u64() {
                    values.month_weeks = clamp_month_weeks(n as u32) as u32;
                }
            }
            // 모서리 둥글기 — 문자열·숫자 모두 수용(검증은 theme::radius_override).
            "radius" => match &value {
                serde_json::Value::String(s) => values.radius = s.clone(),
                serde_json::Value::Number(n) => values.radius = n.to_string(),
                _ => {}
            },
            "sbsOrder" => {
                // Day sbs 열 순서(C-2) — 캘린더 id 문자열 배열. 문자열 배열이
                // 아니면(형식 불일치) 기본값(None)을 유지한다 — 부분 신뢰
                // 값을 열 순서로 승격하지 않는다.
                if let Some(arr) = value.as_array() {
                    if let Some(order) = arr
                        .iter()
                        .map(|v| v.as_str().map(str::to_string))
                        .collect::<Option<Vec<String>>>()
                    {
                        values.sbs_order = Some(order);
                    }
                }
            }
            // ── C-3 확장 키(레거시 29키 화이트리스트 명칭 그대로) ──
            "alertsEnabled" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.alerts_enabled = b;
                }
            }
            "alertSound" => {
                if let Some(s) = value.as_str() {
                    values.alert_sound = s.to_string();
                }
            }
            "defaultAlertMin" => {
                if let Some(n) = tolerant_u32(&value) {
                    values.default_alert_min = n;
                }
            }
            "dndEnabled" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.dnd_enabled = b;
                }
            }
            "dndStart" => {
                if let Some(s) = value.as_str() {
                    values.dnd_start = s.to_string();
                }
            }
            "dndEnd" => {
                if let Some(s) = value.as_str() {
                    values.dnd_end = s.to_string();
                }
            }
            "allDayAlert" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.all_day_alert = b;
                }
            }
            "widgetOrder" => {
                if let Some(s) = value.as_str() {
                    values.widget_order = s.to_string();
                }
            }
            "widgetCollapsed" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.widget_collapsed = b;
                }
            }
            "widgetHidden" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.widget_hidden = b;
                }
            }
            // 일반 탭 토글 3종(C-3 ④ 리뷰 MEDIUM — 재오픈 유지) — 렌더 소비처는
            // 후속 트랙이나 패널 표기 필드로 담는다.
            "showWeekend" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.show_weekend = b;
                }
            }
            "showDeclined" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.show_declined = b;
                }
            }
            "showWeekNum" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.show_week_num = b;
                }
            }
            // ── U0 신규 키(유일) — 디자인 테마. 값 검증은 렌더 시
            // theme::root_css 폴백이 담당하므로 문자열만 옮긴다.
            "designTheme" => {
                if let Some(s) = value.as_str() {
                    values.design_theme = s.to_string();
                }
            }
            // ── 모듈 토글(계획 v1.1 3종) — 관용 불리언 파싱 재사용.
            "modulePalette" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.palette_enabled = b;
                }
            }
            "moduleBlocking" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.blocking_enabled = b;
                }
            }
            "moduleInsights" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.insights_enabled = b;
                }
            }
            "uiZoom" => {
                if let Some(z) = value.as_f64() {
                    values.ui_zoom = snap_zoom(z);
                }
            }
            "secondaryTz" => {
                if let Some(v) = value.as_str() {
                    values.secondary_tz = v.to_string();
                }
            }
            "showLunar" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.show_lunar = b;
                }
            }
            "showSolarTerms" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.show_solar_terms = b;
                }
            }
            "showHolidaysKr" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.show_holidays_kr = b;
                }
            }
            "widgetOpacity" => {
                if let Some(x) = value.as_f64() {
                    values.widget_opacity = clamp_opacity(x);
                }
            }
            "widgetHoverOpacity" => {
                if let Some(x) = value.as_f64() {
                    values.widget_hover_opacity = clamp_opacity(x);
                }
            }
            "widgetOnTop" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.widget_on_top = b;
                }
            }
            "appOpacity" => {
                if let Some(x) = value.as_f64() {
                    values.app_opacity = clamp_opacity(x);
                }
            }
            "appBgOnly" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.app_bg_only = b;
                }
            }
            "appHoverReveal" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.app_hover_reveal = b;
                }
            }
            "newEventOn" => {
                if let Some(v) = value.as_str() {
                    values.new_event_single = v == "single";
                }
            }
            "eventTemplates" => {
                if let Ok(t) = serde_json::from_value::<Vec<crate::state::EventTemplate>>(value.clone()) {
                    values.templates = t;
                    values.templates_set = true;
                }
            }
            "defaultDuration" => {
                if let Some(n) = tolerant_u32(&value).filter(|n| (15..=480).contains(n)) {
                    values.default_duration = n;
                }
            }
            "workStart" => {
                if let Some(v) = value.as_str().filter(|v| parse_hhmm(v).is_some()) {
                    values.work_start = v.to_string();
                }
            }
            "workEnd" => {
                if let Some(v) = value.as_str().filter(|v| parse_hhmm(v).is_some()) {
                    values.work_end = v.to_string();
                }
            }
            "workShade" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.work_shade = b;
                }
            }
            "widgetCalendars" => {
                if let Some(arr) = value.as_array() {
                    values.widget_calendars = arr.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
                }
            }
            "globalQuickAdd" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.global_quick_add = b;
                }
            }
            "calendarSets" => {
                if let Some(arr) = value.as_array() {
                    values.calendar_sets = arr
                        .iter()
                        .map(|set| set.as_array().map(|ids| ids.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default())
                        .collect();
                }
            }
            "focusLog" => {
                if let Some(arr) = value.as_array() {
                    values.focus_log = arr
                        .iter()
                        .filter_map(|v| Some((v.get(0)?.as_str()?.to_string(), v.get(1)?.as_u64()? as u32)))
                        .collect();
                }
            }
            "ddayEvents" => {
                if let Some(arr) = value.as_array() {
                    values.dday_events = arr.iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
                }
            }
            "widgetBgOnly" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.widget_bg_only = b;
                }
            }
            "widgetClickThrough" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.widget_click_through = b;
                }
            }
            // 생활 캘린더 오버레이 토글(스펙 §7) — 납기·구독·생일 칩 표시.
            "lifeCalBills" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.life_cal_bills = b;
                }
            }
            "lifeCalSubs" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.life_cal_subs = b;
                }
            }
            "lifeCalBirthdays" => {
                if let Some(b) = tolerant_bool(&value) {
                    values.life_cal_birthdays = b;
                }
            }
            _ => {}
        }
    }
    // 스냅샷 버전 — 현재 스냅샷에는 버전이 없어(C-2 판정) None 고정. 스냅샷
    // 버전 경로가 생기면 Some으로 전환한다.
    values.expected_version = None;
    values
}

// ---------------------------------------------------------------------------
// Day side-by-side 열 배치 (C-2, 순수)
// ---------------------------------------------------------------------------

/// Day sbs 열(C-2) — [`sbs_columns`]의 렌더 입력. 헤더는 캘린더명·색·
/// provider 마크 텍스트(가정 A4 승인 — 3중신호 제외)를 담는다.
#[derive(Debug, Clone, PartialEq)]
pub struct SbsColRender {
    /// 열의 캘린더 — 말단 "기타" 열은 `None`(재정렬 대상이 아니다).
    pub calendar: Option<Calendar>,
    /// 열 헤더명 — 캘린더명, "기타" 열은 "기타".
    pub title: String,
    /// 헤더 색 — 캘린더 배경색(기타 열은 도메인 기본색).
    pub color: String,
    /// provider 마크 텍스트(A4) — 기타 열은 빈 문자열(원류를 알 수 없다).
    pub provider: String,
    /// 이 열에 수합된 회차(입력 순서 보존).
    pub items: Vec<OccurrenceItem>,
}

/// Day side-by-side 열 배치(C-2, 순수). `day_items`를 `event.calendar_id`로
/// 그룹핑한다. 열 순서는 레거시 `sbsOrder`(캘린더 id 문자열 배열) 우선 —
/// 목록에 실존하는 visible id만 반영하고(미실존·중복 항목 무시), 나머지는
/// ListCalendars 순서를 따른다. `visible == false` 캘린더는 열에서 제외하고,
/// 어느 열에도 속하지 못한 calendar_id의 회차는 말단 "기타" 열로 수합한다
/// (데이터 유실 방지). 캘린더 목록이 비어 있으면(시딩 전) 전체를 단일
/// "기타" 열로 수합한다.
pub fn sbs_columns(
    day_items: &[OccurrenceItem],
    calendars: &[Calendar],
    sbs_order: Option<&[String]>,
) -> Vec<SbsColRender> {
    // 열 후보 — visible 캘린더만.
    let visible: Vec<&Calendar> = calendars.iter().filter(|c| c.visible).collect();
    let mut ordered: Vec<&Calendar> = Vec::with_capacity(visible.len());
    if let Some(order) = sbs_order {
        for key in order {
            if let Some(cal) = visible.iter().copied().find(|c| c.id.to_string() == *key) {
                if !ordered.contains(&cal) {
                    ordered.push(cal);
                }
            }
        }
    }
    for cal in &visible {
        if !ordered.contains(cal) {
            ordered.push(cal);
        }
    }

    let mut cols: Vec<SbsColRender> = ordered
        .into_iter()
        .map(|cal| {
            let key = cal.id.to_string();
            SbsColRender {
                title: cal.title.clone(),
                color: cal.color.background.clone(),
                provider: cal.source.provider.as_str().to_string(),
                items: day_items
                    .iter()
                    .filter(|i| i.event.calendar_id.to_string() == key)
                    .cloned()
                    .collect(),
                calendar: Some(cal.clone()),
            }
        })
        .collect();

    // 말단 "기타" 열 — 열 목록에 없는 calendar_id의 회차 수합(입력 순서 보존).
    let known: Vec<String> = cols
        .iter()
        .filter_map(|c| c.calendar.as_ref().map(|cal| cal.id.to_string()))
        .collect();
    let rest: Vec<OccurrenceItem> = day_items
        .iter()
        .filter(|i| !known.contains(&i.event.calendar_id.to_string()))
        .cloned()
        .collect();
    if !rest.is_empty() {
        cols.push(SbsColRender {
            calendar: None,
            title: "기타".to_string(),
            color: DEFAULT_CALENDAR_BACKGROUND.to_string(),
            provider: String::new(),
            items: rest,
        });
    }
    cols
}

#[cfg(test)]
mod week_layout_tests {
    use super::*;
    use crate::state::SettingsValues;
    use application::{AccountId, CalendarId, EventId};

    fn seoul_tz() -> TzName {
        TzName::new("Asia/Seoul").expect("고정 표시 존은 유효한 IANA 이름")
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("날짜")
    }

    fn item(when: EventTime) -> OccurrenceItem {
        OccurrenceItem {
            event: application::Event::new(
                EventId::generate(),
                SourceRef::local(AccountId::generate()),
                CalendarId::generate(),
                "주 그리드 테스트",
                when.clone(),
            ),
            occurrence: application::Occurrence {
                when,
                original_date: date(2026, 9, 9),
            },
        }
    }

    fn timed(d: NaiveDate, sh: u32, sm: u32, eh: u32, em: u32) -> OccurrenceItem {
        item(
            EventTime::from_wall_clock(
                d.and_hms_opt(sh, sm, 0).expect("시각"),
                d.and_hms_opt(eh, em, 0).expect("시각"),
                seoul_tz(),
            )
            .expect("end > start"),
        )
    }

    #[test]
    fn next_up_prefers_ongoing_then_soonest_and_labels() {
        use application::chrono::{TimeZone, Utc};
        let tz = seoul_tz();
        let d = date(2026, 9, 30);
        let items = vec![
            timed(d, 9, 0, 9, 30),   // 끝남
            timed(d, 10, 0, 11, 0),  // 진행 중(10:20 기준 40분 남음)
            timed(d, 10, 15, 12, 0), // 진행 중 — 더 늦게 끝남
            timed(d, 13, 0, 14, 0),  // 예정
            item(EventTime::all_day(d, d + Duration::days(1)).unwrap()), // 종일 제외
        ];
        let now = Utc.with_ymd_and_hms(2026, 9, 30, 1, 20, 0).unwrap(); // KST 10:20
        let n = next_up(&items, now, &tz).expect("진행 중");
        assert!(n.ongoing);
        assert_eq!(n.minutes, 40, "먼저 끝나는 진행 중");
        assert_eq!(countdown_label(&n, d), "진행 중 · 40분 남음");
        // 진행 중 없음 → 가장 이른 예정.
        let later = Utc.with_ymd_and_hms(2026, 9, 30, 3, 55, 30).unwrap(); // KST 12:55:30
        let n = next_up(&items, later, &tz).unwrap();
        assert!(!n.ongoing);
        assert_eq!((n.minutes, countdown_label(&n, d)), (5, "5분 후".to_string()), "초는 올림");
        let far = vec![timed(d, 23, 0, 23, 30), timed(date(2026, 10, 1), 9, 0, 10, 0), timed(date(2026, 10, 2), 9, 5, 10, 0)];
        let morning = Utc.with_ymd_and_hms(2026, 9, 29, 23, 0, 0).unwrap(); // KST 09-30 08:00
        assert_eq!(countdown_label(&next_up(&far, morning, &tz).unwrap(), d), "오늘 23:00", "12시간 초과 = 시각");
        let n = next_up(&far[1..], morning, &tz).unwrap();
        assert_eq!(countdown_label(&n, d), "내일 09:00");
        let n = next_up(&far[2..], morning, &tz).unwrap();
        assert_eq!(countdown_label(&n, d), "10/02(금) 09:05");
        let hm = NextUp { minutes: 65, ..n.clone() };
        assert_eq!(countdown_label(&NextUp { start_local: d.and_hms_opt(9, 5, 0).unwrap(), ..hm }, d), "1시간 5분 후");
        assert!(next_up(&[], now, &tz).is_none());
    }

    /// 겹침 2건 → lane 2, lane_count 2.
    #[test]
    fn overlapping_two_events_get_two_lanes() {
        let d = date(2026, 9, 9);
        let items = vec![timed(d, 10, 0, 12, 0), timed(d, 11, 0, 13, 0)];
        let layout = week_layout(d, &items, &seoul_tz(), true);
        assert_eq!(layout.len(), 2, "timed 2건 모두 배치");
        let lanes: Vec<usize> = layout.iter().map(|r| r.lane).collect();
        assert_eq!(lanes, vec![0, 1], "겹침 2건은 lane 2개");
        assert!(layout.iter().all(|r| r.lane_count == 2));
        assert_eq!((layout[0].start_min, layout[0].duration_min), (600, 120));
        assert_eq!(layout[0].label, "10:00", "겹침 lane은 시작만(잘림 방지)");
    }

    #[test]
    fn lane_cap_folds_extra_overlaps_into_plus_n() {
        let d = date(2026, 9, 9);
        // 10:00대 5건 동시 겹침 → lane 5.
        let items = vec![
            timed(d, 10, 0, 11, 0), timed(d, 10, 0, 11, 0), timed(d, 10, 0, 11, 30),
            timed(d, 10, 30, 12, 0), timed(d, 10, 30, 11, 0),
        ];
        let raw = week_layout(d, &items, &seoul_tz(), true);
        assert_eq!(raw.iter().map(|r| r.lane_count).max(), Some(5));
        let (shown, more) = cap_week_lanes(raw, 3);
        assert_eq!(shown.len(), 2, "앞 2 lane만 표시");
        assert!(shown.iter().all(|r| r.lane < 2 && r.lane_count == 3));
        assert_eq!(more.len(), 1, "숨긴 3건은 겹치므로 +N 하나");
        assert_eq!(more[0].count, 3);
        assert_eq!((more[0].lane, more[0].lane_count), (2, 3));
        assert_eq!(more[0].start_min, 600);
        // 상한 이하 묶음은 그대로.
        let two = week_layout(d, &items[..2], &seoul_tz(), true);
        let (s2, m2) = cap_week_lanes(two.clone(), 3);
        assert_eq!(s2, two);
        assert!(m2.is_empty());
    }

    #[test]
    fn long_timed_goes_to_band() {
        let d = date(2026, 9, 9);
        assert!(is_long_timed(&timed(d, 8, 0, 22, 0)), "14시간 → 밴드");
        assert!(is_long_timed(&timed(d, 9, 0, 17, 0)), "8시간 경계 포함");
        assert!(!is_long_timed(&timed(d, 9, 0, 16, 59)));
        assert!(!is_long_timed(&item(EventTime::all_day(d, d + Duration::days(1)).unwrap())), "종일은 대상 아님");
    }

    #[test]
    fn agenda_time_label_range_and_overnight() {
        let d = date(2026, 9, 16);
        assert_eq!(agenda_time_label(&timed(d, 10, 0, 11, 30), &seoul_tz()), "10:00–11:30");
        let over = item(EventTime::from_wall_clock(d.and_hms_opt(23, 30, 0).unwrap(),
            (d + Duration::days(1)).and_hms_opt(1, 0, 0).unwrap(), seoul_tz()).unwrap());
        assert_eq!(agenda_time_label(&over, &seoul_tz()), "23:30–01:00+1");
    }

    #[test]
    fn friendly_range_formats() {
        let d = date(2026, 9, 16);
        assert_eq!(friendly_range(&timed(d, 10, 0, 11, 0), &seoul_tz()), "9월 16일 (수) · 10:00 – 11:00 · 1시간");
        assert_eq!(friendly_range(&timed(d, 10, 30, 11, 15), &seoul_tz()), "9월 16일 (수) · 10:30 – 11:15 · 45분");
        let ad = item(EventTime::all_day(date(2026, 9, 17), date(2026, 9, 20)).unwrap());
        assert_eq!(friendly_range(&ad, &seoul_tz()), "9월 17일 (목) – 9월 19일 (토) · 종일 3일");
    }

    /// 라벨 — 1시간 미만은 시작만, 이상은 범위(RSI 라운드 1).
    #[test]
    fn labels_show_range_for_hour_or_longer() {
        let d = date(2026, 9, 9);
        let items = vec![timed(d, 9, 0, 9, 30), timed(d, 13, 0, 14, 30)];
        let l = week_layout(d, &items, &seoul_tz(), true);
        assert_eq!(l[0].label, "09:00");
        assert_eq!(l[1].label, "13:00 – 14:30");
        let l = week_layout(d, &items[1..], &seoul_tz(), false);
        assert_eq!(l[0].label, "오후 1:00 – 오후 2:30");
    }

    #[test]
    fn tasks_sorted_open_due_title() {
        use application::{AccountId, TaskId};
        use domain::task::{TaskOrigin, TaskStatus};
        let mk = |t: &str, due: Option<NaiveDate>, done: bool| application::Task {
            id: TaskId::generate(),
            title: t.to_string(),
            notes: None,
            status: if done { TaskStatus::Completed } else { TaskStatus::NeedsAction },
            due,
            completed_at: None,
            origin: TaskOrigin::Local(AccountId::generate()),
            tasklist: None,
            position: None,
            revision: domain::revision::Revision::Unversioned,
            in_progress: false,
            parent: None,
        };
        let mut v = vec![
            mk("나", None, false), mk("완료", Some(date(2026, 1, 1)), true),
            mk("가2", Some(date(2026, 9, 18)), false), mk("가1", Some(date(2026, 9, 18)), false),
            mk("빠름", Some(date(2026, 9, 1)), false),
        ];
        sort_tasks(&mut v);
        let t: Vec<&str> = v.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(t, ["빠름", "가1", "가2", "나", "완료"]);
    }

    /// 연속(비겹침) 2건 → lane 1 — 첫 이벤트 끝에 두 번째가 이어진다.
    #[test]
    fn consecutive_two_events_share_one_lane() {
        let d = date(2026, 9, 9);
        let items = vec![timed(d, 9, 0, 10, 0), timed(d, 10, 0, 11, 0)];
        let layout = week_layout(d, &items, &seoul_tz(), true);
        assert_eq!(layout.len(), 2);
        assert!(layout.iter().all(|r| r.lane == 0 && r.lane_count == 1), "연속은 lane 1");
    }

    /// 종일(자정을 넘기는 다일 종일 포함)은 시간 그리드에서 제외되고,
    /// 자정을 넘긴 timed는 두 번째 열에서 0분부터 클리핑된다(EC-AD-06).
    #[test]
    fn allday_excluded_and_midnight_crossing_timed_clipped() {
        let tz = seoul_tz();
        let d = date(2026, 9, 9);
        let allday = item(
            EventTime::all_day(d, d + Duration::days(2)).expect("2일 종일"),
        );
        // 9/9 23:00 → 9/10 01:00 — 심야 timed.
        let overnight = item(
            EventTime::from_wall_clock(
                d.and_hms_opt(23, 0, 0).expect("시각"),
                (d + Duration::days(1)).and_hms_opt(1, 0, 0).expect("시각"),
                tz.clone(),
            )
            .expect("심야 구간은 end > start"),
        );
        let first_day = week_layout(d, &[allday.clone(), overnight.clone()], &tz, true);
        assert_eq!(first_day.len(), 1, "종일은 시간 그리드에서 제외");
        assert_eq!((first_day[0].start_min, first_day[0].duration_min), (1380, 60));
        // 두 번째 열(9/10) — 같은 회차가 0분부터 60분으로 클리핑된다.
        let next = d + Duration::days(1);
        let second_day = week_layout(next, &[allday, overnight], &tz, true);
        assert_eq!(second_day.len(), 1);
        assert_eq!((second_day[0].start_min, second_day[0].duration_min), (0, 60));
    }

    /// U1 — 월 그리드 일요일 시작 42셀. 2026-09-01은 화요일.
    #[test]
    fn month_grid_starts_sunday_42_cells() {
        let tz = seoul_tz();
        let grid = month_grid(date(2026, 9, 15), &tz, false);
        assert_eq!(grid.len(), 42);
        assert_eq!(grid[0].date, date(2026, 8, 30), "9월 그리드 시작 = 직전 일요일");
        assert_eq!(grid[41].date, date(2026, 10, 10));
        assert!(!grid[0].in_month);
        assert!(grid[2].in_month, "9/1은 3번째 셀(일·월 col 이후)");
        for (i, cell) in grid.iter().enumerate() {
            // 열 정렬 불변식 — 0열·7열 간격이 전부 일요일.
            if i % 7 == 0 {
                assert_eq!(cell.date.weekday().to_string(), "Sun", "{i}번째 셀");
            }
        }
    }

    /// U1 — 경계월 3건(그리드 시작 정렬·in_month·끝 셀).
    #[test]
    fn month_grid_boundary_months() {
        let tz = seoul_tz();
        // 2026-02-01은 일요일 — 그리드 시작 = 당일, in_month 첫 셀 true.
        let feb = month_grid(date(2026, 2, 17), &tz, false);
        assert_eq!(feb[0].date, date(2026, 2, 1));
        assert!(feb[0].in_month);
        assert_eq!(feb[41].date, date(2026, 3, 14));
        // 2026-08-01은 토요일 — 시작 7/26, 8월 마지막(31일)은 36번째 셀.
        let aug = month_grid(date(2026, 8, 10), &tz, false);
        assert_eq!(aug[0].date, date(2026, 7, 26));
        assert_eq!(aug[41].date, date(2026, 9, 5));
        assert!(aug[36].in_month && !aug[37].in_month, "8/31은 37번째(0-based 36) 셀까지");
        // 2026-12-01은 화요일 — 그리드가 다음 해 1월까지(연 경계).
        let dec = month_grid(date(2026, 12, 25), &tz, false);
        assert_eq!(dec[0].date, date(2026, 11, 29));
        assert_eq!(dec[41].date, date(2027, 1, 9));
        assert!(!dec[41].in_month && dec[41].date.year() == 2027);
    }

    /// U1 개정 — 창 계약: Month도 weekMon 회전 정렬부터 42일, Week는 weekMon.
    #[test]
    fn window_for_month_grid_aligned_and_week_mon() {
        let tz = seoul_tz();
        let midnight = |d: NaiveDate| tz.resolve_wall_clock(d.and_hms_opt(0, 0, 0).expect("자정"));
        // 9월 week_mon=true: 월요일 시작 8/31 + 마지막 셀(10/11) 다음 날 배타적 끝.
        let m = window_for(ViewKind::Month, date(2026, 9, 15), true, &tz);
        assert_eq!(m.start, midnight(date(2026, 8, 31)));
        assert_eq!(m.end, midnight(date(2026, 10, 12)));
        // week_mon=false: 일요일 시작 8/30 + 마지막 셀(10/10) 다음 날 끝.
        let s = window_for(ViewKind::Month, date(2026, 9, 15), false, &tz);
        assert_eq!(s.start, midnight(date(2026, 8, 30)));
        assert_eq!(s.end, midnight(date(2026, 10, 11)));
        // 이전 산출(1일 시작) 결핍 회귀 핀 — 8/30..9/1이 커버된다.
        assert!(m.start < midnight(date(2026, 9, 1)));
        // Week — 2026-09-09(수): weekMon=true → 9/7(월), false → 9/6(일).
        let wed = date(2026, 9, 9);
        assert_eq!(window_for(ViewKind::Week, wed, true, &tz).start, midnight(date(2026, 9, 7)));
        assert_eq!(window_for(ViewKind::Week, wed, false, &tz).start, midnight(date(2026, 9, 6)));
        // Day·Agenda 불변(보존 5) — 1일 창.
        assert_eq!(window_for(ViewKind::Day, wed, false, &tz).start, midnight(wed));
        // 연 뷰 — 1/1부터 이듬해 1/1까지.
        let y = window_for(ViewKind::Year, wed, true, &tz);
        assert_eq!((y.start, y.end), (midnight(date(2026, 1, 1)), midnight(date(2027, 1, 1))));
        assert_eq!(shift_anchor(ViewKind::Year, wed, -1), date(2025, 9, 9));
        assert_eq!((heat_level(0), heat_level(1), heat_level(2), heat_level(4), heat_level(9)), (0, 1, 2, 3, 4));
        assert_eq!(view_title(ViewKind::Year, wed), "2026년");
        let ym = year_months(wed, &tz, true);
        assert_eq!(ym.len(), 12);
        assert!(ym.iter().all(|(f, g)| g.len() == 42 && g.iter().any(|c| c.date == *f && c.in_month)));
        assert_eq!(window_for(ViewKind::Day, wed, false, &tz).end, midnight(date(2026, 9, 10)));
    }

    /// U1 — week_row_segments: 3일 구간·주 경계 분할·앞 클리핑·단일일 제외.
    #[test]
    fn week_row_segments_three_day_and_week_boundary() {
        let tz = seoul_tz();
        let grid_start = date(2026, 8, 30); // 9월 그리드(일요일 시작)
        fn all_day(title: &str, start: NaiveDate, end_excl: NaiveDate) -> OccurrenceItem {
            let when = EventTime::all_day(start, end_excl).expect("종일 범위는 유효");
            OccurrenceItem {
                event: Event::new(
                    EventId::generate(),
                    application::SourceRef::local(AccountId::generate()),
                    CalendarId::generate(),
                    title,
                    when.clone(),
                ),
                occurrence: Occurrence { when, original_date: start },
            }
        }
        let items = vec![
            // 3일 종일 9/9(수)~9/11(금) — 행1 3~5열, 양쪽 cap.
            all_day("3일", date(2026, 9, 9), date(2026, 9, 12)),
            // 주 경계 9/12(토)~9/13(일) — 행1 끝(6열, cap-end 없음) + 행2 시작(0열, cap-start 없음).
            all_day("주경계", date(2026, 9, 12), date(2026, 9, 14)),
            // 그리드 앞 클리핑 8/29~8/31 — 8/30~8/31만(행0 0~1열, continues_before).
            all_day("앞클립", date(2026, 8, 29), date(2026, 9, 1)),
            // 단일일 — 바 아님(셀 칩 몫).
            all_day("단일", date(2026, 9, 9), date(2026, 9, 10)),
        ];
        let segs = week_row_segments(&items, grid_start, &tz);
        assert_eq!(segs.len(), 4, "3일 1 + 주경계 2 + 앞클립 1 (단일일 제외)");
        let title = |i: usize| segs[i].item.event.title.clone();
        // 3일 — 행1(9/6~), 3~5열, 양쪽 cap 있음.
        assert_eq!(title(0), "3일");
        assert_eq!((segs[0].row, segs[0].start_col, segs[0].end_col), (1, 3, 5));
        assert!(!segs[0].continues_before && !segs[0].continues_after);
        // 주경계 전반 — 행1 6열, 다음 주 연속(cap-end 없음).
        assert_eq!((segs[1].row, segs[1].start_col, segs[1].end_col), (1, 6, 6));
        assert!(!segs[1].continues_before && segs[1].continues_after);
        // 주경계 후반 — 행2 0열, 앞 연속(cap-start 없음).
        assert_eq!((segs[2].row, segs[2].start_col, segs[2].end_col), (2, 0, 0));
        assert!(segs[2].continues_before && !segs[2].continues_after);
        // 앞클립 — 행0 0~1열, 그리드 시작 전으로 이어짐.
        assert_eq!((segs[3].row, segs[3].start_col, segs[3].end_col), (0, 0, 1));
        assert!(segs[3].continues_before && !segs[3].continues_after);
    }

    fn ad(title: &str, start: NaiveDate, end_excl: NaiveDate) -> OccurrenceItem {
        let when = EventTime::all_day(start, end_excl).expect("종일 범위는 유효");
        OccurrenceItem {
            event: Event::new(
                EventId::generate(),
                application::SourceRef::local(AccountId::generate()),
                CalendarId::generate(),
                title,
                when.clone(),
            ),
            occurrence: Occurrence { when, original_date: start },
        }
    }

    /// 겹치지 않는 바는 lane을 공유하고, 칩은 바 아래 빈 lane으로 간다.
    #[test]
    fn month_layout_packs_bars_and_chips_into_shared_lanes() {
        let tz = seoul_tz();
        let gs = date(2026, 8, 30);
        let items = vec![
            ad("A", date(2026, 9, 6), date(2026, 9, 8)),  // 행1 0~1열
            ad("B", date(2026, 9, 9), date(2026, 9, 11)), // 행1 3~4열 — A와 비겹침
            ad("칩", date(2026, 9, 6), date(2026, 9, 7)), // 행1 0열 단일일
        ];
        let rows = month_row_layouts(&items, gs, &tz, MONTH_VISIBLE_LANES);
        let r = &rows[1];
        let lane = |t: &str| r.visible.iter().find(|p| p.item.event.title == t).unwrap().lane;
        assert_eq!(lane("A"), 0);
        assert_eq!(lane("B"), 0, "비겹침 바는 같은 lane");
        assert_eq!(lane("칩"), 1, "칩은 바 아래");
        assert_eq!(r.lanes_used, 2);
        assert!(r.hidden.iter().all(|&n| n == 0));
        assert!(rows[0].visible.is_empty() && rows[0].lanes_used == 0);
    }

    /// 넘침: 한 열 5건 → 3건 보임 + "+2", 넘침 없는 열의 4번째 lane은 보임.
    #[test]
    fn month_layout_overflow_reserves_last_lane_for_more() {
        let tz = seoul_tz();
        let gs = date(2026, 8, 30);
        let d = date(2026, 9, 7); // 행1 1열
        let mut items: Vec<_> = (0..5).map(|i| ad(&format!("c{i}"), d, date(2026, 9, 8))).collect();
        // 3열에 정확히 4건 — 전부 보여야 한다.
        let d3 = date(2026, 9, 9);
        items.extend((0..4).map(|i| ad(&format!("k{i}"), d3, date(2026, 9, 10))));
        let rows = month_row_layouts(&items, gs, &tz, 4);
        let r = &rows[1];
        assert_eq!(r.hidden[1], 2, "5건 중 3건 보임");
        assert_eq!(r.visible.iter().filter(|p| p.start_col == 1).count(), 3);
        assert_eq!(r.hidden[3], 0);
        assert_eq!(r.visible.iter().filter(|p| p.start_col == 3).count(), 4);
        // "+N" lane(3)과 보이는 항목의 충돌 없음.
        for c in 0..7 {
            if r.hidden[c] > 0 {
                assert!(!r.visible.iter().any(|p| p.lane == 3 && (p.start_col..=p.end_col).contains(&c)));
            }
        }
        assert_eq!(r.lanes_used, 4);
    }

    /// 넘침 열을 덮는 4번째 lane 바는 전체 숨김(부분 표시로 +N과 충돌 금지).
    #[test]
    fn month_layout_hides_last_lane_bar_crossing_overflow_column() {
        let tz = seoul_tz();
        let gs = date(2026, 8, 30);
        let mut items: Vec<_> = (0..3)
            .map(|i| ad(&format!("bar{i}"), date(2026, 9, 6), date(2026, 9, 13)))
            .collect(); // 행1 전체 3 lane
        items.push(ad("wide", date(2026, 9, 6), date(2026, 9, 9))); // lane 3, 0~2열
        items.push(ad("deep", date(2026, 9, 8), date(2026, 9, 9))); // lane 4, 2열
        let rows = month_row_layouts(&items, gs, &tz, 4);
        let r = &rows[1];
        assert!(r.visible.iter().all(|p| p.item.event.title != "wide"));
        assert_eq!(r.hidden[0], 1);
        assert_eq!(r.hidden[2], 2);
        assert_eq!(r.hidden[3], 0);
    }

    /// U1 — single_day_buckets: 단일일만 버킷, 다일은 제외(바 몫).
    #[test]
    fn single_day_buckets_excludes_multi_day() {
        let tz = seoul_tz();
        fn all_day(start: NaiveDate, end_excl: NaiveDate) -> OccurrenceItem {
            let when = EventTime::all_day(start, end_excl).expect("종일 범위는 유효");
            OccurrenceItem {
                event: Event::new(
                    EventId::generate(),
                    application::SourceRef::local(AccountId::generate()),
                    CalendarId::generate(),
                    "t",
                    when.clone(),
                ),
                occurrence: Occurrence { when, original_date: start },
            }
        }
        let items = vec![
            all_day(date(2026, 9, 9), date(2026, 9, 10)),
            all_day(date(2026, 9, 9), date(2026, 9, 12)),
        ];
        let buckets = single_day_buckets(&items, &tz);
        assert_eq!(buckets.len(), 1, "9/9 버킷만");
        assert_eq!(buckets[&date(2026, 9, 9)].len(), 1, "다일 회차는 칩에 없다");
    }

    /// 일정색 = 일정 자체 색 > 캘린더 색 > 기본색, 숨긴 캘린더 일정 제외.
    #[test]
    fn event_color_falls_back_to_calendar_and_hidden_calendars_drop() {
        let tz = seoul_tz();
        let _ = &tz;
        let mk_cal = |bg: &str, visible: bool| Calendar {
            id: CalendarId::generate(),
            source: application::SourceRef::local(AccountId::generate()),
            title: "c".into(),
            color: application::CalendarColor::new(bg, None).unwrap(),
            visible,
        };
        let shown = mk_cal("#3F51B5", true);
        let hidden = mk_cal("#E67C73", false);
        let item = |cal: CalendarId| {
            let when = EventTime::all_day(date(2026, 9, 1), date(2026, 9, 2)).unwrap();
            OccurrenceItem {
                event: Event::new(EventId::generate(), application::SourceRef::local(AccountId::generate()), cal, "e", when.clone()),
                occurrence: Occurrence { when, original_date: date(2026, 9, 1) },
            }
        };
        let cals = vec![shown.clone(), hidden.clone()];
        let a = item(shown.id);
        assert_eq!(event_color(&a.event, &cals), "#3F51B5", "캘린더 색");
        let mut own = item(shown.id);
        own.event.color = Some(EventColor::Hex("#123456".into()));
        assert_eq!(event_color(&own.event, &cals), "#123456", "일정 자체 색 우선");
        let orphan = item(CalendarId::generate());
        assert_eq!(event_color(&orphan.event, &cals), DEFAULT_CALENDAR_BACKGROUND);
        let kept = filter_visible_calendars(vec![a.clone(), item(hidden.id)], &cals);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].event.calendar_id, shown.id);
        assert_eq!(filter_visible_calendars(vec![a], &[]).len(), 1, "목록 로딩 전 통과");
    }

    /// U3 — density_counts·calendar_counts(색상 필터는
    /// `filter_by_category는_다중선택과_미배정을_처리한다`로 대체).
    #[test]
    fn sidebar_density_counts_and_calendar_counts() {
        let tz = seoul_tz();
        fn allday(title: &str, day: u32) -> OccurrenceItem {
            let when =
                EventTime::all_day(date(2026, 9, day), date(2026, 9, day + 1)).expect("1일 종일");
            OccurrenceItem {
                event: Event::new(
                    EventId::generate(),
                    application::SourceRef::local(AccountId::generate()),
                    CalendarId::generate(),
                    title,
                    when.clone(),
                ),
                occurrence: Occurrence { when, original_date: date(2026, 9, day) },
            }
        }
        // 밀도 — 날짜별 개수.
        let items = vec![allday("a", 9), allday("b", 9), allday("c", 10)];
        let density = density_counts(&items, &tz);
        assert_eq!(density.get(&date(2026, 9, 9)), Some(&2));
        assert_eq!(density.get(&date(2026, 9, 10)), Some(&1));
        assert!(!density.contains_key(&date(2026, 9, 11)));

        // 캘린더 카운트.
        let cal_a = CalendarId::generate();
        let cal_b = CalendarId::generate();
        let mk = |cal: CalendarId, day: u32| {
            let mut i = allday("t", day);
            i.event.calendar_id = cal;
            i
        };
        let items = vec![mk(cal_a, 9), mk(cal_a, 10), mk(cal_b, 9)];
        let counts = calendar_counts(&items);
        assert_eq!(counts.get(&cal_a.to_string()), Some(&2));
        assert_eq!(counts.get(&cal_b.to_string()), Some(&1));
    }

    /// 카테고리 필터 — 빈 집합 전체 통과, 비었지 않은 집합에서 미배정 제외,
    /// 목록에 없는(죽은) id 추가는 결과를 늘리지 않는다.
    #[test]
    fn filter_by_category는_다중선택과_미배정을_처리한다() {
        fn cat_item(title: &str, day: u32, cat: Option<application::CategoryId>) -> OccurrenceItem {
            let when =
                EventTime::all_day(date(2026, 9, day), date(2026, 9, day + 1)).expect("1일 종일");
            let mut i = OccurrenceItem {
                event: Event::new(
                    EventId::generate(),
                    application::SourceRef::local(AccountId::generate()),
                    CalendarId::generate(),
                    title,
                    when.clone(),
                ),
                occurrence: Occurrence { when, original_date: date(2026, 9, day) },
            };
            i.event.category_id = cat;
            i
        }
        let items = vec![
            cat_item("배정-a", 9, Some(application::CategoryId::generate())),
            cat_item("배정-b", 10, Some(application::CategoryId::generate())),
            cat_item("미배정", 11, None),
        ];

        // 빈 집합 — 전체 통과.
        let mut set = std::collections::HashSet::new();
        assert_eq!(filter_by_category(items.clone(), &set).len(), 3, "빈 집합 전체 통과");

        // a만 선택 — b·미배정은 제외.
        let a = items[0].event.category_id.expect("첫 일정은 배정됨");
        set.insert(a);
        let filtered = filter_by_category(items.clone(), &set);
        assert_eq!(filtered.len(), 1, "미배정·미선택 카테고리는 제외");
        assert_eq!(filtered[0].event.category_id, Some(a));

        // 다중 선택 — a·b 둘 다 통과.
        let b = items[1].event.category_id.expect("둘째 일정은 배정됨");
        set.insert(b);
        let both = filter_by_category(items.clone(), &set);
        assert_eq!(both.len(), 2, "다중 선택은 합집합");
        assert!(both.iter().all(|i| i.event.category_id != None), "미배정은 여전히 제외");

        // 없는 id를 추가 선택해도 결과는 늘지 않는다.
        set.insert(application::CategoryId::generate());
        assert_eq!(filter_by_category(items, &set).len(), 2, "죽은 id 무해");
    }

    /// 카테고리 조회(렌더 3곳 공용 헬퍼) — 배정은 매칭, 미배정(`None`)과
    /// 목록에 없는 id(삭제된 카테고리)는 폴백(None → 기존 색 점).
    #[test]
    fn category_of는_매칭과_미배정을_처리한다() {
        let a = application::Category::new(
            application::CategoryId::generate(),
            "A",
            "tag",
            "#111111",
        );
        let cats = vec![a.clone()];
        assert!(category_of(&cats, Some(a.id)).is_some());
        assert!(category_of(&cats, None).is_none());
        assert!(
            category_of(&cats, Some(application::CategoryId::generate())).is_none(),
            "죽은 id → 폴백(기존 점)"
        );
    }

    /// 팔레트 명령 필터(계획 command-palette Task 1) — 빈 쿼리 전체·
    /// 한글/영문 alias 부분일치.
    #[test]
    fn palette_commands는_대소문자무시_부분일치로_필터한다() {
        assert_eq!(palette_commands("").len(), 32, "빈 쿼리 = 전체 명령");
        assert_eq!(palette_commands("주간"), vec![PaletteCommand::ViewWeek, PaletteCommand::WeeklyReport]);
        assert_eq!(palette_commands("업무일지"), vec![PaletteCommand::DailyNote]);
        assert_eq!(
            palette_commands("테마"),
            vec![PaletteCommand::ThemeKlic, PaletteCommand::ThemeDefault, PaletteCommand::ThemeToss, PaletteCommand::ThemeNotion]
        );
        assert_eq!(palette_commands("csv"), vec![PaletteCommand::ExportCsv]);
        // 묶음은 연속(섹션 머리가 한 번씩만).
        let groups: Vec<&str> = palette_commands("").iter().map(palette_command_group).collect();
        let mut seen: Vec<&str> = Vec::new();
        for g in &groups {
            if seen.last() != Some(g) {
                assert!(!seen.contains(g), "묶음 {g}이 흩어짐");
                seen.push(g);
            }
        }
        assert!(palette_commands("집중").contains(&PaletteCommand::Focus25));
        assert!(palette_commands("인쇄").contains(&PaletteCommand::ExportMonthHtml));
        assert!(palette_commands("설정").contains(&PaletteCommand::OpenSettings));
        assert!(palette_commands("sidebar").contains(&PaletteCommand::ToggleSidebar));
        assert!(palette_commands("TODAY").contains(&PaletteCommand::GoToday), "대소문자 무시");
        assert!(palette_commands("ㅇ없는명령zz").is_empty());
    }

    /// 타임블로킹 시각 산출(계획 Task 1) — 30분 스냅 내림·경계 클램프.
    #[test]
    fn minute_at_fraction은_30분_스냅으로_내림한다() {
        assert_eq!(minute_at_fraction(0.0, 30), 0);
        assert_eq!(minute_at_fraction(0.26, 30), 360, "0.26×1440=374.4 → 360");
        assert_eq!(minute_at_fraction(1.0, 30), 1410, "상단 클램프(마지막 슬롯)");
        assert_eq!(minute_at_fraction(0.5, 60), 720);
        assert_eq!(minute_at_fraction(-0.2, 30), 0, "음수 클램프");
    }

    /// 자연어 파싱(계획 natural-input Task 1) — 대표 시나리오·폴백.
    #[test]
    fn natural_repeat_tokens() {
        use crate::state::RepeatChoice as C;
        let today = NaiveDate::from_ymd_opt(2026, 9, 30).unwrap();
        let d = |m, dd| NaiveDate::from_ymd_opt(2026, m, dd).unwrap();
        assert_eq!(split_repeat_tokens("매주 월요일 10시 스탠드업", today), ("월요일 10시 스탠드업".into(), C::Weekly, None));
        assert_eq!(split_repeat_tokens("매주 월요일 10시 스탠드업 12월까지", today), ("월요일 10시 스탠드업".into(), C::Weekly, Some(d(12, 31))));
        assert_eq!(split_repeat_tokens("평일 9시 출근 체크 12월 18일까지", today), ("9시 출근 체크".into(), C::Weekdays, Some(d(12, 18))));
        assert_eq!(split_repeat_tokens("매일 운동 10/31까지", today).1, C::Daily);
        assert_eq!(split_repeat_tokens("매일 운동 10/31까지", today).2, Some(d(10, 31)));
        assert_eq!(split_repeat_tokens("every week 1:1", today), ("1:1".into(), C::Weekly, None));
        assert_eq!(split_repeat_tokens("매년 3월 5일 결혼기념일", today).1, C::Yearly);
        assert_eq!(
            split_repeat_tokens("매월 가계부 3월까지", today).2,
            Some(NaiveDate::from_ymd_opt(2027, 3, 31).unwrap()),
            "지난 달은 내년"
        );
        // 반복어 없으면 원문 그대로(종료일도 해석 안 함).
        assert_eq!(split_repeat_tokens("내일 회의 12월까지", today), ("내일 회의 12월까지".into(), C::None, None));
        assert_eq!(split_repeat_tokens("매주 회고 2027-03까지", today).2, Some(NaiveDate::from_ymd_opt(2027, 3, 31).unwrap()));
        assert_eq!(split_repeat_tokens("매주 회고 2026년 9월 1일까지", today).2, Some(d(9, 1)), "연도 명시 과거는 그대로");
    }

    #[test]
    fn natural_input_대표_시나리오() {
        let today = date(2026, 9, 9); // 수요일.
        // 내일 오후 3시 치과 → 9/10 15:00~16:00, 제목 "치과".
        let r = parse_natural_input("내일 오후 3시 치과", today).unwrap();
        assert_eq!(r.date, date(2026, 9, 10));
        assert_eq!((r.start_min, r.end_min), (15 * 60, 16 * 60));
        assert_eq!(r.title, "치과");

        // 10/12 종일 휴가 → 종일 플래그 + 제목.
        let r = parse_natural_input("10/12 종일 휴가", today).unwrap();
        assert_eq!(r.date, date(2026, 10, 12));
        assert!(r.all_day);
        assert_eq!(r.title, "휴가");

        // 금 2시 반 카페 → 다음 금요일(9/11) 14:30.
        let r = parse_natural_input("금 2시 반 카페", today).unwrap();
        assert_eq!(r.date, date(2026, 9, 11));
        assert_eq!(r.start_min, 14 * 60 + 30);

        // 종료 조합 — "오후 2시 ~5시 회의".
        let r = parse_natural_input("오후 2시 ~5시 회의", today).unwrap();
        assert_eq!((r.start_min, r.end_min), (14 * 60, 17 * 60));

        // 길이 — "내일 10시 2시간 반 작업".
        let r = parse_natural_input("내일 10시 2시간 반 작업", today).unwrap();
        assert_eq!(r.start_min, 10 * 60);
        assert_eq!(r.end_min, 10 * 60 + 150);

        // 오전 12시 = 0시.
        let r = parse_natural_input("오전 12시 데드라인", today).unwrap();
        assert_eq!(r.start_min, 0);

        // 토큰 없음 → None(검색 쿼리 폴백).
        assert!(parse_natural_input("회의", today).is_none());
        assert!(parse_natural_input("", today).is_none());

        // 시각만 → 오늘 9시 기본 아님 — 표기 시각 우선, 날짜는 오늘.
        let r = parse_natural_input("15:30 점심", today).unwrap();
        assert_eq!(r.date, today);
        assert_eq!(r.start_min, 15 * 60 + 30);
        assert_eq!(r.title, "점심");
    }

    #[test]
    fn natural_input_요일과_연도_넘김() {
        let today = date(2026, 9, 9); // 수요일.
        // 수요일 표기 → 오늘 제외 다음 주(9/16).
        let r = parse_natural_input("수요일 회의", today).unwrap();
        assert_eq!(r.date, date(2026, 9, 16));
        // 과거월 표기 → 내년(12/25 → 2026은 아직 미래라 그대로).
        let r = parse_natural_input("12월 25일 크리스마스", today).unwrap();
        assert_eq!(r.date, date(2026, 12, 25));
        let r = parse_natural_input("1월 5일 새해 계획", today).unwrap();
        assert_eq!(r.date, date(2027, 1, 5), "1월은 과거월 — 내년");
    }

    /// `chip_tint` — 유효 hex 산출·무효값 폴백(기본 accent 단일 출처)·
    /// 멀티바이트 입력 패닉 없음(적대검토 #4 회귀 핀).
    #[test]
    fn chip_tint_pins_fallback_and_multibyte() {
        // #5AB98B: 흰색 85% 혼합 → #E6F5EE, 62% 톤 → #387356.
        assert_eq!(chip_tint("#5AB98B"), ("#E6F5EE".to_string(), "#387356".to_string()));
        // 무효 hex → 기본 accent(#2E6BFF) 기준: #E0E9FF / #1D429E.
        assert_eq!(chip_tint("garbage"), ("#E0E9FF".to_string(), "#1D429E".to_string()));
        assert_eq!(chip_tint(""), ("#E0E9FF".to_string(), "#1D429E".to_string()));
        // 멀티바이트 6바이트 — 예전 구현은 &s[0..2] 슬라이스로 panic했다.
        assert_eq!(chip_tint("가나"), ("#E0E9FF".to_string(), "#1D429E".to_string()));
        // 채널 일부만 유효한 형태도 전체 폴백(all-or-nothing).
        assert_eq!(chip_tint("#ZZ6BFF"), ("#E0E9FF".to_string(), "#1D429E".to_string()));
    }

    /// `week_start_on` — 월요일 시작(기본)과 일요일 시작 전환. 2026-09-06은
    /// 일요일이다.
    #[test]
    fn week_start_on_switches_monday_sunday() {
        let sunday = date(2026, 9, 6);
        assert_eq!(week_start_on(sunday, true), date(2026, 8, 31), "weekMon=true는 월요일");
        assert_eq!(week_start_on(sunday, false), sunday, "weekMon=false는 일요일");
        let wednesday = date(2026, 9, 9);
        assert_eq!(week_start_on(wednesday, true), date(2026, 9, 7));
        assert_eq!(week_start_on(wednesday, false), date(2026, 9, 6));
        // 기존 week_start는 불변 — 월요일 고정(월 그리드·LoadRange 창 계약).
        assert_eq!(week_start(wednesday), date(2026, 9, 7));
    }

    /// `settings_from_snapshot` — 전체·부분·미존재(None)·타입 불일치·미소비 키.
    #[test]
    fn settings_from_snapshot_parses_and_keeps_defaults() {
        use serde_json::json;
        let full = settings_from_snapshot(vec![
            ("weekMon".to_string(), Some(json!(false))),
            ("t24".to_string(), Some(json!(false))),
            ("overlapThreshold".to_string(), Some(json!(96))),
            ("theme".to_string(), Some(json!("dark"))),
            ("accent".to_string(), Some(json!("#3366CC"))),
            ("designTheme".to_string(), Some(json!("toss"))),
        ]);
        assert!(!full.week_mon && !full.t24);
        assert_eq!(full.overlap_threshold, 96);
        assert_eq!(full.theme, "dark");
        assert_eq!(full.accent, "#3366CC");
        assert_eq!(full.design_theme, "toss");
        // 모듈 토글 키(계획 v1.1) — 관용 불리언.
        let mods = settings_from_snapshot(vec![
            ("modulePalette".to_string(), Some(json!(false))),
            ("moduleBlocking".to_string(), Some(json!(0))),
        ]);
        assert!(!mods.palette_enabled, "기본 true에서 false로");
        assert!(!mods.blocking_enabled, "관용 불리언(0)도 false로");

        // 부분 스냅샷 — 없는 키는 기본값 유지, 미존재(None)·타입 불일치 무시.
        let partial = settings_from_snapshot(vec![
            ("weekMon".to_string(), None),
            ("t24".to_string(), Some(json!(1))),
            ("overlapThreshold".to_string(), Some(json!("84"))),
            ("theme".to_string(), Some(json!("dark"))),
        ]);
        assert_eq!(partial, SettingsValues { week_mon: true, t24: true, overlap_threshold: 84, theme: "dark".to_string(), accent: "theme".to_string(), color_theme: String::new(), font: String::new(), radius: String::new(), month_weeks: 6, hour_height: 42, design_theme: "klic".to_string(), sbs_order: None, alerts_enabled: true, alert_sound: "default".to_string(), default_alert_min: 10, dnd_enabled: false, dnd_start: "22:00".to_string(), dnd_end: "08:00".to_string(), all_day_alert: true, widget_order: String::new(), widget_collapsed: false, widget_hidden: false, show_weekend: true, show_declined: false, show_week_num: false, expected_version: None, ui_zoom: 1.0, palette_enabled: true, blocking_enabled: true, insights_enabled: true, show_lunar: false, show_solar_terms: false, show_holidays_kr: true, widget_opacity: 0.9, widget_hover_opacity: 1.0, widget_on_top: false, widget_click_through: false, widget_bg_only: true, app_opacity: 1.0, app_bg_only: true, app_hover_reveal: true, dday_events: vec![], focus_log: vec![], calendar_sets: vec![], global_quick_add: true, widget_calendars: vec![], default_duration: 60, templates: vec![], templates_set: false, new_event_single: false, work_start: "09:00".into(), work_end: "18:00".into(), work_shade: true, secondary_tz: String::new(), life_cal_bills: true, life_cal_subs: true, life_cal_birthdays: true });

        // 빈 스냅샷 — 전부 기본값.
        assert_eq!(settings_from_snapshot(vec![]), SettingsValues::default());
    }

    /// `settings_from_snapshot` sbsOrder(C-2) — 문자열 배열은 파싱하고,
    /// 비문자열 원소·배열 아닌 값은 형식 불일치로 기본(None)을 유지한다.
    #[test]
    fn settings_from_snapshot_parses_sbs_order() {
        use serde_json::json;
        let ok = settings_from_snapshot(vec![(
            "sbsOrder".to_string(),
            Some(json!(["01ARZ3NDEKTSV4RRFFQ69G5FAV", "01ARZ3NDEKTSV4RRFFQ69G5FBV"])),
        )]);
        assert_eq!(
            ok.sbs_order,
            Some(vec![
                "01ARZ3NDEKTSV4RRFFQ69G5FAV".to_string(),
                "01ARZ3NDEKTSV4RRFFQ69G5FBV".to_string()
            ])
        );

        // 형식 불일치 — 숫자 원소 섞임·문자열 단일값은 None 유지.
        let bad_elem = settings_from_snapshot(vec![(
            "sbsOrder".to_string(),
            Some(json!(["01ARZ3NDEKTSV4RRFFQ69G5FAV", 2])),
        )]);
        assert_eq!(bad_elem.sbs_order, None, "비문자열 원소는 형식 불일치");
        let not_array = settings_from_snapshot(vec![(
            "sbsOrder".to_string(),
            Some(json!("01ARZ3NDEKTSV4RRFFQ69G5FAV")),
        )]);
        assert_eq!(not_array.sbs_order, None, "배열이 아니면 형식 불일치");
        let absent = settings_from_snapshot(vec![("sbsOrder".to_string(), None)]);
        assert_eq!(absent.sbs_order, None, "미존재(None)는 기본 유지");
    }

    /// `settings_from_snapshot` C-3 확장 키 — 레거시 29키 화이트리스트 명칭
    /// 그대로이며, 관용 스칼라 부호화(문자열 숫자·0/1 숫자·문자열 불리언)도
    /// 받는다(C-1 리뷰 LOW 반영). `expected_version`은 스냅샷 버전 경로 부재
    /// 로 None 고정(C-2 판정 준용).
    #[test]
    fn settings_from_snapshot_parses_c3_keys_tolerantly() {
        use serde_json::json;
        let v = settings_from_snapshot(vec![
            ("alertsEnabled".to_string(), Some(json!(0))),
            ("alertSound".to_string(), Some(json!("chime"))),
            ("defaultAlertMin".to_string(), Some(json!("30"))),
            ("dndEnabled".to_string(), Some(json!(true))),
            ("dndStart".to_string(), Some(json!("22:00"))),
            ("dndEnd".to_string(), Some(json!("08:00"))),
            ("allDayAlert".to_string(), Some(json!("false"))),
            ("widgetOrder".to_string(), Some(json!("tasks,holidays"))),
            ("widgetCollapsed".to_string(), Some(json!(1))),
            ("widgetHidden".to_string(), Some(json!(false))),
            // 일반 탭 토글 3종(C-3 ④ 리뷰 MEDIUM) — 문자열 불리언도 관용 파싱.
            ("showWeekend".to_string(), Some(json!("false"))),
            ("showDeclined".to_string(), Some(json!(1))),
            ("showWeekNum".to_string(), Some(json!(true))),
        ]);
        assert!(!v.alerts_enabled, "0 숫자는 false");
        assert_eq!(v.alert_sound, "chime");
        assert_eq!(v.default_alert_min, 30, "문자열 숫자는 정규화");
        assert!(v.dnd_enabled);
        assert_eq!(v.dnd_start, "22:00");
        assert_eq!(v.dnd_end, "08:00");
        assert!(!v.all_day_alert, "문자열 불리언도 파싱");
        assert_eq!(v.widget_order, "tasks,holidays");
        assert!(v.widget_collapsed, "1 숫자는 true");
        assert!(!v.widget_hidden);
        assert!(!v.show_weekend, "문자열 불리언도 파싱");
        assert!(v.show_declined, "1 숫자는 true");
        assert!(v.show_week_num);
        assert_eq!(
            v.expected_version, None,
            "스냅샷 버전 경로 부재 — None 고정(C-2 판정)"
        );

        // 형식 불일치 — 기본값 유지(음수 문자열·2 이상 숫자 불리언).
        let bad = settings_from_snapshot(vec![
            ("defaultAlertMin".to_string(), Some(json!("-5"))),
            ("alertsEnabled".to_string(), Some(json!(2))),
            ("alertSound".to_string(), Some(json!(7))),
        ]);
        assert_eq!(bad.default_alert_min, 10, "음수 문자열은 기본 유지");
        assert!(bad.alerts_enabled, "0/1 외 숫자는 형식 불일치");
        assert_eq!(bad.alert_sound, "default", "비문자열은 기본 유지");
    }

    /// 생활 캘린더 오버레이 토글(Task 12) — `lifeCalBills`/`lifeCalSubs`/
    /// `lifeCalBirthdays` 파싱. 문자열 불리언도 관용 파싱하고, 키 부재·형식
    /// 불일치는 기본 true를 유지한다.
    #[test]
    fn settings_from_snapshot_parses_life_cal_toggles() {
        use serde_json::json;
        let v = settings_from_snapshot(vec![
            ("lifeCalBills".to_string(), Some(json!(false))),
            ("lifeCalSubs".to_string(), Some(json!("false"))),
            ("lifeCalBirthdays".to_string(), Some(json!("false"))),
        ]);
        assert!(!v.life_cal_bills, "숫자·불리언 파싱");
        assert!(!v.life_cal_subs, "문자열 불리언도 파싱");
        assert!(!v.life_cal_birthdays);

        // 키 부재 — 기본 true.
        let absent = settings_from_snapshot(vec![]);
        assert!(absent.life_cal_bills);
        assert!(absent.life_cal_subs);
        assert!(absent.life_cal_birthdays);

        // 형식 불일치 — 기본 유지.
        let bad = settings_from_snapshot(vec![
            ("lifeCalBills".to_string(), Some(json!("on"))),
            ("lifeCalSubs".to_string(), Some(json!(7))),
            ("lifeCalBirthdays".to_string(), Some(json!([]))),
        ]);
        assert!(bad.life_cal_bills, "알 수 없는 문자열은 기본 유지");
        assert!(bad.life_cal_subs);
        assert!(bad.life_cal_birthdays);
    }

    /// C-3 설정 패널 탭 상수 — 5탭(일반·알림·계정·위젯·정보) 순서 고정.
    #[test]
    fn focus_timer_countdown_and_ongoing() {
        use application::chrono::{TimeZone, Utc};
        let t0 = Utc.with_ymd_and_hms(2026, 9, 30, 9, 0, 0).unwrap();
        let s = crate::state::FocusSession { label: "집중".into(), started: t0, ends: t0 + Duration::minutes(25) };
        assert_eq!(focus_remaining(&s, t0), ("25:00".to_string(), 0.0, false));
        let (l, f, done) = focus_remaining(&s, t0 + Duration::seconds(754));
        assert_eq!(l, "12:26");
        assert!((f - 0.5026).abs() < 0.001 && !done);
        assert_eq!(focus_remaining(&s, t0 + Duration::minutes(26)).2, true);
        let long = crate::state::FocusSession { label: "x".into(), started: t0, ends: t0 + Duration::minutes(90) };
        assert_eq!(focus_remaining(&long, t0).0, "1:30:00");
        // 진행 중 일정 — KST 18:00~19:00, 지금 18:20 → 19:00까지.
        let tz = TzName::new("Asia/Seoul").unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 9, 30).unwrap();
        let when = EventTime::from_wall_clock(day.and_hms_opt(18, 0, 0).unwrap(), day.and_hms_opt(19, 0, 0).unwrap(), tz).unwrap();
        let ev = application::Event::new(application::EventId::generate(), application::SourceRef::local(application::AccountId::generate()), application::CalendarId::generate(), "리뷰", when.clone());
        let items = vec![OccurrenceItem { occurrence: application::Occurrence { original_date: day, when }, event: ev }];
        let now = Utc.with_ymd_and_hms(2026, 9, 30, 9, 20, 0).unwrap();
        let f = focus_for_ongoing(&items, now).expect("진행 중");
        assert_eq!((f.label.as_str(), (f.ends - now).num_minutes()), ("리뷰", 40));
        assert!(focus_for_ongoing(&items, now + Duration::minutes(59) + Duration::seconds(30)).is_none(), "1분 미만");
        assert!(focus_for_ongoing(&items, now - Duration::hours(1)).is_none(), "시작 전");
    }

    #[test]
    fn schedule_checks_overlaps_and_chains() {
        use application::chrono::{TimeZone, Utc};
        let tz = TzName::new("Asia/Seoul").unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
        let mk = |t: &str, sh: u32, sm: u32, eh: u32, em: u32| {
            let when = EventTime::from_wall_clock(day.and_hms_opt(sh, sm, 0).unwrap(), day.and_hms_opt(eh, em, 0).unwrap(), tz.clone()).unwrap();
            let ev = application::Event::new(application::EventId::generate(), application::SourceRef::local(application::AccountId::generate()), application::CalendarId::generate(), t, when.clone());
            OccurrenceItem { occurrence: application::Occurrence { original_date: day, when }, event: ev }
        };
        let items = vec![
            mk("A", 9, 0, 10, 0),
            mk("B", 10, 0, 11, 0),  // A와 경계 접촉 — 겹침 아님, 연속
            mk("C", 11, 5, 12, 0),  // 5분 틈 — 연속
            mk("D", 11, 30, 12, 30), // C와 겹침
            mk("E", 15, 0, 16, 0),  // 떨어짐
        ];
        let from = Utc.with_ymd_and_hms(2026, 10, 4, 15, 0, 0).unwrap();
        let to = from + Duration::days(7);
        let c = schedule_checks(&items, from, to, 5);
        assert_eq!(c.overlaps.len(), 1);
        assert_eq!((c.overlaps[0].0.event.title.as_str(), c.overlaps[0].1.event.title.as_str()), ("C", "D"));
        assert_eq!(c.chains.len(), 1);
        assert_eq!(c.chains[0].iter().map(|i| i.event.title.as_str()).collect::<Vec<_>>(), ["A", "B", "C", "D"]);
        let sum = schedule_checks_summary(&c, &tz);
        assert_eq!(sum, "이번 주 일정 점검: 겹침 1건 (10/5 11:05 'C' × 'D') · 쉬는 틈 없는 연속 1묶음 (10/5 09:00부터 4개)");
        assert!(schedule_checks_summary(&ScheduleChecks::default(), &tz).contains("없습니다"));
        let strict = schedule_checks(&items, from, to, 0);
        assert!(strict.chains.is_empty(), "틈 0분 기준이면 A·B 두 개뿐 — 3개 미만");
        assert!(schedule_checks(&items, to, to + Duration::days(1), 5).overlaps.is_empty(), "창 밖");
    }

    #[test]
    fn month_weeks_rolling_grid() {
        let tz = TzName::new("Asia/Seoul").unwrap();
        let wed = NaiveDate::from_ymd_opt(2026, 9, 30).unwrap();
        let g = month_grid_weeks(wed, &tz, true, 3);
        assert_eq!(g.len(), 21);
        assert_eq!(g[0].date, NaiveDate::from_ymd_opt(2026, 9, 28).unwrap(), "앵커 주 월요일부터");
        assert!(g.iter().all(|c| c.in_month), "N주 보기는 흐림 없음");
        assert_eq!(month_grid_weeks(wed, &tz, true, 6).len(), 42, "6주 = 달력 월");
        let w = window_for_weeks(ViewKind::Month, wed, false, 2, &tz);
        assert_eq!((w.end - w.start).num_days(), 14);
        assert_eq!(weeks_title(NaiveDate::from_ymd_opt(2026, 9, 28).unwrap(), 4), "2026년 9월 28일 – 10월 25일");
        assert_eq!(weeks_title(NaiveDate::from_ymd_opt(2026, 12, 21).unwrap(), 2), "2026년 12월 21일 – 2027년 1월 3일");
        assert!(month_lanes_for_rows(820.0, 2) > month_lanes_for(820.0), "행이 적으면 lane 증가");
        assert_eq!(clamp_month_weeks(9), 6);
        assert_eq!(visible_span(ViewKind::Week, wed, true, 6), Some((NaiveDate::from_ymd_opt(2026, 9, 28).unwrap(), NaiveDate::from_ymd_opt(2026, 10, 5).unwrap())));
        assert_eq!(visible_span(ViewKind::Month, wed, true, 6), None, "달력 월은 표시 안 함");
        assert_eq!(visible_span(ViewKind::Month, wed, true, 2).map(|(a, b)| (b - a).num_days()), Some(14));
        assert_eq!(visible_span(ViewKind::Day, wed, true, 6), Some((wed, wed + Duration::days(1))));
        assert_eq!(clamp_month_weeks(1), 2);
    }

    #[test]
    fn skip_occurrence_adds_exdate() {
        let tz = TzName::new("Asia/Seoul").unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 9, 14).unwrap();
        let when = EventTime::from_wall_clock(day.and_hms_opt(10, 0, 0).unwrap(), day.and_hms_opt(11, 0, 0).unwrap(), tz.clone()).unwrap();
        let mut ev = application::Event::new(application::EventId::generate(), application::SourceRef::local(application::AccountId::generate()), application::CalendarId::generate(), "주간", when);
        assert!(skip_occurrence(&ev, day).is_none(), "반복 아님");
        ev.recurrence = Some(domain::Recurrence::new(domain::Frequency::Weekly, 1).unwrap());
        let d2 = day + Duration::days(7);
        let once = skip_occurrence(&ev, d2).unwrap();
        let twice = skip_occurrence(&once, d2).unwrap();
        assert_eq!(twice.recurrence.as_ref().unwrap().exdates, vec![d2], "중복 없음");
        let occ = twice.recurrence.as_ref().unwrap().expand(&twice.when, &date_window(day, 28, &tz), &tz);
        assert!(occ.iter().all(|o| o.original_date != d2), "그 회차만 빠짐");
        assert_eq!(occ.len(), 3);
    }

    #[test]
    fn hour_height_conversions() {
        let mut s = crate::state::SettingsValues::default();
        assert_eq!(hour_px(&s), 42.0);
        s.hour_height = 72;
        assert_eq!(hour_px(&s), 72.0);
        s.hour_height = 50;
        assert_eq!(hour_px(&s), 42.0, "목록 밖은 기본");
        assert_eq!(grid_minute_at(504.0, 42.0), 720, "42px: 504px = 12:00");
        assert_eq!(grid_minute_at(864.0, 72.0), 720, "72px: 864px = 12:00");
        assert_eq!(grid_minute_at(99999.0, 32.0), 1440);
        assert!(block_is_short(44, 42.0) && !block_is_short(45, 42.0), "기본 42px = 기존 45분 경계");
        assert!(!block_is_short(30, 72.0), "크게: 30분도 두 줄");
        assert!(block_is_short(55, 32.0), "촘촘히: 55분은 한 줄");
    }

    #[test]
    fn focus_log_push_and_total() {
        let today = NaiveDate::from_ymd_opt(2026, 9, 30).unwrap();
        let log = push_focus_log(&[], today, 25);
        let log = push_focus_log(&log, today - Duration::days(3), 50);
        let log = push_focus_log(&log, today - Duration::days(20), 25);
        let log = push_focus_log(&log, today, 0);
        assert_eq!(log.len(), 3, "0분은 버림");
        assert_eq!(focus_total(&log, today, 7), (75, 2));
        assert_eq!(focus_total(&log, today, 30), (100, 3));
        assert_eq!(focus_total(&log, today, 1), (25, 1));
        let big: Vec<(String, u32)> = (0..205).map(|_| ("2026-09-30".to_string(), 1)).collect();
        assert_eq!(push_focus_log(&big, today, 5).len(), 200);
    }

    #[test]
    fn solo_plan_toggles() {
        assert_eq!(solo_plan(&[true, true, false], 1), vec![(0, false)], "1만 남기기");
        assert_eq!(solo_plan(&[false, true, false], 1), vec![(0, true), (2, true)], "이미 단독 → 모두 표시");
        assert_eq!(solo_plan(&[false, false, false], 2), vec![(2, true)], "숨긴 캘린더도 단독으로");
        assert!(solo_plan(&[true], 0).len() == 0, "캘린더 1개 — 변화 없음(이미 단독이면 전체=자기)");
    }

    #[test]
    fn week_head_parts() {
        assert_eq!(weekday_ko("2026-09-14"), "월");
        assert_eq!(day_num("2026-09-14"), "14");
        assert_eq!(day_num("2026-10-01"), "10/1");
        assert_eq!(weekday_ko("bad"), "");
    }

    #[test]
    fn calendar_sets_save_apply() {
        let ids: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let sets = save_calendar_set(&[], 1, vec!["a".into(), "c".into()]);
        assert_eq!(sets.len(), 3);
        assert!(sets[0].is_empty() && sets[1] == vec!["a".to_string(), "c".to_string()]);
        assert_eq!(apply_calendar_set(&sets, 1, &ids, &[true, true, false]), Some(vec![(1, false), (2, true)]));
        assert_eq!(apply_calendar_set(&sets, 0, &ids, &[true, true, true]), None, "빈 칸");
        assert_eq!(apply_calendar_set(&sets, 1, &ids, &[true, false, true]), Some(vec![]), "이미 적용됨");
    }

    #[test]
    fn widget_items_filter_and_order() {
        let tz = TzName::new("Asia/Seoul").unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 9, 30).unwrap();
        let (ca, cb) = (application::CalendarId::generate(), application::CalendarId::generate());
        let mk = |cal: application::CalendarId, t: &str, when: EventTime| {
            let ev = application::Event::new(application::EventId::generate(), application::SourceRef::local(application::AccountId::generate()), cal, t, when.clone());
            OccurrenceItem { occurrence: application::Occurrence { original_date: day, when }, event: ev }
        };
        let items = vec![
            mk(ca, "A 오후", EventTime::from_wall_clock(day.and_hms_opt(15, 0, 0).unwrap(), day.and_hms_opt(16, 0, 0).unwrap(), tz.clone()).unwrap()),
            mk(cb, "B 오전", EventTime::from_wall_clock(day.and_hms_opt(9, 0, 0).unwrap(), day.and_hms_opt(10, 0, 0).unwrap(), tz.clone()).unwrap()),
            mk(ca, "A 종일", EventTime::all_day_days(day, 1).unwrap()),
        ];
        let only_b = widget_items(&items, &[], &[cb.to_string()]);
        assert_eq!(only_b.iter().map(|i| i.event.title.as_str()).collect::<Vec<_>>(), ["B 오전"]);
        let all = widget_items(&items, &[], &[ca.to_string(), cb.to_string()]);
        assert_eq!(all.iter().map(|i| i.event.title.as_str()).collect::<Vec<_>>(), ["A 종일", "B 오전", "A 오후"], "종일 먼저, 시각 순");
    }

    #[test]
    fn widget_calendar_toggle() {
        let vis = vec!["a".to_string(), "b".to_string()];
        assert_eq!(toggle_widget_calendar(&[], &vis, "b"), vec!["a".to_string()], "본체 따름에서 b 빼기");
        assert_eq!(toggle_widget_calendar(&["a".into()], &vis, "c"), vec!["a".to_string(), "c".to_string()]);
        assert!(toggle_widget_calendar(&["a".into()], &vis, "a").is_empty(), "마지막 해제 → 본체 따름");
    }

    #[test]
    fn tidy_notice_paths() {
        assert_eq!(tidy_notice("저장했습니다: /var/folders/sb/x/T/calendar-uitest-exports/cal.csv"), "저장했습니다: cal.csv");
        let home = std::env::var("HOME").unwrap_or_default();
        if !home.is_empty() {
            assert_eq!(tidy_notice(&format!("저장: {home}/Downloads/a.ics")), "저장: ~/Downloads/a.ics");
        }
        assert_eq!(tidy_notice("그대로 둡니다"), "그대로 둡니다");
    }

    #[test]
    fn help_rows_filter() {
        assert_eq!(help_rows("").len(), SHORTCUTS.len());
        let h = help_rows("집중");
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].0, "팔레트 명령");
        assert_eq!(help_rows("CSV")[0].1.len(), 1, "대소문자 무시");
        assert!(help_rows("보기").iter().any(|(g, rows)| *g == "보기" && rows.len() == 6), "그룹명 일치 → 그룹 전체");
        assert!(help_rows("zzz없음").is_empty());
    }

    #[test]
    fn widget_order_normalize_and_move() {
        assert_eq!(widget_order_ids("todo, bogus,TODO,mini").iter().map(|x| x.0).collect::<Vec<_>>(), ["todo", "mini", "cal"]);
        assert_eq!(move_widget_section("mini,cal,todo", 2, -1), "mini,todo,cal");
        assert_eq!(move_widget_section("mini,cal,todo", 0, -1), "mini,cal,todo", "맨 위는 그대로");
        assert_eq!(move_widget_section("", 0, 1), "cal,mini,todo", "빈 값은 기본 순서에서 이동");
    }

    #[test]
    fn alert_minute_options_keep_custom_value() {
        let o = alert_minute_options(10);
        assert_eq!(o[0], (0, "일정 시작 시".to_string()));
        assert!(o.iter().any(|(n, l)| *n == 60 && l == "1시간 전"));
        assert!(o.iter().any(|(n, l)| *n == 1440 && l == "1일 전"));
        assert!(alert_minute_options(7).iter().any(|(n, l)| *n == 7 && l == "7분 전"));
    }

    #[test]
    fn settings_tabs_has_theme_tab() {
        assert_eq!(SETTINGS_TABS.len(), 8);
        assert_eq!(settings_tabs(true).len(), 9, "통계 모듈 on → 탭 9");
        assert_eq!(settings_tabs(false).len(), 8, "off → 기본 8");
        assert_eq!(SETTINGS_TABS, ["일반", "테마", "알림", "노트", "AI", "계정", "위젯", "정보"]);
        assert_eq!(settings_tabs(false).iter().position(|t| *t == "AI"), Some(4), "AI 탭 위치 — 외부 열기용");
    }

    /// `placement_from_window_physical` — 가상화면 절대 물리좌표에서 모니터
    /// 원점을 차감해 모니터 상대 좌표로 역번역한다(P4). 크기·scale·투명도는
    /// 보존된다.
    #[test]
    fn placement_from_window_physical_subtracts_monitor_origin() {
        let p = placement_from_window_physical(
            "\\\\.\\DISPLAY1",
            (1920, 100),
            (320, 420),
            (1920, 0),
            1.5,
            0.9,
        );
        assert_eq!(p.display_id, "\\\\.\\DISPLAY1");
        assert_eq!((p.x, p.y), (0.0, 100.0));
        assert_eq!((p.width, p.height), (320.0, 420.0));
        assert_eq!(p.scale_factor, 1.5);
        assert_eq!(p.opacity, 0.9);
        assert!(p.validate().is_ok());
    }

    /// 음수 원점 모니터(주 모니터 왼쪽) — 절대 좌표가 음수여도 상대 좌표는
    /// 양수로 나온다(다중 모니터 역번역).
    #[test]
    fn placement_from_window_physical_handles_negative_origin() {
        let p = placement_from_window_physical(
            "\\\\.\\DISPLAY2",
            (-1800, 50),
            (320, 420),
            (-1920, 0),
            1.0,
            0.9,
        );
        assert_eq!((p.x, p.y), (120.0, 50.0));
    }

    /// `overlay_mode_from_snapshot` — 저장 세션(mode+placement JSON)을 읽어
    /// 모드로, 부재·형식 불일치는 Disabled로. DesktopEditing 저장분은 §26
    /// 복원 clamp를 적용해 DesktopLocked로 본다.
    #[test]
    fn overlay_mode_from_snapshot_reads_session_and_defaults_disabled() {
        use application::OverlaySessionSnapshot;
        use serde_json::json;

        let saved = OverlaySessionSnapshot {
            mode: OverlayMode::Widget,
            placement: None,
        };
        let snap = vec![(
            application::OVERLAY_SETTINGS_KEY.to_string(),
            Some(json!({ "mode": "Widget", "placement": null })),
        )];
        assert_eq!(overlay_mode_from_snapshot(&snap), OverlayMode::Widget);
        // 역직렬화 실제 형식 검증 — 저장 포맷(save_session의 json!)과 왕복.
        assert_eq!(
            serde_json::from_value::<OverlaySessionSnapshot>(snap[0].1.clone().unwrap())
                .expect("저장 포맷 왕복"),
            saved
        );

        // DesktopEditing 저장분 — §26 clamp로 DesktopLocked.
        let editing = vec![(
            application::OVERLAY_SETTINGS_KEY.to_string(),
            Some(json!({ "mode": "DesktopEditing", "placement": null })),
        )];
        assert_eq!(
            overlay_mode_from_snapshot(&editing),
            OverlayMode::DesktopLocked
        );

        // 부재 키·None·형식 불일치 — Disabled.
        assert_eq!(overlay_mode_from_snapshot(&[]), OverlayMode::Disabled);
        assert_eq!(
            overlay_mode_from_snapshot(&[(
                application::OVERLAY_SETTINGS_KEY.to_string(),
                None
            )]),
            OverlayMode::Disabled
        );
        assert_eq!(
            overlay_mode_from_snapshot(&[(
                application::OVERLAY_SETTINGS_KEY.to_string(),
                Some(json!("깨진 값"))
            )]),
            OverlayMode::Disabled
        );
    }
}

#[cfg(test)]
mod sbs_columns_tests {
    use super::*;
    use application::{AccountId, EventId};

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("날짜")
    }

    fn cal(id: CalendarId, title: &str, visible: bool) -> Calendar {
        Calendar {
            id,
            source: SourceRef::local(AccountId::generate()),
            title: title.to_string(),
            color: domain::calendar::CalendarColor {
                background: "#5AB98B".to_string(),
                foreground: None,
            },
            visible,
        }
    }

    fn item_for(cal_id: CalendarId) -> OccurrenceItem {
        let when =
            EventTime::all_day(date(2026, 9, 9), date(2026, 9, 10)).expect("1일 종일은 유효하다");
        OccurrenceItem {
            event: Event::new(
                EventId::generate(),
                SourceRef::local(AccountId::generate()),
                cal_id,
                "sbs 열 배치 테스트",
                when.clone(),
            ),
            occurrence: Occurrence { when, original_date: date(2026, 9, 9) },
        }
    }

    /// sbsOrder 우선 재정렬 — ListCalendars 순서(A,B)와 무관하게 배열 순서를
    /// 따르고, 배열에 없는 visible 캘린더는 목록 순서로 뒤에 붙는다.
    #[test]
    fn sbs_order_reorders_columns() {
        let a = CalendarId::generate();
        let b = CalendarId::generate();
        let c = CalendarId::generate();
        let calendars = vec![cal(a, "A", true), cal(b, "B", true), cal(c, "C", true)];
        let cols = sbs_columns(
            &[],
            &calendars,
            Some(&[b.to_string(), a.to_string()]),
        );
        let titles: Vec<&str> = cols.iter().map(|col| col.title.as_str()).collect();
        assert_eq!(titles, vec!["B", "A", "C"], "sbsOrder 우선 + 나머지 목록 순서");
    }

    /// invisible 캘린더는 열에서 제외되고, 그 회차는 말단 "기타" 열로 수합된다
    /// (데이터 유실 방지).
    #[test]
    fn invisible_calendar_column_excluded_and_events_kept() {
        let a = CalendarId::generate();
        let b = CalendarId::generate();
        let calendars = vec![cal(a, "A", true), cal(b, "B", false)];
        let items = vec![item_for(a), item_for(b)];
        let cols = sbs_columns(&items, &calendars, None);
        let titles: Vec<&str> = cols.iter().map(|col| col.title.as_str()).collect();
        assert_eq!(titles, vec!["A", "기타"], "invisible 열 제외 + 미수합분 기타");
        assert_eq!(cols[0].items.len(), 1, "A의 회차는 A 열");
        assert_eq!(cols[1].items.len(), 1, "B의 회차는 기타 열로 수합");
        assert!(cols[1].calendar.is_none(), "기타 열은 재정렬 대상이 아니다");
    }

    /// 목록에 없는 calendar_id의 회차 — 말단 "기타" 열로 수합된다.
    #[test]
    fn unknown_calendar_id_events_go_to_misc_column() {
        let a = CalendarId::generate();
        let orphan = CalendarId::generate();
        let calendars = vec![cal(a, "A", true)];
        let items = vec![item_for(orphan), item_for(a), item_for(orphan)];
        let cols = sbs_columns(&items, &calendars, None);
        assert_eq!(cols.len(), 2, "A 열 + 기타 열");
        assert_eq!(cols[0].title, "A");
        assert_eq!(cols[0].items.len(), 1);
        assert_eq!(cols[1].title, "기타");
        assert_eq!(cols[1].items.len(), 2, "기타 회차는 입력 순서대로 수합");
    }

    /// 캘린더 목록이 비어 있으면(시딩 전) 전체를 단일 "기타" 열로 수합한다.
    #[test]
    fn empty_calendar_list_yields_single_misc_column() {
        let items = vec![item_for(CalendarId::generate()), item_for(CalendarId::generate())];
        let cols = sbs_columns(&items, &[], None);
        assert_eq!(cols.len(), 1, "시딩 전 단일 기타 열");
        assert_eq!(cols[0].title, "기타");
        assert_eq!(cols[0].items.len(), 2);
        assert!(cols[0].calendar.is_none());
    }
}

#[cfg(test)]
mod month_grid_tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    /// 2026-09-01은 화요일 — 일요일 시작 그리드 첫 셀 8/30, 월요일 시작은 8/31.
    #[test]
    fn 월그리드는_weekmon_회전을_반영한다() {
        let tz = TzName::new("Asia/Seoul").expect("유효 존");
        let anchor = d("2026-09-15");
        let sun_first = month_grid(anchor, &tz, false);
        let mon_first = month_grid(anchor, &tz, true);
        assert_eq!(sun_first.len(), 42);
        assert_eq!(mon_first.len(), 42);
        assert_eq!(sun_first[0].date, d("2026-08-30"), "일요일 시작");
        assert_eq!(mon_first[0].date, d("2026-08-31"), "월요일 시작");
        // 두 레이아웃 모두 9월 전체 커버.
        assert!(sun_first.iter().any(|c| c.date == d("2026-09-01")));
        assert!(sun_first.iter().any(|c| c.date == d("2026-09-30")));
        assert!(mon_first.iter().any(|c| c.date == d("2026-09-01")));
        assert!(mon_first.iter().any(|c| c.date == d("2026-09-30")));
    }

    /// 월0 인덱스(0=월..6=일) 표시 순서 — week_mon 회전 + 주말 제외.
    #[test]
    fn 월열은_주말_제외와_회전을_반영한다() {
        assert_eq!(month_columns(false, true), vec![6, 0, 1, 2, 3, 4, 5], "일 먼저 전체");
        assert_eq!(month_columns(true, true), vec![0, 1, 2, 3, 4, 5, 6], "월 먼저 전체");
        assert_eq!(month_columns(false, false), vec![0, 1, 2, 3, 4], "주말 숨김은 회전 무관 월~금");
        assert_eq!(month_columns(true, false), vec![0, 1, 2, 3, 4], "월~금");
    }

    #[test]
    fn ui_scale_follows_tighter_axis_in_steps() {
        assert_eq!(ui_scale(1280.0, 820.0), 1.0, "기준 창 = 100%");
        assert_eq!(ui_scale(1800.0, 1100.0), 1.35, "세로가 더 빡빡: 1100/820=1.34 → 1.35");
        assert_eq!(ui_scale(1600.0, 1200.0), 1.25, "가로가 더 빡빡");
        assert_eq!(ui_scale(800.0, 560.0), 0.85, "하한");
        assert_eq!(ui_scale(4000.0, 3000.0), 1.35, "상한");
        assert_eq!(ui_scale(1350.0, 900.0), 1.05, "5% 단위");
        assert_eq!(ui_scale(0.0, 820.0), 1.0, "측정 전");
        // 좁은 창 판정은 배율 적용 후 CSS 폭 기준.
        assert!(800.0 / ui_scale(800.0, 560.0) < NARROW_CSS_WIDTH);
        assert!(1280.0 / ui_scale(1280.0, 820.0) > NARROW_CSS_WIDTH);
    }

    #[test]
    fn user_zoom_steps_and_composes_with_auto() {
        assert_eq!(snap_zoom(1.13), 1.1);
        assert_eq!(snap_zoom(f64::NAN), 1.0);
        assert_eq!(zoom_step(1.0, 1), 1.1);
        assert_eq!(zoom_step(1.5, 1), 1.5, "상한 고정");
        assert_eq!(zoom_step(0.8, -1), 0.8, "하한 고정");
        assert_eq!(zoom_step(1.35, 0), 1.0, "초기화");
        assert_eq!(effective_scale(1.0, 1.2), 1.2);
        assert_eq!(effective_scale(0.85, 0.8), 0.7, "하한");
        assert_eq!(effective_scale(1.35, 1.5), 1.8, "상한");
        assert_eq!(effective_scale(1.05, 1.1), 1.15, "5% 단위 반올림");
    }

    #[test]
    fn month_lanes_fill_available_height() {
        assert_eq!(month_lanes_for(820.0), 3, "기준 창 = 3 lane(상태바 22px 포함)");
        assert_eq!(month_lanes_for(560.0), 2, "하한 2");
        assert_eq!(month_lanes_for(1400.0), 8, "상한 8");
        assert!(month_lanes_for(1000.0) > month_lanes_for(820.0));
    }

    #[test]
    fn month_row_min은_생활칩_행을_더_적립한다() {
        assert_eq!(month_row_min_px(3, 0), 28 + 3 * 20 + 4, "칩 없으면 기존 높이");
        assert_eq!(month_row_min_px(3, 1), 28 + 4 * 20 + 4, "칩 1행(R8)");
        assert_eq!(month_row_min_px(3, 2), 28 + 5 * 20 + 4, "같은 날 칩 2개 = 2행 스택");
        assert_eq!(month_row_min_px(0, 0), 32, "lane 0 하한에서도 daynum+여백은 보장");
    }

    #[test]
    fn dow_headers_rotates_with_week_mon() {
        assert_eq!(dow_headers(true).concat(), "월화수목금토일");
        assert_eq!(dow_headers(false).concat(), "일월화수목금토");
        // month_columns 라벨화와 헤더가 일치(주말 표시 시).
        for wm in [true, false] {
            let via_cols: String =
                month_columns(wm, true).into_iter().map(dow_name_mon0).collect();
            assert_eq!(via_cols, dow_headers(wm).concat());
        }
    }

    #[test]
    fn iso_주번호_라벨() {
        assert_eq!(iso_week_label(d("2026-09-10")), "W37");
        assert_eq!(iso_week_label(d("2026-01-01")), "W1");
    }
}

#[cfg(test)]
mod window_month_weekmon_tests {
    use super::*;
    use crate::state::ViewKind;

    /// weekMon 회전 그리드의 꼬리(10/11)까지 LoadRange 창이 커버 —
    /// 창이 일요일 고정이면 월요일 시작 그리드 마지막 날이 창 밖이었다.
    #[test]
    fn 월_창은_weekmon_그리드_전체를_커버한다() {
        let tz = TzName::new("Asia/Seoul").expect("유효 존");
        let anchor = NaiveDate::parse_from_str("2026-09-15", "%Y-%m-%d").unwrap();
        let grid = month_grid(anchor, &tz, true);
        let win = window_for(ViewKind::Month, anchor, true, &tz);
        let last = grid[41].date.and_hms_opt(23, 59, 0).unwrap();
        let last_wall = tz.resolve_wall_clock(last);
        assert!(win.end > last_wall, "그리드 마지막 날 {last} 종료 시각까지 커버");
    }

    /// 실사용 이벤트 재현 — 2026-09-09(수) 10:00~11:00 KST 주 블록 배치.
    /// 회귀: 블록이 잘못된 칼럼/높이에 렌더되는 현상(2026-09-10 실측).
    #[test]
    fn 주_블록은_해당_요일_칼럼_10시_높이에_배치된다() {
        let tz = TzName::new("Asia/Seoul").unwrap();
        let start = tz.resolve_wall_clock(
            NaiveDate::from_ymd_opt(2026, 9, 9).unwrap().and_hms_opt(10, 0, 0).unwrap(),
        );
        let event = Event::new(
            EventId::generate(),
            application::SourceRef::local(domain::AccountId::generate()),
            CalendarId::generate(),
            "U1 오늘 타임드 칩",
            EventTime::timed(start, start + Duration::hours(1), tz.clone()).unwrap(),
        );
        let item = OccurrenceItem {
            event: event.clone(),
            occurrence: Occurrence { when: event.when.clone(), original_date: NaiveDate::from_ymd_opt(2026, 9, 9).unwrap() },
        };
        let blocks = week_layout(
            NaiveDate::from_ymd_opt(2026, 9, 9).unwrap(),
            &[item],
            &tz,
            true,
        );
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].start_min, 600, "10:00 = 600분");
        assert_eq!(blocks[0].duration_min, 60);
        assert_eq!(blocks[0].label, "10:00 – 11:00", "1시간 이상 = 범위");
    }
}

#[cfg(test)]
mod kr_calendar_tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    const ALL: KrCalOpts = KrCalOpts { lunar: true, solar_terms: true, holidays: true };

    #[test]
    fn chuseok_2026_annotations() {
        // 2026-09-25 = 음력 8/15 추석, 9/26 추석 연휴, 9/23 추분.
        let days = [d(2026, 9, 25), d(2026, 9, 23), d(2026, 9, 11), d(2026, 9, 12)];
        let a = day_annotations(&days, ALL, false);
        assert_eq!(a[0].holiday.as_deref(), Some("추석"));
        assert_eq!(a[0].lunar.as_deref(), Some("음8.15"));
        assert_eq!(a[0].compact(), "추석 · 음8.15");
        assert_eq!(a[1].term, Some("추분"));
        assert!(!a[1].is_holiday());
        // 음력 8/1 = 2026-09-11 초하루.
        assert_eq!(a[2].lunar.as_deref(), Some("8.1"));
        assert_eq!(a[3].lunar, None); // 월 셀은 초하루·보름만
        assert_eq!(a[3].lunar_full.as_deref(), Some("음력 2026년 8월 2일"));
    }

    #[test]
    fn options_off_yield_empty() {
        let off = KrCalOpts { lunar: false, solar_terms: false, holidays: false };
        let a = day_annotations(&[d(2026, 9, 25)], off, true);
        assert_eq!(a[0], DayAnnot::default());
        assert_eq!(a[0].compact(), "");
    }

    #[test]
    fn every_day_lunar_for_week_headers() {
        let a = day_annotations(&[d(2026, 9, 12)], ALL, true);
        assert_eq!(a[0].lunar.as_deref(), Some("음8.2"));
    }

    #[test]
    fn substitute_holiday_label() {
        let a = day_annotations(&[d(2026, 10, 5)], ALL, false);
        assert_eq!(a[0].holiday.as_deref(), Some("대체공휴일"));
    }

    #[test]
    fn settings_parse_kr_and_widget_keys() {
        let v = settings_from_snapshot(vec![
            ("showLunar".into(), Some(serde_json::json!(true))),
            ("showSolarTerms".into(), Some(serde_json::json!("1"))),
            ("showHolidaysKr".into(), Some(serde_json::json!(false))),
            ("widgetOpacity".into(), Some(serde_json::json!(0.05))),
            ("widgetHoverOpacity".into(), Some(serde_json::json!(0.953))),
            ("widgetOnTop".into(), Some(serde_json::json!(true))),
            ("widgetClickThrough".into(), Some(serde_json::json!(true))),
        ]);
        assert!(v.show_lunar && v.show_solar_terms && !v.show_holidays_kr);
        assert_eq!(v.widget_opacity, 0.2);
        assert_eq!(v.widget_hover_opacity, 0.95);
        assert!(v.widget_on_top && v.widget_click_through);
        let k = kr_opts(&v);
        assert!(k.lunar && k.solar_terms && !k.holidays);
    }
}

#[cfg(test)]
mod paid_insight_tests {
    use super::*;
    use application::chrono::TimeZone;

    fn seoul() -> TzName {
        TzName::new("Asia/Seoul").unwrap()
    }
    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    fn ev_with(title: &str, loc: Option<&str>) -> Event {
        let when = EventTime::from_wall_clock(
            d(2026, 9, 16).and_hms_opt(10, 0, 0).unwrap(),
            d(2026, 9, 16).and_hms_opt(11, 0, 0).unwrap(),
            seoul(),
        )
        .unwrap();
        let mut e = Event::new(
            EventId::generate(),
            SourceRef::local(domain::AccountId::generate()),
            CalendarId::generate(),
            title,
            when,
        );
        e.location = loc.map(domain::Location::new);
        e
    }
    fn item(title: &str, date: NaiveDate, sh: u32, sm: u32, eh: u32, em: u32) -> OccurrenceItem {
        let mut e = ev_with(title, None);
        e.when = EventTime::from_wall_clock(
            date.and_hms_opt(sh, sm, 0).unwrap(),
            date.and_hms_opt(eh, em, 0).unwrap(),
            seoul(),
        )
        .unwrap();
        OccurrenceItem {
            occurrence: Occurrence { original_date: date, when: e.when.clone() },
            event: e,
        }
    }

    #[test]
    fn meeting_links_detected() {
        let z = find_meeting_link("회의 https://us02web.zoom.us/j/123?pwd=ab. 참고").unwrap();
        assert_eq!((z.service, z.url.as_str()), ("Zoom", "https://us02web.zoom.us/j/123?pwd=ab"));
        assert_eq!(find_meeting_link("(https://meet.google.com/abc-defg-hij)").unwrap().service, "Google Meet");
        assert_eq!(find_meeting_link("https://teams.microsoft.com/l/meetup-join/x").unwrap().service, "Teams");
        assert_eq!(find_meeting_link("https://example.com/zoom.us"), None, "경로의 호스트명은 무시");
        assert_eq!(find_meeting_link("https://evilzoom.us/j/1"), None, "접미 일치는 점 경계만");
        assert_eq!(find_meeting_link("javascript:zoom.us"), None);
        assert_eq!(find_meeting_link("http"), None);
        let e = ev_with("주간 싱크", Some("https://meet.google.com/xyz"));
        assert_eq!(meeting_link(&e).unwrap().service, "Google Meet");
        let e = ev_with("https://zoom.us/j/9 스탠드업", Some("회의실 A"));
        assert_eq!(meeting_link(&e).unwrap().service, "Zoom", "장소에 없으면 제목");
    }

    #[test]
    fn free_slots_skip_busy_and_past() {
        let day = d(2026, 9, 16);
        let items = vec![
            item("a", day, 10, 0, 11, 0),
            item("b", day, 10, 30, 11, 30), // 겹침 병합
            item("c", day, 13, 0, 13, 20),
            item("d", day, 17, 45, 19, 0), // 근무 끝 넘김
        ];
        let slots = free_slots(&items, &[day], &seoul(), (540, 1080), 30, None);
        let got: Vec<(u32, u32)> = slots.iter().map(|s| (s.start_min, s.end_min)).collect();
        assert_eq!(got, vec![(540, 600), (690, 780), (800, 1065)]);
        // now = 12:07 KST → 12:15부터.
        let now = seoul().tz().with_ymd_and_hms(2026, 9, 16, 12, 7, 0).unwrap().with_timezone(&application::chrono::Utc);
        let slots = free_slots(&items, &[day, d(2026, 9, 15)], &seoul(), (540, 1080), 30, Some(now));
        let got: Vec<(u32, u32)> = slots.iter().map(|s| (s.start_min, s.end_min)).collect();
        assert_eq!(got, vec![(735, 780), (800, 1065)], "지난 날짜·지난 시간 제외");
        let text = format_free_slots(&slots, &seoul(), None);
        assert_eq!(text, "9월 16일 (수) 12:15 – 13:00\n9월 16일 (수) 13:20 – 17:45");
        let ny = TzName::new("America/New_York").unwrap();
        let text = format_free_slots(&slots[..1], &seoul(), Some(&ny));
        assert_eq!(text, "9월 16일 (수) 12:15 – 13:00 (EDT 23:15 – 00:00(+1))");
        assert!(format_free_slots(&[], &seoul(), None).contains("빈 시간이 없습니다"));
    }

    #[test]
    fn secondary_tz_labels() {
        let la = TzName::new("America/Los_Angeles").unwrap();
        let l = secondary_hour_labels(d(2026, 9, 16), &seoul(), &la, true);
        assert_eq!(l.len(), 24);
        assert_eq!(l[0], "08 -1"); // KST 00시 = PDT 전날 08시
        assert_eq!(l[16], "00"); // KST 16시 = PDT 00시(같은 날)
        // DST 끝난 뒤(11월) PST = UTC-8 → 07시.
        assert_eq!(secondary_hour_labels(d(2026, 11, 16), &seoul(), &la, true)[0], "07 -1");
        let india = TzName::new("Asia/Kolkata").unwrap();
        assert_eq!(secondary_hour_labels(d(2026, 9, 16), &seoul(), &india, true)[9], "05:30");
        assert_eq!(secondary_hour_labels(d(2026, 9, 16), &seoul(), &la, false)[16], "오전 12");
        assert_eq!(secondary_tz("", &seoul()), None);
        assert_eq!(secondary_tz("Asia/Seoul", &seoul()), None);
        assert_eq!(secondary_tz("Nope/Zone", &seoul()), None);
        assert_eq!(secondary_tz("UTC", &seoul()).map(|z| z.as_str().to_string()), Some("UTC".into()));
        assert_eq!(tz_abbrev(d(2026, 9, 16), &la), "PDT");
        assert_eq!(tz_abbrev(d(2026, 9, 16), &seoul()), "KST");
    }

    #[test]
    fn palette_has_free_time() {
        assert_eq!(palette_commands("빈 시간"), vec![PaletteCommand::CopyFreeTime]);
    }

    #[test]
    fn build_event_maps_location() {
        let mut draft = crate::state::EventDraft::new_event(d(2026, 9, 16));
        draft.title = "싱크".into();
        draft.location = "  https://zoom.us/j/1  ".into();
        let base = ev_with("x", None);
        draft.target = Some(base);
        let e = build_event(&draft, None, &seoul()).unwrap();
        assert_eq!(e.location.map(|l| l.display_name), Some("https://zoom.us/j/1".into()));
        draft.location = " ".into();
        assert_eq!(build_event(&draft, None, &seoul()).unwrap().location, None);
        draft.description = "준비물\n- 노트북\n".into();
        assert_eq!(build_event(&draft, None, &seoul()).unwrap().description.as_deref(), Some("준비물\n- 노트북"));
        // 메모가 있던 일정에서 지우면 Some("") — 원격도 비운다.
        let mut base = ev_with("x", None);
        base.description = Some("old".into());
        draft.target = Some(base);
        draft.description = "  ".into();
        assert_eq!(build_event(&draft, None, &seoul()).unwrap().description.as_deref(), Some(""));
        // 색: 원본 Preset 유지, 고르면 Hex, 캘린더 색 = None.
        let mut base = ev_with("x", None);
        base.color = Some(EventColor::Preset(5));
        let mut dr = crate::state::EventDraft::from_event(&base);
        assert_eq!(build_event(&dr, None, &seoul()).unwrap().color, Some(EventColor::Preset(5)));
        dr.color = Some(EventColor::Hex("#D50000".into()));
        assert_eq!(build_event(&dr, None, &seoul()).unwrap().color, Some(EventColor::Hex("#D50000".into())));
        dr.color = None;
        assert_eq!(build_event(&dr, None, &seoul()).unwrap().color, None);
    }
}

#[cfg(test)]
mod repeat_tests {
    use super::*;
    use crate::state::{EventDraft, RepeatChoice as C};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    fn tz() -> TzName {
        TzName::new("Asia/Seoul").unwrap()
    }
    fn base_event() -> Event {
        let when = EventTime::from_wall_clock(
            d(2026, 9, 16).and_hms_opt(10, 0, 0).unwrap(),
            d(2026, 9, 16).and_hms_opt(11, 0, 0).unwrap(),
            tz(),
        )
        .unwrap();
        Event::new(EventId::generate(), SourceRef::local(domain::AccountId::generate()), CalendarId::generate(), "t", when)
    }

    #[test]
    fn presets_roundtrip() {
        for c in [C::Daily, C::Weekdays, C::Weekly, C::Monthly, C::Yearly] {
            let mut draft = EventDraft::from_event(&base_event());
            draft.repeat = c;
            draft.repeat_until = Some(d(2026, 12, 31));
            let e = build_event(&draft, None, &tz()).unwrap();
            assert_eq!(repeat_choice_of(e.recurrence.as_ref()), c, "{c:?}");
            let back = EventDraft::from_event(&e);
            assert_eq!((back.repeat, back.repeat_until), (c, Some(d(2026, 12, 31))));
        }
        let mut draft = EventDraft::from_event(&base_event());
        draft.repeat = C::None;
        assert_eq!(build_event(&draft, None, &tz()).unwrap().recurrence, None);
    }

    #[test]
    fn unchanged_preset_keeps_exceptions_and_custom_kept() {
        let mut e = base_event();
        let mut r = domain::Recurrence::new(domain::Frequency::Weekly, 1).unwrap();
        r.exdates = vec![d(2026, 9, 23)];
        e.recurrence = Some(r.clone());
        let mut draft = EventDraft::from_event(&e);
        assert_eq!(draft.repeat, C::Weekly);
        draft.title = "새 제목".into();
        assert_eq!(build_event(&draft, None, &tz()).unwrap().recurrence, Some(r), "EXDATE 보존");
        // 격주 = Custom → 그대로.
        let biweekly = domain::Recurrence::new(domain::Frequency::Weekly, 2).unwrap();
        e.recurrence = Some(biweekly.clone());
        let draft = EventDraft::from_event(&e);
        assert_eq!(draft.repeat, C::Custom);
        assert_eq!(build_event(&draft, None, &tz()).unwrap().recurrence, Some(biweekly.clone()));
        assert_eq!(recurrence_summary(&biweekly), "2주마다");
    }

    #[test]
    fn lunar_yearly_preset() {
        let mut ev = base_event();
        ev.when = EventTime::all_day(d(2026, 9, 25), d(2026, 9, 26)).unwrap();
        let mut draft = EventDraft::from_event(&ev);
        draft.all_day = true;
        draft.end_date = Some(d(2026, 9, 25));
        draft.repeat = C::LunarYearly;
        let e = build_event(&draft, None, &tz()).unwrap();
        let r = e.recurrence.as_ref().unwrap();
        assert!(r.lunar && r.freq == domain::Frequency::Yearly);
        assert_eq!(repeat_choice_of(Some(r)), C::LunarYearly);
        assert_eq!(recurrence_summary(r), "매년 음력");
        assert_eq!(lunar_yearly_label(d(2026, 9, 25)), "매년 음력 8월 15일");
        assert_eq!(lunar_yearly_label(d(2025, 7, 25)), "매년 음력 윤6월 1일");
    }

    #[test]
    fn until_before_start_rejected_and_summary() {
        let mut draft = EventDraft::from_event(&base_event());
        draft.repeat = C::Daily;
        draft.repeat_until = Some(d(2026, 9, 1));
        assert!(build_event(&draft, None, &tz()).is_err());
        draft.repeat_until = Some(d(2026, 10, 31));
        let e = build_event(&draft, None, &tz()).unwrap();
        assert_eq!(recurrence_summary(e.recurrence.as_ref().unwrap()), "매일 · 10월 31일까지");
    }
}

#[cfg(test)]
mod task_board_tests {
    use super::*;
    use application::AppCommand;

    fn task(title: &str, done: bool, doing: bool, parent: Option<domain::TaskId>) -> application::Task {
        domain::Task {
            id: domain::TaskId::generate(),
            title: title.to_string(),
            notes: None,
            status: if done { domain::TaskStatus::Completed } else { domain::TaskStatus::NeedsAction },
            due: None,
            completed_at: None,
            origin: domain::TaskOrigin::Local(domain::AccountId::generate()),
            tasklist: None,
            position: None,
            revision: domain::Revision::Unversioned,
            in_progress: doing,
            parent,
        }
    }

    #[test]
    fn columns_group_top_level_with_sub_progress() {
        let a = task("A", false, false, None);
        let b = task("B", false, true, None);
        let c = task("C", true, false, None);
        let a1 = task("a1", true, false, Some(a.id));
        let a2 = task("a2", false, false, Some(a.id));
        let orphan = task("고아", false, false, Some(domain::TaskId::generate()));
        let cols = board_columns(&[a.clone(), a1.clone(), b.clone(), c.clone(), a2.clone(), orphan.clone()]);
        let titles = |i: usize| cols[i].iter().map(|k| k.task.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(0), vec!["A", "고아"]);
        assert_eq!(titles(1), vec!["B"]);
        assert_eq!(titles(2), vec!["C"]);
        assert_eq!(cols[0][0].subs.len(), 2);
        assert_eq!(cols[0][0].sub_done, 1);
    }

    #[test]
    fn move_commands_per_transition() {
        let todo = task("t", false, false, None);
        assert!(board_move_commands(&todo, BoardCol::Todo).is_empty());
        assert!(matches!(board_move_commands(&todo, BoardCol::Done)[..], [AppCommand::CompleteTask(_)]));
        match &board_move_commands(&todo, BoardCol::Doing)[..] {
            [AppCommand::UpdateTask(u)] => assert!(u.task.in_progress),
            other => panic!("{other:?}"),
        }
        let done = task("d", true, false, None);
        match &board_move_commands(&done, BoardCol::Doing)[..] {
            [AppCommand::ReopenTask(_), AppCommand::UpdateTask(u)] => {
                assert!(u.task.in_progress && u.task.status == domain::TaskStatus::NeedsAction)
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(board_move_commands(&done, BoardCol::Todo)[..], [AppCommand::ReopenTask(_)]));
        let doing = task("g", false, true, None);
        match &board_move_commands(&doing, BoardCol::Todo)[..] {
            [AppCommand::UpdateTask(u)] => assert!(!u.task.in_progress),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn tree_puts_children_under_parent() {
        let a = task("A", false, false, None);
        let b = task("B", false, false, None);
        let b1 = task("b1", false, false, Some(b.id));
        let a1 = task("a1", false, false, Some(a.id));
        let tree = task_tree(&[b1.clone(), a.clone(), b.clone(), a1.clone()]);
        let got: Vec<(String, bool)> = tree.into_iter().map(|(t, c)| (t.title, c)).collect();
        assert_eq!(got, vec![("A".into(), false), ("a1".into(), true), ("B".into(), false), ("b1".into(), true)]);
    }

    #[test]
    fn drop_slot_snaps_to_half_hour() {
        // 42px/시간: y=10시 20분 위치 → 10:00~11:00.
        assert_eq!(task_drop_slot(42.0 * (10.0 + 20.0 / 60.0), 42.0), (600, 660));
        assert_eq!(task_drop_slot(42.0 * 10.6, 42.0), (630, 690));
        // 끝은 자정을 넘지 않는다.
        assert_eq!(task_drop_slot(42.0 * 23.9, 42.0), (1410, 1440));
    }
}

#[cfg(test)]
mod task_rollover_tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    fn task(title: &str, due: Option<NaiveDate>, done: bool) -> application::Task {
        domain::Task {
            id: domain::TaskId::generate(),
            title: title.to_string(),
            notes: None,
            status: if done { domain::TaskStatus::Completed } else { domain::TaskStatus::NeedsAction },
            due,
            completed_at: None,
            origin: domain::TaskOrigin::Local(domain::AccountId::generate()),
            tasklist: None,
            position: None,
            revision: domain::Revision::Unversioned,
            in_progress: false,
            parent: None,
        }
    }

    #[test]
    fn overdue_and_labels() {
        let today = d(2026, 9, 30);
        let ts = vec![
            task("a", Some(d(2026, 9, 18)), false),
            task("b", Some(d(2026, 9, 18)), true),
            task("c", Some(today), false),
            task("d", None, false),
        ];
        let o: Vec<String> = overdue_tasks(&ts, today).into_iter().map(|t| t.title).collect();
        assert_eq!(o, vec!["a"]);
        assert_eq!(due_label(d(2026, 9, 18), today, false), ("09/18".into(), true));
        assert_eq!(due_label(d(2026, 9, 18), today, true), ("09/18".into(), false));
        assert_eq!(due_label(today, today, false), ("오늘".into(), false));
        assert_eq!(due_label(d(2026, 10, 1), today, false), ("내일".into(), false));
        assert_eq!(due_label(d(2026, 9, 29), today, false), ("어제".into(), true));
        let m = open_tasks_by_date(&ts);
        assert_eq!(m.get(&d(2026, 9, 18)), Some(&vec!["a".to_string()]));
        assert_eq!(m.get(&today), Some(&vec!["c".to_string()]));
    }
}

#[cfg(test)]
mod conflict_tests {
    use super::*;

    fn tz() -> TzName {
        TzName::new("Asia/Seoul").unwrap()
    }
    fn d() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 16).unwrap()
    }
    fn item(title: &str, sh: u32, sm: u32, eh: u32, em: u32) -> OccurrenceItem {
        let when = EventTime::from_wall_clock(d().and_hms_opt(sh, sm, 0).unwrap(), d().and_hms_opt(eh, em, 0).unwrap(), tz()).unwrap();
        let e = Event::new(EventId::generate(), SourceRef::local(domain::AccountId::generate()), CalendarId::generate(), title, when.clone());
        OccurrenceItem { occurrence: Occurrence { when, original_date: d() }, event: e }
    }

    #[test]
    fn overlaps_exclude_touching_self_and_allday() {
        let a = item("A", 10, 0, 11, 0);
        let b = item("B", 11, 0, 12, 0); // 경계 접촉
        let c = item("C", 10, 30, 10, 45);
        let mut allday = item("종일", 0, 0, 1, 0);
        allday.occurrence.when = EventTime::all_day(d(), d() + Duration::days(1)).unwrap();
        let items = vec![a.clone(), b, c, allday];
        let mut draft = crate::state::EventDraft::new_event(d());
        draft.start = "10:15".into();
        draft.end = "11:00".into();
        let got = draft_conflicts(&draft, &items, &tz());
        assert_eq!(got, vec![("A".into(), "10:00–11:00".into()), ("C".into(), "10:30–10:45".into())]);
        // 편집 중인 자기 자신은 제외.
        draft.target = Some(a.event.clone());
        assert_eq!(draft_conflicts(&draft, &items, &tz()).len(), 1);
        draft.all_day = true;
        assert!(draft_conflicts(&draft, &items, &tz()).is_empty());
    }
}

#[cfg(test)]
mod dday_tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    fn tz() -> TzName {
        TzName::new("Asia/Seoul").unwrap()
    }
    fn occ(e: &Event, date: NaiveDate) -> OccurrenceItem {
        let when = EventTime::all_day(date, date + Duration::days(1)).unwrap();
        OccurrenceItem { occurrence: Occurrence { when, original_date: date }, event: e.clone() }
    }

    #[test]
    fn labels_and_nearest_occurrence() {
        let today = d(2026, 9, 30);
        assert_eq!(dday_label(d(2026, 11, 19), today), "D-50");
        assert_eq!(dday_label(today, today), "D-Day");
        assert_eq!(dday_label(d(2026, 6, 22), today), "D+100");
        let mk = |t: &str| Event::new(EventId::generate(), SourceRef::local(domain::AccountId::generate()), CalendarId::generate(), t, EventTime::all_day(d(2026, 1, 1), d(2026, 1, 2)).unwrap());
        let bday = mk("생일");
        let exam = mk("수능");
        let met = mk("사귄 날");
        let items = vec![
            occ(&bday, d(2025, 10, 20)), occ(&bday, d(2026, 10, 20)), occ(&bday, d(2027, 10, 20)),
            occ(&exam, d(2026, 11, 19)),
            occ(&met, d(2026, 6, 22)),
        ];
        let tagged = vec![met.id.to_string(), exam.id.to_string(), bday.id.to_string(), "없는 id".into()];
        let got: Vec<(String, String)> = dday_items(&tagged, &items, today, &tz()).into_iter().map(|x| (x.title, x.label)).collect();
        assert_eq!(got, vec![("생일".into(), "D-20".into()), ("수능".into(), "D-50".into()), ("사귄 날".into(), "D+100".into())]);
    }
}

#[cfg(test)]
mod lunar_input_tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    #[test]
    fn parses_lunar_dates() {
        let today = d(2026, 9, 30); // 음력 8/20
        let p = parse_natural_input("음력 1월 1일 설 준비", today).unwrap();
        assert_eq!((p.date, p.title.as_str()), (d(2027, 2, 7), "설 준비"));
        let p = parse_natural_input("할머니 생신 음력 9월9일 종일", today).unwrap();
        assert_eq!(p.date, d(2026, 10, 19));
        assert!(p.all_day);
        assert_eq!(p.title, "할머니 생신");
        // 이미 지난 음력 8/15 → 내년 추석.
        let p = parse_natural_input("음 8/15 성묘", today).unwrap();
        assert_eq!(p.date, d(2027, 9, 15));
        // "음력"만 있고 날짜 없음 → 날짜 토큰 아님(제목으로 남음).
        assert!(parse_natural_input("음력 공부", today).is_none());
    }
}

#[cfg(test)]
mod work_hours_tests {
    use super::*;

    #[test]
    fn default_duration_applies_only_to_implicit() {
        let mut d = crate::state::EventDraft::new_event(NaiveDate::from_ymd_opt(2026, 9, 16).unwrap());
        apply_default_duration(&mut d, 30);
        assert_eq!(d.end, "09:30");
        d.start = "23:00".into();
        apply_default_duration(&mut d, 120);
        assert_eq!(d.end, "23:59");
        d.auto_len = false;
        d.start = "10:00".into();
        apply_default_duration(&mut d, 30);
        assert_eq!(d.end, "23:59", "명시 범위는 그대로");
    }

    #[test]
    fn bands_and_parse() {
        let mut s = crate::state::SettingsValues::default();
        assert_eq!(work_hours(&s), (540, 1080));
        s.work_start = "10:30".into();
        s.work_end = "19:00".into();
        assert_eq!(work_hours(&s), (630, 1140));
        s.work_end = "08:00".into();
        assert_eq!(work_hours(&s), (540, 1080), "끝≤시작은 기본값");
        let wed = NaiveDate::from_ymd_opt(2026, 9, 16).unwrap();
        let b = offhours_bands(wed, (540, 1080));
        assert_eq!(b.len(), 2);
        assert!((b[0].1 - 37.5).abs() < 1e-9 && (b[1].0 - 75.0).abs() < 1e-9);
        let sat = NaiveDate::from_ymd_opt(2026, 9, 19).unwrap();
        assert_eq!(offhours_bands(sat, (540, 1080)), vec![(0.0, 100.0)]);
        let chuseok = NaiveDate::from_ymd_opt(2026, 9, 25).unwrap();
        assert_eq!(offhours_bands_kr(chuseok, (540, 1080), true), vec![(0.0, 100.0)]);
        assert_eq!(offhours_bands_kr(chuseok, (540, 1080), false).len(), 2);
    }
}

#[cfg(test)]
mod snippet_tests {
    use super::*;

    #[test]
    fn snippet_from_memo_or_location() {
        let tz = TzName::new("Asia/Seoul").unwrap();
        let d = NaiveDate::from_ymd_opt(2026, 9, 16).unwrap();
        let when = EventTime::from_wall_clock(d.and_hms_opt(9, 0, 0).unwrap(), d.and_hms_opt(10, 0, 0).unwrap(), tz).unwrap();
        let mut e = Event::new(EventId::generate(), SourceRef::local(domain::AccountId::generate()), CalendarId::generate(), "주간 회의", when);
        e.description = Some("지난주 결산 공유\n다음 분기 예산안 검토 및 확정".into());
        e.location = Some(domain::Location::new("그린팩토리"));
        assert_eq!(search_snippet(&e, "회의"), None, "제목 일치는 보조 줄 없음");
        assert_eq!(search_snippet(&e, "예산").as_deref(), Some("📝 …결산 공유 다음 분기 예산안 검토 및 확정"));
        assert_eq!(search_snippet(&e, "그린").as_deref(), Some("📍 그린팩토리"));
    }
}

#[cfg(test)]
mod progress_tests {
    use super::*;

    #[test]
    fn today_allday_fallback() {
        let d = |m: u32, dd: u32| NaiveDate::from_ymd_opt(2026, m, dd).unwrap();
        let mk = |t: &str, a: NaiveDate, b: NaiveDate| {
            let when = EventTime::all_day(a, b).unwrap();
            let e = Event::new(EventId::generate(), SourceRef::local(domain::AccountId::generate()), CalendarId::generate(), t, when.clone());
            OccurrenceItem { occurrence: Occurrence { when, original_date: a }, event: e }
        };
        let items = vec![mk("출장", d(9, 29), d(10, 2)), mk("휴가 전 정리", d(9, 30), d(10, 1))];
        assert_eq!(today_allday(&items, d(9, 30)).unwrap().0, "오늘 종일 · 휴가 전 정리");
        assert_eq!(today_allday(&items[..1], d(9, 30)).unwrap().0, "오늘 종일 · 출장 (2/3일째)");
        assert!(today_allday(&items, d(10, 5)).is_none());
    }

    #[test]
    fn allday_progress_slices() {
        let d = |m: u32, dd: u32| NaiveDate::from_ymd_opt(2026, m, dd).unwrap();
        let w = EventTime::all_day(d(9, 17), d(9, 22)).unwrap(); // 17~21, 5일
        let (f, l) = allday_progress(&w, d(9, 17), d(9, 20), d(9, 18)).unwrap();
        assert_eq!(l, "2/5일째");
        assert!((f - 0.5).abs() < 1e-9, "17~20 조각 중 17·18 경과");
        let (f2, _) = allday_progress(&w, d(9, 21), d(9, 21), d(9, 18)).unwrap();
        assert_eq!(f2, 0.0, "다음 주 조각은 아직");
        assert!(allday_progress(&w, d(9, 17), d(9, 20), d(9, 22)).is_none(), "끝남");
        let one = EventTime::all_day(d(9, 17), d(9, 18)).unwrap();
        assert!(allday_progress(&one, d(9, 17), d(9, 17), d(9, 17)).is_none(), "하루짜리 제외");
    }
}

#[cfg(test)]
mod template_tests {
    use super::*;
    use crate::state::EventDraft;

    #[test]
    fn roundtrip_template() {
        let day = NaiveDate::from_ymd_opt(2026, 9, 16).unwrap();
        let mut d = EventDraft::new_event(day);
        d.title = " 주간 회의 ".into();
        d.start = "10:00".into();
        d.end = "11:30".into();
        d.location = "https://meet.google.com/x".into();
        d.color = Some(EventColor::Hex("#D50000".into()));
        let t = template_from_draft(&d).unwrap();
        assert_eq!((t.title.as_str(), t.minutes), ("주간 회의", 90));
        let mut n = EventDraft::new_event(NaiveDate::from_ymd_opt(2026, 9, 20).unwrap());
        n.start = "14:00".into();
        apply_template(&mut n, &t);
        assert_eq!((n.title.as_str(), n.end.as_str(), n.date.day()), ("주간 회의", "15:30", 20));
        assert_eq!(n.location, "https://meet.google.com/x");
        assert_eq!(n.color, Some(EventColor::Hex("#D50000".into())));
        let list = upsert_template(&[t.clone()], crate::state::EventTemplate { minutes: 30, ..t.clone() });
        assert_eq!(list.len(), 1, "같은 제목 교체");
        assert_eq!(list[0].minutes, 30);
        assert!(template_from_draft(&EventDraft::new_event(day)).is_none(), "제목 없음");
        // 직렬화 왕복(settings 저장 형식).
        let json = serde_json::to_value(&list).unwrap();
        let v = settings_from_snapshot(vec![("eventTemplates".into(), Some(json))]);
        assert_eq!(v.templates, list);
    }
}

#[cfg(test)]
mod quarter_tests {
    use super::*;

    #[test]
    fn quarter_math() {
        let d = |y: i32, m: u32, dd: u32| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let tz = TzName::new("Asia/Seoul").unwrap();
        assert_eq!(quarter_first(d(2026, 9, 30)), d(2026, 7, 1));
        assert_eq!(quarter_first(d(2026, 10, 1)), d(2026, 10, 1));
        assert_eq!(view_title(ViewKind::Quarter, d(2026, 9, 30)), "2026년 3분기");
        assert_eq!(shift_anchor(ViewKind::Quarter, d(2026, 11, 15), 1), d(2027, 2, 15));
        let ms = quarter_months(d(2026, 8, 3), &tz, true);
        assert_eq!(ms.iter().map(|(f, _)| f.month()).collect::<Vec<_>>(), vec![7, 8, 9]);
        let w = window_for(ViewKind::Quarter, d(2026, 8, 3), true, &tz);
        // 7/1(수) 주의 월요일 6/29부터 10/1 이후까지 덮는다.
        assert_eq!(w.start.date_naive(), d(2026, 6, 29), "7/1(수) 주의 월요일");
        assert!(w.end.with_timezone(&tz.tz()).date_naive() >= d(2026, 10, 1));
    }
}

#[cfg(test)]
mod quick_add_tests {
    use super::*;

    fn at(h: u32, m: u32) -> application::chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 9, 30).unwrap().and_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn slots_and_examples() {
        assert_eq!(quick_add_slot(at(9, 51)), (NaiveDate::from_ymd_opt(2026, 9, 30).unwrap(), 600));
        assert_eq!(quick_add_slot(at(10, 0)), (NaiveDate::from_ymd_opt(2026, 9, 30).unwrap(), 630));
        assert_eq!(quick_add_slot(at(22, 40)), (NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(), 540));
        let ex = default_templates();
        assert!(ex.len() >= 6 && ex.iter().any(|t| t.title == "스탠드업" && t.minutes == 15));
        let d = quick_draft(ex.iter().find(|t| t.title == "스탠드업"), at(9, 51));
        assert_eq!((d.title.as_str(), d.start.as_str(), d.end.as_str()), ("스탠드업", "10:00", "10:15"));
        let v = quick_draft(ex.iter().find(|t| t.title == "휴가"), at(9, 51));
        assert!(v.all_day);
        let blank = quick_draft(None, at(9, 51));
        assert_eq!((blank.title.as_str(), blank.end.as_str()), ("", "11:00"));
        // 저장본이 생기면 예시 대신 저장본.
        let mut s = crate::state::SettingsValues::default();
        assert_eq!(effective_templates(&s).len(), ex.len());
        s.templates_set = true;
        assert!(effective_templates(&s).is_empty());
    }
}

#[cfg(test)]
mod dblclick_tests {
    use super::*;
    use std::time::{Duration as SD, Instant};

    #[test]
    fn double_click_window() {
        let d = NaiveDate::from_ymd_opt(2026, 9, 16).unwrap();
        let t0 = Instant::now();
        assert!(!is_double_click(None, d, 0, t0));
        assert!(is_double_click(Some((d, 0, t0)), d, 0, t0 + SD::from_millis(300)));
        assert!(!is_double_click(Some((d, 0, t0)), d, 0, t0 + SD::from_millis(600)), "느리면 아님");
        assert!(!is_double_click(Some((d, 0, t0)), d + Duration::days(1), 0, t0 + SD::from_millis(100)), "다른 날");
        assert!(!is_double_click(Some((d, 600, t0)), d, 720, t0 + SD::from_millis(100)), "다른 시각");
        assert!(blank_click_opens(true, false));
        assert!(!blank_click_opens(false, false));
        assert!(blank_click_opens(false, true));
        let v = settings_from_snapshot(vec![("newEventOn".into(), Some(serde_json::json!("single")))]);
        assert!(v.new_event_single);
        assert!(!crate::state::SettingsValues::default().new_event_single, "기본 = 더블클릭");
    }
}

#[cfg(test)]
mod tone_tests {
    use super::*;

    #[test]
    fn tones() {
        let d = |m: u32, dd: u32| NaiveDate::from_ymd_opt(2026, m, dd).unwrap();
        let hs = domain::holidays_kr::korean_holidays(2026);
        assert_eq!(day_tone(d(9, 24), &hs), "red", "추석 연휴(목)");
        assert_eq!(day_tone(d(9, 26), &hs), "red", "추석 연휴(토)는 공휴일이 우선");
        assert_eq!(day_tone(d(9, 27), &hs), "red", "일요일");
        assert_eq!(day_tone(d(9, 19), &hs), "sat");
        assert_eq!(day_tone(d(9, 23), &hs), "");
        assert_eq!(day_tone(d(9, 24), &[]), "", "공휴일 끔 → 평일");
    }
}

// ---------------------------------------------------------------------------
// 생활납기 카드 파생 테스트 (스펙 §3·§6 — Task 9)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_bill_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{Bill, BillId, BillPayment};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn bill(due_day: u8) -> Bill {
        Bill {
            id: BillId::generate(),
            name: "전기".into(),
            due_day,
            amount_hint: Some(30_000),
            memo: None,
            archived: false,
            tracked_on: None,
        }
    }

    fn pay(b: &Bill, period: &str, paid_on: NaiveDate) -> BillPayment {
        BillPayment { id: format!("{period}-{}", b.id), bill_id: b.id, period: period.into(), paid_on, amount: None }
    }

    fn life(bills: Vec<Bill>, payments: Vec<BillPayment>) -> LoadLifeResult {
        LoadLifeResult { bills, payments, subs: Vec::new(), people: Vec::new(), checkins: Vec::new(), occasions: Vec::new(), sub_payments: Vec::new(), savings: Vec::new(), person_dates: Vec::new(), gifts: Vec::new(), saving_contributions: Vec::new() }
    }

    /// anchor에서 k개월 전 달(내림차)의 완납 행 — k는 빼기 개월 수(0 = anchor 달).
    fn history(b: &Bill, ks: std::ops::RangeInclusive<u32>, anchor: NaiveDate) -> Vec<BillPayment> {
        (*ks.start()..=*ks.end())
            .filter_map(|k| anchor.checked_sub_months(Months::new(k)))
            .map(|first| pay(b, &domain::bill::period_key(first), first))
            .collect()
    }

    #[test]
    fn 납기_카드_미납_롤오버와_누적() {
        let b = bill(25);
        // due_day 25, 오늘 2026-10-04. 9월 결제 없음, 10월 없음, 8월 결제 있음 —
        // 그 이전 달은 전부 완납 이력(windows는 payments를 전체 기록으로 소비한다).
        let mut pays = history(&b, 3..=11, d(2026, 10, 1)); // 2026-07..2025-11
        pays.push(pay(&b, "2026-08", d(2026, 8, 25)));
        assert_eq!(pays.len(), 10);
        let l = life(vec![b.clone()], pays);
        let cards = bill_cards(&l, d(2026, 10, 4));
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].due, d(2026, 10, 25), "당월 due 10/25는 아직 안 지났으니 당월 표시");
        assert!(!cards[0].paid_this_month);
        assert_eq!(cards[0].missed, 1, "missed = 1(9월만 — 8월은 결제했고 10월은 아직 안 지남)");
        assert_eq!(dday_label(cards[0].due, d(2026, 10, 4)), "D-21", "D-day = due − today");

        // 오늘을 10/26로 바꾸면 당월 due가 지났으니 다음 달로 롤오버, 10월이 누적에 합류.
        let cards = bill_cards(&l, d(2026, 10, 26));
        assert_eq!(cards[0].due, d(2026, 11, 25), "지났으면 다음 달 due로 롤오버");
        assert!(!cards[0].paid_this_month);
        assert_eq!(cards[0].missed, 2, "9월 + 10월 = 2");

        // 9·10월 결제를 추가하고 오늘 10/26이면 → due 11/25, missed 0.
        let mut pays = vec![pay(&b, "2026-09", d(2026, 9, 25)), pay(&b, "2026-10", d(2026, 10, 5))];
        pays.push(pay(&b, "2026-08", d(2026, 8, 25)));
        pays.extend(history(&b, 3..=11, d(2026, 10, 1)));
        let paid_up = life(vec![b.clone()], pays);
        let cards = bill_cards(&paid_up, d(2026, 10, 26));
        assert_eq!(cards[0].due, d(2026, 11, 25));
        assert!(cards[0].paid_this_month);
        assert_eq!(cards[0].missed, 0);
    }

    #[test]
    fn 완납_당월은_카드에서_체크상태() {
        let b = bill(25);
        // payments에 당월 period가 있으면 paid_this_month = true — due는 다음 달.
        let mut pays = history(&b, 3..=11, d(2026, 10, 1));
        pays.push(pay(&b, "2026-08", d(2026, 8, 25)));
        pays.push(pay(&b, "2026-09", d(2026, 9, 25)));
        pays.push(pay(&b, "2026-10", d(2026, 10, 2)));
        let l = life(vec![b.clone()], pays);
        let cards = bill_cards(&l, d(2026, 10, 4));
        assert!(cards[0].paid_this_month);
        assert_eq!(cards[0].due, d(2026, 11, 25), "완납이면 다음 달 due 표시");
        assert_eq!(cards[0].missed, 0);

        // 기한 당일(10/25)은 아직 안 지난 것 — 롤오버 없음.
        let l2 = life(vec![b.clone()], vec![]);
        let cards = bill_cards(&l2, d(2026, 10, 25));
        assert_eq!(cards[0].due, d(2026, 10, 25), "당일은 미경과");
        assert!(!cards[0].paid_this_month);

        // 당월 완납이 기한 전이라도 카드 due는 다음 달(이번 달은 끝났으니).
        let p3 = vec![pay(&b, "2026-10", d(2026, 10, 2))];
        let l3 = life(vec![b], p3);
        let cards = bill_cards(&l3, d(2026, 10, 4));
        assert!(cards[0].paid_this_month);
        assert_eq!(cards[0].due, d(2026, 11, 25));
    }

    #[test]
    fn 미납_집계는_최근_12개월에_갇힌다() {
        let b = bill(25);
        // 당월 기한 전(10/04) — 창 12개월(2025-11..2026-10) 중 당월은 미경과로
        // 걸러지고 나머지 11개월이 전부 미납이면 11.
        assert_eq!(missed_months(&b, &[], d(2026, 10, 4)), 11);
        // 기한 경과(10/26) — 당월이 누적에 합류해 상한 12. 그 이전 밀린 달은 못 센다.
        assert_eq!(missed_months(&b, &[], d(2026, 10, 26)), 12);
        // 창 안 한 달(2026-03)을 완납하면 그 달이 빠진다.
        let payments = vec![pay(&b, "2026-03", d(2026, 3, 25))];
        assert_eq!(missed_months(&b, &payments, d(2026, 10, 4)), 10);
        // 연 경계 — 2027-01-26 기준 창 2027-01..2026-02, 당월 기한 지나 12.
        assert_eq!(missed_months(&b, &[], d(2027, 1, 26)), 12);
        // 창 12개월을 전부(당월 포함해 13개를 채워도 상한은 12) 완납 → 0.
        let all = history(&b, 0..=12, d(2026, 10, 1));
        assert_eq!(all.len(), 13, "연 경계를 넘어 당월 포함 13개월");
        assert_eq!(missed_months(&b, &all, d(2026, 10, 4)), 0);
        assert_eq!(missed_months(&b, &all, d(2026, 10, 26)), 0);

        // tracked_on None은 기존 동작(무제한 룩백)을 유지한다 — 위 단정 전부.
        let mut untracked = bill(25);
        untracked.tracked_on = None;
        assert_eq!(missed_months(&untracked, &[], d(2026, 10, 4)), 11, "None = 추적 시작일 제한 없음");
    }

    #[test]
    fn 이번_달_추적_시작_납기는_유령_누적_미납이_없다() {
        // 신규 납기 — 이번 달 tracked_on. 결제 이력이 전혀 없어도 그 이전
        // 달은 납기가 존재하지 않았으므로 미납이 아니다(당월은 미경과로
        // 걸러진다). 클리어 불가능한 유령 배지("누적 미납 11")를 막는다.
        let mut b = bill(25);
        b.tracked_on = Some(d(2026, 10, 4));
        assert_eq!(missed_months(&b, &[], d(2026, 10, 4)), 0);
        assert_eq!(
            missed_months(&b, &[], d(2026, 10, 26)),
            1,
            "추적 시작 달 자체는 기한 경과 후 실미납 1로 센다(유령이 아니다)"
        );

        // 다음 달에도 그 1개(10월)만 — 이전 달은 여전히 제외.
        assert_eq!(missed_months(&b, &[], d(2026, 11, 26)), 2, "10월+11월 — 추적 시작 이후 달만");
    }

    #[test]
    fn 추적_시작_이전_달은_누적에서_뺀다() {
        // 3개월 전(2026-07) 추적 시작 — 창 12개월 중 2026-07 이전 달(2025-11
        // ..2026-06, 8개)은 제외되고 7·8·9월만 후보. 당월(10월)은 기한 전이라 3.
        let mut b = bill(25);
        b.tracked_on = Some(d(2026, 7, 10));
        assert_eq!(missed_months(&b, &[], d(2026, 10, 4)), 3);
        assert_eq!(missed_months(&b, &[], d(2026, 10, 26)), 4, "기한 경과 후 당월 합류 — 7~10월");

        // tracked 당월(7월)을 완납하면 1개가 빠진다 — 경계 달은 추적 창에 포함.
        let pays = vec![pay(&b, "2026-07", d(2026, 7, 25))];
        assert_eq!(missed_months(&b, &pays, d(2026, 10, 4)), 2);
    }

    #[test]
    fn 짧은_달_클램프와_무효_납기일() {
        // due_day 31 — 2026-02는 28일로 클램프돼도 경과했으면 미납. 2026-04-01
        // 기준 창 2026-04..2025-05에서 4월(4/31)은 아직 미경과로 빠지고 3/31·2/28을
        // 포함한 나머지 11개월이 경과 → 11(말일 납기는 당월 판정이 그 달 끝에야 켜진다).
        let b = bill(31);
        assert_eq!(missed_months(&b, &[], d(2026, 4, 1)), 11);
        // due_day 29 — 2026-02는 28일로 클램프(< 3/30). 3/30 기준 당월(3/29) 포함 12.
        let b29 = bill(29);
        assert_eq!(missed_months(&b29, &[], d(2026, 3, 30)), 12);
        // 윤년 — 2024-02는 29일 그대로 창에 들어간다(클램프 없음·미판정 스킵 없음).
        assert_eq!(missed_months(&b29, &[], d(2024, 3, 30)), 12);
        // 무효한 due_day(저장될 수 없지만 방어) — 판정 불가, 미납 집계에서 뺀다.
        let bad = bill(0);
        assert_eq!(missed_months(&bad, &[], d(2026, 10, 4)), 0);
    }

    #[test]
    fn 카드_정렬은_미납_먼저_due_오름차순() {
        let a = bill(20);
        let c = bill(5);
        let e = bill(25);
        let l = life(vec![a.clone(), c.clone(), e.clone()], vec![]);
        let cards = bill_cards(&l, d(2026, 10, 4));
        let due_days: Vec<u8> = cards.iter().map(|x| x.bill.due_day).collect();
        assert_eq!(due_days, vec![5, 20, 25], "미납끼리는 due 오름차순");

        // 5일짜리를 당월 완납하면 맨 뒤로 — 미납이 먼저다.
        let p = vec![pay(&c, "2026-10", d(2026, 10, 1))];
        let l = life(vec![a, c.clone(), e], p);
        let cards = bill_cards(&l, d(2026, 10, 4));
        let due_days: Vec<u8> = cards.iter().map(|x| x.bill.due_day).collect();
        assert_eq!(due_days, vec![20, 25, 5], "완납 카드는 미납 뒤로");
        assert!(cards[0].due < cards[1].due);
        assert_eq!(cards[2].due, d(2026, 11, 5), "완납 카드 due도 다음 달");
    }

    #[test]
    fn 보관된_납기는_카드에서_뺀다() {
        let mut b = bill(25);
        b.archived = true;
        let l = life(vec![b], vec![]);
        assert!(bill_cards(&l, d(2026, 10, 4)).is_empty());
    }

    // ── 이번달 생활비 합계(monthly_bill_summary) ─────────────────────────────

    /// 실납부액이 있는 완납 행 — 위 `pay`(건너뛰기 None)와 짝을 이룬다.
    fn pay_amt(b: &Bill, period: &str, amount: i64, paid_on: NaiveDate) -> BillPayment {
        BillPayment {
            id: format!("{period}-{}", b.id),
            bill_id: b.id,
            period: period.into(),
            paid_on,
            amount: Some(amount),
        }
    }

    #[test]
    fn 항목이_없으면_이번달_생활비도_전부_0이다() {
        let s = monthly_bill_summary(&[], &[], d(2026, 10, 4));
        assert_eq!(s.total, 0);
        assert_eq!(s.paid, 0);
        assert_eq!(s.remaining, 0);
    }

    #[test]
    fn 전체_미납은_예상합이_곧_남음이다() {
        let a = bill(10);
        let c = bill(25);
        let s = monthly_bill_summary(&[a, c], &[], d(2026, 10, 4));
        assert_eq!(s.total, 60_000, "두 항목 amount_hint 합");
        assert_eq!(s.paid, 0);
        assert_eq!(s.remaining, 60_000);
    }

    #[test]
    fn 힌트_없는_납기는_합계에서_0으로_더한다() {
        // 월 예상(monthly_cost_items)과 같은 식 — 힌트 없음은 0 기여.
        let mut b = bill(25);
        b.amount_hint = None;
        let s = monthly_bill_summary(&[b], &[], d(2026, 10, 4));
        assert_eq!(s.total, 0);
        assert_eq!(s.remaining, 0);
    }

    #[test]
    fn 일부_납부는_실납액만_빼서_남음을_낸다() {
        let a = bill(10);
        let c = bill(25);
        let pays = vec![pay_amt(&c, "2026-10", 25_000, d(2026, 10, 2))];
        let s = monthly_bill_summary(&[a, c], &pays, d(2026, 10, 4));
        assert_eq!(s.total, 60_000);
        assert_eq!(s.paid, 25_000, "이번달 완납 기록의 실납액만");
        assert_eq!(s.remaining, 35_000);
    }

    #[test]
    fn 실납부액을_건너뛴_완납은_실납_0이다() {
        // 건너뛰기(None) 기록은 금액을 모른다 — 합에서 0 기여.
        let a = bill(10);
        let pays = vec![pay(&a, "2026-10", d(2026, 10, 2))];
        let s = monthly_bill_summary(&[a], &pays, d(2026, 10, 4));
        assert_eq!(s.paid, 0);
        assert_eq!(s.remaining, 30_000);
    }

    #[test]
    fn 전체_납부면_남음이_0이다() {
        let a = bill(10);
        let c = bill(25);
        let pays = vec![
            pay_amt(&a, "2026-10", 30_000, d(2026, 10, 2)),
            pay_amt(&c, "2026-10", 30_000, d(2026, 10, 3)),
        ];
        let s = monthly_bill_summary(&[a, c], &pays, d(2026, 10, 4));
        assert_eq!(s.total, 60_000);
        assert_eq!(s.paid, 60_000);
        assert_eq!(s.remaining, 0);
    }

    #[test]
    fn 초과_납부는_남음이_음수로_남는다() {
        let a = bill(10); // hint 30_000
        let pays = vec![pay_amt(&a, "2026-10", 40_000, d(2026, 10, 2))];
        let s = monthly_bill_summary(&[a], &pays, d(2026, 10, 4));
        assert_eq!(s.paid, 40_000);
        assert_eq!(s.remaining, -10_000, "클램프 없음 — 완료 처리는 표시 몫");
    }

    #[test]
    fn 보관된_납기는_합계와_실납에서_모두_뺀다() {
        // 대상 기준은 섹션 표시(bill_cards)와 같다 — 보관된 납기는 합계에서
        // 빠지고, 그 납기의 당월 완납 기록도 실납에 더하지 않는다.
        let mut gone = bill(5);
        gone.archived = true;
        let live = bill(25);
        let pays = vec![pay_amt(&gone, "2026-10", 30_000, d(2026, 10, 1))];
        let s = monthly_bill_summary(&[gone, live], &pays, d(2026, 10, 4));
        assert_eq!(s.total, 30_000, "활성 납기 1건만");
        assert_eq!(s.paid, 0, "보관된 납기의 기록은 실납에도 안 더한다");
        assert_eq!(s.remaining, 30_000);
    }

    #[test]
    fn 다음달_완납_기록은_이번달_합계에서_뺀다() {
        let a = bill(10);
        let pays = vec![pay_amt(&a, "2026-11", 30_000, d(2026, 11, 2))];
        let s = monthly_bill_summary(&[a], &pays, d(2026, 10, 4));
        assert_eq!(s.paid, 0, "기간 키가 다르면 다른 달");
        assert_eq!(s.remaining, 30_000);
    }
}

// ---------------------------------------------------------------------------
// 생활 구독 카드 파생 테스트 (스펙 §3·§6 — Task 10)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_sub_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{SubCycle, SubStatus, Subscription, SubscriptionId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn sub(name: &str, cycle: SubCycle, anchor: NaiveDate, status: SubStatus) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: name.into(),
            amount: 13_500,
            cycle,
            anchor_on: anchor,
            status,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: None,
            paused_until: None,
            sort_order: 0,
        }
    }

    fn life(subs: Vec<Subscription>) -> LoadLifeResult {
        LoadLifeResult { bills: Vec::new(), payments: Vec::new(), subs, people: Vec::new(), checkins: Vec::new(), occasions: Vec::new(), sub_payments: Vec::new(), savings: Vec::new(), person_dates: Vec::new(), gifts: Vec::new(), saving_contributions: Vec::new() }
    }

    #[test]
    fn 구독_카드는_active_paused_cancelled_순으로_정렬한다() {
        let cancelled = sub("해지한것", SubCycle::Monthly, d(2026, 1, 10), SubStatus::Cancelled);
        let paused = sub("멈춘것", SubCycle::Monthly, d(2026, 2, 20), SubStatus::Paused);
        let late = sub("늦은것", SubCycle::Monthly, d(2026, 10, 28), SubStatus::Active);
        let early = sub("이른것", SubCycle::Monthly, d(2026, 9, 17), SubStatus::Active);
        // 입력 순서를 일부러 섞는다 — 정렬이 만든 순서만 본다.
        let l = life(vec![cancelled.clone(), paused.clone(), late.clone(), early.clone()]);
        let cards = sub_cards(&l, d(2026, 10, 4));
        let names: Vec<&str> = cards.iter().map(|c| c.sub.name.as_str()).collect();
        assert_eq!(names, vec!["이른것", "늦은것", "멈춘것", "해지한것"],
            "Active(next_due 오름차순) → Paused → Cancelled(최하단)");
        // 같은 Active끼리는 next_due 오름차순.
        assert!(cards[0].next_due < cards[1].next_due);
    }

    #[test]
    fn next_due는_active만_있다() {
        let active = sub("활성", SubCycle::Yearly, d(2026, 1, 31), SubStatus::Active);
        let paused = sub("일시정지", SubCycle::Monthly, d(2026, 1, 10), SubStatus::Paused);
        let cancelled = sub("해지", SubCycle::Monthly, d(2026, 1, 10), SubStatus::Cancelled);
        let cards = sub_cards(&life(vec![active, paused, cancelled]), d(2026, 10, 4));
        assert_eq!(cards.len(), 3);
        assert_eq!(cards[0].next_due, Some(d(2027, 1, 31)), "Active — anchor 파생 다음 결제일");
        assert_eq!(cards[1].next_due, None, "Paused는 D-day·월 합계 제외");
        assert_eq!(cards[2].next_due, None, "Cancelled는 D-day·월 합계 제외");
    }

    #[test]
    fn 해지_전환은_다음_결제일을_잃고_순서가_내려간다() {
        let s = sub("넷플릭스", SubCycle::Monthly, d(2026, 9, 17), SubStatus::Active);
        let l = life(vec![s.clone()]);
        let cards = sub_cards(&l, d(2026, 10, 4));
        assert_eq!(cards[0].next_due, Some(d(2026, 10, 17)));
        // 해지(Cancelled) 전환 후 — next_due None, 같은 life에서 Cancelled 정렬로 내려감.
        let mut cancelled = s;
        cancelled.status = SubStatus::Cancelled;
        cancelled.cancelled_on = Some(d(2026, 10, 4));
        let cards = sub_cards(&life(vec![cancelled]), d(2026, 10, 4));
        assert_eq!(cards[0].next_due, None, "해지 행은 D-day 없음");
    }
}

// ---------------------------------------------------------------------------
// 경조사(v13) 올해 합계 파생 테스트
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_occasion_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{Occasion, OccasionId, OccasionKind};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn occasion(date: NaiveDate, amount: Option<i64>) -> Occasion {
        Occasion {
            id: OccasionId::generate(),
            kind: OccasionKind::Wedding,
            name: "김철수".into(),
            date,
            amount,
            memo: None,
            direction: domain::OccasionDirection::Sent,
            remind_days: None,
            relation: None,
        }
    }

    fn life(occasions: Vec<Occasion>) -> LoadLifeResult {
        LoadLifeResult {
            bills: Vec::new(),
            payments: Vec::new(),
            subs: Vec::new(),
            people: Vec::new(),
            checkins: Vec::new(),
            occasions,
            sub_payments: Vec::new(),
            savings: Vec::new(),
            person_dates: Vec::new(),
            gifts: Vec::new(),
            saving_contributions: Vec::new(),
        }
    }

    #[test]
    fn 올해_합계는_연도_경계에서_갈라난다() {
        // 작년 12월 vs 올해 1월 — 문자열·월 감각이 아니라 연도 등호로만 판정.
        let l = life(vec![
            occasion(d(2025, 12, 31), Some(30_000)),
            occasion(d(2026, 1, 1), Some(50_000)),
            occasion(d(2026, 10, 3), Some(100_000)),
        ]);
        let (sum, n) = occasion_year_total(&l, d(2026, 10, 5));
        assert_eq!(sum, 150_000, "작년 12월은 올해 합계에서 제외");
        assert_eq!(n, 2, "올해 1월·10월 두 건");
        // 연말 하루 전후 — 12월 31일 기준엔 그해 행만.
        let (sum, n) = occasion_year_total(&l, d(2025, 12, 31));
        assert_eq!(sum, 30_000);
        assert_eq!(n, 1);
    }

    #[test]
    fn 금액_미입력은_합계_제외_건수_포함이다() {
        let l = life(vec![
            occasion(d(2026, 3, 1), Some(50_000)),
            occasion(d(2026, 5, 5), None),
        ]);
        let (sum, n) = occasion_year_total(&l, d(2026, 10, 5));
        assert_eq!(sum, 50_000, "None은 합계에서 뺀다");
        assert_eq!(n, 2, "None도 기록된 경조사 — 건수엔 포함");
    }

    #[test]
    fn 빈_장부는_합계도_건수도_0이다() {
        let (sum, n) = occasion_year_total(&life(vec![]), d(2026, 10, 5));
        assert_eq!((sum, n), (0, 0));
    }

    #[test]
    fn 올해_요약은_종류별_합계를_낸다() {
        let mut wedding = occasion(d(2026, 10, 3), Some(50_000));
        wedding.kind = OccasionKind::Wedding;
        let mut funeral = occasion(d(2026, 5, 5), Some(30_000));
        funeral.kind = OccasionKind::Funeral;
        let mut last_year = occasion(d(2025, 12, 31), Some(999_999));
        last_year.kind = OccasionKind::Wedding;

        let (sum, n, by_kind) =
            occasion_year_summary(&[wedding, funeral, last_year], 2026);
        assert_eq!(sum, 80_000, "올해 행만 합산");
        assert_eq!(n, 2, "연도 필터가 건수에도 적용된다");
        assert_eq!(
            by_kind.get("결혼"),
            Some(&50_000),
            "종류 키는 한글 표기(display) — 배지와 같은 라벨"
        );
        assert_eq!(by_kind.get("장례"), Some(&30_000));
        assert_eq!(by_kind.len(), 2, "작년 행은 맵에서도 제외");
    }

    #[test]
    fn 올해_요약에서_미입력은_합계_제외_건수_포함이다() {
        let mut bare = occasion(d(2026, 5, 5), None);
        bare.kind = OccasionKind::Funeral;
        let mut paid = occasion(d(2026, 6, 6), Some(30_000));
        paid.kind = OccasionKind::Funeral;

        let (sum, n, by_kind) = occasion_year_summary(&[bare, paid], 2026);
        assert_eq!(sum, 30_000, "None은 합계·맵에서 제외");
        assert_eq!(n, 2, "None도 기록된 경조사 — 건수엔 포함");
        assert_eq!(by_kind.get("장례"), Some(&30_000), "None 행은 종류별 맵에도 없다");
    }

    #[test]
    fn 종류별_합계_키는_관계_결합_라벨이다() {
        // v17 — 같은 장례라 관계가 다르면 칩이 갈라진다(부모상·본인상), 관계
        // 없는 행은 기존 표기("장례") 그대로 묶인다. 키는 행 배지와 같은 라벨.
        let mut parent = occasion(d(2026, 4, 1), Some(30_000));
        parent.kind = OccasionKind::Funeral;
        parent.relation = Some("부모".into());
        let mut self_ = occasion(d(2026, 5, 1), Some(20_000));
        self_.kind = OccasionKind::Funeral;
        self_.relation = Some("본인".into());
        let mut plain = occasion(d(2026, 6, 1), Some(10_000));
        plain.kind = OccasionKind::Funeral;
        let mut dol = occasion(d(2026, 7, 1), Some(50_000));
        dol.kind = OccasionKind::FirstBirthday;
        dol.relation = Some("자녀".into());

        let (_, n, by_kind) =
            occasion_year_summary(&[parent, self_, plain, dol], 2026);
        assert_eq!(n, 4);
        assert_eq!(by_kind.get("부모상"), Some(&30_000));
        assert_eq!(by_kind.get("본인상"), Some(&20_000));
        assert_eq!(by_kind.get("장례"), Some(&10_000), "관계 없는 행은 기존 표기");
        assert_eq!(by_kind.get("자녀 돌잔치"), Some(&50_000));
        assert_eq!(by_kind.len(), 4, "결합 라벨별로 갈라진다");
    }
}

// ---------------------------------------------------------------------------
// 생활 캘린더 합성 칩 전개 테스트 (스펙 §7 — Task 12)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_chip_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{
        Bill, BillId, BillPayment, Person, PersonId, SubCycle, SubStatus, Subscription,
        SubscriptionId,
    };

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn bill(name: &str, due_day: u8) -> Bill {
        Bill {
            id: BillId::generate(),
            name: name.into(),
            due_day,
            amount_hint: Some(30_000),
            memo: None,
            archived: false,
            tracked_on: None,
        }
    }

    fn sub(name: &str, cycle: SubCycle, anchor: NaiveDate, status: SubStatus) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: name.into(),
            amount: 13_500,
            cycle,
            anchor_on: anchor,
            status,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: None,
            paused_until: None,
            sort_order: 0,
        }
    }

    fn pay(b: &Bill, period: &str) -> BillPayment {
        BillPayment {
            id: format!("{period}-{}", b.id),
            bill_id: b.id,
            period: period.into(),
            paid_on: d(2026, 10, 1),
            amount: None,
        }
    }

    fn life(bills: Vec<Bill>, payments: Vec<BillPayment>, subs: Vec<Subscription>) -> LoadLifeResult {
        LoadLifeResult { bills, payments, subs, people: Vec::new(), checkins: Vec::new(), occasions: Vec::new(), sub_payments: Vec::new(), savings: Vec::new(), person_dates: Vec::new(), gifts: Vec::new(), saving_contributions: Vec::new() }
    }

    /// 한 달짜리 창(포함).
    fn month(y: i32, m: u32) -> (i32, u32, i32, u32) {
        (y, m, y, m)
    }

    #[test]
    fn 오버레이_전개_월말과_토글() {
        let b31 = bill("관리비", 31);
        let active = sub("넷플릭스", SubCycle::Monthly, d(2026, 9, 17), SubStatus::Active);
        let paused = sub("멈춘구독", SubCycle::Monthly, d(2026, 9, 17), SubStatus::Paused);
        let today = d(2026, 10, 4);
        let l = life(vec![b31.clone()], vec![], vec![active.clone(), paused.clone()]);

        // 2026-10 창 — due_day 31 납기(10/31) + 앵커 9/17 월간 구독(10/17).
        // Paused 구독은 회차가 없다.
        let chips = life_chips(&l, today, month(2026, 10), true, true, false);
        let dates: Vec<NaiveDate> = chips.iter().map(|c| c.date).collect();
        assert_eq!(dates, vec![d(2026, 10, 17), d(2026, 10, 31)], "날짜 오름차순");
        assert_eq!(chips[0].kind, LifeChipKind::Subscription);
        assert_eq!(chips[0].label, "넷플릭스");
        assert_eq!(chips[0].id, active.id.to_string(), "id는 클릭 점프용 원본 식별자");
        assert_eq!(chips[1].kind, LifeChipKind::Bill);
        assert_eq!(chips[1].label, "관리비");
        assert_eq!(chips[1].id, b31.id.to_string());

        // 월말 클램프 — 2026-02 창이면 due_day 31이 2/28로 붙는다.
        let chips = life_chips(&l, today, month(2026, 2), true, false, false);
        assert_eq!(chips.len(), 1);
        assert_eq!(chips[0].date, d(2026, 2, 28), "31일 납기는 2월 말일로 클램프");

        // bills_on=false → 납기 칩 없음, 구독만. subs_on=false → 구독 칩 없음.
        let chips = life_chips(&l, today, month(2026, 10), false, true, false);
        assert_eq!(chips.len(), 1);
        assert_eq!(chips[0].kind, LifeChipKind::Subscription);
        let chips = life_chips(&l, today, month(2026, 10), true, false, false);
        assert_eq!(chips.len(), 1);
        assert_eq!(chips[0].kind, LifeChipKind::Bill);

        // 창 경계 — 과거 달 창엔 구독 회차가 없다(전개는 next_due, 즉 오늘
        // 이후 첫 회차부터다).
        assert!(
            life_chips(&l, today, month(2026, 9), false, true, false).is_empty(),
            "9월 창: 앵커 9/17은 과거 회차라 전개 안 함"
        );
        // 창 끝을 넘어 전개하지 않는다 — 12월 창은 12/17 한 회차(11/17은 창 밖).
        assert_eq!(
            life_chips(&l, today, month(2026, 12), false, true, false),
            vec![LifeChip {
                date: d(2026, 12, 17),
                label: "넷플릭스".into(),
                kind: LifeChipKind::Subscription,
                id: active.id.to_string(),
            }]
        );
        // 두 달 창 — 납기는 매달, 구독은 창 내 회차만.
        let b25 = bill("전기", 25);
        let l2 = life(vec![b25], vec![], vec![active.clone()]);
        let chips = life_chips(&l2, today, (2026, 9, 2026, 10), true, true, false);
        let dates: Vec<NaiveDate> = chips.iter().map(|c| c.date).collect();
        assert_eq!(
            dates,
            vec![d(2026, 9, 25), d(2026, 10, 17), d(2026, 10, 25)],
            "납기는 창 내 매달 due, 구독은 9/17(과거) 미전개·10/17만"
        );
        // 역전 창(끝 < 시작)은 빈 결과.
        assert!(life_chips(&l, today, (2026, 10, 2026, 9), true, true, false).is_empty());
    }

    #[test]
    fn 오버레이는_완납_당월을_숨긴다() {
        let b = bill("전기", 25);
        // 9월만 완납 — 9월 창에선 그 달 칩이 숨고, 10월 창에선 그대로 보인다.
        let l = life(vec![b.clone()], vec![pay(&b, "2026-09")], vec![]);
        assert!(
            life_chips(&l, d(2026, 10, 4), month(2026, 9), true, false, false).is_empty(),
            "payments에 그 달 period가 있으면 그 달 납기 칩 없음"
        );
        let chips = life_chips(&l, d(2026, 10, 4), month(2026, 10), true, false, false);
        assert_eq!(chips.len(), 1);
        assert_eq!(chips[0].date, d(2026, 10, 25));

        // 다른 납기의 완납 행은 숨기지 않는다 — (bill_id, period) 조합만 본다.
        let other = bill("관리비", 25);
        let l2 = life(vec![b.clone(), other.clone()], vec![pay(&other, "2026-09")], vec![]);
        let chips = life_chips(&l2, d(2026, 10, 4), month(2026, 9), true, false, false);
        assert_eq!(chips.len(), 1, "완납된 건 관리비만 숨는다");
        assert_eq!(chips[0].label, "전기");
        assert_eq!(chips[0].date, d(2026, 9, 25));

        // 보관(archived) 납기는 전개하지 않는다.
        let mut gone = bill("보관한것", 25);
        gone.archived = true;
        let l3 = life(vec![gone], vec![], vec![]);
        assert!(life_chips(&l3, d(2026, 10, 4), month(2026, 10), true, true, false).is_empty());
    }

    #[test]
    fn 앵커가_과거인_구독의_창_내_회차() {
        let today = d(2026, 10, 4);
        // 월말 앵커(2026-01-31) — 클램프 회차를 거쳐도 앵커 일자가 복귀한다.
        let eom = sub("월말구독", SubCycle::Monthly, d(2026, 1, 31), SubStatus::Active);
        let l = life(vec![], vec![], vec![eom.clone()]);
        let chips = life_chips(&l, today, (2026, 10, 2026, 12), false, true, false);
        let dates: Vec<NaiveDate> = chips.iter().map(|c| c.date).collect();
        assert_eq!(
            dates,
            vec![d(2026, 10, 31), d(2026, 11, 30), d(2026, 12, 31)],
            "10/31 → 11/30(클램프) → 12/31(앵커 일자 복귀)"
        );

        // 연간 구독 — 2/29 앵커의 다음 회차는 2027-02-28(클램프).
        let yearly = sub("연간구독", SubCycle::Yearly, d(2024, 2, 29), SubStatus::Active);
        let ly = life(vec![], vec![], vec![yearly.clone()]);
        assert!(life_chips(&ly, today, (2026, 10, 2026, 12), false, true, false).is_empty());
        let chips = life_chips(&ly, today, (2026, 10, 2027, 2), false, true, false);
        assert_eq!(chips.len(), 1);
        assert_eq!(chips[0].date, d(2027, 2, 28), "2/29 연간 anchor — 2027년은 2/28로 클램프");
        assert_eq!(chips[0].id, yearly.id.to_string());
    }

    #[test]
    fn 칩은_날짜별로_묶여_조회된다() {
        let b5 = bill("보험", 5);
        let s = sub("넷플릭스", SubCycle::Monthly, d(2026, 9, 17), SubStatus::Active);
        let l = life(vec![b5], vec![], vec![s]);
        let chips = life_chips(&l, d(2026, 10, 4), month(2026, 10), true, true, false);
        let map = chips_by_date(chips);
        assert_eq!(map.len(), 2);
        assert_eq!(map[&d(2026, 10, 5)][0].label, "보험");
        assert_eq!(map[&d(2026, 10, 17)][0].label, "넷플릭스");
        assert_eq!(map[&d(2026, 10, 17)][0].kind, LifeChipKind::Subscription);
    }

    fn person(name: &str, birthday: Option<NaiveDate>, archived: bool) -> Person {
        Person {
            id: PersonId::generate(),
            name: name.into(),
            relation: "가족".into(),
            cycle_days: 30,
            memo: None,
            archived,
            birthday,
            favorite: false,
        }
    }

    #[test]
    fn 생일_칩은_다음_생일이_창_안일_때만_나온다() {
        let today = d(2026, 10, 4);
        let mom = person("어머니", Some(d(1960, 10, 20)), false);
        let mut l = life(vec![], vec![], vec![]);
        l.people = vec![
            mom.clone(),
            person("보관인", Some(d(1960, 10, 20)), true),
            person("생일없음", None, false),
            person("내년생일", Some(d(1990, 3, 1)), false),
        ];
        // 10월 창 — 어머니의 다음 생일(10/20)만. 보관·생일 미기입은 제외.
        assert_eq!(
            life_chips(&l, today, month(2026, 10), false, false, true),
            vec![LifeChip {
                date: d(2026, 10, 20),
                label: "어머니".into(),
                kind: LifeChipKind::Birthday,
                id: mom.id.to_string(),
            }]
        );
        // 토글 꺼짐 → 생일 칩 없음.
        assert!(life_chips(&l, today, month(2026, 10), false, false, false).is_empty());
        // 다음 생일이 2027-03-01인 사람 — 그 해 창에만 나온다.
        let chips = life_chips(&l, today, (2027, 2, 2027, 3), false, false, true);
        assert_eq!(chips.len(), 1);
        assert_eq!(chips[0].date, d(2027, 3, 1));
        assert_eq!(chips[0].label, "내년생일");
    }

    #[test]
    fn 같은_날짜_순서는_납기_구독_생일이다() {
        let today = d(2026, 10, 4);
        let b = bill("전기", 20);
        let s = sub("넷플릭스", SubCycle::Monthly, d(2026, 9, 20), SubStatus::Active);
        let mom = person("어머니", Some(d(1960, 10, 20)), false);
        let mut l = life(vec![b], vec![], vec![s]);
        l.people = vec![mom];
        let chips = life_chips(&l, today, month(2026, 10), true, true, true);
        let kinds: Vec<LifeChipKind> = chips.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, vec![LifeChipKind::Bill, LifeChipKind::Subscription, LifeChipKind::Birthday]);
        assert!(chips.iter().all(|c| c.date == d(2026, 10, 20)));
    }
}

// ---------------------------------------------------------------------------
// 생활 인간관계 카드 파생 테스트 (스펙 §3·§6 — Task 11)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_person_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{Checkin, Person, PersonId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn person(name: &str, cycle: u32) -> Person {
        Person {
            id: PersonId::generate(),
            name: name.into(),
            relation: "친구".into(),
            cycle_days: cycle,
            memo: None,
            archived: false,
            birthday: None,
            favorite: false,
        }
    }

    fn checkin(p: &Person, on: NaiveDate) -> Checkin {
        Checkin { id: format!("ck-{}", p.name), person_id: p.id, checked_on: on, memo: None }
    }

    fn life(people: Vec<Person>, checkins: Vec<Checkin>) -> LoadLifeResult {
        LoadLifeResult { bills: Vec::new(), payments: Vec::new(), subs: Vec::new(), people, checkins, occasions: Vec::new(), sub_payments: Vec::new(), savings: Vec::new(), person_dates: Vec::new(), gifts: Vec::new(), saving_contributions: Vec::new() }
    }

    #[test]
    fn 체크인_없는_사람은_기록없음_연체다() {
        let p = person("기록없는", 7);
        let cards = person_cards(&life(vec![p], vec![]), d(2026, 10, 4));
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].last, None, "last = MAX(checked_on) — 기록 없으면 None");
        assert_eq!(cards[0].elapsed, None, "경과도 None — UI는 '기록 없음'으로 표시");
        assert!(cards[0].overdue, "기록 없으면 항상 연체");
    }

    #[test]
    fn 경과와_연체는_마지막_체크인_하나만_본다() {
        let p = person("일주일", 7);
        // 오래된 기록이 먼저 들어와도 last는 최근(MAX)이어야 한다.
        let l = life(vec![p.clone()], vec![
            checkin(&p, d(2026, 9, 20)),
            checkin(&p, d(2026, 9, 27)),
        ]);
        let cards = person_cards(&l, d(2026, 10, 4));
        assert_eq!(cards[0].last, Some(d(2026, 9, 27)), "last = MAX(checked_on)");
        assert_eq!(cards[0].elapsed, Some(7), "9/27 → 10/4 = 7일");
        assert!(!cards[0].overdue, "7일 주기 7일 경과 = 미연체(엄격 >)");

        // 하루 지나면 8일 > 7 — 연체로.
        let cards = person_cards(&l, d(2026, 10, 5));
        assert_eq!(cards[0].elapsed, Some(8));
        assert!(cards[0].overdue);
    }

    #[test]
    fn 정렬은_연체_먼저_같은_군에선_경과_큰_순이다() {
        let none = person("기록없음", 30); // None — 연체군 최상단
        let stale = person("많이지남", 7); // 9/14 → 20일, 연체
        let mid = person("조금지남", 7); // 9/20 → 14일, 연체
        let fresh = person("최근", 30); // 10/3 → 1일, 미연체
        let zero = person("오늘", 30); // 10/4 → 0일, 미연체
        let l = life(
            vec![fresh.clone(), zero.clone(), mid.clone(), none.clone(), stale.clone()],
            vec![
                checkin(&fresh, d(2026, 10, 3)),
                checkin(&zero, d(2026, 10, 4)),
                checkin(&mid, d(2026, 9, 20)),
                checkin(&stale, d(2026, 9, 14)),
            ],
        );
        let cards = person_cards(&l, d(2026, 10, 4));
        let names: Vec<&str> = cards.iter().map(|c| c.person.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["기록없음", "많이지남", "조금지남", "최근", "오늘"],
            "연체(기록 없음 → 경과 큰 순) → 미연체(경과 큰 순)"
        );
        assert!(cards[0].overdue && cards[2].overdue && !cards[3].overdue && !cards[4].overdue);
    }

    #[test]
    fn 보관된_사람은_카드에서_뺀다() {
        let mut p = person("지운사람", 7);
        p.archived = true;
        let l = life(vec![p], vec![]);
        assert!(person_cards(&l, d(2026, 10, 4)).is_empty());
    }

    #[test]
    fn 마감_임박은_주기_3일_전에_들어온다() {
        // v16 연락 주기 현황 — 경과일 >= cycle_days − 3.
        let p = person("일주일", 7);
        let mk = |on: NaiveDate| life(vec![p.clone()], vec![checkin(&p, on)]);
        // 경계 — 3일 전(경과 4)부터 임박, 그 전날(경과 3)은 아직.
        assert!(person_cards(&mk(d(2026, 9, 30)), d(2026, 10, 4))[0].due_soon, "경과 4 ≥ 7−3");
        assert!(!person_cards(&mk(d(2026, 10, 1)), d(2026, 10, 4))[0].due_soon, "경과 3 < 4");
        // 연체(경과 9 > 7)에 들어가도 임박은 true로 남는다 — 배지 갈아타기가
        // 아니라 "지금 연락해야 한다"의 연속 표기다.
        let overdue_card = person_cards(&mk(d(2026, 9, 25)), d(2026, 10, 4))[0].clone();
        assert!(overdue_card.overdue && overdue_card.due_soon);
        // 주기보다 짧은 여유 — 임박 아님.
        assert!(!person_cards(&mk(d(2026, 10, 2)), d(2026, 10, 4))[0].due_soon, "경과 2");
    }

    #[test]
    fn 기록_없는_사람은_임박이_아니라_연체다() {
        // due_soon은 경과일이 있어야 판정한다 — 기록 없음은 overdue가 담당.
        let p = person("기록없는", 7);
        let card = person_cards(&life(vec![p], vec![]), d(2026, 10, 4))[0].clone();
        assert!(card.overdue);
        assert!(!card.due_soon, "경과 없음 — 임박 아님");
    }

    #[test]
    fn 짧은_주기도_정수_비교로_안전하다() {
        // cycle_days − 3이 음수(주기 2)여도 부호 없는 언더플로 없이 판정한다
        // — 비교는 i64로 한다.
        let p = person("이틀", 2);
        let l = life(vec![p.clone()], vec![checkin(&p, d(2026, 10, 3))]);
        let card = person_cards(&l, d(2026, 10, 4))[0].clone();
        assert_eq!(card.elapsed, Some(1));
        assert!(card.due_soon, "주기 2 — 경과 1 ≥ 2−3(−1) — 임박");
        assert!(!card.overdue, "경과 1 ≤ 2 — 미연체");
    }

    #[test]
    fn 즐겨찾기는_연체군보다_맨_위다() {
        // v16 — 기존 정렬 키(연체 먼저·경과 큰 순) 앞에 favorite DESC.
        let mut stale = person("연체", 7); // 9/14 → 20일, 연체군 원래 1등
        stale.favorite = true;
        let fresh = person("최근", 30); // 10/3 → 1일, 미연체
        let l = life(
            vec![fresh.clone(), stale.clone()],
            vec![checkin(&fresh, d(2026, 10, 3)), checkin(&stale, d(2026, 9, 14))],
        );
        let cards = person_cards(&l, d(2026, 10, 4));
        let names: Vec<&str> = cards.iter().map(|c| c.person.name.as_str()).collect();
        assert_eq!(names, vec!["연체", "최근"], "즐겨찾기가 연체보다 앞선다");
        // 즐겨찾기 둘 사이에선 기존 키(연체 먼저·경과 큰 순)가 그대로 적용된다.
        let mut fresh_fav = fresh;
        fresh_fav.favorite = true;
        let l = life(
            vec![fresh_fav.clone(), stale.clone()],
            vec![checkin(&fresh_fav, d(2026, 10, 3)), checkin(&stale, d(2026, 9, 14))],
        );
        let cards = person_cards(&l, d(2026, 10, 4));
        let names: Vec<&str> = cards.iter().map(|c| c.person.name.as_str()).collect();
        assert_eq!(names, vec!["연체", "최근"], "즐겨찾기 군 안에선 기존 키 유지");
    }

    #[test]
    fn 연락_주기_배지는_기록없음_여유_임박_지연을_가른다() {
        let cycle = 7;
        let mk = |on: Option<NaiveDate>| {
            let p = person("대상", cycle);
            let logs = on.map(|on| vec![checkin(&p, on)]).unwrap_or_default();
            person_cards(&life(vec![p], logs), d(2026, 10, 4))[0].clone()
        };
        // 기록 없음 — 배지 없다(경과 배지의 "기록 없음"이 담당).
        assert!(contact_badge(&mk(None)).is_none());
        // 여유(경과 1 < 주기−3) — 배지 없다.
        assert!(contact_badge(&mk(Some(d(2026, 10, 3)))).is_none());
        // 임박 경계 — 경과 4(주기−3)부터 「D-3 임박」, 남은 0이면 「D-Day 임박」.
        let (lbl, tone) = contact_badge(&mk(Some(d(2026, 9, 30)))).expect("경과 4 — 임박");
        assert_eq!((lbl.as_str(), tone), ("D-3 임박", "warn"));
        let (lbl, tone) = contact_badge(&mk(Some(d(2026, 9, 28)))).expect("경과 6 — D-1");
        assert_eq!((lbl.as_str(), tone), ("D-1 임박", "warn"));
        let (lbl, tone) = contact_badge(&mk(Some(d(2026, 9, 27)))).expect("경과 7 — 당일");
        assert_eq!((lbl.as_str(), tone), ("D-Day 임박", "warn"));
        // 연체(경과 9 > 7) — 「지연」 하나로 합친다(due_soon이 true로 남아도
        // 강한 쪽 표기 하나).
        let (lbl, tone) = contact_badge(&mk(Some(d(2026, 9, 25)))).expect("경과 9 — 연체");
        assert_eq!((lbl.as_str(), tone), ("지연", "overdue"));
    }
}

// ---------------------------------------------------------------------------
// 생활 파생 Wave 2 — 7일 임박 타임라인 테스트
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_upcoming_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{Bill, BillId, BillPayment, SubCycle, SubStatus, Subscription, SubscriptionId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn bill(due_day: u8) -> Bill {
        Bill {
            id: BillId::generate(),
            name: "전기".into(),
            due_day,
            amount_hint: Some(30_000),
            memo: None,
            archived: false,
            tracked_on: None,
        }
    }

    fn pay(b: &Bill, period: &str) -> BillPayment {
        BillPayment {
            id: format!("{period}-{}", b.id),
            bill_id: b.id,
            period: period.into(),
            paid_on: d(2026, 10, 1),
            amount: None,
        }
    }

    fn sub(name: &str, cycle: SubCycle, anchor: NaiveDate, status: SubStatus) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: name.into(),
            amount: 13_500,
            cycle,
            anchor_on: anchor,
            status,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: None,
            paused_until: None,
            sort_order: 0,
        }
    }

    fn life(
        bills: Vec<Bill>,
        payments: Vec<BillPayment>,
        subs: Vec<Subscription>,
    ) -> LoadLifeResult {
        LoadLifeResult {
            bills,
            payments,
            subs,
            people: Vec::new(),
            checkins: Vec::new(),
            occasions: Vec::new(),
            sub_payments: Vec::new(),
            savings: Vec::new(),
            person_dates: Vec::new(),
            gifts: Vec::new(),
            saving_contributions: Vec::new(),
        }
    }

    #[test]
    fn 당일과_7일차는_경계에_포함된다() {
        let b_today = bill(5); // due 10/05 — 당일
        let b_in7 = bill(12); // due 10/12 — today+7 포함 경계
        let b_out = bill(13); // due 10/13 — 경계 밖
        let l = life(vec![b_today, b_in7, b_out], vec![], vec![]);
        let items = upcoming_7d(&l, d(2026, 10, 5));
        let dates: Vec<NaiveDate> = items.iter().map(|i| i.date).collect();
        assert_eq!(dates, vec![d(2026, 10, 5), d(2026, 10, 12)], "당일·today+7 포함, 8일차 제외");
        assert_eq!(items[0].kind, LifeChipKind::Bill);
    }

    #[test]
    fn 완납한_당월_납기는_숨긴다() {
        let b = bill(12);
        let l = life(vec![b.clone()], vec![pay(&b, "2026-10")], vec![]);
        assert!(
            upcoming_7d(&l, d(2026, 10, 5)).is_empty(),
            "완납 은닉 — life_chips와 같은 규약"
        );
        // 지난 달 완납은 당월 칩을 숨기지 않는다.
        let l2 = life(vec![b.clone()], vec![pay(&b, "2026-09")], vec![]);
        assert_eq!(upcoming_7d(&l2, d(2026, 10, 5)).len(), 1);
    }

    #[test]
    fn 일시정지와_해지_구독은_숨긴다() {
        let paused = sub("멈춤", SubCycle::Monthly, d(2026, 9, 8), SubStatus::Paused);
        let cancelled = sub("해지", SubCycle::Monthly, d(2026, 9, 9), SubStatus::Cancelled);
        let active = sub("활성", SubCycle::Monthly, d(2026, 9, 10), SubStatus::Active);
        let l = life(vec![], vec![], vec![paused, cancelled, active]);
        let items = upcoming_7d(&l, d(2026, 10, 5));
        assert_eq!(items.len(), 1, "Active(10/10 회차)만 보인다");
        assert_eq!(items[0].label, "활성");
        assert_eq!(items[0].date, d(2026, 10, 10));
        assert_eq!(items[0].kind, LifeChipKind::Subscription);
    }

    #[test]
    fn 구독_금액은_회차_결제액이고_힌트_없는_납기는_None이다() {
        // 연간 구독도 월환산(/12)이 아니라 1회 결제액 그대로 표시한다.
        let yearly = sub("연간", SubCycle::Yearly, d(2025, 10, 8), SubStatus::Active);
        let items = upcoming_7d(&life(vec![], vec![], vec![yearly]), d(2026, 10, 5));
        assert_eq!(items[0].amount, Some(13_500), "연간도 1회 결제액");

        let mut nb = bill(6);
        nb.amount_hint = None;
        let items = upcoming_7d(&life(vec![nb], vec![], vec![]), d(2026, 10, 5));
        assert_eq!(items[0].amount, None, "힌트 없는 납기는 None");
    }

    #[test]
    fn 날짜순이고_같은_날짜면_납기가_먼저다() {
        let b = bill(10); // 10/10
        let s = sub("구독", SubCycle::Monthly, d(2026, 9, 10), SubStatus::Active); // 10/10 회차
        let items = upcoming_7d(&life(vec![b], vec![], vec![s]), d(2026, 10, 5));
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].kind, LifeChipKind::Bill, "같은 날짜는 납기 먼저(칩 규약)");
        assert_eq!(items[1].kind, LifeChipKind::Subscription);
        assert!(items.windows(2).all(|w| w[0].date <= w[1].date), "날짜 오름차순");
    }

    #[test]
    fn 보관된_납기는_숨긴다() {
        let mut b = bill(6);
        b.archived = true;
        assert!(upcoming_7d(&life(vec![b], vec![], vec![]), d(2026, 10, 5)).is_empty());
    }
}

// ---------------------------------------------------------------------------
// 생활 파생 Wave 2 — 월 비용 차트 테스트
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_cost_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{Bill, BillId, SubCycle, SubStatus, Subscription, SubscriptionId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn bill(due_day: u8, hint: Option<i64>) -> Bill {
        Bill {
            id: BillId::generate(),
            name: "전기".into(),
            due_day,
            amount_hint: hint,
            memo: None,
            archived: false,
            tracked_on: None,
        }
    }

    fn sub(amount: i64, cycle: SubCycle, status: SubStatus) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: "넷플릭스".into(),
            amount,
            cycle,
            anchor_on: d(2026, 1, 1),
            status,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: None,
            paused_until: None,
            sort_order: 0,
        }
    }

    fn life(bills: Vec<Bill>, subs: Vec<Subscription>) -> LoadLifeResult {
        LoadLifeResult {
            bills,
            payments: Vec::new(),
            subs,
            people: Vec::new(),
            checkins: Vec::new(),
            occasions: Vec::new(),
            sub_payments: Vec::new(),
            savings: Vec::new(),
            person_dates: Vec::new(),
            gifts: Vec::new(),
            saving_contributions: Vec::new(),
        }
    }

    #[test]
    fn 도메인당_한_항목씩_두_조각이다() {
        let l = life(
            vec![bill(25, Some(30_000)), bill(10, Some(20_000))],
            vec![sub(13_500, SubCycle::Monthly, SubStatus::Active)],
        );
        let items = monthly_cost_items(&l, d(2026, 10, 5));
        assert_eq!(items.len(), 2, "납기 1 + 구독 1 — 구독 세분화 없음");
        assert_eq!(items[0].label, "생활납기");
        assert_eq!(items[0].amount, 50_000, "활성 납기 amount_hint 합");
        assert_eq!(items[1].label, "구독");
        assert_eq!(items[1].amount, 13_500, "Active 월환산");
        assert_eq!(monthly_cost_total(&items), 63_500);
    }

    #[test]
    fn 연간_구독은_월환산_반올림이다() {
        let l = life(vec![], vec![sub(115_000, SubCycle::Yearly, SubStatus::Active)]);
        let items = monthly_cost_items(&l, d(2026, 10, 5));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].amount, 9_583, "(115_000 + 6) / 12 — 도메인 monthly_total과 같은 라운딩");
    }

    #[test]
    fn 없는_도메인은_항목째로_뺀다() {
        // 납기 없음 — 구독만.
        let only_subs = life(vec![], vec![sub(13_500, SubCycle::Monthly, SubStatus::Active)]);
        let items = monthly_cost_items(&only_subs, d(2026, 10, 5));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, LifeChipKind::Subscription);
        // 구독 전부 비활성 — 납기만.
        let only_bills = life(
            vec![bill(25, Some(30_000))],
            vec![sub(13_500, SubCycle::Monthly, SubStatus::Paused)],
        );
        let items = monthly_cost_items(&only_bills, d(2026, 10, 5));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, LifeChipKind::Bill);
        // 둘 다 없음 — 빈 차트.
        assert!(monthly_cost_items(&life(vec![], vec![]), d(2026, 10, 5)).is_empty());
        assert_eq!(monthly_cost_total(&[]), 0);
    }

    #[test]
    fn 보관된_납기는_빼고_힌트_없는_납기는_0으로_더한다() {
        let mut gone = bill(25, Some(30_000));
        gone.archived = true;
        let l = life(vec![gone, bill(10, None)], vec![]);
        let items = monthly_cost_items(&l, d(2026, 10, 5));
        assert_eq!(items.len(), 1, "보관된 납기 제외 — 힌트 없는 납기는 행이 살아 있다");
        assert_eq!(items[0].amount, 0, "힌트 없음은 0으로 더한다");
        assert_eq!(monthly_cost_total(&items), 0);
    }
}

// ---------------------------------------------------------------------------
// 생활 파생 Wave 2 — 생일 D-day 테스트
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_birthday_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{Person, PersonId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn person(name: &str, birthday: Option<NaiveDate>) -> Person {
        Person {
            id: PersonId::generate(),
            name: name.into(),
            relation: "가족".into(),
            cycle_days: 30,
            memo: None,
            archived: false,
            birthday,
            favorite: false,
        }
    }

    fn life(people: Vec<Person>) -> LoadLifeResult {
        LoadLifeResult {
            bills: Vec::new(),
            payments: Vec::new(),
            subs: Vec::new(),
            people,
            checkins: Vec::new(),
            occasions: Vec::new(),
            sub_payments: Vec::new(),
            savings: Vec::new(),
            person_dates: Vec::new(),
            gifts: Vec::new(),
            saving_contributions: Vec::new(),
        }
    }

    #[test]
    fn 생일_목록은_기입한_사람만_다가오는_순이다() {
        let late = person("5월", Some(d(1990, 5, 5))); // 다음 생일 2027-05-05
        let soon = person("10월", Some(d(1985, 10, 8))); // 2026-10-08
        let onday = person("당일", Some(d(1970, 10, 5))); // 2026-10-05 — D-Day
        let none = person("기입없음", None);
        let items = birthday_items(
            &life(vec![late.clone(), none, soon.clone(), onday.clone()]),
            d(2026, 10, 5),
        );
        let names: Vec<&str> = items.iter().map(|i| i.person.name.as_str()).collect();
        assert_eq!(names, vec!["당일", "10월", "5월"], "다음 생일 빠른 순, 기입 없음 제외");
        assert_eq!(items[0].dday_label, "D-Day", "당일 생일은 D-Day");
        assert_eq!(items[1].dday_label, "D-3");
        assert_eq!(items[2].date, d(2027, 5, 5), "생일은 과거로 가지 않는다 — 내년 회차");
        assert_eq!(items[2].dday_label, "D-212");
    }

    #[test]
    fn 윤년_생일은_목록에서도_평년에_2월28일이다() {
        let leap = person("윤년생", Some(d(2024, 2, 29)));
        let items = birthday_items(&life(vec![leap]), d(2026, 10, 5));
        assert_eq!(items[0].date, d(2027, 2, 28));
        assert_eq!(items[0].dday_label, "D-146");
    }

    #[test]
    fn 보관된_사람은_생일_목록에서_뺀다() {
        let mut gone = person("지운사람", Some(d(1990, 1, 1)));
        gone.archived = true;
        assert!(birthday_items(&life(vec![gone]), d(2026, 10, 5)).is_empty());
    }
}

// ---------------------------------------------------------------------------
// 생활 파생 Wave 2(3차) — 추가 기념일 D-day 테스트 (v16)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_person_date_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{Person, PersonDate, PersonDateId, PersonId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn person(id: PersonId, name: &str, archived: bool) -> Person {
        Person {
            id,
            name: name.into(),
            relation: "가족".into(),
            cycle_days: 30,
            memo: None,
            archived,
            birthday: None,
            favorite: false,
        }
    }

    fn pd(person_id: PersonId, kind: &str, date: NaiveDate) -> PersonDate {
        PersonDate { id: PersonDateId::generate(), person_id, kind: kind.into(), date }
    }

    fn life(people: Vec<Person>, person_dates: Vec<PersonDate>) -> LoadLifeResult {
        LoadLifeResult {
            bills: Vec::new(),
            payments: Vec::new(),
            subs: Vec::new(),
            people,
            checkins: Vec::new(),
            occasions: Vec::new(),
            sub_payments: Vec::new(),
            savings: Vec::new(),
            person_dates,
            gifts: Vec::new(),
            saving_contributions: Vec::new(),
        }
    }

    #[test]
    fn 추가_기념일은_다음_회차_빠른_순이다() {
        let mom = PersonId::generate();
        let wedding = pd(mom, "결혼기념일", d(2015, 10, 17)); // 회차 2026-10-17
        let join = pd(mom, "입사일", d(2005, 10, 5));         // 회차 2026-10-05 — 당일
        let later = pd(mom, "돌잔치", d(2020, 12, 24));       // 회차 2026-12-24
        let items = person_date_items(
            &life(vec![person(mom, "엄마", false)], vec![later, wedding.clone(), join.clone()]),
            d(2026, 10, 5),
        );
        let kinds: Vec<&str> = items.iter().map(|i| i.person_date.kind.as_str()).collect();
        assert_eq!(kinds, vec!["입사일", "결혼기념일", "돌잔치"], "다음 회차 빠른 순");
        assert_eq!(items[0].date, d(2026, 10, 5), "당일 기념일은 오늘 회차");
        assert_eq!(items[0].dday_label, "D-Day", "라벨은 dday_label 단일 출처");
        assert_eq!(items[1].dday_label, "D-12");
        assert_eq!(items[2].date, d(2026, 12, 24));
        assert_eq!(items[1].person.name, "엄마", "소유 인물이 함께 온다");
    }

    #[test]
    fn 추가_기념일의_연_반복은_내년으로_넘어간다() {
        // 지난 회차는 과거로 가지 않는다 — 생일과 같은 next_annual 규칙.
        let mom = PersonId::generate();
        let wedding = pd(mom, "결혼기념일", d(2015, 5, 5));
        let items = person_date_items(
            &life(vec![person(mom, "엄마", false)], vec![wedding]),
            d(2026, 10, 5),
        );
        assert_eq!(items[0].date, d(2027, 5, 5), "올해 회차 지남 → 내년");
        assert_eq!(items[0].dday_label, "D-212");
    }

    #[test]
    fn 보관된_사람과_스냅샷에_없는_사람의_기념일은_뺀다() {
        let gone = PersonId::generate();
        let ghost = PersonId::generate();
        let items = person_date_items(
            &life(
                vec![person(gone, "지운사람", true)],
                vec![pd(gone, "결혼기념일", d(2015, 10, 17)), pd(ghost, "입사일", d(2005, 3, 2))],
            ),
            d(2026, 10, 5),
        );
        assert!(items.is_empty(), "보관 인물·목록에 없는 인물 모두 제외");
    }

    #[test]
    fn 윤년_기념일은_평년에_2월28일이다() {
        let mom = PersonId::generate();
        let leap = pd(mom, "입사일", d(2024, 2, 29));
        let items = person_date_items(
            &life(vec![person(mom, "엄마", false)], vec![leap]),
            d(2026, 10, 5),
        );
        assert_eq!(items[0].date, d(2027, 2, 28), "2027 평년 — 2/28 클램프");
    }

    #[test]
    fn 기념일_도트는_표시_달의_다음_회차만_중복_없이_낸다() {
        // 미니 달력 도트 — life_chips 생일 도트와 같은 "다음 회차가 창에
        // 들어올 때만" 규약. 창(2026-10) 밖 회차는 점이 없다.
        let mom = PersonId::generate();
        let dad = PersonId::generate();
        let l = life(
            vec![person(mom, "엄마", false), person(dad, "아빠", false)],
            vec![
                pd(mom, "결혼기념일", d(2015, 10, 17)), // 회차 2026-10-17
                pd(dad, "입사일", d(2005, 10, 17)),     // 같은 날 — 한 점으로 합친다
                pd(mom, "돌잔치", d(2020, 12, 24)),     // 창 밖(12월) — 제외
            ],
        );
        let dots = anniversary_dot_dates(&l, d(2026, 10, 5), 2026, 10);
        assert_eq!(dots, vec![d(2026, 10, 17)], "같은 날 둘은 한 날짜");
        // 지난 달 회차는 다음 회차가 넘어가 창에 없다(생일 도트와 같은 규약).
        let passed = life(
            vec![person(mom, "엄마", false)],
            vec![pd(mom, "결혼기념일", d(2015, 9, 1))],
        );
        assert!(anniversary_dot_dates(&passed, d(2026, 10, 5), 2026, 10).is_empty());
        assert_eq!(
            anniversary_dot_dates(&passed, d(2026, 10, 5), 2027, 9),
            vec![d(2027, 9, 1)],
            "다음 달 창에서는 다음 회차가 점이 된다"
        );
        // 보관된 인물의 기념일은 점이 없다(person_date_items 규약 승계).
        let gone = life(
            vec![person(mom, "엄마", true)],
            vec![pd(mom, "결혼기념일", d(2015, 10, 17))],
        );
        assert!(anniversary_dot_dates(&gone, d(2026, 10, 5), 2026, 10).is_empty());
    }
}

// ---------------------------------------------------------------------------
// 생활 파생 Wave 3b — 인물별 선물 목록 테스트 (v16)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_gift_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{Gift, GiftDirection, PersonId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn gift(person_id: PersonId, item: &str, on: NaiveDate, id: &str, idea: bool) -> Gift {
        Gift {
            // 같은 날 동률의 결정적 규약 검증이라 ULID를 명시한다(시간 정렬
            // 가능 — 뒤 문자가 더 최신).
            id: domain::GiftId(ulid::Ulid::from_string(id).expect("ULID")),
            person_id,
            direction: GiftDirection::Given,
            item: item.into(),
            amount: Some(10_000),
            on_date: on,
            is_idea: idea,
        }
    }

    fn life(gifts: Vec<Gift>) -> LoadLifeResult {
        LoadLifeResult {
            bills: Vec::new(),
            payments: Vec::new(),
            subs: Vec::new(),
            people: Vec::new(),
            checkins: Vec::new(),
            occasions: Vec::new(),
            sub_payments: Vec::new(),
            savings: Vec::new(),
            person_dates: Vec::new(),
            gifts,
            saving_contributions: Vec::new(),
        }
    }

    #[test]
    fn 선물은_최신순이고_같은_날은_id_내림차순이다() {
        let me = PersonId::generate();
        let other = PersonId::generate();
        // 같은 날 두 건 — id 내림차순이 결정적이려면 ULID를 명시한다.
        let l = life(vec![
            gift(me, "이전날", d(2026, 10, 1), "01ARZ3NDEKTSV4RRFFQ69G5FAV", false),
            gift(me, "같은날-오래된", d(2026, 10, 3), "01ARZ3NDEKTSV4RRFFQ69G5FBV", false),
            gift(me, "같은날-최신", d(2026, 10, 3), "01ARZ3NDEKTSV4RRFFQ69G5FCV", true),
            gift(other, "다른사람", d(2026, 10, 3), "01ARZ3NDEKTSV4RRFFQ69G5FDV", false),
        ]);
        let rows = gifts_for(&l.gifts, me);
        let items: Vec<&str> = rows.iter().map(|g| g.item.as_str()).collect();
        assert_eq!(
            items,
            vec!["같은날-최신", "같은날-오래된", "이전날"],
            "날짜 내림차순 · 같은 날 id 내림차순"
        );
        assert!(rows[0].is_idea, "아이디어 행도 목록에 포함된다(배지는 표기 몫)");
    }
}

// ---------------------------------------------------------------------------
// 생활 파생 Wave 3b — 인물 메모 마크다운 렌더 테스트 (v16)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_memo_tests {
    use super::*;

    #[test]
    fn 메모_렌더는_마크다운을_살균_HTML로_낸다() {
        // 노트 파이프라인 재사용 — 굵게·목록이 HTML로, script는 살균에서 떨어진다.
        let html = memo_html(Some("**굵게**와 - 첫째\n- 둘째 목록")).expect("본문 있음");
        assert!(html.contains("<strong>굵게</strong>"), "{html}");
        assert!(html.contains("<li>"), "{html}");
        let dirty = memo_html(Some("<script>alert(1)</script>안녕")).expect("본문 있음");
        assert!(!dirty.contains("<script>"), "살균 — {dirty}");
        assert!(dirty.contains("안녕"), "텍스트는 남는다 — {dirty}");
        // 빈 메모·공백만은 None — 보기 블록째 숨긴다.
        assert_eq!(memo_html(None), None);
        assert_eq!(memo_html(Some("   \n  ")), None);
    }
}

// ---------------------------------------------------------------------------
// 생활 파생 Wave 2 — 해지 절약 테스트
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_saved_tests {
    use super::*;
    use domain::{SubCycle, SubStatus, Subscription, SubscriptionId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn sub(amount: i64, cycle: SubCycle, status: SubStatus) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: "구독".into(),
            amount,
            cycle,
            anchor_on: d(2026, 1, 1),
            status,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: None,
            paused_until: None,
            sort_order: 0,
        }
    }

    #[test]
    fn 해지한_구독만_월환산으로_더한다() {
        let subs = vec![
            sub(13_500, SubCycle::Monthly, SubStatus::Cancelled), // 13_500
            sub(9_900, SubCycle::Monthly, SubStatus::Active),     // 제외 — 아직 쓰는 중
            sub(5_000, SubCycle::Monthly, SubStatus::Paused),     // 제외 — 돌아올 수 있다
            sub(120_000, SubCycle::Yearly, SubStatus::Cancelled), // (120_000+6)/12 = 10_000
        ];
        assert_eq!(saved_monthly(&subs), 23_500, "Cancelled만, 연간은 월환산 반올림");
    }

    #[test]
    fn 해지가_없으면_절약은_0이다() {
        assert_eq!(saved_monthly(&[]), 0);
        assert_eq!(
            saved_monthly(&[sub(13_500, SubCycle::Monthly, SubStatus::Active)]),
            0,
            "Active는 지출이지 절약이 아니다"
        );
    }

    #[test]
    fn 연간_라운딩은_도메인과_같은_식이다() {
        // (115_000 + 6) / 12 = 9_583 — domain::monthly_total과 같은 라운딩
        // 출처(monthly_equivalent)를 쓴다.
        assert_eq!(
            saved_monthly(&[sub(115_000, SubCycle::Yearly, SubStatus::Cancelled)]),
            9_583
        );
    }
}

// ---------------------------------------------------------------------------
// 생활 파생 Wave 2 — 구독 가격 변동 테스트
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_price_tests {
    use super::*;
    use domain::{SubPayment, SubPaymentId, Subscription, SubscriptionId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn sub(amount: i64) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: "넷플릭스".into(),
            amount,
            cycle: domain::SubCycle::Monthly,
            anchor_on: d(2026, 9, 17),
            status: domain::SubStatus::Active,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: None,
            paused_until: None,
            sort_order: 0,
        }
    }

    fn pay(s: &Subscription, paid_on: NaiveDate, amount: i64) -> SubPayment {
        SubPayment { id: SubPaymentId::generate(), sub_id: s.id, paid_on, amount }
    }

    #[test]
    fn 이력이_없거나_같으면_None이다() {
        let s = sub(17_000);
        assert_eq!(payment_price_changed(&s, &[]), None, "이력 없음 — 변동 판단 불가");
        assert_eq!(
            payment_price_changed(&s, &[pay(&s, d(2026, 9, 17), 17_000)]),
            None,
            "마지막 실납부액 == 정기금액"
        );
    }

    #[test]
    fn 마지막_결제가_정기금액과_다르면_변동이다() {
        let s = sub(19_000); // 인상 후 정기금액
        let history = vec![
            pay(&s, d(2026, 8, 17), 17_000),
            pay(&s, d(2026, 9, 17), 17_000), // 마지막 — 인상 전 가격으로 냈다
        ];
        assert_eq!(
            payment_price_changed(&s, &history),
            Some((17_000, 19_000)),
            "(마지막 실납부액, 현재 정기금액)"
        );
    }

    #[test]
    fn 다른_구독의_이력은_보지_않는다() {
        let s = sub(17_000);
        let other = sub(9_900);
        let history = vec![pay(&other, d(2026, 9, 17), 1_000)];
        assert_eq!(payment_price_changed(&s, &history), None, "sub_id로 걸러 낸다");
    }

    #[test]
    fn 마지막은_가장_최근_결제다() {
        let s = sub(17_000);
        // 소급 기입 허용 로그 — 목록 순서와 날짜 순서가 어긋나도 최근 날짜 하나만 본다.
        let history = vec![
            pay(&s, d(2026, 10, 17), 19_000),
            pay(&s, d(2026, 9, 17), 15_000),
        ];
        assert_eq!(
            payment_price_changed(&s, &history),
            Some((19_000, 17_000)),
            "MAX(paid_on) 기준"
        );
    }
}

// ---------------------------------------------------------------------------
// 생활 파생 Wave 5 — 2차 파생 테스트 (체험 배지·카테고리·6개월 추이·월
// 리포트·수수 순수·체크인 정렬·당월 임박·트레이 요약)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_trial_badge_tests {
    use super::*;
    use domain::{SubCycle, SubStatus, Subscription, SubscriptionId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn sub_with_trial(trial_end: Option<NaiveDate>) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: "유튜브 프리미엄".into(),
            amount: 14_900,
            cycle: SubCycle::Monthly,
            anchor_on: d(2026, 10, 1),
            status: SubStatus::Active,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end,
            category: None,
            paused_until: None,
            sort_order: 0,
        }
    }

    #[test]
    fn 만료_임박은_취소_요망_경고_배지다() {
        let s = sub_with_trial(Some(d(2026, 10, 7)));
        assert_eq!(
            trial_badge(&s, d(2026, 10, 5)),
            Some(("체험 D-2 취소 요망".to_string(), "warn")),
            "임박 구간(남은 1~3일) — 남은 일수가 라벨에 그대로 간다"
        );
        // 경계 — 남은 3일부터 임박(domain trial_state 규약).
        let s3 = sub_with_trial(Some(d(2026, 10, 8)));
        assert_eq!(
            trial_badge(&s3, d(2026, 10, 5)),
            Some(("체험 D-3 취소 요망".to_string(), "warn")),
        );
    }

    #[test]
    fn 체험_중은_정보_배지다() {
        let s = sub_with_trial(Some(d(2026, 10, 15)));
        assert_eq!(
            trial_badge(&s, d(2026, 10, 5)),
            Some(("체험 D-10".to_string(), "info")),
        );
        // 경계 — 남은 4일은 아직 Active.
        let s4 = sub_with_trial(Some(d(2026, 10, 9)));
        assert_eq!(trial_badge(&s4, d(2026, 10, 5)), Some(("체험 D-4".to_string(), "info")));
    }

    #[test]
    fn 만료는_종료_배지고_당일부터다() {
        let s = sub_with_trial(Some(d(2026, 10, 5)));
        assert_eq!(
            trial_badge(&s, d(2026, 10, 5)),
            Some(("체험 종료".to_string(), "muted")),
            "만료 당일부터 종료"
        );
        let past = sub_with_trial(Some(d(2026, 10, 1)));
        assert_eq!(trial_badge(&past, d(2026, 10, 5)), Some(("체험 종료".to_string(), "muted")));
    }

    #[test]
    fn 체험_없는_구독은_배지가_없다() {
        assert_eq!(trial_badge(&sub_with_trial(None), d(2026, 10, 5)), None);
    }
}

// ---------------------------------------------------------------------------
// 생활 파생 — 구독 결제일 배지 테스트(4종 납기 통일 — 미결제 과거 D+N·임박
// 강조·날짜 병기). 커버 매트릭스: 커버·미커버·기록 없는 신규·앵커 미래·
// 회차 경계(당일 결제=커버)·여러 회차 적체·월말 클램프 역산·비활성.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_sub_due_badge_tests {
    use super::*;
    use domain::{SubPayment, SubPaymentId, Subscription, SubscriptionId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn sub(cycle: domain::SubCycle, anchor: NaiveDate) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: "넷플릭스".into(),
            amount: 17_000,
            cycle,
            anchor_on: anchor,
            status: domain::SubStatus::Active,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: None,
            paused_until: None,
            sort_order: 0,
        }
    }

    fn pay(s: &Subscription, paid_on: NaiveDate, amount: i64) -> SubPayment {
        SubPayment { id: SubPaymentId::generate(), sub_id: s.id, paid_on, amount }
    }

    #[test]
    fn 과거_회차가_결제_기록_없이_지났으면_미결제_D_N이다() {
        // 기록 없는 신규 포함 — 앵커가 과거면 첫 회차부터 미결제 적체다.
        let s = sub(domain::SubCycle::Monthly, d(2026, 9, 17));
        let b = sub_due_badge(&s, &[], d(2026, 10, 6)).unwrap();
        assert_eq!(b, SubDueBadge { date: d(2026, 9, 17), days: 19, unpaid_past: true },
            "9/17 회차 미커버 — D+19 미결제");
        // 그 회차를 결제하면 다음 회차(D-N)로 복귀한다.
        let b = sub_due_badge(&s, &[pay(&s, d(2026, 9, 20), 17_000)], d(2026, 10, 6)).unwrap();
        assert_eq!(b, SubDueBadge { date: d(2026, 10, 17), days: -11, unpaid_past: false },
            "9/20 결제가 [9/17, 10/17) 창을 커버 — 다음 회차 D-11");
    }

    #[test]
    fn 회차_결제는_당일부터_다음_회차_전날까지를_커버한다() {
        let s = sub(domain::SubCycle::Monthly, d(2026, 9, 17));
        // 경계 — 회차 당일 결제는 커버(당일 결제=커버).
        let b = sub_due_badge(&s, &[pay(&s, d(2026, 9, 17), 17_000)], d(2026, 10, 6)).unwrap();
        assert_eq!(b.unpaid_past, false, "회차 당일 결제도 커버");
        // 경계 — 다음 회차 전날 결제도 아직 이전 회차의 커버다.
        let b = sub_due_badge(&s, &[pay(&s, d(2026, 10, 16), 17_000)], d(2026, 10, 6)).unwrap();
        assert_eq!(b.unpaid_past, false, "[회차, 다음 회차) 창의 끝단");
        // 경계 — 다음 회차 당일의 결제는 이전 회차를 커버하지 못한다(그 회차의
        // 결제다). 오늘이 9월 회차 이후라면 9월은 미결제로 남는다.
        let b = sub_due_badge(&s, &[pay(&s, d(2026, 10, 17), 17_000)], d(2026, 10, 6)).unwrap();
        assert_eq!(b, SubDueBadge { date: d(2026, 9, 17), days: 19, unpaid_past: true },
            "10/17 결제는 10월 회차의 것 — 9월 미결제 유지");
        // 다른 구독의 기록은 커버가 아니다.
        let other = sub(domain::SubCycle::Monthly, d(2026, 9, 17));
        let b = sub_due_badge(&s, &[pay(&other, d(2026, 9, 20), 17_000)], d(2026, 10, 6)).unwrap();
        assert_eq!(b.unpaid_past, true, "sub_id로 걸러 낸다");
    }

    #[test]
    fn 여러_회차가_적체돼도_가장_최근_미결제_회차만_본다() {
        let s = sub(domain::SubCycle::Monthly, d(2026, 6, 17));
        let b = sub_due_badge(&s, &[], d(2026, 10, 6)).unwrap();
        assert_eq!(b, SubDueBadge { date: d(2026, 9, 17), days: 19, unpaid_past: true },
            "6·7·8·9월 적체 중 최근 회차(9/17)만 — 배지 한 칸에 다 넣지 않는다");
        // 옛 회차를 결제해도 최근 회차 미커버면 여전히 미결제다.
        let b = sub_due_badge(&s, &[pay(&s, d(2026, 7, 1), 17_000)], d(2026, 10, 6)).unwrap();
        assert_eq!(b, SubDueBadge { date: d(2026, 9, 17), days: 19, unpaid_past: true },
            "7/1 결제는 6월 회차 창 [6/17, 7/17)의 것 — 9월엔 무관");
    }

    #[test]
    fn 앵커가_아직_오지_않으면_다음_결제일_통상_표시다() {
        let s = sub(domain::SubCycle::Monthly, d(2026, 11, 1));
        let b = sub_due_badge(&s, &[], d(2026, 10, 6)).unwrap();
        assert_eq!(b, SubDueBadge { date: d(2026, 11, 1), days: -26, unpaid_past: false },
            "최초 회차 자체가 미래 — 역방향 회차 없음(next_due == 앵커)");
    }

    #[test]
    fn 당일_회차는_미결제면_0이고_결제하면_다음_회차다() {
        // 앵커 == 오늘 — 당일 회차가 오늘 이하 최근 회차다.
        let s = sub(domain::SubCycle::Monthly, d(2026, 10, 6));
        let b = sub_due_badge(&s, &[], d(2026, 10, 6)).unwrap();
        assert_eq!(b, SubDueBadge { date: d(2026, 10, 6), days: 0, unpaid_past: true },
            "당일 회차 미결제 — days 0(표기는 D-Day 강조)");
        let b = sub_due_badge(&s, &[pay(&s, d(2026, 10, 6), 17_000)], d(2026, 10, 6)).unwrap();
        assert_eq!(b, SubDueBadge { date: d(2026, 11, 6), days: -31, unpaid_past: false },
            "당일 결제=커버 — 다음 회차");
    }

    #[test]
    fn 월말_클램프를_거친_역방향_회차도_앵커_열을_따른다() {
        // 1/31 → 2/28(클램프) → 3/31 — next_due의 전진과 같은 열을 거꾸로 건넨다.
        let s = sub(domain::SubCycle::Monthly, d(2026, 1, 31));
        let b = sub_due_badge(&s, &[], d(2026, 3, 5)).unwrap();
        assert_eq!(b, SubDueBadge { date: d(2026, 2, 28), days: 5, unpaid_past: true },
            "클램프 회차 2/28이 최근 회차, 다음은 앵커 일자 3/31");
        // 2/29 연간 — 2026년 회차는 2/28로 클램프된다.
        let y = sub(domain::SubCycle::Yearly, d(2024, 2, 29));
        let b = sub_due_badge(&y, &[], d(2026, 10, 6)).unwrap();
        assert_eq!(b, SubDueBadge { date: d(2026, 2, 28), days: 220, unpaid_past: true });
    }

    #[test]
    fn 일시정지와_해지는_배지가_없다() {
        let mut s = sub(domain::SubCycle::Monthly, d(2026, 9, 17));
        s.status = domain::SubStatus::Paused;
        assert_eq!(sub_due_badge(&s, &[], d(2026, 10, 6)), None, "배지 대신 상태 칩");
        s.status = domain::SubStatus::Cancelled;
        assert_eq!(sub_due_badge(&s, &[], d(2026, 10, 6)), None);
    }

    #[test]
    fn 배지_표기는_미결제_강조와_날짜_병기_형식이다() {
        // 임박 D-3 — 미납 경과와 같은 빨강 토큰(알림 D-3 임계와 정렬).
        let b = SubDueBadge { date: d(2026, 10, 25), days: -3, unpaid_past: false };
        assert_eq!(
            sub_due_badge_label(&b, d(2026, 10, 22)),
            ("D-3 · 10/25".to_string(), "life-badge overdue")
        );
        // 당일 회차 미결제 — D-Day 강조.
        let b = SubDueBadge { date: d(2026, 10, 25), days: 0, unpaid_past: true };
        assert_eq!(
            sub_due_badge_label(&b, d(2026, 10, 25)),
            ("D-Day · 10/25".to_string(), "life-badge overdue")
        );
        // 미결제 과거 — D+N 미결제.
        let b = SubDueBadge { date: d(2026, 9, 30), days: 5, unpaid_past: true };
        assert_eq!(
            sub_due_badge_label(&b, d(2026, 10, 5)),
            ("D+5 · 09/30".to_string(), "life-badge overdue")
        );
        // 그 외 — 중립 배지(dday_label 단일 출처).
        let b = SubDueBadge { date: d(2026, 11, 20), days: -15, unpaid_past: false };
        assert_eq!(
            sub_due_badge_label(&b, d(2026, 11, 5)),
            ("D-15 · 11/20".to_string(), "life-badge")
        );
        // 경계 — D-4부터는 중립(임박은 당일~D-3).
        let b = SubDueBadge { date: d(2026, 11, 5), days: -4, unpaid_past: false };
        assert_eq!(
            sub_due_badge_label(&b, d(2026, 11, 1)),
            ("D-4 · 11/05".to_string(), "life-badge")
        );
    }
}

#[cfg(test)]
mod life_category_tests {
    use super::*;
    use domain::{SubCycle, SubStatus, Subscription, SubscriptionId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn sub(
        category: Option<&str>,
        amount: i64,
        cycle: SubCycle,
        status: SubStatus,
    ) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: "넷플릭스".into(),
            amount,
            cycle,
            anchor_on: d(2026, 1, 1),
            status,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: category.map(str::to_string),
            paused_until: None,
            sort_order: 0,
        }
    }

    #[test]
    fn 같은_카테고리는_합쳐서_큰_순이다() {
        let subs = vec![
            sub(Some("video"), 17_000, SubCycle::Monthly, SubStatus::Active),
            sub(Some("video"), 9_900, SubCycle::Monthly, SubStatus::Active),
            sub(Some("music"), 8_000, SubCycle::Monthly, SubStatus::Active),
        ];
        let bd = category_breakdown(&subs);
        assert_eq!(
            bd,
            vec![("video".to_string(), 26_900), ("music".to_string(), 8_000)],
            "같은 카테고리 합산, 금액 내림차순"
        );
        assert_eq!(category_total(&bd), 34_900, "총액은 조각의 합");
    }

    #[test]
    fn 연간은_월환산으로_더한다() {
        let subs = vec![sub(Some("work"), 120_000, SubCycle::Yearly, SubStatus::Active)];
        assert_eq!(
            category_breakdown(&subs),
            vec![("work".to_string(), 10_000)],
            "(120_000 + 6) / 12 — 도메인 monthly_equivalent와 같은 라운딩"
        );
    }

    #[test]
    fn 해지와_정지와_미분류는_뺀다() {
        let subs = vec![
            sub(Some("video"), 17_000, SubCycle::Monthly, SubStatus::Cancelled),
            sub(Some("video"), 9_900, SubCycle::Monthly, SubStatus::Paused),
            sub(None, 13_500, SubCycle::Monthly, SubStatus::Active),
        ];
        assert!(
            category_breakdown(&subs).is_empty(),
            "Active이면서 카테고리 있는 구독만 남는다"
        );
        assert_eq!(category_total(&[]), 0, "빈 조각의 총액은 0");
    }
}

// ---------------------------------------------------------------------------
// 생활 파생 Wave 2(3차) — 연간 전망·통계 테스트 (v16)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_annual_tests {
    use super::*;
    use domain::{SubCycle, SubStatus, Subscription, SubscriptionId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn sub(category: Option<&str>, amount: i64, cycle: SubCycle, status: SubStatus) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: "넷플릭스".into(),
            amount,
            cycle,
            anchor_on: d(2026, 1, 1),
            status,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: category.map(str::to_string),
            paused_until: None,
            sort_order: 0,
        }
    }

    #[test]
    fn 연간_환산은_월간은_12배_연간은_그대로다() {
        assert_eq!(
            annual_equivalent(&sub(Some("video"), 13_500, SubCycle::Monthly, SubStatus::Active)),
            162_000,
            "월간 × 12 — 절삭 없음"
        );
        assert_eq!(
            annual_equivalent(&sub(Some("video"), 115_000, SubCycle::Yearly, SubStatus::Active)),
            115_000,
            "연간은 1회 금액 그대로"
        );
    }

    #[test]
    fn 연간_전망은_active만_더하고_월정규화는_12로_나눈다() {
        let subs = vec![
            sub(Some("video"), 13_500, SubCycle::Monthly, SubStatus::Active),  // 162_000
            sub(Some("music"), 120_000, SubCycle::Yearly, SubStatus::Active),  // 120_000
            sub(Some("video"), 9_900, SubCycle::Monthly, SubStatus::Paused),   // 제외
            sub(Some("video"), 17_000, SubCycle::Monthly, SubStatus::Cancelled), // 제외
        ];
        let report = annual_report(&subs);
        assert_eq!(report.total, 282_000, "Active만 — monthly_total의 제외 규약");
        assert_eq!(report.monthly_normalized, 23_500, "282_000 ÷ 12 = 23_500 정확히");
        // 빈 목록 — 0 전망.
        assert_eq!(annual_report(&[]), AnnualReport { total: 0, monthly_normalized: 0 });
    }

    #[test]
    fn 월정규화는_연간_구독만_절삭을_받는다() {
        // 115_000 연간 — /12 = 9_583(정수 절삭). 월 합계(monthly_total)의
        // 반올림 9_583과 같은 값이지만 계약은 별개다.
        let subs = vec![sub(Some("video"), 115_000, SubCycle::Yearly, SubStatus::Active)];
        let report = annual_report(&subs);
        assert_eq!(report.total, 115_000);
        assert_eq!(report.monthly_normalized, 9_583, "115_000 ÷ 12 절삭");
    }

    #[test]
    fn 카테고리별_연간_분포는_미분류를_묶는다() {
        let subs = vec![
            sub(Some("video"), 13_500, SubCycle::Monthly, SubStatus::Active), // 162_000
            sub(None, 9_900, SubCycle::Monthly, SubStatus::Active),           // 미분류 118_800
            sub(None, 120_000, SubCycle::Yearly, SubStatus::Active),          // 미분류 +120_000
            sub(Some("video"), 9_900, SubCycle::Monthly, SubStatus::Paused),  // 제외
        ];
        assert_eq!(
            annual_category_breakdown(&subs),
            vec![("미분류".to_string(), 238_800), ("video".to_string(), 162_000)],
            "None 카테고리는 '미분류'로 합산, 금액 내림차순"
        );
        // 조각 합 == 전망 총액 — 분포가 총액을 덮는다(category_breakdown과
        // 다른 규약의 이유).
        let total = annual_report(&subs).total;
        let pieces: i64 = annual_category_breakdown(&subs).iter().map(|(_, a)| *a).sum();
        assert_eq!(pieces, total, "조각 합 == 연간 총액");
        assert!(annual_category_breakdown(&[]).is_empty());
    }
}

// 생활 파생 Wave 3(3차) — 구독 정렬·필터 테스트 (v16)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_sub_sort_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{SubCycle, SubPayment, SubPaymentId, SubStatus, Subscription, SubscriptionId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn sub(
        name: &str,
        amount: i64,
        cycle: SubCycle,
        status: SubStatus,
        category: Option<&str>,
        anchor: (i32, u32, u32),
        sort_order: i32,
    ) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: name.into(),
            amount,
            cycle,
            anchor_on: d(anchor.0, anchor.1, anchor.2),
            status,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: category.map(str::to_string),
            paused_until: None,
            sort_order,
        }
    }

    /// 스냅샷 목록 — `next_due`는 파생값이라 정렬 테스트에선 앵커에서 유도되게
    /// 두고 상태·sort_order로만 시나리오를 만든다. 목록 순서가 곧 저장소 반환
    /// 순(sort_order, name)이라 파이프라인 입력 그대로다.
    fn life(subs: Vec<Subscription>) -> LoadLifeResult {
        LoadLifeResult {
            bills: Vec::new(),
            payments: Vec::new(),
            subs,
            people: Vec::new(),
            checkins: Vec::new(),
            occasions: Vec::new(),
            sub_payments: Vec::new(),
            savings: Vec::new(),
            person_dates: Vec::new(),
            gifts: Vec::new(),
            saving_contributions: Vec::new(),
        }
    }

    fn names(cards: &[SubCard]) -> Vec<&str> {
        cards.iter().map(|c| c.sub.name.as_str()).collect()
    }

    #[test]
    fn 결제임박순은_active_임박순이고_나머지_상태는_뒤다() {
        let today = d(2026, 10, 6);
        let l = life(vec![
            sub("취소", 1_000, SubCycle::Monthly, SubStatus::Cancelled, None, (2026, 1, 1), 0),
            sub("늦음", 1_000, SubCycle::Monthly, SubStatus::Active, None, (2026, 1, 20), 1),
            sub("정지", 1_000, SubCycle::Monthly, SubStatus::Paused, None, (2026, 1, 1), 2),
            sub("임박", 1_000, SubCycle::Monthly, SubStatus::Active, None, (2026, 1, 10), 3),
        ]);
        let cards = sub_cards_in(&l, today, SubSort::DueSoon);
        assert_eq!(
            names(&cards),
            vec!["임박", "늦음", "정지", "취소"],
            "due ASC(앵커 10일 → 10-10, 20일 → 10-20), None 마지막"
        );
        // 기본 함수(sub_cards)도 같은 규약이다.
        assert_eq!(names(&sub_cards(&l, today)), names(&cards));
    }

    #[test]
    fn 결제임박순은_미결제_적체_행이_최상단이다() {
        // 납기의 미납 경과 상단과 같은 규약 — 미결제 과거 회차 행은 아직
        // 멀어 보이는 다음 결제일과 무관하게 정시 행 위로 뜬다. 같은 미결제
        // 그룹 안은 회차일 오름차순(가장 오래 적체된 것 먼저).
        let today = d(2026, 10, 6);
        let subs = vec![
            sub("임박", 1_000, SubCycle::Monthly, SubStatus::Active, None, (2026, 10, 7), 0),
            sub("오래적체", 1_000, SubCycle::Monthly, SubStatus::Active, None, (2026, 6, 10), 1),
            sub("적체", 1_000, SubCycle::Monthly, SubStatus::Active, None, (2026, 9, 17), 2),
            sub("정지", 1_000, SubCycle::Monthly, SubStatus::Paused, None, (2026, 1, 1), 3),
        ];
        let old_id = subs[1].id;
        let l = life(subs.clone());
        let cards = sub_cards_in(&l, today, SubSort::DueSoon);
        assert_eq!(
            names(&cards),
            vec!["오래적체", "적체", "임박", "정지"],
            "미결제 그룹(회차 오름차순) → 정시(next_due 오름차순) → Paused"
        );
        assert_eq!(cards[0].due_badge.map(|b| (b.unpaid_past, b.days)), Some((true, 26)),
            "오래적체 — 9/10 회차 D+26");
        assert_eq!(cards[2].due_badge.map(|b| b.unpaid_past), Some(false),
            "임박 — 앵커 미래, 정시 그룹");

        // 결제하면 정시 그룹으로 복귀한다 — 회차가 지났어도 next_due 순서대로.
        let mut paid = life(subs);
        paid.sub_payments = vec![SubPayment {
            id: SubPaymentId::generate(),
            sub_id: old_id,
            paid_on: d(2026, 9, 15),
            amount: 1_000,
        }];
        let cards = sub_cards_in(&paid, today, SubSort::DueSoon);
        assert_eq!(
            names(&cards),
            vec!["적체", "임박", "오래적체", "정지"],
            "9/15 결제가 [9/10, 10/10) 창을 커버 — 오래적체는 정시 그룹(D-4)으로"
        );
        assert_eq!(cards[2].due_badge.map(|b| (b.date, b.unpaid_past)),
            Some((d(2026, 10, 10), false)));

        // Manual은 미결제와 무관하게 스냅샷 순서 그대로다.
        assert_eq!(
            names(&sub_cards_in(&paid, today, SubSort::Manual)),
            vec!["임박", "오래적체", "적체", "정지"]
        );
    }

    #[test]
    fn 금액순은_월정규화_내림차순이고_동률은_이름순이다() {
        let today = d(2026, 10, 6);
        let l = life(vec![
            // 연간 120_000 → 월 10_000, 월간 9_900, 월간 13_500.
            sub("아이클라우드", 120_000, SubCycle::Yearly, SubStatus::Active, None, (2026, 1, 1), 0),
            sub("헬스장", 9_900, SubCycle::Monthly, SubStatus::Active, None, (2026, 1, 1), 1),
            sub("넷플릭스", 13_500, SubCycle::Monthly, SubStatus::Active, None, (2026, 1, 1), 2),
            // 넷플릭스와 같은 월정규화 13_500 — 이름 오름차순으로 넷플릭스가 앞선다.
            sub("다음", 13_500, SubCycle::Monthly, SubStatus::Paused, None, (2026, 1, 1), 3),
        ]);
        let cards = sub_cards_in(&l, today, SubSort::CostDesc);
        assert_eq!(
            names(&cards),
            vec!["넷플릭스", "다음", "아이클라우드", "헬스장"],
            "13_500(동률, 이름순) → 10_000(연간/12) → 9_900"
        );
    }

    #[test]
    fn 이름순은_이름_오름차순이다() {
        let today = d(2026, 10, 6);
        let l = life(vec![
            sub("헬스장", 1_000, SubCycle::Monthly, SubStatus::Active, None, (2026, 1, 1), 0),
            sub("넷플릭스", 1_000, SubCycle::Monthly, SubStatus::Cancelled, None, (2026, 1, 1), 1),
            sub("아이클라우드", 1_000, SubCycle::Monthly, SubStatus::Paused, None, (2026, 1, 1), 2),
        ]);
        let cards = sub_cards_in(&l, today, SubSort::NameAsc);
        assert_eq!(names(&cards), vec!["넷플릭스", "아이클라우드", "헬스장"], "상태 무관 이름순");
    }

    #[test]
    fn 사용자_지정은_파이프라인에서도_스냅샷_순서이고_이동이_그_순서를_바꾼다() {
        // 이음새 회귀 — 파생(sub_cards)이 rank로 선 정렬한 뒤 Manual을
        // 적용하면 저장 순서가 파괴됐었다. 스냅샷 순서를 rank와 일부러
        // 어긋나게(정지·해지가 Active 사이, 결제 늦은 Active가 먼저) 만들어
        // 실제 파이프라인(sub_cards_in)으로 고정한다.
        let today = d(2026, 10, 6);
        let l = life(vec![
            sub("정지행", 1_000, SubCycle::Monthly, SubStatus::Paused, None, (2026, 1, 1), 0),
            sub("멀음", 1_000, SubCycle::Monthly, SubStatus::Active, None, (2026, 1, 20), 1),
            sub("가까움", 1_000, SubCycle::Monthly, SubStatus::Active, None, (2026, 1, 10), 2),
            sub("해지행", 1_000, SubCycle::Monthly, SubStatus::Cancelled, None, (2026, 1, 1), 3),
        ]);
        let manual = sub_cards_in(&l, today, SubSort::Manual);
        assert_eq!(
            names(&manual),
            vec!["정지행", "멀음", "가까움", "해지행"],
            "스냅샷(sort_order) 그대로 — rank 선정렬 파괴 없음"
        );
        // 같은 스냅샷의 결제임박순은 여전히 rank 규약(대조).
        assert_eq!(
            names(&sub_cards_in(&l, today, SubSort::DueSoon)),
            vec!["가까움", "멀음", "정지행", "해지행"]
        );

        // 이동 — UI와 같은 swap(「가까움」을 한 칸 위로: idx 2 ↔ 1) 후 표시
        // 순서 전체를 전송한다. 저장소는 0..n을 기록하므로 다음 스냅샷의
        // 목록 순서가 곧 전송 순서다.
        let mut order: Vec<&str> = names(&manual);
        order.swap(2, 1);
        assert_eq!(order, vec!["정지행", "가까움", "멀음", "해지행"]);
        let reloaded = life(vec![
            sub("정지행", 1_000, SubCycle::Monthly, SubStatus::Paused, None, (2026, 1, 1), 0),
            sub("가까움", 1_000, SubCycle::Monthly, SubStatus::Active, None, (2026, 1, 10), 1),
            sub("멀음", 1_000, SubCycle::Monthly, SubStatus::Active, None, (2026, 1, 20), 2),
            sub("해지행", 1_000, SubCycle::Monthly, SubStatus::Cancelled, None, (2026, 1, 1), 3),
        ]);
        assert_eq!(
            names(&sub_cards_in(&reloaded, today, SubSort::Manual)),
            order,
            "스냅샷 재조회 후에도 이동 결과가 유지된다(버튼이 유효)"
        );
    }

    #[test]
    fn 카테고리_후보는_고유_값이고_null은_뺀다() {
        let subs = vec![
            sub("a", 1_000, SubCycle::Monthly, SubStatus::Active, Some("게임"), (2026, 1, 1), 0),
            sub("b", 1_000, SubCycle::Monthly, SubStatus::Active, Some("스트리밍"), (2026, 1, 1), 1),
            sub("c", 1_000, SubCycle::Monthly, SubStatus::Active, Some("게임"), (2026, 1, 1), 2),
            sub("d", 1_000, SubCycle::Monthly, SubStatus::Active, None, (2026, 1, 1), 3),
        ];
        assert_eq!(
            subscription_categories(&subs),
            vec!["게임".to_string(), "스트리밍".to_string()],
            "고유 + 가나다순, NULL 제외(category_breakdown 관례)"
        );
        assert!(subscription_categories(&[]).is_empty());
    }

    #[test]
    fn 필터는_해당_카테고리만_남기고_전체는_그대로다() {
        let today = d(2026, 10, 6);
        let l = life(vec![
            sub("a", 1_000, SubCycle::Monthly, SubStatus::Active, Some("게임"), (2026, 1, 1), 0),
            sub("b", 1_000, SubCycle::Monthly, SubStatus::Paused, None, (2026, 1, 1), 1),
            sub("c", 1_000, SubCycle::Monthly, SubStatus::Active, Some("스트리밍"), (2026, 1, 1), 2),
        ]);
        assert_eq!(
            filter_sub_cards(sub_cards_in(&l, today, SubSort::Manual), None).len(),
            3,
            "전체는 무필터"
        );
        let got = filter_sub_cards(sub_cards_in(&l, today, SubSort::Manual), Some("게임"));
        assert_eq!(names(&got), vec!["a"], "선택 카테고리만");
        // 필터는 표시 전용 — 카드 내부(금액 등)는 건드리지 않는다.
        assert_eq!(got[0].sub.category.as_deref(), Some("게임"));
    }
}

// 생활 파생 Wave 3(3차) — 저축 예상일·기여 이력·경조사 사전 알림 테스트 (v16)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod life_saving_occasion_tests {
    use super::*;
    use domain::{SavingContribution, SavingContributionId, SavingGoal, SavingGoalId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn goal(target: i64, current: i64) -> SavingGoal {
        SavingGoal {
            id: SavingGoalId::generate(),
            name: "노트북".into(),
            target_amount: target,
            current_amount: current,
            archived: false,
        }
    }

    fn contrib(saving_id: SavingGoalId, amount: i64, on_date: NaiveDate) -> SavingContribution {
        SavingContribution { id: SavingContributionId::generate(), saving_id, amount, on_date }
    }

    /// 발급 순서가 보이는 id — ULID raw값 고정(같은 밀리초 발급은 하위 랜덤
    /// 비트라 순서가 보장되지 않아, tie-break 검증엔 명시값이 필요하다).
    fn cid(n: u128) -> SavingContributionId {
        SavingContributionId(ulid::Ulid::from(n))
    }

    #[test]
    fn 예상일은_속도가_성립할_때만_있다() {
        let today = d(2026, 10, 6);
        let g = goal(1_000_000, 100_000);
        // 기여 없음 — 속도 0, 미표시.
        assert_eq!(saving_eta_label(&g, &[], today), None);
        // 최근 90일에 900_000 넣음 → 90일 뒤 도달 예상.
        let log = vec![contrib(g.id, 900_000, d(2026, 9, 1))];
        let label = saving_eta_label(&g, &log, today).expect("예상일 성립");
        assert_eq!(label, "~ 1월 4일 완료 예정", "속도 10_000/일 × 90일");
        // 창 밖뿐인 기여 — 속도 0, 미표시.
        let old = vec![contrib(g.id, 900_000, d(2026, 1, 1))];
        assert_eq!(saving_eta_label(&g, &old, today), None, "90일 창 밖");
        // 순인출 — 속도 음수, 미표시.
        let net_out = vec![
            contrib(g.id, 500_000, d(2026, 9, 1)),
            contrib(g.id, -500_000, d(2026, 9, 2)),
        ];
        assert_eq!(saving_eta_label(&g, &net_out, today), None, "순인출은 진행 불가");
    }

    #[test]
    fn 완료_상태는_예상일을_표시하지_않는다() {
        let today = d(2026, 10, 6);
        // 잔여 0 — 도달일이 없다(완료).
        let done = goal(100_000, 100_000);
        let log = vec![contrib(done.id, 100_000, d(2026, 9, 1))];
        assert_eq!(saving_eta_label(&done, &log, today), None, "완료는 미표시");
        // 초과도 같다.
        let over = goal(100_000, 150_000);
        assert_eq!(saving_eta_label(&over, &log, today), None, "초과도 미표시");
    }

    #[test]
    fn 기여_이력은_최근순이고_전체_개수를_보존한다() {
        let g = goal(1_000_000, 0);
        let other = goal(1_000_000, 0);
        // id 1..7 — 발급 순서가 곧 id 순서(ULID 시간 정렬).
        let log = vec![
            SavingContribution { id: cid(1), saving_id: g.id, amount: 10_000, on_date: d(2026, 8, 1) },
            SavingContribution { id: cid(2), saving_id: other.id, amount: 999_999, on_date: d(2026, 8, 2) }, // 다른 목표
            SavingContribution { id: cid(3), saving_id: g.id, amount: 20_000, on_date: d(2026, 10, 1) },
            SavingContribution { id: cid(4), saving_id: g.id, amount: -5_000, on_date: d(2026, 10, 1) }, // 같은 날, 더 늦은 발급
            SavingContribution { id: cid(5), saving_id: g.id, amount: 30_000, on_date: d(2026, 9, 15) },
            SavingContribution { id: cid(6), saving_id: g.id, amount: 40_000, on_date: d(2026, 9, 20) },
            SavingContribution { id: cid(7), saving_id: g.id, amount: 50_000, on_date: d(2026, 9, 25) },
        ];
        let (rows, total) = recent_contributions(&log, g.id, 5);
        assert_eq!(total, 6, "이 목표의 로그 6건 — 자르기 전 전체 개수");
        assert_eq!(rows.len(), 5, "최근 5건으로 자름");
        let dates: Vec<_> = rows.iter().map(|r| r.on_date).collect();
        assert_eq!(
            dates,
            vec![d(2026, 10, 1), d(2026, 10, 1), d(2026, 9, 25), d(2026, 9, 20), d(2026, 9, 15)],
            "날짜 내림차순, 같은 날은 id 내림차순(−5_000이 나중 발급이라 먼저)"
        );
        assert_eq!(rows[0].amount, -5_000, "출금은 음수 그대로(표기에서 부호·색 구분)");
        assert!(rows.iter().all(|r| r.amount != 999_999), "다른 목표 로그 미포함");
        // 빈 로그 — 빈 이력, 0건.
        assert_eq!(recent_contributions(&[], g.id, 5), (Vec::new(), 0));
    }

    #[test]
    fn 사전_알림_키는_remind_days로_직렬화된다() {
        assert_eq!(remind_days_from_key("0"), Some(None), "없음(기본)");
        assert_eq!(remind_days_from_key("1"), Some(Some(1)), "전날");
        assert_eq!(remind_days_from_key("3"), Some(Some(3)));
        assert_eq!(remind_days_from_key("7"), Some(Some(7)));
        assert_eq!(remind_days_from_key("30"), Some(Some(30)));
        // 범위 밖·형식 오류 — None(파싱 실패, 폼이 조용히 무시).
        assert_eq!(remind_days_from_key("2"), None);
        assert_eq!(remind_days_from_key("300"), None);
        assert_eq!(remind_days_from_key("abc"), None);
        assert_eq!(remind_days_from_key(""), None);
    }

    #[test]
    fn 관계_키는_relation으로_직렬화된다() {
        // v17 — ""(없음)=None, 프리셋 관계어는 그대로 Some. 셀렉트 값 ↔ 도메인
        // 값 왕복(추가·편집 폼이 같은 표를 쓴다).
        assert_eq!(relation_from_key(""), None, "없음(기본) — 미기입");
        assert_eq!(relation_from_key("부모"), Some("부모".to_string()));
        assert_eq!(relation_from_key("조부"), Some("조부".to_string()));
        assert_eq!(relation_from_key("본인"), Some("본인".to_string()));
        // 공밄은 없음으로 접는다(셀렉트 밖 값 관용).
        assert_eq!(relation_from_key("   "), None);
        assert_eq!(relation_from_key(" 부모 "), Some("부모".to_string()));
    }
}

#[cfg(test)]
mod life_trend_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{BillId, BillPayment, SubPayment, SubPaymentId, SubscriptionId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn bill_pay(period: &str, paid_on: NaiveDate, amount: Option<i64>) -> BillPayment {
        BillPayment {
            id: format!("{period}-x"),
            bill_id: BillId::generate(),
            period: period.into(),
            paid_on,
            amount,
        }
    }

    fn sub_pay(paid_on: NaiveDate, amount: i64) -> SubPayment {
        SubPayment {
            id: SubPaymentId::generate(),
            sub_id: SubscriptionId::generate(),
            paid_on,
            amount,
        }
    }

    fn life(payments: Vec<BillPayment>, sub_payments: Vec<SubPayment>) -> LoadLifeResult {
        LoadLifeResult {
            bills: Vec::new(),
            payments,
            subs: Vec::new(),
            people: Vec::new(),
            checkins: Vec::new(),
            occasions: Vec::new(),
            sub_payments,
            savings: Vec::new(),
            person_dates: Vec::new(),
            gifts: Vec::new(),
            saving_contributions: Vec::new(),
        }
    }

    #[test]
    fn 지출은_실납부_달에_배분된다() {
        let l = life(
            vec![
                bill_pay("2026-08", d(2026, 8, 10), Some(30_000)),
                bill_pay("2026-10", d(2026, 10, 2), Some(21_000)),
            ],
            vec![sub_pay(d(2026, 9, 17), 13_500)],
        );
        let rows = monthly_spend_6m(&l, d(2026, 10, 5));
        assert_eq!(rows.len(), 6, "이번 달로 끝나는 6칸");
        assert_eq!(rows[0].month, "2026-05", "가장 오래된 칸 = 5개월 전");
        assert_eq!(rows[5].month, "2026-10", "마지막 칸 = 이번 달");
        assert_eq!(rows[3].total, 30_000, "2026-08 — period가 아니라 paid_on 달 기준");
        assert_eq!(rows[4].total, 13_500, "2026-09 — 구독 결제액도 같은 칸에");
        assert_eq!(rows[5].total, 21_000);
    }

    #[test]
    fn 창_밖_이력은_빠지고_금액_없는_완납은_0_기여다() {
        let l = life(
            vec![
                bill_pay("2026-04", d(2026, 4, 10), Some(50_000)), // 창 밖(6개월 전보다 이전)
                bill_pay("2026-05", d(2026, 5, 10), None),         // 창 안, 금액 미기입
            ],
            vec![],
        );
        let rows = monthly_spend_6m(&l, d(2026, 10, 5));
        assert_eq!(rows[0].month, "2026-05");
        assert_eq!(rows[0].total, 0, "금액 없는 완납은 0으로 더한다");
        assert!(rows.iter().all(|r| r.total == 0), "창 밖 4월 50_000은 어느 칸에도 없다");
    }

    #[test]
    fn 빈_이력은_6칸_모두_0이다() {
        let rows = monthly_spend_6m(&life(vec![], vec![]), d(2026, 10, 5));
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0].month, "2026-05");
        assert_eq!(rows[5].month, "2026-10");
        assert!(rows.iter().all(|r| r.total == 0));
    }

    #[test]
    fn 월_리포트는_지난달_대비_증감률이다() {
        let l = life(
            vec![
                bill_pay("2026-09", d(2026, 9, 25), Some(200_000)),
                bill_pay("2026-10", d(2026, 10, 2), Some(250_000)),
            ],
            vec![],
        );
        let r = month_report(&l, d(2026, 10, 5));
        assert_eq!(r.last, 200_000, "지난달(2026-09)");
        assert_eq!(r.this, 250_000, "이번 달(2026-10)");
        assert_eq!(r.delta_pct, Some(25), "(250-200)/200×100 = +25%");
    }

    #[test]
    fn 지출이_줄면_음수_증감이다() {
        let l = life(
            vec![
                bill_pay("2026-09", d(2026, 9, 25), Some(200_000)),
                bill_pay("2026-10", d(2026, 10, 2), Some(150_000)),
            ],
            vec![],
        );
        let r = month_report(&l, d(2026, 10, 5));
        assert_eq!(r.delta_pct, Some(-25), "(150-200)/200×100 = −25%");
    }

    #[test]
    fn 지난달이_0이면_증감률은_없다() {
        let l = life(vec![bill_pay("2026-10", d(2026, 10, 2), Some(50_000))], vec![]);
        let r = month_report(&l, d(2026, 10, 5));
        assert_eq!(r.last, 0);
        assert_eq!(r.this, 50_000);
        assert_eq!(r.delta_pct, None, "0으로 나눔 방지 — 금액만 내보낸다");
    }

    #[test]
    fn 연도를_넘는_창도_달_표기가_정확하다() {
        // 오늘이 1월 — 6칸 창이 두 해에 걸친다(2026-08 .. 2027-01).
        let l = life(
            vec![
                bill_pay("2026-08", d(2026, 8, 31), Some(8_000)),
                bill_pay("2026-12", d(2026, 12, 31), Some(12_000)),
                bill_pay("2027-01", d(2027, 1, 2), Some(1_000)),
            ],
            vec![],
        );
        let rows = monthly_spend_6m(&l, d(2027, 1, 15));
        let months: Vec<&str> = rows.iter().map(|r| r.month.as_str()).collect();
        assert_eq!(
            months,
            vec!["2026-08", "2026-09", "2026-10", "2026-11", "2026-12", "2027-01"],
            "1월 오늘 — 창이 연도를 넘어도 칸 표기는 정확"
        );
        assert_eq!(rows[0].total, 8_000, "2026-08 실납부");
        assert_eq!(rows[4].total, 12_000, "2026-12 실납부");
        assert_eq!(rows[5].total, 1_000, "2027-01 실납부");
    }
}

#[cfg(test)]
mod life_net_tests {
    use super::*;
    use domain::{Occasion, OccasionDirection, OccasionId, OccasionKind};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn occasion(date: NaiveDate, amount: Option<i64>, direction: OccasionDirection) -> Occasion {
        Occasion {
            id: OccasionId::generate(),
            kind: OccasionKind::Wedding,
            name: "상대".into(),
            date,
            amount,
            memo: None,
            direction,
            remind_days: None,
            relation: None,
        }
    }

    #[test]
    fn 순수는_받음에서_보냄을_뺀_것이다() {
        let list = vec![
            occasion(d(2026, 3, 1), Some(50_000), OccasionDirection::Sent),
            occasion(d(2026, 6, 1), Some(30_000), OccasionDirection::Sent),
            occasion(d(2026, 9, 1), Some(100_000), OccasionDirection::Received),
        ];
        assert_eq!(
            occasion_net(&list, 2026),
            (80_000, 100_000, 20_000),
            "(보냄, 받음, 순수 = 받음 − 보냄)"
        );
    }

    #[test]
    fn 보낸_돈이_많으면_순수는_음수다() {
        let list = vec![occasion(d(2026, 3, 1), Some(60_000), OccasionDirection::Sent)];
        assert_eq!(occasion_net(&list, 2026), (60_000, 0, -60_000));
    }

    #[test]
    fn 연도_밖_행은_양쪽에서_뺀다() {
        let list = vec![
            occasion(d(2025, 12, 31), Some(999_999), OccasionDirection::Sent),
            occasion(d(2026, 1, 1), Some(10_000), OccasionDirection::Received),
        ];
        assert_eq!(occasion_net(&list, 2025), (999_999, 0, -999_999));
        assert_eq!(occasion_net(&list, 2026), (0, 10_000, 10_000));
    }

    #[test]
    fn 금액_미입력은_양쪽_합계에서_뺀다() {
        let list = vec![
            occasion(d(2026, 3, 1), None, OccasionDirection::Sent),
            occasion(d(2026, 4, 1), None, OccasionDirection::Received),
            occasion(d(2026, 5, 1), Some(40_000), OccasionDirection::Sent),
        ];
        assert_eq!(occasion_net(&list, 2026), (40_000, 0, -40_000), "None은 합계 제외");
    }
}

#[cfg(test)]
mod life_checkin_order_tests {
    use super::*;
    use domain::{Checkin, PersonId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn checkin(id: &str, person_id: PersonId, on: NaiveDate) -> Checkin {
        Checkin { id: id.into(), person_id, checked_on: on, memo: None }
    }

    #[test]
    fn 사람별_체크인은_최신이_먼저다() {
        let p = PersonId::generate();
        let other = PersonId::generate();
        let log = vec![
            checkin("01J8ZOLD0000000000000000", p, d(2026, 8, 1)),
            checkin("01J8ZOTHER00000000000000", other, d(2026, 10, 1)), // 다른 사람 — 제외
            checkin("01J8ZMID0000000000000000", p, d(2026, 9, 15)),
        ];
        let got = checkins_for(&log, p);
        let dates: Vec<NaiveDate> = got.iter().map(|c| c.checked_on).collect();
        assert_eq!(dates, vec![d(2026, 9, 15), d(2026, 8, 1)], "checked_on 내림차순, 타인 제외");
    }

    #[test]
    fn 같은_날짜면_ULID가_큰_것이_먼저다() {
        let p = PersonId::generate();
        // ULID는 시간순 사전식 정렬 — 같은 날짜 안에선 id 내림차순이 늦게 찍힌
        // 기록 순서다. 입력 순서를 섞어도 결과는 같아야 한다.
        let log = vec![
            checkin("01JAAAAAAAAAAAAAAAAAAAAA", p, d(2026, 10, 1)),
            checkin("01JZZZZZZZZZZZZZZZZZZZZZ", p, d(2026, 10, 1)),
        ];
        let got = checkins_for(&log, p);
        assert_eq!(got[0].id, "01JZZZZZZZZZZZZZZZZZZZZZ", "같은 날짜 동률은 id 내림차순");
        assert_eq!(got[1].id, "01JAAAAAAAAAAAAAAAAAAAAA");
    }

    #[test]
    fn 기록이_없으면_빈_목록이다() {
        assert!(checkins_for(&[], PersonId::generate()).is_empty());
    }
}

#[cfg(test)]
mod life_month_upcoming_tests {
    use super::*;
    use application::LoadLifeResult;
    use domain::{Bill, BillId, BillPayment, SubCycle, SubStatus, Subscription, SubscriptionId};

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn bill(due_day: u8) -> Bill {
        Bill {
            id: BillId::generate(),
            name: "전기".into(),
            due_day,
            amount_hint: Some(30_000),
            memo: None,
            archived: false,
            tracked_on: None,
        }
    }

    fn pay(b: &Bill, period: &str) -> BillPayment {
        BillPayment {
            id: format!("{period}-{}", b.id),
            bill_id: b.id,
            period: period.into(),
            paid_on: d(2026, 10, 1),
            amount: None,
        }
    }

    fn sub(name: &str, cycle: SubCycle, anchor: NaiveDate, status: SubStatus) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: name.into(),
            amount: 13_500,
            cycle,
            anchor_on: anchor,
            status,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: None,
            paused_until: None,
            sort_order: 0,
        }
    }

    fn life(
        bills: Vec<Bill>,
        payments: Vec<BillPayment>,
        subs: Vec<Subscription>,
    ) -> LoadLifeResult {
        LoadLifeResult {
            bills,
            payments,
            subs,
            people: Vec::new(),
            checkins: Vec::new(),
            occasions: Vec::new(),
            sub_payments: Vec::new(),
            savings: Vec::new(),
            person_dates: Vec::new(),
            gifts: Vec::new(),
            saving_contributions: Vec::new(),
        }
    }

    #[test]
    fn 당월_끝까지가_지평선이다() {
        // 오늘 10/05 — 7일 지평(10/12) 밖이지만 당월 안쪽인 항목들.
        let b_mid = bill(20); // 10/20
        let b_end = bill(31); // 10/31 — 월말 당일 포함 경계
        let s_in = sub("당월구독", SubCycle::Monthly, d(2026, 9, 25), SubStatus::Active); // 10/25 회차
        let l = life(vec![b_mid, b_end], vec![], vec![s_in]);
        let items = upcoming_this_month(&l, d(2026, 10, 5));
        let dates: Vec<NaiveDate> = items.iter().map(|i| i.date).collect();
        assert_eq!(
            dates,
            vec![d(2026, 10, 20), d(2026, 10, 25), d(2026, 10, 31)],
            "당월 안쪽 전부 — 월말 당일까지 포함"
        );
        // 같은 10/20 납기 하나만으로는 7일 목록이 비어 있다 — 지평선이 넓어진 게 전부다.
        assert!(upcoming_7d(&life(vec![bill(20)], vec![], vec![]), d(2026, 10, 5)).is_empty());
    }

    #[test]
    fn 당월을_벗어난_구독_회차는_뺀다() {
        let next_month = sub("11월구독", SubCycle::Monthly, d(2026, 10, 4), SubStatus::Active);
        let next_year = sub("내년구독", SubCycle::Yearly, d(2025, 12, 1), SubStatus::Active);
        let l = life(vec![], vec![], vec![next_month, next_year]);
        assert!(
            upcoming_this_month(&l, d(2026, 10, 5)).is_empty(),
            "다음 달(11/04)·내년(12/01) 회차는 당월 목록에 없다"
        );
    }

    #[test]
    fn 완납한_당월_납기는_숨기고_보관된_납기도_뺀다() {
        let b = bill(12);
        let mut gone = bill(15);
        gone.archived = true;
        let l = life(vec![b.clone(), gone], vec![pay(&b, "2026-10")], vec![]);
        assert!(
            upcoming_this_month(&l, d(2026, 10, 5)).is_empty(),
            "완납 은닉·보관 제외 — upcoming_7d와 같은 규약"
        );
    }

    #[test]
    fn 트레이_요약은_건수를_한_줄로_낸다() {
        let b = bill(10); // 10/10 — 7일 안
        let s = sub("구독", SubCycle::Monthly, d(2026, 9, 10), SubStatus::Active); // 10/10 회차
        let l = life(vec![b], vec![], vec![s]);
        let line = tray_summary(&l, d(2026, 10, 5));
        assert_eq!(line, "생활: 납기 1건·구독 1건 마감 임박");
        assert!(!line.contains('—'), "트레이 한 줄에 em-dash는 쓰지 않는다");
        assert!(!line.contains('\n'), "줄바꿈도 없다 — 단일 문장 계약");
    }

    #[test]
    fn 임박이_없으면_없다는_한_줄이다() {
        assert_eq!(
            tray_summary(&life(vec![], vec![], vec![]), d(2026, 10, 5)),
            "생활: 이번 주 마감 없음"
        );
        // 당월 안이지만 7일 밖 — 트레이는 7일 기준이라 없음.
        let l = life(vec![bill(20)], vec![], vec![]);
        assert_eq!(tray_summary(&l, d(2026, 10, 5)), "생활: 이번 주 마감 없음");
    }

    #[test]
    fn 트레이_요약은_0건_종은_문장에서_뺀다() {
        // 납기만 임박 — "구독 0건"을 말하지 않는다(한쪽만 0인 절반 템플릿).
        let l = life(vec![bill(10)], vec![], vec![]);
        assert_eq!(tray_summary(&l, d(2026, 10, 5)), "생활: 납기 1건 마감 임박");
        // 구독만 임박.
        let s = sub("구독", SubCycle::Monthly, d(2026, 9, 10), SubStatus::Active);
        let l2 = life(vec![], vec![], vec![s]);
        assert_eq!(tray_summary(&l2, d(2026, 10, 5)), "생활: 구독 1건 마감 임박");
    }
}
