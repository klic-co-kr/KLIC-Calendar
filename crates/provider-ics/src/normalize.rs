//! ICS VEVENT → canonical [`domain::Event`] 정규화 (PRD §9.3, §8.3).
//!
//! 계약 문서 §5.4 레거시 수제 파서 관측 대비 판정:
//!
//! | 항목 | 레거시 관측 | 신구조 판정 |
//! |---|---|---|
//! | TZID | 무시하고 로컬 해석 (§5.4) | **개선** — `TzName`(IANA)으로 해석. 단 chrono-tz에 없는 커스텀 TZID는 부동(display) 존 폴백 + 통계(`tzid_unresolved_fallback`)로 잔존 한계 표기 유지 |
//! | DTEND 부재 | 종일 24h·시간형 1h (§5.4) | **유지** — domain은 0길이를 허용하고 승격은 provider 책임(§8.3)이므로 같은 정규화를 여기서 수행 |
//! | DTEND == DTSTART | 0길이 → 24h/1h 폴백 (§5.7-5) | **유지** — calendarlabs 실측 fixture 전 이벤트가 이 케이스 |
//! | EXDATE | 미지원 (§5.4) | **개선** — domain `Recurrence::exdates`로 매핑 |
//! | RECURRENCE-ID | 미지원 (§5.4) | **개선** — domain `RecurrenceOverride`(§10.3 event_exceptions)로 매핑 |
//! | 미지원 FREQ | 첫 발생만 표시 (§5.4) | **유지** — 규칙 폐기 + 첫 발생(마스터 `when`)만, 통계로 노출 |
//! | VALARM | 파싱 안 함 (§5.4) | **개선** — 상대 TRIGGER → `Reminder::BeforeStart`, 절대 → `AtAbsolute` |
//!
//! REV 표기: `Revision`은 SEQUENCE가 있으면 `Sequence(n)`, 없으면
//! `Unversioned`(계약 문서 §0.5 — ICS 원본 개정 토큰 부재 관측 유지).

use crate::parser::{unescape_text, Component, ParseStats};
use chrono::{DateTime, Duration, FixedOffset, NaiveDate, NaiveDateTime, TimeZone, Utc};
use domain::{
    AccountId, CalendarId, Event, EventId, EventTime, Frequency, Location, Recurrence,
    RecurrenceOverride, Reminder, Revision, SourceRef, ProviderKind, TzName, Until,
};
use provider_api::ProviderError;

/// ICS 날짜·시각 값의 해석 결과 (RFC 5545 §3.3.4/§3.3.5).
///
/// - `Date` — `VALUE=DATE` 또는 8자리 숫자 → 종일(floating 날짜).
/// - `Utc` — `Z` 접미 절대 시각 → 존 UTC로 고정.
/// - `ZonedWall` — TZID 파라미터 → IANA 존의 wall-clock (DST 정책은
///   `EventTime::from_wall_clock`이 적용: 봄 gap 클리핑·가을 첫 해석).
/// - `Floating` — 존 표기가 전혀 없는 naive 시각 → 구독 display 존으로 해석
///   (레거시 "로컬 해석"의 신구조 상당 — §5.4).
#[derive(Debug, Clone, PartialEq)]
pub enum DtValue {
    Date(NaiveDate),
    Utc(DateTime<FixedOffset>),
    ZonedWall { wall: NaiveDateTime, tz: TzName },
    Floating(NaiveDateTime),
}

/// 원본 VEVENT의 추출 결과 (파서 중간 표현 — provider 경계 밖으로 나가지
/// 않는다, PRD §9.3: 경계를 넘는 것은 canonical Event뿐).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VEvent {
    pub uid: String,
    pub summary: String,
    pub location: Option<String>,
    pub description: Option<String>,
    pub start: Option<DtValue>,
    pub end: Option<DtValue>,
    pub rrule: Option<String>,
    pub exdates: Vec<DtValue>,
    pub recurrence_id: Option<DtValue>,
    pub sequence: Option<u64>,
    /// STATUS:CANCELLED 예외 인스턴스 → 취소 override (RFC 5545).
    pub cancelled: bool,
    pub reminders: Vec<Reminder>,
}

/// 동일 UID의 마스터(규칙 소유) + 예외 인스턴스 묶음.
#[derive(Debug, Clone, PartialEq)]
pub struct EventGroup {
    pub master: VEvent,
    /// RECURRENCE-ID로 마스터 회차를 수정·취소하는 VEVENT들.
    pub exceptions: Vec<VEvent>,
}

/// 컴포넌트 트리에서 VEVENT를 재귀 수집한다.
///
/// VTIMEZONE 내부로 진입해도 VEVENT는 없으므로 안전하며, 반대로 VTIMEZONE의
/// STANDARD/DAYLIGHT 하위 RRULE이 이벤트 규칙으로 오인되지 않는다 — 컴포넌트
/// 경계가 그 보장이다. VALARM도 VEVENT가 아니므로 수집되지 않고,
/// `parse_vevent`가 자식 VALARM만 본다.
pub fn collect_vevents(components: &[Component], out: &mut Vec<Component>) {
    for c in components {
        if c.name == "VEVENT" {
            out.push(c.clone());
        }
        collect_vevents(&c.children, out);
    }
}

/// DTSTART/DTEND/EXDATE/RECURRENCE-ID 값 해석 (계약 문서 §5.4 parseDt의
/// 개선판 — TZID를 버리지 않는다).
pub fn parse_dt(
    value: &str,
    params: &[(String, String)],
    _display_tz: &TzName,
    stats: &mut ParseStats,
) -> Option<DtValue> {
    let v = value.trim();
    let declared_date = params
        .iter()
        .any(|(k, val)| k == "VALUE" && val.eq_ignore_ascii_case("DATE"));
    if declared_date || (v.len() == 8 && v.bytes().all(|b| b.is_ascii_digit())) {
        return NaiveDate::parse_from_str(v, "%Y%m%d").ok().map(DtValue::Date);
    }
    if let Some(stripped) = v.strip_suffix('Z') {
        let naive = NaiveDateTime::parse_from_str(stripped, "%Y%m%dT%H%M%S").ok()?;
        return Some(DtValue::Utc(Utc.from_utc_datetime(&naive).fixed_offset()));
    }
    let naive = NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S").ok()?;
    match params.iter().find(|(k, _)| k == "TZID").map(|(_, v)| v.trim().to_string()) {
        Some(tzid) => match TzName::new(&tzid) {
            Ok(tz) => Some(DtValue::ZonedWall { wall: naive, tz }),
            // chrono-tz에 없는 커스텀 존(VTIMEZONE 로컬 정의 등) — 부동 폴백.
            Err(_) => {
                stats.tzid_unresolved_fallback += 1;
                Some(DtValue::Floating(naive))
            }
        },
        None => Some(DtValue::Floating(naive)),
    }
}

/// `DtValue`를 절대 시각으로 고정한다. `Date`는 절대화가 무의미(존 무관)하므로
/// `None` — 절대 시각이 필요한 LAST-MODIFIED·TRIGGER 용도.
fn to_absolute(value: &DtValue, display_tz: &TzName) -> Option<DateTime<FixedOffset>> {
    match value {
        DtValue::Date(_) => None,
        DtValue::Utc(dt) => Some(*dt),
        DtValue::ZonedWall { wall, tz } => Some(tz.resolve_wall_clock(*wall)),
        DtValue::Floating(wall) => Some(display_tz.resolve_wall_clock(*wall)),
    }
}

/// VALARM TRIGGER → domain [`Reminder`].
///
/// 상태 기반(`-PT30M`, `-P1D`)은 `BeforeStart { minutes }`로, 절대
/// (`VALUE=DATE-TIME`)은 `AtAbsolute`로 매핑한다. 양의 duration(시작 이후
/// 발화)은 domain이 표현하지 않아 스킵 + 통계 — 조용한 유실 방지용 기록.
pub fn parse_trigger(
    prop_value: &str,
    params: &[(String, String)],
    display_tz: &TzName,
    stats: &mut ParseStats,
) -> Option<Reminder> {
    let value = prop_value.trim();
    let absolute = params
        .iter()
        .any(|(k, v)| k == "VALUE" && v.eq_ignore_ascii_case("DATE-TIME"))
        || value.ends_with('Z')
        || (value.len() == 8 && value.bytes().all(|b| b.is_ascii_digit()));
    if absolute {
        return parse_dt(value, params, display_tz, stats)
            .as_ref()
            .and_then(|dv| to_absolute(dv, display_tz))
            .map(Reminder::AtAbsolute);
    }

    // RFC 5545 dur-value: [+/-]P[n]W|[n]D[T[n]H[n]M[n]S]
    let (negative, rest) = match value.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, value.strip_prefix('+').unwrap_or(value)),
    };
    let rest = rest.to_ascii_uppercase();
    let body = rest.strip_prefix('P')?;
    if body.is_empty() {
        return None;
    }
    let mut total_minutes: i64 = 0;
    let mut number = String::new();
    let mut in_time = false;
    let mut matched_any = false;
    for c in body.chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' => number.push(c),
            'W' if !in_time => {
                total_minutes += parse_component::<i64>(&number)? * 10_080;
                number.clear();
                matched_any = true;
            }
            'D' if !in_time => {
                total_minutes += parse_component::<i64>(&number)? * 1_440;
                number.clear();
                matched_any = true;
            }
            'H' => {
                total_minutes += parse_component::<i64>(&number)? * 60;
                number.clear();
                matched_any = true;
            }
            'M' => {
                total_minutes += parse_component::<i64>(&number)?;
                number.clear();
                matched_any = true;
            }
            'S' => {
                // 초는 분으로 절삭 (domain 분 단위 표현 한계 — 버림).
                total_minutes += parse_component::<i64>(&number)? / 60;
                number.clear();
                matched_any = true;
            }
            _ => return None,
        }
    }
    if !matched_any {
        return None;
    }
    if negative {
        Some(Reminder::BeforeStart { minutes: total_minutes })
    } else {
        // 시작 이후 발화 트리거 — v1 domain 표현 없음.
        stats.skipped_reminders += 1;
        None
    }
}

fn parse_component<T: std::str::FromStr>(raw: &str) -> Option<T> {
    raw.parse().ok()
}

/// VEVENT 컴포넌트 하나를 [`VEvent`]로 추출한다.
///
/// UID·DTSTART는 RFC 5545 필수 — 결손 시 버리고 통계(관용 스킵이지만
/// 기록은 남긴다). 자식 VALARM의 TRIGGER를 알림으로 수집한다.
pub fn parse_vevent(
    comp: &Component,
    display_tz: &TzName,
    stats: &mut ParseStats,
) -> Option<VEvent> {
    stats.vevents_seen += 1;
    let mut ev = VEvent::default();

    for prop in &comp.props {
        match prop.name.as_str() {
            "UID" => ev.uid = unescape_text(&prop.value).trim().to_string(),
            "SUMMARY" => ev.summary = unescape_text(&prop.value),
            "LOCATION" => ev.location = Some(unescape_text(&prop.value)),
            "DESCRIPTION" => ev.description = Some(unescape_text(&prop.value)),
            "DTSTART" => ev.start = parse_dt(&prop.value, &prop.params, display_tz, stats),
            "DTEND" => ev.end = parse_dt(&prop.value, &prop.params, display_tz, stats),
            "RRULE" => ev.rrule = Some(prop.value.trim().to_string()),
            "EXDATE" => {
                // RFC 5545: 쉼표로 여러 값을 한 줄에 허용.
                for part in prop.value.split(',') {
                    if let Some(dv) = parse_dt(part, &prop.params, display_tz, stats) {
                        ev.exdates.push(dv);
                    }
                }
            }
            "RECURRENCE-ID" => {
                ev.recurrence_id = parse_dt(&prop.value, &prop.params, display_tz, stats)
            }
            "SEQUENCE" => ev.sequence = prop.value.trim().parse::<u64>().ok(),
            "STATUS" => ev.cancelled = prop.value.trim().eq_ignore_ascii_case("CANCELLED"),
            _ => {} // ATTENDEE·ORGANIZER·TRANSP 등 — v1 범위 밖 (모듈 doc 판정표).
        }
    }

    // VALARM(TRIGGER) — 레거시 미파싱 항목의 개선.
    for alarm in &comp.children {
        if alarm.name != "VALARM" {
            continue;
        }
        if let Some(trigger) = alarm.prop("TRIGGER") {
            if let Some(reminder) =
                parse_trigger(&trigger.value, &trigger.params, display_tz, stats)
            {
                ev.reminders.push(reminder);
            } else {
                stats.skipped_reminders += 1;
            }
        }
    }

    if ev.uid.is_empty() || ev.start.is_none() {
        stats.invalid_events_skipped += 1;
        return None;
    }
    Some(ev)
}

/// UID로 마스터와 예외를 묶는다.
///
/// 마스터 선정: RECURRENCE-ID가 없는 첫 VEVENT. 동일 UID 마스터 중복은 첫
/// 것을 유지하고 통계(관측 데이터 품질 방어). 예외의 마스터가 없으면 고아로
/// 버린다 — 예외 단독으로는 회차 위치를 특정할 수 없다(RFC 5545).
pub fn group_events(events: Vec<VEvent>, stats: &mut ParseStats) -> Vec<EventGroup> {
    let mut groups: Vec<EventGroup> = Vec::new();
    let mut index_by_uid: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    let mut pending_exceptions: Vec<VEvent> = Vec::new();

    for ev in events {
        if ev.recurrence_id.is_some() {
            pending_exceptions.push(ev);
            continue;
        }
        if index_by_uid.contains_key(&ev.uid) {
            stats.duplicate_masters += 1;
            continue;
        }
        index_by_uid.insert(ev.uid.clone(), groups.len());
        groups.push(EventGroup { master: ev, exceptions: Vec::new() });
    }

    for exc in pending_exceptions {
        match index_by_uid.get(&exc.uid) {
            Some(&idx) => groups[idx].exceptions.push(exc),
            None => stats.orphan_exceptions += 1,
        }
    }
    groups
}

/// RRULE 문자열 → domain [`Recurrence`] (계약 문서 §5.4 전개 규칙의 개선).
///
/// 지원: FREQ(DAILY/WEEKLY/MONTHLY/YEARLY)·INTERVAL·COUNT·UNTIL·BYDAY·
/// BYMONTHDAY — domain `Recurrence` 하위 집합과 정확히 일치한다. 미지원
/// FREQ(SECONDLY 등)·검증 실패는 `None`: 호출부가 규칙 없이 마스터 첫
/// 발생만 남기는 레거시 동작(§5.4 "미지원 FREQ는 첫 발생만")으로 폴백한다.
/// BYDAY의 nth 접두사(`1SU`, `-1FR`)는 제거하고 요일만 취한다 — domain도
/// nth를 미지원하며, 이는 레거시(BYDAY nth 무시)와 동일한 범위다.
pub fn parse_rrule(spec: &str, display_tz: &TzName) -> Option<Recurrence> {
    let mut freq = None;
    let mut interval = 1u32;
    let mut count = None;
    let mut until = None;
    let mut by_day: Vec<chrono::Weekday> = Vec::new();
    let mut by_month_day: Vec<u32> = Vec::new();

    for part in spec.split(';') {
        let (key, value) = part.split_once('=')?;
        let key = key.trim().to_ascii_uppercase();
        let value = value.trim();
        match key.as_str() {
            "FREQ" => {
                freq = match value.to_ascii_uppercase().as_str() {
                    "DAILY" => Some(Frequency::Daily),
                    "WEEKLY" => Some(Frequency::Weekly),
                    "MONTHLY" => Some(Frequency::Monthly),
                    "YEARLY" => Some(Frequency::Yearly),
                    _ => None, // SECONDLY/MINUTELY/HOURLY — 미지원 → 규칙 폐기.
                };
            }
            "INTERVAL" => interval = value.parse().ok()?, // 비수치 → 규칙 폐기.
            "COUNT" => count = value.parse::<u32>().ok(), // 비수치는 무시(관용).
            "UNTIL" => until = parse_until(value, display_tz),
            "BYDAY" => {
                for day in value.split(',') {
                    // nth 접두사 제거: "1SU"/"-1FR" → "SU"/"FR" (레거시 동일).
                    let name = day.trim().trim_start_matches(|c: char| !c.is_ascii_alphabetic());
                    let weekday = match name.to_ascii_uppercase().as_str() {
                        "MO" => Some(chrono::Weekday::Mon),
                        "TU" => Some(chrono::Weekday::Tue),
                        "WE" => Some(chrono::Weekday::Wed),
                        "TH" => Some(chrono::Weekday::Thu),
                        "FR" => Some(chrono::Weekday::Fri),
                        "SA" => Some(chrono::Weekday::Sat),
                        "SU" => Some(chrono::Weekday::Sun),
                        _ => None,
                    };
                    if let Some(w) = weekday {
                        by_day.push(w);
                    }
                }
            }
            "BYMONTHDAY" => {
                for day in value.split(',') {
                    if let Ok(d) = day.trim().parse::<u32>() {
                        if (1..=31).contains(&d) {
                            by_month_day.push(d);
                        }
                    }
                }
            }
            // BYSETPOS·WKST 등 domain 미지원 항목 — 무시 (edge case 문서 §8-7).
            _ => {}
        }
    }

    let mut rule = Recurrence::new(freq?, interval).ok()?;
    rule.by_day = by_day;
    rule.by_month_day = by_month_day;
    rule.count = count;
    rule.until = until;
    rule.validate().ok()?;
    Some(rule)
}

/// UNTIL 값 해석 — DATE(8자리)·DATE-TIME(Z 접미)·부동 DATE-TIME.
/// 부동은 display 존으로 절대화해 `Until::DateTime`으로 둔다.
fn parse_until(value: &str, display_tz: &TzName) -> Option<Until> {
    let v = value.trim();
    if v.len() == 8 && v.bytes().all(|b| b.is_ascii_digit()) {
        return NaiveDate::parse_from_str(v, "%Y%m%d").ok().map(Until::Date);
    }
    let naive = if let Some(stripped) = v.strip_suffix('Z') {
        Utc.from_utc_datetime(&NaiveDateTime::parse_from_str(stripped, "%Y%m%dT%H%M%S").ok()?)
            .fixed_offset()
    } else {
        let naive = NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S").ok()?;
        display_tz.resolve_wall_clock(naive)
    };
    Some(Until::DateTime(naive))
}

/// EXDATE 값 → 회차 날짜 (domain `exdates: Vec<NaiveDate>` 표현에 맞춤).
fn exdate_to_date(value: &DtValue) -> Option<NaiveDate> {
    match value {
        DtValue::Date(d) => Some(*d),
        DtValue::Utc(dt) => Some(dt.naive_utc().date()),
        DtValue::ZonedWall { wall, .. } => Some(wall.date()),
        DtValue::Floating(wall) => Some(wall.date()),
    }
}

/// DTSTART/DTEND 쌍 → [`EventTime`] (DTEND 폴백 계약 — §5.4/§5.7-5).
///
/// - 종일: DTEND 부재·0길이·역전·종류 불일치 → `start + 1일` (24h 승격).
///   domain은 0길이를 허용하지만 승격은 provider 책임(§8.3)이므로 여기서
///   정규화한다.
/// - 시간형: DTEND 부재·0길이·역전 → `start + 1시간` (레거시 d<=0 폴백 동일).
///   종류 혼용(DATE vs DATE-TIME)은 폴백 + 통계.
pub fn build_event_time(
    start: &DtValue,
    end: Option<&DtValue>,
    display_tz: &TzName,
    stats: &mut ParseStats,
) -> Option<EventTime> {
    match start {
        DtValue::Date(s) => {
            let end_exclusive = match end {
                Some(DtValue::Date(e)) if e > s => *e,
                Some(DtValue::Date(_)) => {
                    stats.zero_length_all_day += 1;
                    *s + Duration::days(1)
                }
                Some(_) => {
                    stats.mixed_dt_kinds += 1;
                    *s + Duration::days(1)
                }
                None => {
                    stats.missing_dtend += 1;
                    *s + Duration::days(1)
                }
            };
            EventTime::all_day(*s, end_exclusive).ok()
        }
        DtValue::Utc(s) => {
            let end_abs = match end {
                Some(DtValue::Utc(e)) => Some(*e),
                Some(other) => {
                    stats.mixed_dt_kinds += 1;
                    to_absolute(other, display_tz)
                }
                None => None,
            };
            let (s, e) = absolute_timed_with_fallback(*s, end_abs, display_tz, stats);
            EventTime::timed(s, e, TzName::new("UTC").ok()?).ok()
        }
        DtValue::ZonedWall { wall, tz } => {
            let end_wall = match end {
                Some(DtValue::ZonedWall { wall: w, .. }) => Some(*w),
                Some(DtValue::Utc(e)) => Some(e.naive_utc()),
                Some(DtValue::Floating(f)) => Some(*f),
                Some(DtValue::Date(_)) => {
                    stats.mixed_dt_kinds += 1;
                    None
                }
                None => None,
            };
            let (s, e) = wall_timed_with_fallback(*wall, end_wall, tz, stats);
            EventTime::from_wall_clock(s, e, tz.clone()).ok()
        }
        DtValue::Floating(wall) => {
            let end_wall = match end {
                Some(DtValue::Floating(f)) => Some(*f),
                Some(DtValue::Utc(e)) => Some(e.naive_utc()),
                Some(DtValue::ZonedWall { wall: w, .. }) => Some(*w),
                Some(DtValue::Date(_)) => {
                    stats.mixed_dt_kinds += 1;
                    None
                }
                None => None,
            };
            let (s, e) = wall_timed_with_fallback(*wall, end_wall, display_tz, stats);
            EventTime::from_wall_clock(s, e, display_tz.clone()).ok()
        }
    }
}

/// 시간형 wall-clock 폴백: end 부재 → +1h, end ≤ start(0길이·역전) → +1h.
fn wall_timed_with_fallback(
    start: NaiveDateTime,
    end: Option<NaiveDateTime>,
    _tz: &TzName,
    stats: &mut ParseStats,
) -> (NaiveDateTime, NaiveDateTime) {
    match end {
        Some(e) if e > start => (start, e),
        Some(_) => {
            stats.zero_length_timed += 1;
            (start, start + Duration::hours(1))
        }
        None => {
            stats.missing_dtend += 1;
            (start, start + Duration::hours(1))
        }
    }
}

/// 절대 시각(UTC 시작) 폴백 — 동일 규칙을 절대 도메인에서 적용.
fn absolute_timed_with_fallback(
    start: DateTime<FixedOffset>,
    end: Option<DateTime<FixedOffset>>,
    display_tz: &TzName,
    stats: &mut ParseStats,
) -> (DateTime<FixedOffset>, DateTime<FixedOffset>) {
    match end {
        Some(e) if e > start => (start, e),
        Some(_) => {
            stats.zero_length_timed += 1;
            (start, start + Duration::hours(1))
        }
        None => {
            let _ = display_tz;
            stats.missing_dtend += 1;
            (start, start + Duration::hours(1))
        }
    }
}

/// [`EventGroup`] → canonical [`Event`] (PRD §9.3 정규화 총괄).
///
/// 반복 규칙은 **원본 규칙이 정본**(§8.3, EC-RR-12)이므로 서버 확장 회차가
/// 아니라 RRULE 문자열을 domain `Recurrence`로 옮긴다. 예외
/// (RECURRENCE-ID)는 `RecurrenceOverride`로 흡수하고, 예외 VEVENT 자체는
/// 독립 이벤트로 내보내지 않는다.
pub fn normalize_group(
    group: &EventGroup,
    account_id: AccountId,
    calendar_id: CalendarId,
    display_tz: &TzName,
    stats: &mut ParseStats,
) -> Option<Event> {
    let master = &group.master;
    let start = master.start.as_ref()?;
    let when = build_event_time(start, master.end.as_ref(), display_tz, stats)?;

    let recurrence = master.rrule.as_ref().and_then(|spec| {
        let mut rule = parse_rrule(spec, display_tz)?;
        rule.exdates = master.exdates.iter().filter_map(exdate_to_date).collect();
        for exc in &group.exceptions {
            let Some(rid) = &exc.recurrence_id else { continue };
            let Some(original_date) = exdate_to_date(rid) else { continue };
            if exc.cancelled {
                rule.overrides.push(RecurrenceOverride::cancelled(original_date));
                continue;
            }
            let Some(exc_start) = exc.start.as_ref() else { continue };
            if let Some(when) =
                build_event_time(exc_start, exc.end.as_ref(), display_tz, stats)
            {
                rule.overrides.push(RecurrenceOverride::modified(original_date, when));
            }
        }
        if rule.validate().is_err() {
            stats.unsupported_rrule_dropped += 1;
            return None;
        }
        Some(rule)
    });
    if master.rrule.is_none() && !group.exceptions.is_empty() {
        // 규칙 없는 마스터에 붙은 예외는 회차 매핑 근거가 없다 — 유실 기록.
        stats.orphan_exceptions += group.exceptions.len();
    }

    let title = if master.summary.trim().is_empty() {
        "(제목 없음)".to_string() // §1.4 — 폴백 결정은 provider 정규화 단계.
    } else {
        master.summary.clone()
    };

    let mut event = Event::new(
        EventId::generate(),
        SourceRef::new(ProviderKind::Ics, account_id, Some(master.uid.clone())),
        calendar_id,
        title,
        when,
    );
    event.recurrence = recurrence;
    event.location = master.location.clone().map(Location::new);
    event.description = master.description.clone().filter(|d| !d.trim().is_empty());
    event.reminders = master.reminders.clone();
    event.revision = master
        .sequence
        .map(Revision::Sequence)
        .unwrap_or(Revision::Unversioned);
    Some(event)
}

/// 구독 URL 정규화 (계약 문서 §5.1 — webcal 치환·http(s) 한정).
///
/// `webcal://`/`webcals://` → `https://` 치환(레거시 ics.js:25 동작 유지),
/// 그 외 스킴은 거부한다. URL 자체가 자격증명(§5.1)이므로 오류 문자열에
/// 원문을 포함하지 않는다.
pub fn normalize_subscription_url(url: &str) -> Result<String, ProviderError> {
    let trimmed = url.trim();
    let substituted = trimmed
        .strip_prefix("webcal://")
        .map(|rest| format!("https://{rest}"))
        .or_else(|| trimmed.strip_prefix("webcals://").map(|rest| format!("https://{rest}")))
        .unwrap_or_else(|| trimmed.to_string());
    if substituted.starts_with("https://") || substituted.starts_with("http://") {
        Ok(substituted)
    } else {
        Err(ProviderError::ProviderUnavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_components;
    use chrono::NaiveDate;

    fn kst() -> TzName {
        TzName::new("Asia/Seoul").expect("유효 존")
    }

    fn ny() -> TzName {
        TzName::new("America/New_York").expect("유효 존")
    }

    fn stats() -> ParseStats {
        ParseStats::default()
    }

    // ---------------- parse_dt ----------------

    #[test]
    fn date_value_becomes_all_day() {
        let mut s = stats();
        let dv = parse_dt("20261020", &[], &kst(), &mut s).expect("해석");
        assert_eq!(dv, DtValue::Date(NaiveDate::from_ymd_opt(2026, 10, 20).unwrap()));
    }

    #[test]
    fn utc_suffix_becomes_absolute_utc() {
        let mut s = stats();
        let dv = parse_dt("20261015T090000Z", &[], &kst(), &mut s).expect("해석");
        match dv {
            DtValue::Utc(dt) => assert_eq!(dt.to_rfc3339(), "2026-10-15T09:00:00+00:00"),
            other => panic!("Utc여야 한다: {other:?}"),
        }
    }

    #[test]
    fn tzid_is_resolved_not_ignored() {
        // 레거시 개선: TZID 무시(§5.4) → IANA 존 해석.
        let mut s = stats();
        let params = vec![("TZID".to_string(), "Asia/Seoul".to_string())];
        let dv = parse_dt("20261102T100000", &params, &kst(), &mut s).expect("해석");
        assert_eq!(
            dv,
            DtValue::ZonedWall {
                wall: NaiveDate::from_ymd_opt(2026, 11, 2)
                    .unwrap()
                    .and_hms_opt(10, 0, 0)
                    .unwrap(),
                tz: kst()
            }
        );
        assert_eq!(s.tzid_unresolved_fallback, 0);
    }

    #[test]
    fn unknown_tzid_falls_back_to_display_zone_with_stats() {
        // 커스텀 VTIMEZONE 존 — 부동 폴백 + 한계 표기 통계 (계약 §5.4 유지).
        let mut s = stats();
        let params = vec![("TZID".to_string(), "Moon/Base-1".to_string())];
        let dv = parse_dt("20261102T100000", &params, &kst(), &mut s).expect("해석");
        assert_eq!(
            dv,
            DtValue::Floating(
                NaiveDate::from_ymd_opt(2026, 11, 2)
                    .unwrap()
                    .and_hms_opt(10, 0, 0)
                    .unwrap()
            )
        );
        assert_eq!(s.tzid_unresolved_fallback, 1);
    }

    #[test]
    fn bare_datetime_is_floating() {
        let mut s = stats();
        let dv = parse_dt("20261015T190000", &[], &kst(), &mut s).expect("해석");
        assert!(matches!(dv, DtValue::Floating(_)));
    }

    // ---------------- build_event_time / DTEND 폴백 ----------------

    #[test]
    fn zero_length_all_day_is_promoted_to_24h() {
        // 계약 §5.7-5 — calendarlabs 실측: DTSTART==DTEND 0길이 종일.
        let mut s = stats();
        let start = DtValue::Date(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap());
        let end = DtValue::Date(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap());
        let when = build_event_time(&start, Some(&end), &kst(), &mut s).expect("생성");
        match when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start, NaiveDate::from_ymd_opt(2025, 1, 1).unwrap());
                assert_eq!(end_exclusive, NaiveDate::from_ymd_opt(2025, 1, 2).unwrap());
                assert_eq!(when.duration(), Duration::hours(24));
            }
            other => panic!("AllDay여야 한다: {other:?}"),
        }
        assert_eq!(s.zero_length_all_day, 1);
    }

    #[test]
    fn missing_all_day_dtend_defaults_to_one_day() {
        let mut s = stats();
        let start = DtValue::Date(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap());
        let when = build_event_time(&start, None, &kst(), &mut s).expect("생성");
        assert_eq!(when.duration(), Duration::hours(24));
        assert_eq!(s.missing_dtend, 1);
    }

    #[test]
    fn zero_length_timed_is_promoted_to_1h() {
        let mut s = stats();
        let wall = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap().and_hms_opt(9, 0, 0).unwrap();
        let start = DtValue::ZonedWall { wall, tz: kst() };
        let end = DtValue::ZonedWall { wall, tz: kst() };
        let when = build_event_time(&start, Some(&end), &kst(), &mut s).expect("생성");
        assert_eq!(when.duration(), Duration::hours(1), "0길이 → 1시간 폴백(§5.4)");
        assert_eq!(s.zero_length_timed, 1);
    }

    #[test]
    fn mixed_date_time_kinds_fall_back_and_count() {
        let mut s = stats();
        let wall = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap().and_hms_opt(9, 0, 0).unwrap();
        let start = DtValue::ZonedWall { wall, tz: kst() };
        let end = DtValue::Date(NaiveDate::from_ymd_opt(2026, 10, 15).unwrap());
        let when = build_event_time(&start, Some(&end), &kst(), &mut s).expect("생성");
        assert_eq!(when.duration(), Duration::hours(1), "종류 혼용 → 1h 폴백");
        assert_eq!(s.mixed_dt_kinds, 1);
    }

    #[test]
    fn dst_gap_end_is_clipped_to_next_valid_instant() {
        // synthetic e5 — NY 2027-03-14 01:30–02:30: 종료 wall 02:30은 존재하지
        // 않는 시각(gap)이다. 도메인 정책(§8-1): gap 클리핑 → 03:30 EDT.
        // 시작 EST(-05:00)=06:30Z, 종료 EDT(-04:00)=07:30Z → 절대 1시간.
        let mut s = stats();
        let start_wall =
            NaiveDate::from_ymd_opt(2027, 3, 14).unwrap().and_hms_opt(1, 30, 0).unwrap();
        let end_wall = NaiveDate::from_ymd_opt(2027, 3, 14).unwrap().and_hms_opt(2, 30, 0).unwrap();
        let start = DtValue::ZonedWall { wall: start_wall, tz: ny() };
        let end = DtValue::ZonedWall { wall: end_wall, tz: ny() };
        let when = build_event_time(&start, Some(&end), &kst(), &mut s).expect("생성");
        match when {
            EventTime::Timed { start, end, .. } => {
                assert_eq!(start.to_rfc3339(), "2027-03-14T01:30:00-05:00", "EST 시작");
                assert_eq!(end.to_rfc3339(), "2027-03-14T03:30:00-04:00", "gap → 03:30 EDT 클리핑");
                assert_eq!(end - start, Duration::hours(1), "절대 차는 wall 차와 동일");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }
    }

    #[test]
    fn floating_timed_uses_display_zone() {
        let mut s = stats();
        let wall = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap().and_hms_opt(19, 0, 0).unwrap();
        let start = DtValue::Floating(wall);
        let end = DtValue::Floating(wall + Duration::hours(1));
        let when = build_event_time(&start, Some(&end), &kst(), &mut s).expect("생성");
        match when {
            EventTime::Timed { start, tz, .. } => {
                assert_eq!(start.to_rfc3339(), "2026-10-15T19:00:00+09:00");
                assert_eq!(tz.as_str(), "Asia/Seoul");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }
    }

    // ---------------- parse_rrule ----------------

    #[test]
    fn weekly_byday_with_count_parses() {
        let ev = mini_event(
            "UID:w@example.com\nDTSTART;TZID=Asia/Seoul:20261102T100000\n\
             DTEND;TZID=Asia/Seoul:20261102T110000\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=10\n\
             EXDATE;TZID=Asia/Seoul:20261104T100000\nEXDATE;TZID=Asia/Seoul:20261109T100000\n",
        );
        let rule = parse_rrule(ev.rrule.as_deref().expect("RRULE"), &kst()).expect("규칙");
        assert_eq!(rule.freq, Frequency::Weekly);
        assert!(rule.by_day.contains(&chrono::Weekday::Mon));
        assert!(rule.by_day.contains(&chrono::Weekday::Wed));
        assert_eq!(rule.count, Some(10));
        // EXDATE는 VEvent에서 수집된다 — 규칙으로의 매핑은 normalize_group 몫
        // (fixture_synthetic e3 테스트가 정규화 경로를 검증한다).
        assert_eq!(ev.exdates.len(), 2);
        assert_eq!(ev.exdates[0].clone(), {
            let mut s = stats();
            parse_dt(
                "20261104T100000",
                &[("TZID".to_string(), "Asia/Seoul".to_string())],
                &kst(),
                &mut s,
            )
            .expect("해석")
        });
    }

    #[test]
    fn monthly_until_parses_to_datetime() {
        let rule = parse_rrule("FREQ=MONTHLY;UNTIL=20271101T120000Z", &kst()).expect("규칙");
        match rule.until {
            Some(Until::DateTime(dt)) => {
                assert_eq!(dt.to_rfc3339(), "2027-11-01T12:00:00+00:00")
            }
            other => panic!("Until::DateTime이어야 한다: {other:?}"),
        }
    }

    #[test]
    fn until_date_form_parses_to_date() {
        let rule = parse_rrule("FREQ=DAILY;UNTIL=20261231;INTERVAL=2", &kst()).expect("규칙");
        assert_eq!(rule.interval, 2);
        assert_eq!(rule.until, Some(Until::Date(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap())));
    }

    #[test]
    fn unsupported_freq_drops_rule_for_first_occurrence_fallback() {
        // 계약 §5.4: 미지원 FREQ → 첫 발생만 (레거시 동작 유지).
        assert!(parse_rrule("FREQ=HOURLY;COUNT=5", &kst()).is_none());
        assert!(parse_rrule("FREQ=SECONDLY", &kst()).is_none());
    }

    #[test]
    fn nth_prefix_in_byday_is_stripped() {
        let rule = parse_rrule("FREQ=MONTHLY;BYDAY=1SU,-1FR", &kst()).expect("규칙");
        // nth 의미는 버리고 요일만 취한다 (domain 미지원 항목 — 레거시 동일 범위).
        assert!(rule.by_day.contains(&chrono::Weekday::Sun));
        assert!(rule.by_day.contains(&chrono::Weekday::Fri));
        assert_eq!(rule.by_day.len(), 2);
    }

    #[test]
    fn invalid_interval_drops_rule() {
        assert!(parse_rrule("FREQ=DAILY;INTERVAL=0", &kst()).is_none());
        assert!(parse_rrule("FREQ=DAILY;INTERVAL=x", &kst()).is_none());
    }

    // ---------------- TRIGGER ----------------

    #[test]
    fn relative_trigger_maps_to_before_start() {
        let mut s = stats();
        let r = parse_trigger("-PT30M", &[], &kst(), &mut s).expect("알림");
        assert_eq!(r, Reminder::BeforeStart { minutes: 30 });
        let r = parse_trigger("-P1DT12H", &[], &kst(), &mut s).expect("알림");
        assert_eq!(r, Reminder::BeforeStart { minutes: 1_440 + 720 });
    }

    #[test]
    fn absolute_trigger_maps_to_at_absolute() {
        let mut s = stats();
        let params = vec![("VALUE".to_string(), "DATE-TIME".to_string())];
        let r = parse_trigger("20261225T083000Z", &params, &kst(), &mut s).expect("알림");
        match r {
            Reminder::AtAbsolute(dt) => assert_eq!(dt.to_rfc3339(), "2026-12-25T08:30:00+00:00"),
            other => panic!("AtAbsolute여야 한다: {other:?}"),
        }
    }

    #[test]
    fn positive_trigger_is_skipped_with_stats() {
        let mut s = stats();
        let r = parse_trigger("PT15M", &[], &kst(), &mut s);
        assert!(r.is_none(), "시작 이후 발화는 v1 domain 표현 없음");
        assert_eq!(s.skipped_reminders, 1);
    }

    // ---------------- 그룹핑·정규화 ----------------

    fn mini_component(body: &str) -> Component {
        let input = format!("BEGIN:VEVENT\n{body}END:VEVENT\n");
        let mut s = stats();
        parse_components(&input, &mut s).remove(0)
    }

    /// 컴포넌트까지 파싱한 [`VEvent`] — [`group_events`] 입력용.
    fn mini_event(body: &str) -> VEvent {
        let comp = mini_component(body);
        let mut s = stats();
        parse_vevent(&comp, &kst(), &mut s).expect("VEVENT 파싱")
    }

    #[test]
    fn override_exception_attaches_to_master() {
        // synthetic e4 — 마스터 + RECURRENCE-ID 예외 묶음.
        let mut s = stats();
        let master = mini_event(
            "UID:syn-e4@example.com\nSUMMARY:마스터\nDTSTART;TZID=Asia/Seoul:20261102T090000\n\
             DTEND;TZID=Asia/Seoul:20261102T093000\nRRULE:FREQ=DAILY;COUNT=6\n",
        );
        let exc = mini_event(
            "UID:syn-e4@example.com\nRECURRENCE-ID;TZID=Asia/Seoul:20261104T090000\n\
             SUMMARY:회차 변경\nDTSTART;TZID=Asia/Seoul:20261104T140000\n\
             DTEND;TZID=Asia/Seoul:20261104T150000\n",
        );
        let groups = group_events(vec![master, exc], &mut s);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].exceptions.len(), 1);

        let event = normalize_group(&groups[0], AccountId::generate(), CalendarId::generate(), &kst(), &mut s)
            .expect("정규화");
        let rule = event.recurrence.expect("규칙");
        assert_eq!(rule.freq, Frequency::Daily);
        assert_eq!(rule.overrides.len(), 1);
        let o = &rule.overrides[0];
        assert_eq!(o.original_date, NaiveDate::from_ymd_opt(2026, 11, 4).unwrap());
        match &o.when {
            Some(w) => match w {
                EventTime::Timed { start, .. } => {
                    assert_eq!(start.to_rfc3339(), "2026-11-04T14:00:00+09:00")
                }
                other => panic!("Timed여야 한다: {other:?}"),
            },
            None => panic!("변경 회차의 when이 있어야 한다"),
        }
        // 예외는 독립 이벤트로 나오지 않는다 — 규칙의 override로만 존재.
    }

    #[test]
    fn cancelled_exception_maps_to_cancelled_override() {
        let mut s = stats();
        let master = mini_event(
            "UID:c@example.com\nDTSTART;TZID=Asia/Seoul:20261102T090000\nRRULE:FREQ=DAILY;COUNT=5\n",
        );
        let exc = mini_event(
            "UID:c@example.com\nRECURRENCE-ID;TZID=Asia/Seoul:20261103T090000\nSTATUS:CANCELLED\nDTSTART;TZID=Asia/Seoul:20261103T090000\n",
        );
        let groups = group_events(vec![master, exc], &mut s);
        let event = normalize_group(&groups[0], AccountId::generate(), CalendarId::generate(), &kst(), &mut s)
            .expect("정규화");
        let rule = event.recurrence.expect("규칙");
        assert_eq!(rule.overrides.len(), 1);
        assert!(rule.overrides[0].cancelled);
        assert!(rule.overrides[0].when.is_none());
    }

    #[test]
    fn orphan_exception_is_dropped_with_stats() {
        let mut s = stats();
        let exc = mini_event(
            "UID:ghost@example.com\nRECURRENCE-ID;TZID=Asia/Seoul:20261103T090000\nDTSTART;TZID=Asia/Seoul:20261103T100000\n",
        );
        let groups = group_events(vec![exc], &mut s);
        assert!(groups.is_empty(), "마스터 없는 예외는 폐기");
        assert_eq!(s.orphan_exceptions, 1);
    }

    #[test]
    fn duplicate_master_keeps_first_with_stats() {
        let mut s = stats();
        let a = mini_event("UID:d@example.com\nDTSTART:20261102T090000Z\n");
        let b = mini_event("UID:d@example.com\nDTSTART:20261202T090000Z\n");
        let groups = group_events(vec![a, b], &mut s);
        assert_eq!(groups.len(), 1);
        assert_eq!(s.duplicate_masters, 1);
    }

    #[test]
    fn event_without_uid_or_dtstart_is_skipped() {
        let mut s = stats();
        let no_uid = mini_component("DTSTART:20261102T090000Z\nSUMMARY:x\n");
        assert!(parse_vevent(&no_uid, &kst(), &mut s).is_none());
        assert_eq!(s.invalid_events_skipped, 1);
        let mut s2 = stats();
        let no_start = mini_component("UID:y@example.com\nSUMMARY:x\n");
        assert!(parse_vevent(&no_start, &kst(), &mut s2).is_none());
        assert_eq!(s2.invalid_events_skipped, 1);
    }

    #[test]
    fn revision_is_sequence_when_present_else_unversioned() {
        let mut s = stats();
        let with = mini_event("UID:a@example.com\nSEQUENCE:3\nDTSTART:20261102T090000Z\n");
        let groups = group_events(vec![with], &mut s);
        let ev = normalize_group(&groups[0], AccountId::generate(), CalendarId::generate(), &kst(), &mut s)
            .expect("정규화");
        assert_eq!(ev.revision, Revision::Sequence(3));

        let mut s2 = stats();
        let without = mini_event("UID:b@example.com\nDTSTART:20261102T090000Z\n");
        let groups = group_events(vec![without], &mut s2);
        let ev = normalize_group(&groups[0], AccountId::generate(), CalendarId::generate(), &kst(), &mut s2)
            .expect("정규화");
        assert_eq!(ev.revision, Revision::Unversioned, "계약 §0.5 — ICS 개정 토큰 부재");
    }

    #[test]
    fn empty_summary_falls_back_to_placeholder() {
        let mut s = stats();
        let comp = mini_event("UID:a@example.com\nDTSTART:20261102T090000Z\nSUMMARY:   \n");
        let groups = group_events(vec![comp], &mut s);
        let ev = normalize_group(&groups[0], AccountId::generate(), CalendarId::generate(), &kst(), &mut s)
            .expect("정규화");
        assert_eq!(ev.title, "(제목 없음)");
    }

    #[test]
    fn source_ref_uses_uid_as_remote_id() {
        let mut s = stats();
        let comp = mini_event("UID:uid-42@example.com\nDTSTART:20261102T090000Z\n");
        let groups = group_events(vec![comp], &mut s);
        let ev = normalize_group(&groups[0], AccountId::generate(), CalendarId::generate(), &kst(), &mut s)
            .expect("정규화");
        assert_eq!(ev.source.provider, ProviderKind::Ics);
        assert_eq!(ev.source.remote_id.as_deref(), Some("uid-42@example.com"));
    }

    // ---------------- URL 정규화 ----------------

    #[test]
    fn webcal_is_substituted_with_https() {
        assert_eq!(
            normalize_subscription_url("webcal://example.com/cal.ics").expect("정규화"),
            "https://example.com/cal.ics"
        );
        assert_eq!(
            normalize_subscription_url("  webcals://example.com/cal.ics ").expect("정규화"),
            "https://example.com/cal.ics"
        );
    }

    #[test]
    fn http_and_https_are_kept() {
        assert_eq!(
            normalize_subscription_url("http://example.com/a.ics").expect("정규화"),
            "http://example.com/a.ics"
        );
        assert!(normalize_subscription_url("ftp://example.com/a.ics").is_err());
        assert!(normalize_subscription_url("file:///etc/passwd").is_err());
    }

    // ---------------- fixture 전수 계약 (PRD §19.2 — 실측 fixture 3종) ----------------

    fn fixture(name: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/phase0/fixtures")
            .join(name);
        std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("fixture 누락 {}: {e}", path.display()))
    }

    fn parse_fixture(name: &str) -> (Vec<EventGroup>, ParseStats) {
        let text = fixture(name);
        let tz = kst();
        let mut st = ParseStats::default();
        let roots = parse_components(&text, &mut st);
        let mut comps = Vec::new();
        collect_vevents(&roots, &mut comps);
        let events =
            comps.iter().filter_map(|c| parse_vevent(c, &tz, &mut st)).collect();
        (group_events(events, &mut st), st)
    }

    fn find_uid<'g>(groups: &'g [EventGroup], suffix: &str) -> &'g EventGroup {
        groups
            .iter()
            .find(|g| g.master.uid.starts_with(suffix))
            .unwrap_or_else(|| panic!("UID {suffix} 없음"))
    }

    #[test]
    fn fixture_google_holidays_all_day_317_events() {
        let (groups, mut st) = parse_fixture("us-holidays-google.ics");
        assert_eq!(groups.len(), 317, "실측 VEVENT 전수 — 중복 UID 드롭 없음");
        assert_eq!(st.duplicate_masters, 0);
        assert_eq!(st.invalid_events_skipped, 0);
        // 전 이벤트 종일, DTEND = DTSTART + 1 (배타적 정규 형태).
        for g in &groups {
            let ev = normalize_group(g, AccountId::generate(), CalendarId::generate(), &kst(), &mut st)
                .expect("정규화");
            assert!(ev.is_all_day(), "google 휴일 feed는 전부 종일이다");
            assert_eq!(ev.revision, Revision::Sequence(0), "SEQUENCE:0 승격");
        }
        // 첫 VEVENT — Martin Luther King Jr. Day.
        let mlk = find_uid(&groups, "20210118_09lrg7ebq0id94snlvledsknmc@google.com");
        let ev = normalize_group(mlk, AccountId::generate(), CalendarId::generate(), &kst(), &mut st)
            .expect("정규화");
        assert_eq!(ev.title, "Martin Luther King Jr. Day");
        match ev.when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start, NaiveDate::from_ymd_opt(2021, 1, 18).unwrap());
                assert_eq!(end_exclusive, NaiveDate::from_ymd_opt(2021, 1, 19).unwrap());
            }
            other => panic!("AllDay여야 한다: {other:?}"),
        }
    }

    #[test]
    fn fixture_google_folding_and_escapes_are_unwound() {
        // 폴딩("Setting\n s") + 이스케이프("\,") 해제 — 개행 후 정상 문장.
        let (groups, _st) = parse_fixture("us-holidays-google.ics");
        let dst_event = groups
            .iter()
            .find(|g| g.master.summary == "Daylight Saving Time starts")
            .expect("DST 이벤트");
        let desc = dst_event.master.description.as_deref().expect("DESCRIPTION");
        assert!(
            desc.contains("To hide observances, go to Google Calendar Settings > Holidays in United States"),
            "unfold+unescape 결과: {desc:?}"
        );
    }

    #[test]
    fn fixture_calendarlabs_zero_length_all_day_promoted_to_24h() {
        // 계약 문서 §5.7-5 — DTEND==DTSTART 0길이 27건 전부 24시간 승격.
        // 승격 카운트는 normalize_group(build_event_time)에서 집계되므로
        // 전수 정규화 후 단언한다.
        let (groups, mut st) = parse_fixture("us-holidays-calendarlabs.ics");
        assert_eq!(groups.len(), 27);
        for g in &groups {
            normalize_group(g, AccountId::generate(), CalendarId::generate(), &kst(), &mut st)
                .expect("정규화");
        }
        assert_eq!(st.zero_length_all_day, 27, "실측 전 이벤트가 0길이 케이스");

        let new_year = find_uid(&groups, "6932e11920fef1764942105@calendarlabs.com");
        let ev = normalize_group(new_year, AccountId::generate(), CalendarId::generate(), &kst(), &mut st)
            .expect("정규화");
        assert_eq!(ev.title, "New Year's Day");
        match ev.when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start, NaiveDate::from_ymd_opt(2025, 1, 1).unwrap());
                assert_eq!(end_exclusive, NaiveDate::from_ymd_opt(2025, 1, 2).unwrap());
            }
            other => panic!("AllDay여야 한다: {other:?}"),
        }
    }

    #[test]
    fn fixture_synthetic_covers_all_declared_cases() {
        let (groups, mut st) = parse_fixture("synthetic-edge-cases.ics");
        assert_eq!(groups.len(), 8, "마스터 8건 — e4 예외는 override로 흡수");
        assert_eq!(st.vevents_seen, 9);
        assert_eq!(st.orphan_exceptions, 0);
        assert_eq!(st.tzid_unresolved_fallback, 0, "fixture TZID는 전부 실재 IANA 존");

        // e1 — UTC timed + VALARM 상대 트리거.
        let e1 = find_uid(&groups, "syn-e1-timed-utc@example.com");
        let ev = normalize_group(e1, AccountId::generate(), CalendarId::generate(), &kst(), &mut st)
            .expect("정규화");
        match &ev.when {
            EventTime::Timed { start, tz, .. } => {
                assert_eq!(start.to_rfc3339(), "2026-10-15T09:00:00+00:00");
                assert_eq!(tz.as_str(), "UTC");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }
        assert_eq!(ev.when.duration(), Duration::hours(1));
        assert_eq!(
            ev.reminders,
            vec![Reminder::BeforeStart { minutes: 30 }],
            "레거시가 버린 VALARM — 개선 항목"
        );

        // e2 — 종일 배타적 DTEND.
        let e2 = find_uid(&groups, "syn-e2-allday-exclusive@example.com");
        let ev = normalize_group(e2, AccountId::generate(), CalendarId::generate(), &kst(), &mut st)
            .expect("정규화");
        match ev.when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start, NaiveDate::from_ymd_opt(2026, 10, 20).unwrap());
                assert_eq!(end_exclusive, NaiveDate::from_ymd_opt(2026, 10, 21).unwrap());
            }
            other => panic!("AllDay여야 한다: {other:?}"),
        }

        // e3 — 주 2회 + EXDATE 2건.
        let e3 = find_uid(&groups, "syn-e3-weekly-exdate@example.com");
        let ev = normalize_group(e3, AccountId::generate(), CalendarId::generate(), &kst(), &mut st)
            .expect("정규화");
        let rule = ev.recurrence.as_ref().expect("규칙");
        assert_eq!(rule.freq, Frequency::Weekly);
        assert_eq!(rule.count, Some(10));
        assert_eq!(rule.exdates.len(), 2, "레거시 미지원 EXDATE — 개선 항목");

        // e4 — override 1건.
        let e4 = find_uid(&groups, "syn-e4-daily-master@example.com");
        let ev = normalize_group(e4, AccountId::generate(), CalendarId::generate(), &kst(), &mut st)
            .expect("정규화");
        let rule = ev.recurrence.as_ref().expect("규칙");
        assert_eq!(rule.overrides.len(), 1, "레거시 미지원 RECURRENCE-ID — 개선 항목");
        assert_eq!(rule.overrides[0].original_date, NaiveDate::from_ymd_opt(2026, 11, 4).unwrap());

        // e5 — DST 경계 (NY 2027-03-14 01:30–02:30): 종료 02:30은 gap →
        // 클리핑 03:30 EDT. 절대 차 1시간, 오프셋은 EST→EDT로 바뀐다.
        let e5 = find_uid(&groups, "syn-e5-dst-boundary@example.com");
        let ev = normalize_group(e5, AccountId::generate(), CalendarId::generate(), &kst(), &mut st)
            .expect("정규화");
        match &ev.when {
            EventTime::Timed { start, end, .. } => {
                assert_eq!(start.to_rfc3339(), "2027-03-14T01:30:00-05:00");
                assert_eq!(end.to_rfc3339(), "2027-03-14T03:30:00-04:00", "gap 클리핑");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }

        // e6 — 플로팅 → display 존(KST) 해석.
        let e6 = find_uid(&groups, "syn-e6-floating@example.com");
        let ev = normalize_group(e6, AccountId::generate(), CalendarId::generate(), &kst(), &mut st)
            .expect("정규화");
        match ev.when {
            EventTime::Timed { start, tz, .. } => {
                assert_eq!(start.to_rfc3339(), "2026-10-15T19:00:00+09:00");
                assert_eq!(tz.as_str(), "Asia/Seoul");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }

        // e7 — UNTIL + 폴딩 + 이스케이프.
        let e7 = find_uid(&groups, "syn-e7-until-fold-escape@example.com");
        let ev = normalize_group(e7, AccountId::generate(), CalendarId::generate(), &kst(), &mut st)
            .expect("정규화");
        let rule = ev.recurrence.as_ref().expect("규칙");
        assert_eq!(rule.freq, Frequency::Monthly);
        assert_eq!(
            rule.until,
            Some(Until::DateTime(
                chrono::DateTime::parse_from_rfc3339("2027-11-01T12:00:00+00:00").unwrap()
            ))
        );
        assert!(
            ev.title.contains("쉼표, 세미콜론; 백슬래시\\ 개행n)"),
            "escape 해제 결과: {:?}",
            ev.title
        );

        // e8 — 절대 VALARM 트리거.
        let e8 = find_uid(&groups, "syn-e8-absolute-alarm@example.com");
        let ev = normalize_group(e8, AccountId::generate(), CalendarId::generate(), &kst(), &mut st)
            .expect("정규화");
        match ev.reminders.first() {
            Some(Reminder::AtAbsolute(dt)) => {
                assert_eq!(dt.to_rfc3339(), "2026-12-25T08:30:00+00:00")
            }
            other => panic!("AtAbsolute여야 한다: {other:?}"),
        }
    }
}
