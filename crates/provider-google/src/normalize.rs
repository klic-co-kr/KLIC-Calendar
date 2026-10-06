//! Google Event DTO → canonical [`domain::Event`] 정규화 + 쓰기 방향 body
//! (계약 문서 §1.4 읽기/쓰기 매핑표의 Rust 구현).
//!
//! ## 관측 대비 판정 (§1.4/§1.8)
//!
//! | 항목 | 레거시 관측 | 신구조 판정 |
//! |---|---|---|
//! | summary 폴백 | `'(제목 없음)'` (google-calendar.js:516) | **유지** |
//! | 종일 판정 | `!!start.date && !start.dateTime` (509) | **유지** — date는 배타적 end 그대로(§1.4 "원본이 이미 배타적") |
//! | attendees | `resource:true` 제외(530-538) | **유지** — [`domain::Attendee`] doc의 제외 규칙 |
//! | reminders | overrides[0].minutes / useDefault:false+빈 overrides→'none' / 그 외 'default' | **변환** — domain `Vec<Reminder>`는 삼태가 없다: popup override→`BeforeStart`, `useDefault:true`→빈 목록(캘린더 기본 적용은 application 몫 — 판정 기록) |
//! | colorId | 서버 정본 팔레트(colors.get) | **매핑** — `EventColor::Preset(n)`로 인덱스만 옮긴다(hex 환산은 application의 colors.get 캐시 몫 — §1.4 "팔레트는 실측값") |
//! | transparency | transparent=한가함(524) | **미표현** — domain Event에 busy/free 필드가 없어 v1 스킵 + 통계(판정 기록) |
//! | etag | **읽지 않았다**(506-540 참조 없음) | **개선** — `Revision::ETag`(§1.6 [PRD 요구]) |
//! | recurrence | singleEvents:true로 서버 전개, RRULE 파싱 안 함(§1.8-2) | **개선** — `singleEvents=false` 마스터 수신으로 원본 규칙이 정본(§8.3, EC-RR-12). RRULE/EXDATE → domain `Recurrence` |
//! | status=cancelled | 통과만 | **개선** — tombstone 후보 리포트(§10.3 방향) |
//!
//! 쓰기 방향(§1.4 buildRequestBody 관측): 종일 `date` + 배타적 end(도메인이
//! 이미 배타적이라 `nextDay(+1)` 재연산 없음 — 판정 기록), 시간형 naive
//! `dateTime` + `timeZone` IANA, **patch 전용 null-clearing**(§1.4 — date와
//! dateTime 공존 시 "Invalid start time" 재발 방지), colorId null=기본색 복귀,
//! reminders 삼태 매핑, attendees는 email 있는 항목만.

use std::collections::HashMap;

use domain::chrono::{self, DateTime, Duration, NaiveDate, NaiveDateTime};
use domain::{
    AccountId, Attendee, CalendarId, Event, EventColor, EventTime, Frequency, ProviderKind,
    Recurrence, RecurrenceOverride, Reminder, ResponseStatus, Revision, SourceRef, TzName, Until,
};
use serde::{Deserialize, Serialize};

/// 정규화 통계 — 조용한 스킵·승격의 관측 장치(§0.2 방어, provider-ics
/// ParseStats 선례 준용).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NormalizeStats {
    pub events_seen: u32,
    pub cancelled_events: u32,
    pub invalid_events_skipped: u32,
    /// timeZone 필드가 없거나 IANA 해석 불가 — UTC 폴백(절대 시각은 dateTime
    /// 오프셋이 보존하므로 표시 규칙만 UTC로 고정된다).
    pub tz_unresolved_fallback: u32,
    /// domain이 표현하지 못해 버린 값(transparency 등).
    pub unsupported_dropped: u32,
    /// 참조한 반복 마스터가 같은 응답에 없어 붙이지 못한 예외(고아 — ICS
    /// 선례 준용).
    pub unattached_overrides: u32,
    /// end 누락·역전 승격 폴백.
    pub end_fallback: u32,
}

/// sync 흐름 전체 통계(페이지 포함) — [`crate::provider::GoogleSyncOutcome`]
/// 이 노출한다.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncStats {
    pub normalize: NormalizeStats,
    pub pages_fetched: u32,
}

// ---------------------------------------------------------------------------
// wire DTO (Google Calendar API v3 events 자원 — 계약 문서 §1.2/§1.4 대상 필드)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleEventTime {
    pub date: Option<String>,
    pub date_time: Option<String>,
    pub time_zone: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleAttendee {
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    /// JSON 키 `self`는 Rust 예약어 — `is_self`로 받는다.
    #[serde(rename = "self", default, skip_serializing_if = "Option::is_none")]
    pub is_self: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optional: Option<bool>,
    /// 회의실·장비 — 정규화에서 제외한다(§1.4 관측).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organizer: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleReminderOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleReminders {
    #[serde(default)]
    pub use_default: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<Vec<GoogleReminderOverride>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleEvent {
    #[serde(default)]
    pub id: Option<String>,
    /// [PRD 요구] `Revision::ETag`(§1.6 — 레거시는 미사용).
    #[serde(default)]
    pub etag: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub start: Option<GoogleEventTime>,
    #[serde(default)]
    pub end: Option<GoogleEventTime>,
    /// 반복 마스터의 원본 규칙 (§1.8-2 [PRD 요구] — 원본 규칙이 정본).
    #[serde(default)]
    pub recurrence: Option<Vec<String>>,
    #[serde(default)]
    pub attendees: Option<Vec<GoogleAttendee>>,
    #[serde(default)]
    pub reminders: Option<GoogleReminders>,
    #[serde(default)]
    pub color_id: Option<String>,
    #[serde(default)]
    pub transparency: Option<String>,
    #[serde(default)]
    pub html_link: Option<String>,
    /// 이 항목이 반복 이벤트의 회차(예외)임을 표시.
    #[serde(default)]
    pub recurring_event_id: Option<String>,
    /// 회차가 원래 시작했어야 할 시각 — override의 original_date 근거.
    #[serde(default)]
    pub original_start: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleEventPage {
    /// 누락(키 없음)은 승격 대상 — 빈 배열(`[]`)은 정상 빈 창이다(§0.2
    /// 방어 판정: envelope 잘림과 진짜 빈 창을 구분한다).
    #[serde(default)]
    pub items: Option<Vec<GoogleEvent>>,
    #[serde(default)]
    pub next_page_token: Option<String>,
    /// 마지막 페이지의 증분 토큰 — 이것이 SyncCursor의 원천이다(§1.3).
    #[serde(default)]
    pub next_sync_token: Option<String>,
}

/// calendarList 항목 (§1.2 — calendarList.list). 표시명 우선순위는
/// `summaryOverride || summary || id`(§1.8-6), 색 기본값은
/// `backgroundColor || '#5AB98B'` / `foregroundColor || '#1D1D1D'`(§1.8-7),
/// accessRole은 쓰기 가능 판단 재료(§1.8-8).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleCalendarListEntry {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub summary_override: Option<String>,
    #[serde(default)]
    pub background_color: Option<String>,
    #[serde(default)]
    pub foreground_color: Option<String>,
    #[serde(default)]
    pub access_role: Option<String>,
    #[serde(default)]
    pub primary: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleCalendarListPage {
    #[serde(default)]
    pub items: Option<Vec<GoogleCalendarListEntry>>,
    #[serde(default)]
    pub next_page_token: Option<String>,
}

// ---------------------------------------------------------------------------
// 읽기 방향 매핑
// ---------------------------------------------------------------------------

/// start/end 쌍 → [`EventTime`] (§1.4 — dateTime+timeZone → Timed,
/// 도메인 `from_wall_clock` 경유; date → AllDay 배타적).
///
/// - 시간형: end 누락·역전은 +1시간 승격 폴백 + 통계(domain 불변식 방어,
///   ICS 폴백 정규화 준용).
/// - 종일: end 누락·0길이·역전은 +1일 승격 폴백 + 통계.
pub fn parse_event_time(
    start: &GoogleEventTime,
    end: Option<&GoogleEventTime>,
    stats: &mut NormalizeStats,
) -> Option<EventTime> {
    if let Some(start_dt) = start.date_time.as_deref() {
        let start_abs = DateTime::parse_from_rfc3339(start_dt).ok()?;
        let end_abs = match end
            .and_then(|e| e.date_time.as_deref())
            .and_then(|v| DateTime::parse_from_rfc3339(v).ok())
        {
            Some(e) if e > start_abs => Some(e),
            Some(_) => {
                stats.end_fallback += 1;
                None
            }
            None => {
                stats.end_fallback += 1;
                None
            }
        };
        let end_final = end_abs.unwrap_or(start_abs + Duration::hours(1));
        // timeZone이 정본이면 wall-clock을 존 규칙으로 고정한다(from_wall_clock
        // 경유 — 과업 계약). IANA 해석 실패 시 절대 시각을 보존하고 표기 존만
        // UTC로 고정한다 — dateTime 오프셋이 절본이고 잃을 것은 반복 확장의
        // 달력 규칙뿐이다(판정 기록).
        match start.time_zone.as_deref().map(TzName::new) {
            Some(Ok(tz)) => {
                return EventTime::from_wall_clock(
                    start_abs.naive_local(),
                    end_final.naive_local(),
                    tz,
                )
                .ok()
            }
            _ => {
                stats.tz_unresolved_fallback += 1;
                return EventTime::timed(start_abs, end_final, TzName::new("UTC").ok()?).ok();
            }
        }
    }
    let start_date = start
        .date
        .as_deref()
        .and_then(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d").ok())?;
    let end_exclusive = match end
        .and_then(|e| e.date.as_deref())
        .and_then(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d").ok())
    {
        Some(e) if e > start_date => e,
        Some(_) => {
            stats.end_fallback += 1;
            start_date + Duration::days(1)
        }
        None => {
            stats.end_fallback += 1;
            start_date + Duration::days(1)
        }
    };
    EventTime::all_day(start_date, end_exclusive).ok()
}

fn parse_response_status(raw: &str) -> ResponseStatus {
    match raw {
        "accepted" => ResponseStatus::Accepted,
        "declined" => ResponseStatus::Declined,
        "tentative" => ResponseStatus::Tentative,
        _ => ResponseStatus::NeedsAction,
    }
}

/// attendees 정규화 — `resource:true` 제외(§1.4), email 없는 항목 제외.
/// `self` 항목의 응답 상태가 내 RSVP다(§1.4) — domain은 self 표기를 갖지
/// 않아 전체를 상태와 함께 옮긴다(판정 기록: canRsvp 특정은 application이
/// organizer/self 관측으로 수행).
fn parse_attendees(raw: &[GoogleAttendee]) -> Vec<Attendee> {
    raw.iter()
        .filter(|a| !a.resource.unwrap_or(false))
        .filter_map(|a| {
            let email = a.email.as_deref()?.trim();
            if email.is_empty() {
                return None;
            }
            let mut attendee = Attendee::new(
                email,
                parse_response_status(a.response_status.as_deref().unwrap_or("needsAction")),
            );
            attendee.name = a
                .display_name
                .clone()
                .map(|n| n.trim().to_string())
                .filter(|n| !n.is_empty());
            attendee.optional = a.optional.unwrap_or(false);
            Some(attendee)
        })
        .collect()
}

/// reminders 정규화 — popup override → `BeforeStart`, 그 외 method는 스킵+
/// 통계, `useDefault:true`는 빈 목록(캘린더 기본 — application 적용).
fn parse_reminders(
    raw: &GoogleReminders,
    stats: &mut NormalizeStats,
) -> Vec<Reminder> {
    let use_default = raw.use_default.unwrap_or(true);
    if use_default {
        // 'default' — 캘린더 기본 알림. domain 삼태 부재로 빈 목록 + 판정 기록.
        stats.unsupported_dropped += 1;
        return Vec::new();
    }
    (raw.overrides.as_deref().unwrap_or_default())
        .iter()
        .filter_map(|o| match (o.method.as_deref(), o.minutes) {
            (Some("popup"), Some(m)) if m >= 0 => Some(Reminder::BeforeStart { minutes: m }),
            _ => {
                stats.unsupported_dropped += 1;
                None
            }
        })
        .collect()
}

/// RRULE 본문 파서 — domain `Recurrence` 하위 집합과 정확히 일치하는
/// FREQ/INTERVAL/COUNT/UNTIL/BYDAY/BYMONTHDAY만 (provider-ics parse_rrule과
/// 같은 하위집합; crate 의존 없이 중복 수용 — 판정 기록).
fn parse_rrule_body(spec: &str) -> Option<Recurrence> {
    let mut freq = None;
    let mut interval = 1u32;
    let mut count = None;
    let mut until = None;
    let mut by_day: Vec<chrono::Weekday> = Vec::new();
    let mut by_month_day: Vec<u32> = Vec::new();

    for part in spec.split(';') {
        let (key, value) = part.split_once('=')?;
        match key.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                freq = match value.trim().to_ascii_uppercase().as_str() {
                    "DAILY" => Some(Frequency::Daily),
                    "WEEKLY" => Some(Frequency::Weekly),
                    "MONTHLY" => Some(Frequency::Monthly),
                    "YEARLY" => Some(Frequency::Yearly),
                    _ => None,
                };
            }
            "INTERVAL" => interval = value.trim().parse().ok()?,
            "COUNT" => count = value.trim().parse::<u32>().ok(),
            "UNTIL" => until = parse_until(value.trim()),
            "BYDAY" => {
                for day in value.split(',') {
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

/// UNTIL — iCal DATE(`YYYYMMDD`) 또는 DATE-TIME(`...Z`/부동). 부동은 날짜만
/// 취한다(Google은 UTC Z 형태로 발행한다 — 판정 기록).
fn parse_until(value: &str) -> Option<Until> {
    if value.len() == 8 && value.bytes().all(|b| b.is_ascii_digit()) {
        return NaiveDate::parse_from_str(value, "%Y%m%d").ok().map(Until::Date);
    }
    let naive = NaiveDateTime::parse_from_str(value.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok()?;
    Some(Until::DateTime(
        chrono::DateTime::parse_from_rfc3339(&format!("{}Z", naive.format("%Y-%m-%dT%H:%M:%S")))
            .ok()?,
    ))
}

/// EXDATE 값(`20261015T100000` / `20261015` / Z 접미) → 회차 날짜.
fn exdate_date(value: &str) -> Option<NaiveDate> {
    let v = value.trim().trim_end_matches('Z');
    if v.len() == 8 {
        NaiveDate::parse_from_str(v, "%Y%m%d").ok()
    } else {
        NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S").ok().map(|n| n.date())
    }
}

/// `recurrence[]` → domain [`Recurrence`] (§1.4 — RRULE+EXDATE, 원본 규칙이
/// 정본). RRULE이 없거나 파싱 불가면 `None`(단일 발생 폴백).
pub fn parse_recurrence_fields(fields: &[String], stats: &mut NormalizeStats) -> Option<Recurrence> {
    let mut rule = None;
    let mut exdates: Vec<NaiveDate> = Vec::new();
    for field in fields {
        // RFC 5545 형태 — 파라미터가 이름과 값 사이에 있다:
        // `EXDATE;TZID=Asia/Seoul:20261021T100000`.
        let Some((left, rest)) = field.split_once(':') else { continue };
        let name = left.split(';').next().unwrap_or(left).trim().to_ascii_uppercase();
        match name.as_str() {
            "RRULE" => {
                if let Some(r) = parse_rrule_body(rest) {
                    rule = Some(r);
                } else {
                    stats.unsupported_dropped += 1;
                }
            }
            "EXDATE" => {
                for value in rest.split(',') {
                    if let Some(d) = exdate_date(value) {
                        exdates.push(d);
                    } else {
                        stats.unsupported_dropped += 1;
                    }
                }
            }
            // RDATE 등 domain 미지원 — 스킵 + 통계.
            _ => stats.unsupported_dropped += 1,
        }
    }
    rule.map(|mut r| {
        r.exdates = exdates;
        r
    })
}

/// 단일 DTO → canonical [`Event`] (§1.4 총괄). 취소 항목은 `None` + 통계 —
/// tombstone 후보는 호출부(provider)가 리포트한다.
pub fn normalize_event(
    raw: &GoogleEvent,
    account_id: AccountId,
    calendar_id: CalendarId,
    stats: &mut NormalizeStats,
) -> Option<Event> {
    stats.events_seen += 1;
    if raw.status.as_deref() == Some("cancelled") {
        stats.cancelled_events += 1;
        return None;
    }
    let remote_id = raw.id.clone().filter(|s| !s.trim().is_empty());
    let (Some(remote_id), Some(start)) = (remote_id, raw.start.clone()) else {
        stats.invalid_events_skipped += 1;
        return None;
    };
    let when = parse_event_time(&start, raw.end.as_ref(), stats)?;

    let title = match raw.summary.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => String::from("(제목 없음)"), // §1.4 폴백
    };

    let mut event = Event::new(
        domain::EventId::generate(),
        SourceRef::new(ProviderKind::GoogleCalendar, account_id, Some(remote_id)),
        calendar_id,
        title,
        when,
    );
    if let Some(fields) = &raw.recurrence {
        event.recurrence = parse_recurrence_fields(fields, stats);
    }
    event.location = raw
        .location
        .clone()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .map(domain::Location::new);
    event.description = raw.description.clone().filter(|d| !d.trim().is_empty());
    event.attendees = raw.attendees.as_deref().map(parse_attendees).unwrap_or_default();
    if let Some(r) = &raw.reminders {
        event.reminders = parse_reminders(r, stats);
    }
    event.color = raw.color_id.as_deref().and_then(|c| match c.trim().parse::<u8>() {
        Ok(n) => Some(EventColor::Preset(n)),
        Err(_) => {
            stats.unsupported_dropped += 1;
            None
        }
    });
    event.revision = raw
        .etag
        .clone()
        .map(Revision::ETag)
        .unwrap_or(Revision::Unversioned);
    // transparency — domain busy/free 미표현(v1 한계, 모듈 doc 판정표).
    if raw.transparency.is_some() {
        stats.unsupported_dropped += 1;
    }
    Some(event)
}

/// 한 페이지(또는 누적 배치)의 정규화 결과 — 마스터/예외 묶음 처리(ICS
/// group_events 선례: 예외는 독립 이벤트가 아니라 override로 흡수한다).
#[derive(Debug, Clone, PartialEq)]
pub struct Batch {
    pub events: Vec<Event>,
    /// status=cancelled 중 반복 회차가 아닌 항목의 remote_id — tombstone 후보.
    pub tombstones: Vec<String>,
}

/// DTO 배치 정규화. 2-패스: ①마스터(반복 회차 아님) ②회차(recurringEventId
/// 있음 — cancelled는 override 부착, 아닌 것은 원래 회차 시작으로 재배치된
/// 예외로 override 부착). 마스터가 없는 회차는 고아 통계(ICS 선례).
pub fn normalize_batch(
    raw: &[GoogleEvent],
    account_id: AccountId,
    calendar_id: CalendarId,
    stats: &mut NormalizeStats,
) -> Batch {
    let mut events: Vec<Event> = Vec::new();
    let mut index_by_remote: HashMap<String, usize> = HashMap::new();
    let mut pending_instances: Vec<&GoogleEvent> = Vec::new();
    let mut tombstones = Vec::new();

    for item in raw {
        if item.recurring_event_id.is_some() {
            pending_instances.push(item);
            continue;
        }
        if item.status.as_deref() == Some("cancelled") {
            stats.cancelled_events += 1;
            if let Some(id) = item.id.as_deref().filter(|s| !s.trim().is_empty()) {
                tombstones.push(id.to_string());
            }
            continue;
        }
        let Some(event) = normalize_event(item, account_id, calendar_id, stats) else {
            continue;
        };
        if let Some(remote) = event.source.remote_id.clone() {
            index_by_remote.insert(remote, events.len());
        }
        events.push(event);
    }

    for instance in pending_instances {
        let cancelled = instance.status.as_deref() == Some("cancelled");
        let Some(original) = instance.original_start.as_deref().and_then(exdate_iso_date) else {
            stats.unattached_overrides += 1;
            if cancelled {
                stats.cancelled_events += 1;
            }
            continue;
        };
        let master_idx = instance
            .recurring_event_id
            .as_deref()
            .and_then(|r| index_by_remote.get(r).copied());
        let Some(master_idx) = master_idx else {
            // 마스터가 이 응답에 없다(증분 페이지 분리) — 붙일 근거 부재.
            stats.unattached_overrides += 1;
            if cancelled {
                stats.cancelled_events += 1;
            }
            continue;
        };
        if cancelled {
            stats.cancelled_events += 1;
            if let Some(rule) = events[master_idx].recurrence.as_mut() {
                rule.overrides.push(RecurrenceOverride::cancelled(original));
            }
        } else {
            let when = instance
                .start
                .clone()
                .zip(instance.end.clone())
                .and_then(|(s, e)| parse_event_time(&s, Some(&e), stats));
            match when {
                Some(w) => {
                    if let Some(rule) = events[master_idx].recurrence.as_mut() {
                        rule.overrides.push(RecurrenceOverride::modified(original, w));
                    }
                }
                None => stats.unattached_overrides += 1,
            }
        }
    }

    Batch { events, tombstones }
}

/// ISO 날짜(`2026-10-15T09:00:00+09:00` 등) → 날짜 부분.
fn exdate_iso_date(value: &str) -> Option<NaiveDate> {
    DateTime::parse_from_rfc3339(value.trim())
        .ok()
        .map(|dt| dt.naive_local().date())
        .or_else(|| NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok())
}

// ---------------------------------------------------------------------------
// 쓰기 방향 body (§1.4 buildRequestBody 관측)
// ---------------------------------------------------------------------------

/// patch가 start/end를 보내는지 — 시간을 건드리지 않는 patch(예: 색만)는
/// start/end를 아예 빼야 서버 오염이 없다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    Create,
    Patch,
}

/// 색 → colorId. `Hex`는 Google 서버 팔레트 모델과 불일치해 전송 불가(스킵 —
/// 기존 colorId를 지우지도 않는다 — 보존 판정).
fn color_id(event: &Event) -> Option<String> {
    match &event.color {
        Some(EventColor::Preset(n)) => Some(n.to_string()),
        Some(EventColor::Hex(_)) => None,
        None => None,
    }
}

fn start_end_pair(event: &Event, mode: WriteMode) -> serde_json::Value {
    let clear_opposite = matches!(mode, WriteMode::Patch);
    match &event.when {
        EventTime::AllDay { start, end_exclusive } => {
            // 배타적 end를 그대로 보낸다 — Google 종일 end는 배타적(§1.4)이고
            // 레거시 nextDay(+1)는 inclusive UI 날짜 보정이므로 재연산하지
            // 않는다(판정 기록).
            let mut obj = serde_json::json!({
                "date": start.format("%Y-%m-%d").to_string(),
            });
            let mut end_obj = serde_json::json!({
                "date": end_exclusive.format("%Y-%m-%d").to_string(),
            });
            if clear_opposite {
                obj["dateTime"] = serde_json::Value::Null;
                obj["timeZone"] = serde_json::Value::Null;
                end_obj["dateTime"] = serde_json::Value::Null;
                end_obj["timeZone"] = serde_json::Value::Null;
            }
            serde_json::json!({ "start": obj, "end": end_obj })
        }
        EventTime::Timed { start, .. } => {
            // 레거시 형태: naive `{date}T{HH:mm}:00` + timeZone IANA
            // (google-calendar.js:380-386 — 초는 0으로 절삭 관측 준용).
            let naive = start.naive_local();
            let dt = naive.format("%Y-%m-%dT%H:%M:00").to_string();
            let tz = event
                .when
                .tz()
                .map(|t| t.as_str().to_string())
                .unwrap_or_else(|| "UTC".to_string());
            let mut obj = serde_json::json!({ "dateTime": dt, "timeZone": tz });
            let mut end_obj = obj.clone();
            if clear_opposite {
                obj["date"] = serde_json::Value::Null;
                end_obj["date"] = serde_json::Value::Null;
            }
            // end wall — start wall + 길이(도메인 duration은 절대 차).
            if let EventTime::Timed { end, .. } = &event.when {
                end_obj["dateTime"] =
                    serde_json::Value::String(end.naive_local().format("%Y-%m-%dT%H:%M:00").to_string());
            }
            serde_json::json!({ "start": obj, "end": end_obj })
        }
    }
}

/// reminders body. 판정 기록: domain `Vec<Reminder>`는 'default' 삼태가
/// 없다 — **Create**에서 빈 목록은 명시 none(`useDefault:false`+빈
/// overrides, §1.4 'none' 매핑 준용)으로 사용자 의도를 그대로 만들고,
/// **Patch**에서 빈 목록은 필드 생략으로 원본 보존을 택한다(Google 이벤트의
/// 기본 알림이 domain에서 '빈 목록'으로 옮겨졌기 때문에 patch마다
/// `useDefault:false`를 보내면 사용자 모르게 기본 알림이 지워진다 — 레거시
/// 삼태('default'→useDefault:true)의 손실을 방어하는 쪽을 고른다).
/// AtAbsolute 혼재 역시 정확 전송 불가라 생략한다.
fn reminders_body(event: &Event, mode: WriteMode) -> serde_json::Value {
    let popups: Vec<serde_json::Value> = event
        .reminders
        .iter()
        .filter_map(|r| match r {
            Reminder::BeforeStart { minutes } => Some(serde_json::json!({
                "method": "popup",
                "minutes": minutes
            })),
            // AtAbsolute — Google popup 모델 미표현, 전송 생략(보존 판정).
            Reminder::AtAbsolute(_) => None,
        })
        .collect();
    if popups.len() != event.reminders.len() {
        // AtAbsolute 혼재 — 도메인 전체를 정확히 옮길 수 없어 필드 생략.
        return serde_json::Value::Null;
    }
    match (mode, popups.is_empty()) {
        (WriteMode::Patch, true) => serde_json::Value::Null,
        // useDefault는 항상 false — 명시 목록 또는 명시 none.
        _ => serde_json::json!({ "useDefault": false, "overrides": popups }),
    }
}

/// 생성·수정 body 조립 (§1.4 쓰기 규칙 총괄).
///
/// - `sendUpdates`는 쿼리 파라미터로 호출부가 붙인다(참석자 있으면 'all',
///   없으면 'none' — §1.4). RSVP 전용 patch는 `sendUpdates:'none'` 고정.
/// - **patch null-clearing**: start/end 객체에 반대 종류 필드를 명시적
///   null로 보낸다(§1.4 — 미전송 시 date·dateTime 공존로 "Invalid start
///   time" 재발 방지).
/// - colorId: `Patch`에서 도메인 None은 **null 전송**(기본색 복귀 — §1.4),
///   `Create`에서는 생략.
pub fn build_event_body(event: &Event, mode: WriteMode) -> serde_json::Value {
    let mut body = serde_json::json!({
        "summary": event.title,
    });
    if let Some(loc) = &event.location {
        body["location"] = serde_json::Value::String(loc.display_name.clone());
    }
    // description — 메모. None은 생략(patch 생략 = 원본 보존). 빈 메모로
    // 지우기는 Some("")로 표현한다.
    if let Some(desc) = &event.description {
        body["description"] = serde_json::Value::String(desc.clone());
    }

    let start_end = start_end_pair(event, mode);
    body["start"] = start_end["start"].clone();
    body["end"] = start_end["end"].clone();

    if !event.attendees.is_empty() {
        // email 있는 항목만 {email, optional} (§1.4).
        let attendees: Vec<serde_json::Value> = event
            .attendees
            .iter()
            .filter(|a| !a.email.trim().is_empty())
            .map(|a| {
                serde_json::json!({
                    "email": a.email,
                    "optional": a.optional
                })
            })
            .collect();
        body["attendees"] = serde_json::Value::Array(attendees);
    }

    match mode {
        WriteMode::Create => {
            let reminders = reminders_body(event, mode);
            if !reminders.is_null() {
                body["reminders"] = reminders;
            }
            if let Some(cid) = color_id(event) {
                body["colorId"] = serde_json::Value::String(cid);
            }
        }
        WriteMode::Patch => {
            let reminders = reminders_body(event, mode);
            if !reminders.is_null() {
                body["reminders"] = reminders;
            }
            // §1.4: ''/null이면 null로 보내 캘린더 기본색으로(색 제거).
            body["colorId"] = match color_id(event) {
                Some(cid) => serde_json::Value::String(cid),
                None => serde_json::Value::Null,
            };
        }
    }
    body
}

/// 참석자 수 → sendUpdates (§1.4 — 있으면 'all', 없으면 'none').
pub fn send_updates_for(event: &Event) -> &'static str {
    if event.attendees.iter().any(|a| !a.email.trim().is_empty()) {
        "all"
    } else {
        "none"
    }
}

/// RSVP patch body — attendees 전체 유지, self 항목의 responseStatus만 교체
/// (§1.4 respondEvent 관측: 전체를 다시 patch하되 self만 교체).
pub fn build_rsvp_body(attendees: &[GoogleAttendee], self_email: &str, status: ResponseStatus) -> Option<serde_json::Value> {
    let mut found = false;
    let mapped: Vec<serde_json::Value> = attendees
        .iter()
        .map(|a| {
            let mut out = serde_json::json!({ "email": a.email });
            if let Some(name) = &a.display_name {
                out["displayName"] = serde_json::Value::String(name.clone());
            }
            if a.optional.is_some() {
                out["optional"] = serde_json::Value::Bool(a.optional.unwrap_or(false));
            }
            if a.resource.is_some() {
                out["resource"] = serde_json::Value::Bool(a.resource.unwrap_or(false));
            }
            let is_self = a.is_self.unwrap_or(false)
                || a.email
                    .as_deref()
                    .map(|e| e.eq_ignore_ascii_case(self_email))
                    .unwrap_or(false);
            if is_self {
                found = true;
                out["responseStatus"] =
                    serde_json::Value::String(response_status_wire(status).to_string());
            } else if let Some(rs) = &a.response_status {
                out["responseStatus"] = serde_json::Value::String(rs.clone());
            }
            out
        })
        .collect();
    if found {
        Some(serde_json::json!({ "attendees": mapped }))
    } else {
        None
    }
}

fn response_status_wire(status: ResponseStatus) -> &'static str {
    match status {
        ResponseStatus::Accepted => "accepted",
        ResponseStatus::Declined => "declined",
        ResponseStatus::Tentative => "tentative",
        ResponseStatus::NeedsAction => "needsAction",
    }
}

// ---------------------------------------------------------------------------
// 테스트 — fixture google-event.json 3케이스 canonical 검증 (네트워크 금지)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::Value;

    const FIXTURE: &str = include_str!("../../../docs/phase0/fixtures/google-event.json");

    fn fixture_case(name: &str) -> GoogleEvent {
        let root: Value = serde_json::from_str(FIXTURE).expect("fixture JSON");
        serde_json::from_value(root["cases"][name].clone()).expect("DTO 역직렬화")
    }

    fn stats() -> NormalizeStats {
        NormalizeStats::default()
    }

    #[test]
    fn fixture_timed_maps_to_timed_with_tz_and_default_reminder() {
        let raw = fixture_case("timed");
        let mut st = stats();
        let event = normalize_event(&raw, AccountId::generate(), CalendarId::generate(), &mut st)
            .expect("정규화");
        match &event.when {
            EventTime::Timed { start, end, tz } => {
                assert_eq!(start.to_rfc3339(), "2026-10-15T10:00:00+09:00");
                assert_eq!(end.to_rfc3339(), "2026-10-15T11:00:00+09:00");
                assert_eq!(tz.as_str(), "Asia/Seoul", "§1.4 dateTime+timeZone → Timed");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }
        assert_eq!(event.when.duration(), Duration::hours(1));
        assert_eq!(event.title, "타임드 이벤트");
        assert_eq!(
            event.location.as_ref().map(|l| l.display_name.as_str()),
            Some("회의실 A")
        );
        assert!(event.reminders.is_empty(), "useDefault:true → 캘린더 기본(application 적용)");
        assert_eq!(event.revision, Revision::ETag("ETAG-DUMMY-001".into()), "§1.6 개선");
        assert_eq!(
            st.unsupported_dropped, 2,
            "transparency 미표현 1건 + useDefault 'default' 삼태 미표현 1건"
        );
    }

    #[test]
    fn fixture_allday_maps_to_exclusive_all_day() {
        let raw = fixture_case("allday");
        let mut st = stats();
        let event = normalize_event(&raw, AccountId::generate(), CalendarId::generate(), &mut st)
            .expect("정규화");
        match event.when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start, NaiveDate::from_ymd_opt(2026, 10, 20).unwrap());
                assert_eq!(end_exclusive, NaiveDate::from_ymd_opt(2026, 10, 21).unwrap(),
                    "§1.4 — 종일 end는 원본이 이미 배타적");
            }
            other => panic!("AllDay여야 한다: {other:?}"),
        }
        assert!(event.reminders.is_empty(), "useDefault:false + 빈 overrides → none");
    }

    #[test]
    fn fixture_full_maps_attendees_color_reminders_and_excludes_resource() {
        let raw = fixture_case("full");
        let mut st = stats();
        let event = normalize_event(&raw, AccountId::generate(), CalendarId::generate(), &mut st)
            .expect("정규화");

        assert_eq!(event.attendees.len(), 3, "resource:true 참석자 제외(§1.4)");
        let me = event
            .attendees
            .iter()
            .find(|a| a.email == "me@example.com")
            .expect("self 참석자");
        assert_eq!(me.status, ResponseStatus::NeedsAction, "self의 응답 상태 = 내 RSVP");
        assert_eq!(me.name.as_deref(), Some("나(자문)"));
        let accepter = event.attendees.iter().find(|a| a.email == "accepter@example.com").unwrap();
        assert_eq!(accepter.status, ResponseStatus::Accepted);
        assert!(!event.attendees.iter().any(|a| a.email == "room-1@example.com"));

        assert_eq!(event.color, Some(EventColor::Preset(3)), "colorId '3' → Preset(§1.4)");
        assert_eq!(
            event.reminders,
            vec![Reminder::BeforeStart { minutes: 30 }],
            "popup 30분 override → BeforeStart"
        );
        assert_eq!(event.revision, Revision::ETag("ETAG-DUMMY-003".into()));
    }

    #[test]
    fn empty_summary_falls_back_to_placeholder() {
        let mut raw = fixture_case("timed");
        raw.summary = Some("   ".into());
        let mut st = stats();
        let event = normalize_event(&raw, AccountId::generate(), CalendarId::generate(), &mut st).unwrap();
        assert_eq!(event.title, "(제목 없음)", "§1.4 — 폴백은 provider 정규화 몫");
    }

    #[test]
    fn cancelled_event_is_rejected_and_counted() {
        let mut raw = fixture_case("timed");
        raw.status = Some("cancelled".into());
        let mut st = stats();
        assert!(normalize_event(&raw, AccountId::generate(), CalendarId::generate(), &mut st).is_none());
        assert_eq!(st.cancelled_events, 1, "tombstone 후보 판정은 provider 리포트 몫");
    }

    #[test]
    fn missing_or_invalid_end_is_promoted_with_stats() {
        let mut raw = fixture_case("timed");
        raw.end = None;
        let mut st = stats();
        let event = normalize_event(&raw, AccountId::generate(), CalendarId::generate(), &mut st).unwrap();
        assert_eq!(event.when.duration(), Duration::hours(1), "end 누락 → +1h 승격 폴백");
        assert_eq!(st.end_fallback, 1);

        let mut allday = fixture_case("allday");
        let start_date = allday.start.clone().and_then(|s| s.date);
        allday.end = Some(GoogleEventTime { date: start_date, date_time: None, time_zone: None });
        let mut st2 = stats();
        let event2 = normalize_event(&allday, AccountId::generate(), CalendarId::generate(), &mut st2).unwrap();
        assert_eq!(event2.when.duration(), Duration::hours(24), "종일 0길이 → +1일 승격");
        assert_eq!(st2.end_fallback, 1);
    }

    #[test]
    fn missing_timezone_falls_back_to_utc_with_stats() {
        let mut raw = fixture_case("timed");
        if let Some(s) = raw.start.as_mut() {
            s.time_zone = None;
        }
        let mut st = stats();
        let event = normalize_event(&raw, AccountId::generate(), CalendarId::generate(), &mut st).unwrap();
        match &event.when {
            EventTime::Timed { start, tz, .. } => {
                assert_eq!(tz.as_str(), "UTC", "IANA 해석 불가 → UTC 표기 폴백");
                // 절대 시각 동치 — 와이어 오프셋(+09:00) 표기는 그대로 남고
                // 01:00Z와 같은 순간이다(crono DateTime 비교는 순간 기준).
                let expected = DateTime::parse_from_rfc3339("2026-10-15T01:00:00Z").unwrap();
                assert_eq!(*start, expected, "절대 시각은 dateTime 오프셋이 보존한다");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }
        assert_eq!(st.tz_unresolved_fallback, 1);
    }

    #[test]
    fn missing_items_key_is_a_parse_failure_not_empty_success() {
        // §0.2 방어 — envelope 잘림(items 키 부재)은 빈 목록이 아니라 승격 원료.
        let page: Result<GoogleEventPage, _> = serde_json::from_str(r#"{"nextSyncToken":"t"}"#);
        let page = page.expect("역직렬화 자체는 성공");
        assert!(page.items.is_none(), "items 키 누락 — 호출부가 InvalidRemoteData로 승격");
        let empty: GoogleEventPage = serde_json::from_str(r#"{"items":[],"nextSyncToken":"t"}"#).unwrap();
        assert!(empty.items.as_deref().unwrap_or_default().is_empty(), "빈 배열은 정상 빈 창");
    }

    #[test]
    fn recurrence_fields_map_to_domain_rule_with_exdates() {
        let mut raw = fixture_case("timed");
        raw.recurrence = Some(vec![
            "RRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=10".to_string(),
            "EXDATE;TZID=Asia/Seoul:20261021T100000".to_string(),
            "EXDATE:20261026".to_string(),
        ]);
        let mut st = stats();
        let event = normalize_event(&raw, AccountId::generate(), CalendarId::generate(), &mut st).unwrap();
        let rule = event.recurrence.as_ref().expect("규칙 — §1.8-2 개선(원본 규칙 정본)");
        assert_eq!(rule.freq, Frequency::Weekly);
        assert_eq!(rule.count, Some(10));
        assert_eq!(rule.exdates.len(), 2);
        assert!(rule.exdates.contains(&NaiveDate::from_ymd_opt(2026, 10, 26).unwrap()));

        // UNTIL UTC 형태.
        let rule2 = parse_rrule_body("FREQ=MONTHLY;UNTIL=20271101T120000Z").expect("규칙");
        assert_eq!(
            rule2.until,
            Some(Until::DateTime(
                chrono::DateTime::parse_from_rfc3339("2027-11-01T12:00:00Z").unwrap()
            ))
        );
        // 미지원 FREQ — 규칙 폐기 + 통계.
        let mut st2 = stats();
        assert!(parse_recurrence_fields(&["RRULE:FREQ=HOURLY".to_string()], &mut st2).is_none());
        assert_eq!(st2.unsupported_dropped, 1);
    }

    #[test]
    fn batch_attaches_overrides_and_reports_tombstones() {
        let mut master = fixture_case("timed");
        master.recurrence = Some(vec!["RRULE:FREQ=DAILY;COUNT=6".to_string()]);
        let mut moved = fixture_case("allday");
        moved.id = Some("instance-1".into());
        moved.status = None;
        moved.recurring_event_id = Some("google-event-timed-001".into());
        moved.original_start = Some("2026-10-17T10:00:00+09:00".into());
        moved.start = Some(GoogleEventTime {
            date: None,
            date_time: Some("2026-10-17T14:00:00+09:00".into()),
            time_zone: Some("Asia/Seoul".into()),
        });
        moved.end = Some(GoogleEventTime {
            date: None,
            date_time: Some("2026-10-17T15:00:00+09:00".into()),
            time_zone: Some("Asia/Seoul".into()),
        });
        let cancelled_instance = GoogleEvent {
            id: Some("instance-2".into()),
            status: Some("cancelled".into()),
            recurring_event_id: Some("google-event-timed-001".into()),
            original_start: Some("2026-10-18T10:00:00+09:00".into()),
            ..fixture_case("timed")
        };
        let plain_cancelled = GoogleEvent {
            id: Some("gone-1".into()),
            status: Some("cancelled".into()),
            ..fixture_case("timed")
        };
        let batch_raw = vec![master, moved, cancelled_instance, plain_cancelled];

        let mut st = stats();
        let batch = normalize_batch(&batch_raw, AccountId::generate(), CalendarId::generate(), &mut st);
        assert_eq!(batch.events.len(), 1, "예외는 독립 이벤트로 내보내지 않는다(ICS 선례)");
        assert_eq!(batch.tombstones, vec!["gone-1".to_string()], "반복 회차가 아닌 취소만 tombstone");
        let rule = batch.events[0].recurrence.as_ref().expect("규칙");
        assert_eq!(rule.overrides.len(), 2, "변경 회차 + 취소 회차 = override 2건");
        assert_eq!(rule.overrides[0].original_date, NaiveDate::from_ymd_opt(2026, 10, 17).unwrap());
        assert!(rule.overrides[0].when.is_some());
        assert_eq!(rule.overrides[1].original_date, NaiveDate::from_ymd_opt(2026, 10, 18).unwrap());
        assert!(rule.overrides[1].when.is_none(), "취소 override");
        assert_eq!(st.cancelled_events, 2);
        assert_eq!(st.unattached_overrides, 0);
    }

    #[test]
    fn batch_orphan_instance_is_counted_and_dropped() {
        let mut orphan = fixture_case("timed");
        orphan.recurring_event_id = Some("no-such-master".into());
        orphan.original_start = Some("2026-10-17T10:00:00+09:00".into());
        let mut st = stats();
        let batch = normalize_batch(&[orphan], AccountId::generate(), CalendarId::generate(), &mut st);
        assert!(batch.events.is_empty());
        assert_eq!(st.unattached_overrides, 1, "마스터 없는 회차 — 고아 통계(ICS 선례)");
    }

    // ---------------- 쓰기 방향 ----------------

    fn timed_event() -> Event {
        let tz = TzName::new("Asia/Seoul").unwrap();
        let when = EventTime::from_wall_clock(
            NaiveDate::from_ymd_opt(2026, 10, 16).unwrap().and_hms_opt(14, 0, 0).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 16).unwrap().and_hms_opt(15, 30, 0).unwrap(),
            tz,
        )
        .unwrap();
        let mut event = Event::new(
            domain::EventId::generate(),
            SourceRef::new(ProviderKind::GoogleCalendar, AccountId::generate(), Some("remote-1".into())),
            CalendarId::generate(),
            "회의",
            when,
        );
        event.color = Some(EventColor::Preset(3));
        event.reminders = vec![Reminder::BeforeStart { minutes: 10 }];
        event.attendees.push(Attendee::new("a@example.com", ResponseStatus::Accepted));
        event
    }

    #[test]
    fn create_body_sends_timed_naive_with_timezone_and_send_updates_all() {
        let event = timed_event();
        let body = build_event_body(&event, WriteMode::Create);
        assert_eq!(body["summary"], "회의");
        assert_eq!(body["start"]["dateTime"], "2026-10-16T14:00:00", "레거시 naive+초절삭 형태");
        assert_eq!(body["start"]["timeZone"], "Asia/Seoul");
        assert_eq!(body["end"]["dateTime"], "2026-10-16T15:30:00");
        assert_eq!(body["colorId"], "3");
        assert_eq!(body["reminders"]["useDefault"], false);
        assert_eq!(body["reminders"]["overrides"][0]["minutes"], 10);
        assert_eq!(body["attendees"][0]["email"], "a@example.com");
        assert_eq!(send_updates_for(&event), "all", "§1.4 — 참석자 있으면 all");
        assert!(body.get("date").is_none());
    }

    #[test]
    fn create_body_sends_exclusive_all_day_dates() {
        let mut event = timed_event();
        event.when = EventTime::all_day(
            NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 23).unwrap(),
        )
        .unwrap();
        event.attendees.clear();
        event.reminders.clear();
        let body = build_event_body(&event, WriteMode::Create);
        assert_eq!(body["start"]["date"], "2026-10-20");
        assert_eq!(body["end"]["date"], "2026-10-23", "도메인 배타적 end를 그대로 전송");
        assert_eq!(body["reminders"]["useDefault"], false, "빈 목록 = 명시 none(§1.4)");
        assert_eq!(body["reminders"]["overrides"].as_array().unwrap().len(), 0);
        assert_eq!(send_updates_for(&event), "none", "§1.4 — 참석자 없으면 none");
    }

    #[test]
    fn patch_body_clears_opposite_time_field_explicitly() {
        // §1.4 patch 전용 규칙 — date·dateTime 공존 방지를 명시 null로.
        let mut event = timed_event();
        event.when = EventTime::all_day(
            NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 21).unwrap(),
        )
        .unwrap();
        let body = build_event_body(&event, WriteMode::Patch);
        assert_eq!(body["start"]["date"], "2026-10-20");
        assert_eq!(body["start"]["dateTime"], serde_json::Value::Null, "반대 필드 명시 null");
        assert_eq!(body["end"]["dateTime"], serde_json::Value::Null);

        let event = timed_event();
        let body = build_event_body(&event, WriteMode::Patch);
        assert_eq!(body["start"]["date"], serde_json::Value::Null, "timed patch는 date를 null로");
        assert_eq!(body["start"]["dateTime"], "2026-10-16T14:00:00");
    }

    #[test]
    fn patch_body_nulls_color_when_domain_has_none() {
        let mut event = timed_event();
        event.color = None;
        let body = build_event_body(&event, WriteMode::Patch);
        assert_eq!(body["colorId"], serde_json::Value::Null, "§1.4 — null 전송으로 기본색 복귀");
        let body_create = build_event_body(&event, WriteMode::Create);
        assert!(
            body_create.get("colorId").is_none(),
            "생성 시 미지정 색은 생략한다"
        );
    }

    #[test]
    fn hex_color_is_not_sent_to_google_palette_api() {
        let mut event = timed_event();
        event.color = Some(EventColor::Hex("#3F51B5".into()));
        let body = build_event_body(&event, WriteMode::Patch);
        assert!(body["colorId"].is_null(), "Hex는 Google 팔레트 모델과 불일치 — 생략");
    }

    #[test]
    fn rsvp_body_swaps_only_self_response_status() {
        let attendees = vec![
            GoogleAttendee {
                email: Some("organizer@example.com".into()),
                response_status: Some("accepted".into()),
                ..Default::default()
            },
            GoogleAttendee {
                email: Some("me@example.com".into()),
                is_self: Some(true),
                response_status: Some("needsAction".into()),
                ..Default::default()
            },
        ];
        let body = build_rsvp_body(&attendees, "me@example.com", ResponseStatus::Declined)
            .expect("self 존재");
        let list = body["attendees"].as_array().unwrap();
        assert_eq!(list[0]["responseStatus"], "accepted", "타인 상태 보존");
        assert_eq!(list[1]["responseStatus"], "declined", "self만 교체");
        // email 매칭 폴백 — is_self 플래그가 없어도 self를 찾는다.
        let no_flag = vec![GoogleAttendee {
            email: Some("me@example.com".into()),
            response_status: Some("needsAction".into()),
            ..Default::default()
        }];
        let body2 = build_rsvp_body(&no_flag, "ME@example.com", ResponseStatus::Accepted).expect("self");
        assert_eq!(body2["attendees"][0]["responseStatus"], "accepted");
        // self 없음 — RSVP 불가.
        let none = vec![GoogleAttendee { email: Some("x@example.com".into()), ..Default::default() }];
        assert!(build_rsvp_body(&none, "me@example.com", ResponseStatus::Accepted).is_none());
    }

    #[test]
    fn wall_date_extraction_covers_rfc3339_and_bare_date() {
        let dt = chrono::FixedOffset::east_opt(9 * 3600).unwrap()
            .with_ymd_and_hms(2026, 10, 17, 10, 0, 0).unwrap();
        assert_eq!(
            exdate_iso_date(&dt.to_rfc3339()),
            Some(NaiveDate::from_ymd_opt(2026, 10, 17).unwrap())
        );
        assert_eq!(
            exdate_iso_date("2026-10-17"),
            Some(NaiveDate::from_ymd_opt(2026, 10, 17).unwrap())
        );
    }

    #[test]
    fn description_roundtrips_as_memo() {
        let mut e = domain::Event::new(
            domain::EventId::generate(),
            domain::SourceRef::local(domain::AccountId::generate()),
            domain::CalendarId::generate(),
            "메모 일정",
            domain::EventTime::all_day(
                domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 30).unwrap(),
                domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
            )
            .unwrap(),
        );
        let body = build_event_body(&e, WriteMode::Patch);
        assert!(body.get("description").is_none(), "None은 생략(원본 보존)");
        e.description = Some("준비물: 노트북".into());
        let body = build_event_body(&e, WriteMode::Patch);
        assert_eq!(body["description"], "준비물: 노트북");
    }
}
