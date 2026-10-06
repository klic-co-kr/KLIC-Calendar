//! ICS 파일 가져오기(calcurse "import iCalendar") — 문서 → 로컬 이벤트(순수).
//!
//! 구독 동기화와 같은 파서·정규화 경로를 쓰되 출처를 **로컬**로 바꾼다:
//! 가져온 일정은 사용자 소유 사본이며 원본 파일과 동기화하지 않는다.
//! 원본 UID는 버린다(로컬 이벤트는 remote_id 금지 — §8.1).

use domain::{AccountId, CalendarId, Event, SourceRef, TzName};

use crate::normalize::{collect_vevents, group_events, normalize_group, parse_vevent};
use crate::parser::{parse_components, ParseStats};

/// 가져오기 결과.
#[derive(Debug)]
pub struct ImportResult {
    pub events: Vec<Event>,
    /// 해석하지 못해 버린 항목 수(시작 없음·규칙 불가 등).
    pub skipped: usize,
}

/// `.ics` 텍스트 → 로컬 계정·캘린더 소속 이벤트.
pub fn import_calendar(text: &str, account_id: AccountId, calendar_id: CalendarId, tz: &TzName) -> ImportResult {
    let mut stats = ParseStats::default();
    let roots = parse_components(text, &mut stats);
    let mut comps = Vec::new();
    collect_vevents(&roots, &mut comps);
    let total = comps.len();
    let parsed: Vec<_> = comps.iter().filter_map(|c| parse_vevent(c, tz, &mut stats)).collect();
    let groups = group_events(parsed, &mut stats);
    let n_groups = groups.len();
    let events: Vec<Event> = groups
        .iter()
        .filter_map(|g| normalize_group(g, account_id, calendar_id, tz, &mut stats))
        .map(|mut e| {
            e.source = SourceRef::local(account_id);
            e.revision = domain::Revision::Unversioned;
            e
        })
        .collect();
    // 예외 VEVENT는 마스터에 흡수되므로 "버림" = 그룹 중 정규화 실패 + 파싱 실패.
    let exceptions: usize = groups.iter().map(|g| g.exceptions.len()).sum();
    let skipped = (total - exceptions).saturating_sub(n_groups) + (n_groups - events.len());
    ImportResult { events, skipped }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::ProviderKind;

    #[test]
    fn imports_as_local_events() {
        let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:naver-1\r\nDTSTART;TZID=Asia/Seoul:20261016T140000\r\nDTEND;TZID=Asia/Seoul:20261016T150000\r\nSUMMARY:네이버에서 온 회의\r\nDESCRIPTION:메모\\n둘째 줄\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:bad\r\nSUMMARY:시작 없음\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:bd\r\nDTSTART;VALUE=DATE:20261020\r\nRRULE:FREQ=YEARLY\r\nSUMMARY:생일\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let acct = AccountId::generate();
        let cal = CalendarId::generate();
        let r = import_calendar(ics, acct, cal, &TzName::new("Asia/Seoul").unwrap());
        assert_eq!(r.events.len(), 2);
        assert_eq!(r.skipped, 1);
        let m = &r.events[0];
        assert_eq!(m.title, "네이버에서 온 회의");
        assert_eq!(m.description.as_deref(), Some("메모\n둘째 줄"));
        assert_eq!(m.source.provider, ProviderKind::Local);
        assert_eq!(m.source.remote_id, None);
        assert_eq!(m.calendar_id, cal);
        assert!(r.events[1].recurrence.is_some());
    }
}
