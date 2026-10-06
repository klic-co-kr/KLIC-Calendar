//! 캘린더 이벤트 canonical 모델 (PRD §8).
//!
//! 이 타입은 Dioxus, HTTP client, OS API, DB, Provider DTO를 몰라야 한다
//! (PRD §4.1 Domain First). Provider 응답의 정규화는 provider adapter가
//! 끝낸 뒤 이 모델로 올라온다 (§9.3).

use crate::attendee::Attendee;
use crate::event_time::{EventTime, TimeRange, TzName};
use crate::id::{CalendarId, CategoryId, EventId};
use crate::recurrence::{ExpansionLimit, Occurrence, Recurrence};
use crate::reminder::Reminder;
use crate::revision::Revision;
use crate::source::SourceRef;
use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};

/// 장소 표현. 지도·경로 탐색은 integrations 몫이다 (§6.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub display_name: String,
}

impl Location {
    pub fn new(display_name: impl Into<String>) -> Self {
        Self { display_name: display_name.into() }
    }
}

/// 이벤트 색 (PRD §8 `color: Option<EventColor>`).
///
/// - `Preset(n)` — provider 팔레트 인덱스(Google colorId '1'~'11',
///   MS 카테고리 preset). 인덱스→hex 매핑은 provider가 소유한다
///   (서버 정본 — 계약 문서 §1.4/§3.4).
/// - `Hex` — 이미 정규화된 `#RRGGBB`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventColor {
    Preset(u8),
    Hex(String),
}

impl EventColor {
    /// `#RRGGBB` 검증 생성자. 무효 형식이면 `None`.
    pub fn hex(s: &str) -> Option<Self> {
        let h = s.strip_prefix('#').unwrap_or(s);
        if h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()) {
            Some(Self::Hex(format!("#{h}")))
        } else {
            None
        }
    }
}

/// canonical 이벤트 (PRD §8 구조 그대로).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub id: EventId,
    pub source: SourceRef,
    pub calendar_id: CalendarId,
    /// 제목. provider의 `'(제목 없음)'` 폴백을 이미 거친 값이다
    /// (계약 문서 §1.4 — 폴백 결정은 provider 정규화 단계).
    pub title: String,
    pub when: EventTime,
    /// 원본 반복 규칙 — 서버 확장 회차가 아니라 규칙이 정본이다
    /// (§8.3, EC-RR-12의 신규 방침).
    pub recurrence: Option<Recurrence>,
    pub location: Option<Location>,
    /// 메모(본문) — Google `description`, ICS `DESCRIPTION`, MS `body`.
    /// 구 직렬화(필드 없음)와 호환되도록 기본값 None.
    #[serde(default)]
    pub description: Option<String>,
    pub attendees: Vec<Attendee>,
    pub reminders: Vec<Reminder>,
    pub color: Option<EventColor>,
    /// 로컬 전용 카테고리 배정(계획 2026-10-04). upsert 보존 계약 —
    /// 이 필드는 event_repository의 DO UPDATE SET에 없다(동기화 보존).
    /// 배정 변경은 category_repository::assign 전용 경로만.
    #[serde(default)]
    pub category_id: Option<CategoryId>,
    pub revision: Revision,
}

impl Event {
    /// 최소 필드 생성(빈 참석자·알림, 색·반복 없음, Unversioned).
    /// 시간 불변식은 `EventTime` 생성자가 이미 보장한다.
    pub fn new(
        id: EventId,
        source: SourceRef,
        calendar_id: CalendarId,
        title: impl Into<String>,
        when: EventTime,
    ) -> Self {
        Self {
            id,
            source,
            calendar_id,
            title: title.into(),
            when,
            recurrence: None,
            location: None,
            description: None,
            attendees: Vec::new(),
            reminders: Vec::new(),
            color: None,
            category_id: None,
            revision: Revision::Unversioned,
        }
    }

    pub fn is_recurring(&self) -> bool {
        self.recurrence.is_some()
    }

    pub fn is_all_day(&self) -> bool {
        self.when.is_all_day()
    }

    /// 이 이벤트의 회차를 조회창 안으로 전개한다 (lazy — 이 호출은 어떤
    /// 영속 상태도 만들지 않는다, §8.3). 반복이 없으면 `when`이 창과
    /// 겹칠 때 단일 회차다.
    pub fn occurrences(&self, window: &TimeRange, view_tz: &TzName) -> Vec<Occurrence> {
        match &self.recurrence {
            None => {
                if self.when.overlaps_range(window, view_tz) {
                    vec![Occurrence {
                        when: self.when.clone(),
                        original_date: self.when.wall_start().date(),
                    }]
                } else {
                    Vec::new()
                }
            }
            Some(rule) => rule.expand(&self.when, window, view_tz),
        }
    }

    /// [`Self::occurrences`]의 관측 가능 버전 (EC-RR-10 상한 도달 노출).
    pub fn occurrences_checked(
        &self,
        window: &TimeRange,
        view_tz: &TzName,
    ) -> Result<Vec<Occurrence>, ExpansionLimit> {
        match &self.recurrence {
            None => Ok(self.occurrences(window, view_tz)),
            Some(rule) => rule.expand_checked(&self.when, window, view_tz),
        }
    }

    /// 조회창과 겹치는 회차가 하나라도 있는가 (§10.4 — 창 경계를 가로지르는
    /// 반복도 규칙 전개로 판정한다).
    pub fn overlaps_range(&self, window: &TimeRange, view_tz: &TzName) -> bool {
        !self.occurrences(window, view_tz).is_empty()
    }

    /// 이 이벤트가 `instant` 이전에 끝나는가 — **비반복 이벤트의** range
    /// 질의 헬퍼. 반복 이벤트는 회차 전개(`occurrences`)로 판정한다.
    pub fn ends_before(&self, instant: DateTime<FixedOffset>, view_tz: &TzName) -> bool {
        if self.is_recurring() {
            return false; // 반복 이벤트는 정의상 이 질의의 대상이 아니다.
        }
        self.when.ends_before(instant, view_tz)
    }

    /// 이 이벤트가 `instant` 이후에 시작하는가 — 비반복 range 질의 헬퍼.
    pub fn begins_after(&self, instant: DateTime<FixedOffset>, view_tz: &TzName) -> bool {
        if self.is_recurring() {
            return false;
        }
        self.when.begins_after(instant, view_tz)
    }

    /// 목록 정렬 키 — (절대 시작, ULID id). 절대 시작이 같은 두 이벤트는
    /// ID로 tie-break 한다 (EC-KST-05 결정: 동률 처리 규칙 명시).
    /// ULID는 시간 정렬 가능하므로(PRD §8.1) 이 키로 정렬이 결정적이다.
    pub fn sort_key(&self, view_tz: &TzName) -> (DateTime<FixedOffset>, EventId) {
        (self.when.absolute_span(view_tz).0, self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attendee::ResponseStatus;
    use crate::event_time::EventTime;
    use crate::id::AccountId;
    use crate::recurrence::Frequency;
    use crate::source::ProviderKind;
    use chrono::{Duration, NaiveDate};

    fn kst() -> TzName {
        TzName::new("Asia/Seoul").unwrap()
    }

    fn sample_event(when: EventTime) -> Event {
        Event::new(
            EventId::generate(),
            SourceRef::local(AccountId::generate()),
            CalendarId::generate(),
            "회의",
            when,
        )
    }

    /// EC-KST-05 — 동률 tie-break: 같은 절대 시작(00:30 KST vs 전날 15:30Z)은
    /// ULID id 순으로 결정적 정렬된다.
    #[test]
    fn ec_kst_05_tie_break_by_ulid_id() {
        let tz = kst();
        let a_when = EventTime::from_wall_clock(
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(0, 30, 0).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(2, 30, 0).unwrap(),
            tz.clone(),
        )
        .unwrap();
        let a = sample_event(a_when);
        let b_when = EventTime::timed(
            DateTime::parse_from_rfc3339("2026-09-30T15:30:00Z").unwrap(),
            DateTime::parse_from_rfc3339("2026-09-30T17:30:00Z").unwrap(),
            TzName::new("UTC").unwrap(),
        )
        .unwrap();
        let b = sample_event(b_when);

        let ka = a.sort_key(&tz);
        let kb = b.sort_key(&tz);
        assert_eq!(ka.0, kb.0, "두 이벤트는 동일 절대 시작");
        // 동률이면 id 비교로 결정된다 — 어느 방향이든 결정적.
        assert_ne!(ka.1, kb.1);
        let mut v = vec![ka, kb];
        v.sort();
        assert_eq!(v.len(), 2);
    }

    /// 비반복 이벤트의 단일 회차 전개.
    #[test]
    fn non_recurring_event_single_occurrence() {
        let tz = kst();
        let when = EventTime::from_wall_clock(
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(10, 0, 0).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(11, 0, 0).unwrap(),
            tz.clone(),
        )
        .unwrap();
        let ev = sample_event(when);
        assert!(!ev.is_recurring());

        let win = TimeRange::new(
            tz.resolve_wall_clock(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()),
            tz.resolve_wall_clock(NaiveDate::from_ymd_opt(2026, 10, 2).unwrap().and_hms_opt(0, 0, 0).unwrap()),
        )
        .unwrap();
        let occ = ev.occurrences(&win, &tz);
        assert_eq!(occ.len(), 1);
        assert!(ev.overlaps_range(&win, &tz));

        let other = TimeRange::new(
            tz.resolve_wall_clock(NaiveDate::from_ymd_opt(2026, 11, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()),
            tz.resolve_wall_clock(NaiveDate::from_ymd_opt(2026, 11, 2).unwrap().and_hms_opt(0, 0, 0).unwrap()),
        )
        .unwrap();
        assert!(!ev.overlaps_range(&other, &tz));
        assert!(ev.ends_before(other.start, &tz));
        assert!(ev.begins_after(other.start - Duration::days(60), &tz));
    }

    /// Event 전체 직렬화 roundtrip — EventTime 커스텀 serde 포함.
    #[test]
    fn event_serde_roundtrip() {
        let tz = kst();
        let when = EventTime::from_wall_clock(
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(10, 0, 0).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(11, 0, 0).unwrap(),
            tz.clone(),
        )
        .unwrap();
        let mut ev = sample_event(when);
        ev.attendees.push(crate::attendee::Attendee {
            email: "user@example.com".to_string(),
            name: Some("사용자".to_string()),
            status: ResponseStatus::Accepted,
            optional: false,
        });
        ev.reminders.push(crate::reminder::Reminder::BeforeStart { minutes: 10 });
        ev.color = Some(EventColor::Preset(3));
        ev.revision = Revision::ETag("\"v33\"".to_string());
        ev.source = SourceRef::new(
            ProviderKind::GoogleCalendar,
            AccountId::generate(),
            Some("evt-1".to_string()),
        );

        let json = serde_json::to_string(&ev).unwrap();
        let back: Event = serde_json::from_str(&json).unwrap();
        assert_eq!(ev, back);
    }

    #[test]
    fn event_color_hex_validation() {
        assert_eq!(EventColor::hex("#5AB98B"), Some(EventColor::Hex("#5AB98B".to_string())));
        assert_eq!(EventColor::hex("5AB98B"), Some(EventColor::Hex("#5AB98B".to_string())));
        assert_eq!(EventColor::hex("#12345"), None);
        assert_eq!(EventColor::hex("#12345G"), None);
    }

    /// 반복 이벤트의 occurrences 연결(§10.4 — 창 안 회차만, 규칙 정본).
    #[test]
    fn recurring_event_occurrences_route_through_rule() {
        let tz = kst();
        let when = EventTime::from_wall_clock(
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(9, 0, 0).unwrap(),
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(9, 30, 0).unwrap(),
            tz.clone(),
        )
        .unwrap();
        let mut ev = sample_event(when);
        ev.recurrence = Some(Recurrence::new(Frequency::Daily, 1).unwrap());
        assert!(ev.is_recurring());

        let win = TimeRange::new(
            tz.resolve_wall_clock(NaiveDate::from_ymd_opt(2026, 10, 1).unwrap().and_hms_opt(0, 0, 0).unwrap()),
            tz.resolve_wall_clock(NaiveDate::from_ymd_opt(2026, 10, 4).unwrap().and_hms_opt(0, 0, 0).unwrap()),
        )
        .unwrap();
        let occ = ev.occurrences(&win, &tz);
        assert_eq!(occ.len(), 3, "10-01, 10-02, 10-03");
        assert_eq!(occ[0].original_date, NaiveDate::from_ymd_opt(2026, 10, 1).unwrap());
        // 이벤트의 sort_key는 마스터 when 기준(첫 회차 시작).
        assert_eq!(ev.sort_key(&tz).0, occ[0].when.absolute_span(&tz).0);
    }
}
