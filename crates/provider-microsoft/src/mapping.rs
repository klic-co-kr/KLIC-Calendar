//! Graph event DTO → canonical [`Event`] 매핑 (계약 문서 §3.4) + 쓰기 본문
//! 작성(§3.4 buildBody) + delta 아이템 분류(§3.3 [갭] delta 신규).
//!
//! 매핑 계약(§3.4 관측 → canonical 대응):
//! - `subject` 없음/빈값 → `'(제목 없음)'` 폴백 → `title`.
//! - `isAllDay` → [`EventTime::AllDay`] — Graph 종일 start/end는 로컬 자정
//!   `00:00:00` 문자열이고 end는 **배타적**(다음날 자정)이다. end 날짜가
//!   start 이하로 오면(서버 변형) start+1일로 보정해 배타적 +1일 최소치를
//!   보장한다 (EC-AD-01/EC-LG-05).
//! - timed `start/end.dateTime`는 `Prefer: outlook.timezone` 결과로
//!   **오프셋 없는 로컬 네이티브 문자열**이다 — [`EventTime::from_wall_clock`]
//!   로 `start.timeZone` 필드(유일한 존 정보, §3.8-1) 규칙으로 절대화한다.
//!   오프셋이 붙어 오면(RFC 3339) 그 절대 시각을 그대로 쓰되 존 이름은
//!   timeZone 필드로 기록한다 (EC-LG-04 흡수).
//! - `attendees[]` — `type === 'resource'` 제외, `optional` → 선택 참석자,
//!   `tentativelyAccepted → Tentative` 매핑.
//! - `categories[]` — 이벤트 색 = 카테고리(단순형: 첫 카테고리). 카테고리
//!   이름 → preset은 masterCategories 팔레트(`presetN`)로 해석해
//!   [`EventColor::Preset`]으로 나른다. 팔레트에 없는 이름은 색 없음 —
//!   이름만으로 색을 만들어내는 것은 금지(§3.8-8: preset은 서버 문자열).
//! - `changeKey` → [`Revision::ChangeKey`] ([PRD 요구] §3.6 — 레거시는
//!   미추출).
//! - 알림: `isReminderOn:false` → 알림 없음, `true`+분 → [`Reminder::BeforeStart`],
//!   `true`+분 부재 → 기본 15분(buildBody의 default 처리 관측 대응).
//!
//! canonical 슬롯이 없어 **의도적으로 버리는** 필드(판정 기록 — domain
//! [`Event`]는 description·organizer·free/busy·링크 슬롯이 없다; 확장은
//! domain 소유권 변경이 필요하므로 본 crate에서 흉내내지 않는다):
//! `bodyPreview`(description), `organizer`, `showAs`(free/busy),
//! `webLink`, `onlineMeeting.joinUrl`/`onlineMeetingUrl`, 이벤트 단위
//! `responseStatus`(내 RSVP — attendee 목록의 status로 대표된다).

use domain::{
    AccountId, Attendee, CalendarId, Event, EventColor, EventTime, Location, Reminder,
    ResponseStatus, Revision, SourceRef, TzName,
};
use domain::chrono::{DateTime, NaiveDate, NaiveDateTime, Timelike};
use domain::ProviderKind;

/// 제목 폴백 — 레거시 `'(제목 없음)'` 관측값 (§3.4).
pub const UNTITLED_SUBJECT: &str = "(제목 없음)";

/// masterCategories 팔레트 항목 — 카테고리 이름과 preset 인덱스.
///
/// Graph는 색을 `preset0`~`preset24` **문자열**로만 준다 (§3.8-8) — hex
/// 하드매핑 테이블(ms-graph.js:461-471 실측값)은 계약 문서에 열거되지
/// 않아 본 crate은 preset 인덱스까지만 정규화하고 hex 환산은 서버 정본
/// 확보 후 application/UI 측 표로 보강한다(판정 기록: 실측 없는 hex를
/// 지어내지 않는다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphCategory {
    pub name: String,
    pub preset: Option<u8>,
}

/// Graph의 preset 문자열 → 인덱스. 범위 밖은 무효로 본다 (§3.8-8).
pub fn parse_preset(color: &str) -> Option<u8> {
    let n = color.strip_prefix("preset")?;
    n.parse::<u8>().ok().filter(|n| *n <= 24)
}

/// delta 스트림 아이템 분류 (§3.3 [갭] 신규 구현).
///
/// Event variant가 큰 것은 delta 스트림의 자연스러운 분포다 — 박싱으로
/// 크기를 줄이면 모든 호출부가 리다이렉션 비용을 지불한다(allow 근거).
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum ParsedGraphItem {
    /// 정규화 완료 canonical 이벤트.
    Event(Event),
    /// `@removed` 항목 — tombstone 후보 (원격 삭제 반영, §19.3).
    Removed { remote_id: String },
    /// 반복 시리즈 마스터 — calendarView/delta는 회차를 별개 아이템으로
    /// 이미 전개하므로 마스터 자체는 스킵한다(중복 방지; 회차는 instance
    /// 아이템으로 들어온다 — §3.2 calendarView 확장 관측 준수).
    SeriesMaster { remote_id: String },
}

/// Graph event JSON 하나를 canonical로 정규화한다.
///
/// 개별 아이템의 오염(id/time 부재·존 이름 무효)은 `Err(사유)`로
/// 반환해 **호출부가 스킵+통계**로 degrade하게 한다 — 한 이벤트 오염이
/// 전체 동기화를 죽이지 않는다(§5.3 ICS 선례와 같은 방향, §0.2와 반대:
/// 전량 오염은 호출부가 승격 판정한다).
pub fn parse_event_value(
    value: &serde_json::Value,
    account_id: AccountId,
    calendar_id: CalendarId,
    palette: &[GraphCategory],
) -> Result<ParsedGraphItem, String> {
    // @removed — {id, "@removed":{"reason":"deleted"}} (§3.3 [갭]).
    if value.get("@removed").is_some() {
        let remote_id = string_field(value, "id").ok_or("삭제 아이템에 id 없음")?;
        return Ok(ParsedGraphItem::Removed { remote_id });
    }

    let remote_id = string_field(value, "id").ok_or("id 없음")?;

    let event_type = string_field(value, "type").unwrap_or_default();
    if event_type == "seriesMasterInstance" {
        return Ok(ParsedGraphItem::SeriesMaster { remote_id });
    }

    let subject = string_field(value, "subject")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| UNTITLED_SUBJECT.to_string());

    let is_all_day = value.get("isAllDay").and_then(|v| v.as_bool()).unwrap_or(false);
    let when = if is_all_day {
        let start = date_part(&start_time(value).ok_or("종일 start.dateTime 없음")?)
            .ok_or("종일 start 날짜 해석 실패")?;
        let end = date_part(&end_time(value).ok_or("종일 end.dateTime 없음")?)
            .ok_or("종일 end 날짜 해석 실패")?;
        // Graph는 배타적 end(다음날 자정)를 준다 — 그래도 start 이하면
        // +1일 보정 (EC-AD-01 최소 1일, EC-LG-05).
        let end_exclusive = if end > start { end } else { start + domain::chrono::Duration::days(1) };
        EventTime::all_day(start, end_exclusive).map_err(|e| e.to_string())?
    } else {
        let start_raw = start_time(value).ok_or("start.dateTime 없음")?;
        let end_raw = end_time(value).ok_or("end.dateTime 없음")?;
        // 존 정보는 timeZone 필드뿐이다 (§3.8-1). 무효 존은 스킵 사유다.
        let tz_name = value
            .get("start")
            .and_then(|s| s.get("timeZone"))
            .and_then(|v| v.as_str())
            .ok_or("start.timeZone 없음")?;
        let tz = TzName::new(tz_name).map_err(|e| e.to_string())?;
        match DateTime::parse_from_rfc3339(&start_raw) {
            // 오프셋이 붙어 온 경우 — 절대 시각 직결(Prefer 미적용 응답).
            Ok(start) => {
                let end = DateTime::parse_from_rfc3339(&end_raw)
                    .map_err(|_| "end 오프셋 시각 해석 실패".to_string())?;
                EventTime::timed(start, end, tz).map_err(|e| e.to_string())?
            }
            Err(_) => {
                // 오프셋 없는 로컬 네이티브 문자열 — wall-clock을 존 규칙으로
                // 고정 (EC-LG-04, gap 클리핑·ambiguity 첫 해석 정책 상속).
                let start = parse_naive(&start_raw).ok_or("start naive 해석 실패")?;
                let end = parse_naive(&end_raw).ok_or("end naive 해석 실패")?;
                EventTime::from_wall_clock(start, end, tz).map_err(|e| e.to_string())?
            }
        }
    };

    let mut event = Event::new(
        domain::EventId::generate(),
        SourceRef::new(ProviderKind::MicrosoftGraph, account_id, Some(remote_id.clone())),
        calendar_id,
        subject,
        when,
    );

    if let Some(name) = value
        .get("location")
        .and_then(|l| l.get("displayName"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        event.location = Some(Location::new(name));
    }
    // 메모 — bodyPreview(평문 255자 미리보기)는 표시 전용. 쓰기 경로는 body를
    // 보내지 않는다: 미리보기로 원본 HTML 본문을 덮어쓰는 손실 방지.
    event.description = value
        .get("bodyPreview")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if let Some(attendees) = value.get("attendees").and_then(|v| v.as_array()) {
        event.attendees = attendees
            .iter()
            .filter_map(parse_attendee)
            .collect();
    }

    event.reminders = build_reminders(value);

    // 이벤트 색 = 첫 카테고리 (단순형, §3.4) — 팔레트로 preset 해석.
    event.color = first_category(value).and_then(|name| {
        palette.iter().find(|c| c.name == name).and_then(|c| c.preset).map(EventColor::Preset)
    });

    // [PRD 요구] §3.6 — changeKey → Revision::ChangeKey.
    event.revision = string_field(value, "changeKey")
        .map(Revision::ChangeKey)
        .unwrap_or(Revision::Unversioned);

    Ok(ParsedGraphItem::Event(event))
}

fn parse_attendee(value: &serde_json::Value) -> Option<Attendee> {
    let kind = string_field(value, "type").unwrap_or_default();
    if kind == "resource" {
        return None; // 회의실·장비 리소스 제외 (§3.4).
    }
    let email = value
        .get("emailAddress")
        .and_then(|e| e.get("address"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let name = value
        .get("emailAddress")
        .and_then(|e| e.get("name"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let response = value
        .get("status")
        .and_then(|s| s.get("response"))
        .and_then(|v| v.as_str())
        .unwrap_or("none");
    let mut attendee = Attendee::new(email, map_response_status(response));
    attendee.name = name;
    attendee.optional = kind == "optional";
    Some(attendee)
}

/// `responseStatus.response` 정규화 (§3.4 — `tentativelyAccepted→tentative`).
///
/// `organizer`는 주최자 본인 참석이므로 `Accepted`로 본다(판정 기록 —
/// legacy는 organizer를 canRsvp=false로만 다뤘고 상태 대응은 관측에
/// 없었다; 참석자 목록에서 상태 누락보다 합리적 해석이다).
/// 그 외(무응답)는 `NeedsAction`.
pub fn map_response_status(response: &str) -> ResponseStatus {
    match response {
        "accepted" | "organizer" => ResponseStatus::Accepted,
        "declined" => ResponseStatus::Declined,
        "tentativelyAccepted" => ResponseStatus::Tentative,
        _ => ResponseStatus::NeedsAction, // none 포함.
    }
}

/// 알림 정규화 (§3.4 — false→'none', 숫자→분, true+분 부재→기본 15분).
fn build_reminders(value: &serde_json::Value) -> Vec<Reminder> {
    let on = value.get("isReminderOn").and_then(|v| v.as_bool());
    match on {
        Some(false) | None => Vec::new(),
        Some(true) => {
            let minutes = value
                .get("reminderMinutesBeforeStart")
                .and_then(|v| v.as_i64())
                .unwrap_or(15);
            vec![Reminder::BeforeStart { minutes }]
        }
    }
}

fn first_category(value: &serde_json::Value) -> Option<String> {
    value
        .get("categories")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn start_time(value: &serde_json::Value) -> Option<String> {
    value
        .get("start")
        .and_then(|s| s.get("dateTime"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

fn end_time(value: &serde_json::Value) -> Option<String> {
    value
        .get("end")
        .and_then(|s| s.get("dateTime"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

fn string_field(value: &serde_json::Value, key: &str) -> Option<String> {
    value.get(key).and_then(|v| v.as_str()).map(str::to_string)
}

fn date_part(date_time: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(date_time.get(0..10)?, "%Y-%m-%d").ok()
}

fn parse_naive(raw: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(raw, "%Y-%m-%dT%H:%M:%S%.f").ok()
}

// ---------------------------------------------------------------------------
// 쓰기 — buildBody (§3.4)
// ---------------------------------------------------------------------------

/// canonical 이벤트 → Graph 이벤트 본문 (§3.4 쓰기 관측).
///
/// - 종일: `{date}T00:00:00` ~ `{end_exclusive}T00:00:00` — canonical end가
///   이미 배타적이므로 nextDay 변환 없이 그대로 쓴다(legacy는 포함적 end를
///   +1일 했고 canonical은 배타적이므로 와이어 결과가 동일하다).
/// - 시간형: `{date}T{HH:MM}:00` + `timeZone`(원본 존 IANA). 종일의
///   timeZone은 floating 날짜를 와이어로 명시할 존이 필요해 표시 존을 쓴다
///   (§3.4 "로컬 tz 명시" 관측 대응).
/// - categories: [`EventColor::Preset`] → 팔레트 역조회로 첫 일치 이름.
///   해석 불가(Hex·무색·미등록)면 키를 **생략**해 서버 값을 건드리지
///   않는다 — `[]`을 보내면 Graph가 색을 지우므로(§3.4) 보존이 기본이다.
/// - 알림: 없음→`isReminderOn:false`, 15분(기본)→`true`+15, 그 외 분 값.
pub fn build_event_body(
    event: &Event,
    display_tz: &TzName,
    palette: &[GraphCategory],
) -> serde_json::Value {
    let mut body = serde_json::Map::new();
    body.insert("subject".into(), serde_json::Value::String(event.title.clone()));

    let (start_dt, end_dt, tz_name, is_all_day) = match &event.when {
        EventTime::AllDay { start, end_exclusive } => (
            format!("{start}T00:00:00"),
            format!("{end_exclusive}T00:00:00"),
            display_tz.as_str().to_string(),
            true,
        ),
        EventTime::Timed { start, end, tz } => (
            format!(
                "{}T{:02}:{:02}:00",
                start.date_naive(),
                start.time().hour(),
                start.time().minute()
            ),
            format!(
                "{}T{:02}:{:02}:00",
                end.date_naive(),
                end.time().hour(),
                end.time().minute()
            ),
            tz.as_str().to_string(),
            false,
        ),
    };
    body.insert("isAllDay".into(), serde_json::Value::Bool(is_all_day));
    body.insert(
        "start".into(),
        serde_json::json!({ "dateTime": start_dt, "timeZone": tz_name }),
    );
    body.insert(
        "end".into(),
        serde_json::json!({ "dateTime": end_dt, "timeZone": tz_name }),
    );

    if let Some(location) = &event.location {
        body.insert(
            "location".into(),
            serde_json::json!({ "displayName": location.display_name }),
        );
    }

    if !event.attendees.is_empty() {
        let attendees: Vec<serde_json::Value> = event
            .attendees
            .iter()
            .map(|a| {
                let mut entry = serde_json::Map::new();
                let mut address = serde_json::Map::new();
                address.insert("address".into(), serde_json::Value::String(a.email.clone()));
                if let Some(name) = &a.name {
                    address.insert("name".into(), serde_json::Value::String(name.clone()));
                }
                entry.insert("emailAddress".into(), serde_json::Value::Object(address));
                entry.insert(
                    "type".into(),
                    serde_json::Value::String(if a.optional { "optional" } else { "required" }.into()),
                );
                serde_json::Value::Object(entry)
            })
            .collect();
        body.insert("attendees".into(), serde_json::Value::Array(attendees));
    }

    match event.reminders.first() {
        None => {
            body.insert("isReminderOn".into(), serde_json::Value::Bool(false));
        }
        Some(Reminder::BeforeStart { minutes }) => {
            body.insert("isReminderOn".into(), serde_json::Value::Bool(true));
            body.insert(
                "reminderMinutesBeforeStart".into(),
                serde_json::Value::Number((*minutes).into()),
            );
        }
        Some(Reminder::AtAbsolute(_)) => {
            // Graph는 시작 대비 분만 지원한다(§3.4 관측) — 절대 발화는
            // 와이어로 표현 불가, 시작 대비로 환산은 여기서 하지 않는다
            // (판정 기록: 정보 손실 변환 대신 미지원 필드 생략).
        }
    }

    if let Some(EventColor::Preset(preset)) = &event.color {
        if let Some(name) = palette.iter().find(|c| c.preset == Some(*preset)).map(|c| c.name.clone()) {
            body.insert(
                "categories".into(),
                serde_json::json!([name]),
            );
        }
    }

    serde_json::Value::Object(body)
}

// ---------------------------------------------------------------------------
// 캘린더 목록·팔레트 DTO
// ---------------------------------------------------------------------------

/// `/me/calendars` 항목 (§3.2 — $select=id,name,color,hexColor,canEdit,
/// isDefaultCalendar).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct GraphCalendarDto {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, rename = "hexColor")]
    pub hex_color: Option<String>,
    #[serde(default, rename = "canEdit")]
    pub can_edit: Option<bool>,
    #[serde(default, rename = "isDefaultCalendar")]
    pub is_default_calendar: Option<bool>,
}

impl GraphCalendarDto {
    /// 표시명 — name 부재는 id로 대체한다(빈 문자열 센티널 금지 원칙).
    pub fn title(&self) -> String {
        self.name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.id)
            .to_string()
    }
}

/// masterCategories 항목 (§3.2 — 카테고리 팔레트).
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct GraphCategoryDto {
    #[serde(default, rename = "displayName")]
    pub display_name: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const FIXTURE: &str = include_str!("../../../docs/phase0/fixtures/ms-graph-event.json");

    fn fixture_case(name: &str) -> Value {
        let root: Value = serde_json::from_str(FIXTURE).expect("fixture JSON");
        root["cases"][name].clone()
    }

    fn palette() -> Vec<GraphCategory> {
        vec![
            GraphCategory { name: "중요".into(), preset: Some(3) },
            GraphCategory { name: "업무".into(), preset: Some(7) },
        ]
    }

    fn parse(case: &str) -> Event {
        let account = AccountId::generate();
        let calendar = CalendarId::generate();
        match parse_event_value(&fixture_case(case), account, calendar, &palette()) {
            Ok(ParsedGraphItem::Event(e)) => e,
            other => panic!("{case}은 이벤트로 파싱돼야 한다: {other:?}"),
        }
    }

    /// fixture timed 케이스 — Prefer 네이브 시각·존 흡수·변경키 (§3.4/§3.6).
    #[test]
    fn fixture_timed_case_absorbs_naive_local_time() {
        let event = parse("timed");
        assert_eq!(event.title, "타임드 이벤트");
        let tz = TzName::new("Asia/Seoul").unwrap();
        match &event.when {
            EventTime::Timed { start, end, tz: stored } => {
                assert_eq!(stored, &tz, "timeZone 필드가 존 정보의 유일한 근거");
                assert_eq!(start.to_rfc3339(), "2026-10-15T10:00:00+09:00");
                assert_eq!(end.to_rfc3339(), "2026-10-15T11:00:00+09:00");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }
        assert_eq!(
            event.revision,
            Revision::ChangeKey("CHANGEKEY-DUMMY-001".into()),
            "changeKey → Revision::ChangeKey (§3.6 [PRD 요구])"
        );
        assert_eq!(
            event.location.as_ref().map(|l| l.display_name.as_str()),
            Some("회의실 A")
        );
        assert_eq!(event.reminders, vec![Reminder::BeforeStart { minutes: 15 }]);
        assert_eq!(event.color, None, "빈 카테고리는 색 없음");
    }

    /// fixture allday 케이스 — 배타적 end 그대로, +1일은 start 이하일 때만.
    #[test]
    fn fixture_allday_case_keeps_exclusive_end() {
        let event = parse("allday");
        match &event.when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(start.to_string(), "2026-10-20");
                assert_eq!(end_exclusive.to_string(), "2026-10-21", "Graph end는 배타적");
            }
            other => panic!("AllDay여야 한다: {other:?}"),
        }
        assert_eq!(event.reminders, Vec::new(), "isReminderOn:false → 알림 없음");
    }

    /// fixture full 케이스 — resource 제외·optional·tentative·카테고리 색.
    #[test]
    fn fixture_full_case_normalizes_attendees_and_category_color() {
        let event = parse("full");
        assert_eq!(event.attendees.len(), 2, "resource 참석자는 제외된다 (§3.4)");
        let me = &event.attendees[0];
        assert_eq!(me.email, "me@example.com");
        assert_eq!(me.status, ResponseStatus::Tentative, "tentativelyAccepted → Tentative");
        assert!(!me.optional);
        let optional = &event.attendees[1];
        assert!(optional.optional, "type:optional → 선택 참석자");
        assert_eq!(optional.status, ResponseStatus::NeedsAction, "none → 무응답");
        assert_eq!(
            event.color,
            Some(EventColor::Preset(3)),
            "첫 카테고리 → 팔레트 preset (§3.4 단순형)"
        );
        assert_eq!(event.reminders, vec![Reminder::BeforeStart { minutes: 30 }]);
        assert_eq!(
            event.revision,
            Revision::ChangeKey("CHANGEKEY-DUMMY-003".into())
        );
    }

    #[test]
    fn allday_same_day_end_gets_plus_one_day() {
        let mut value = fixture_case("allday");
        // 서버 변형 — end가 start와 같은 날(포함적 표기 유입).
        value["end"]["dateTime"] = Value::String("2026-10-20T00:00:00".into());
        let account = AccountId::generate();
        let calendar = CalendarId::generate();
        let parsed = match parse_event_value(&value, account, calendar, &palette()) {
            Ok(ParsedGraphItem::Event(e)) => e,
            other => panic!("이벤트여야 한다: {other:?}"),
        };
        match parsed.when {
            EventTime::AllDay { start, end_exclusive } => {
                assert_eq!(end_exclusive - start, domain::chrono::Duration::days(1), "+1일 보정");
            }
            other => panic!("AllDay여야 한다: {other:?}"),
        }
    }

    #[test]
    fn missing_subject_falls_back_to_legacy_placeholder() {
        let mut value = fixture_case("timed");
        value["subject"] = Value::String(String::new());
        let account = AccountId::generate();
        let calendar = CalendarId::generate();
        let parsed = match parse_event_value(&value, account, calendar, &[]) {
            Ok(ParsedGraphItem::Event(e)) => e,
            other => panic!("이벤트여야 한다: {other:?}"),
        };
        assert_eq!(parsed.title, UNTITLED_SUBJECT, "'(제목 없음)' 폴백 (§3.4)");
    }

    #[test]
    fn offset_rfc3339_datetimes_are_taken_as_absolute() {
        // Prefer 미적용(오프셋 동봉) 응답 — 절대 시각 직결 (EC-LG-04 흡수).
        let mut value = fixture_case("timed");
        value["start"]["dateTime"] = Value::String("2026-10-15T01:00:00.0000000Z".into());
        value["end"]["dateTime"] = Value::String("2026-10-15T02:00:00.0000000Z".into());
        let account = AccountId::generate();
        let calendar = CalendarId::generate();
        let parsed = match parse_event_value(&value, account, calendar, &[]) {
            Ok(ParsedGraphItem::Event(e)) => e,
            other => panic!("이벤트여야 한다: {other:?}"),
        };
        match &parsed.when {
            EventTime::Timed { start, .. } => {
                assert_eq!(start.to_rfc3339(), "2026-10-15T01:00:00+00:00");
            }
            other => panic!("Timed여야 한다: {other:?}"),
        }
    }

    #[test]
    fn corrupt_items_are_reported_not_silent() {
        let account = AccountId::generate();
        let calendar = CalendarId::generate();
        // id 없음.
        let value = serde_json::json!({ "subject": "x" });
        assert!(parse_event_value(&value, account, calendar, &[]).is_err());
        // 무효 존 이름 — 존 정보는 timeZone 필드뿐 (§3.8-1).
        let mut value = fixture_case("timed");
        value["start"]["timeZone"] = Value::String("Mars/Olympus".into());
        assert!(parse_event_value(&value, account, calendar, &[]).is_err());
        // @removed 분류.
        let removed = serde_json::json!({ "id": "gone-1", "@removed": { "reason": "deleted" } });
        assert_eq!(
            parse_event_value(&removed, account, calendar, &[]).unwrap(),
            ParsedGraphItem::Removed { remote_id: "gone-1".into() },
            "@removed → tombstone 후보 (§3.3 [갭])"
        );
        // 시리즈 마스터 스킵 — 회차는 별개 아이템으로 온다.
        let master = serde_json::json!({ "id": "m-1", "type": "seriesMasterInstance" });
        assert_eq!(
            parse_event_value(&master, account, calendar, &[]).unwrap(),
            ParsedGraphItem::SeriesMaster { remote_id: "m-1".into() }
        );
    }

    #[test]
    fn response_status_mapping_covers_graph_vocabulary() {
        assert_eq!(map_response_status("accepted"), ResponseStatus::Accepted);
        assert_eq!(map_response_status("organizer"), ResponseStatus::Accepted);
        assert_eq!(map_response_status("declined"), ResponseStatus::Declined);
        assert_eq!(map_response_status("tentativelyAccepted"), ResponseStatus::Tentative);
        assert_eq!(map_response_status("none"), ResponseStatus::NeedsAction);
        assert_eq!(map_response_status("anything-else"), ResponseStatus::NeedsAction);
    }

    #[test]
    fn preset_parsing_bounds_to_server_vocabulary() {
        assert_eq!(parse_preset("preset0"), Some(0));
        assert_eq!(parse_preset("preset24"), Some(24));
        assert_eq!(parse_preset("preset25"), None, "범위 밖 (§3.8-8)");
        assert_eq!(parse_preset("none"), None);
    }

    #[test]
    fn write_body_matches_legacy_wire_shape() {
        let tz = TzName::new("Asia/Seoul").unwrap();
        let account = AccountId::generate();
        let calendar = CalendarId::generate();
        let timed = match parse_event_value(&fixture_case("full"), account, calendar, &palette()) {
            Ok(ParsedGraphItem::Event(e)) => e,
            other => panic!("{other:?}"),
        };
        let body = build_event_body(&timed, &tz, &palette());
        assert_eq!(body["subject"], "참석자·카테고리·온라인 회의 포함");
        assert_eq!(body["isAllDay"], false);
        assert_eq!(body["start"]["dateTime"], "2026-10-16T14:00:00", "와이어 시각 형식 (§3.4)");
        assert_eq!(body["start"]["timeZone"], "Asia/Seoul", "원본 존 명시 (§3.4)");
        assert_eq!(body["end"]["dateTime"], "2026-10-16T15:30:00");
        assert_eq!(body["isReminderOn"], true);
        assert_eq!(body["reminderMinutesBeforeStart"], 30);
        assert_eq!(body["categories"], serde_json::json!(["중요"]), "Preset 역조회 → 카테고리");
        assert_eq!(body["attendees"].as_array().map(Vec::len), Some(2));
        assert_eq!(body["attendees"][0]["emailAddress"]["address"], "me@example.com");
        assert_eq!(body["attendees"][0]["type"], "required");
        assert_eq!(body["attendees"][1]["type"], "optional");

        // 종일 — canonical 배타적 end가 와이어 그대로(legacy +1일과 동치).
        let allday = match parse_event_value(&fixture_case("allday"), account, calendar, &[]) {
            Ok(ParsedGraphItem::Event(e)) => e,
            other => panic!("{other:?}"),
        };
        let body = build_event_body(&allday, &tz, &[]);
        assert_eq!(body["isAllDay"], true);
        assert_eq!(body["start"]["dateTime"], "2026-10-20T00:00:00");
        assert_eq!(body["end"]["dateTime"], "2026-10-21T00:00:00", "배타적 end 와이어");
    }

    #[test]
    fn unresolvable_color_omits_categories_to_preserve_server_value() {
        // [] 을 보내면 Graph가 색을 지운다 — 해석 불가면 키 생략이 기본.
        let tz = TzName::new("Asia/Seoul").unwrap();
        let account = AccountId::generate();
        let calendar = CalendarId::generate();
        let mut event = match parse_event_value(&fixture_case("full"), account, calendar, &palette()) {
            Ok(ParsedGraphItem::Event(e)) => e,
            other => panic!("{other:?}"),
        };
        event.color = None;
        let body = build_event_body(&event, &tz, &[]);
        assert!(body.get("categories").is_none(), "무색 → categories 생략");
        event.color = Some(EventColor::Hex("#FF0000".into()));
        let body = build_event_body(&event, &tz, &palette());
        assert!(body.get("categories").is_none(), "Hex는 카테고리로 역변환 불가 — 생략");
    }

    #[test]
    fn calendar_dto_normalizes_title_and_defaults() {
        let dto: GraphCalendarDto = serde_json::from_str(
            r##"{"id":"cal-1","name":"업무","hexColor":"#FF8800","canEdit":true,"isDefaultCalendar":true}"##,
        )
        .unwrap();
        assert_eq!(dto.title(), "업무");
        assert!(dto.can_edit.unwrap_or(false));
        let nameless: GraphCalendarDto = serde_json::from_str(r#"{"id":"cal-2"}"#).unwrap();
        assert_eq!(nameless.title(), "cal-2", "name 부재는 id 대체 — 빈 센티널 금지");
    }
}
