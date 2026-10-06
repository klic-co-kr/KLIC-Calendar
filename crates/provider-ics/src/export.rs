//! ICS 내보내기(RFC 5545) — 도메인 이벤트 → `.ics` 문자열(순수).
//!
//! GitHub 조사 2차(Obsidian Full Calendar Remastered "ICS Export"). 원본 규칙이
//! 정본이므로 반복 일정은 RRULE 1건 + EXDATE + 수정 회차 VEVENT(RECURRENCE-ID)로
//! 내보낸다. 시각은 `TZID=<IANA>`로 원본 존을 보존한다(Google·Apple·Outlook은
//! VTIMEZONE 없는 IANA TZID를 해석한다). 줄은 75옥텟에서 접는다(§3.1).

use domain::chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use domain::{Event, EventTime, Frequency, Recurrence, Reminder, Until};

/// 이벤트 목록 → VCALENDAR 문서.
pub fn export_calendar(events: &[Event], cal_name: &str) -> String {
    let mut out = Vec::new();
    out.push("BEGIN:VCALENDAR".to_string());
    out.push("VERSION:2.0".to_string());
    out.push("PRODID:-//acc0mplish//Calendar//KO".to_string());
    out.push("CALSCALE:GREGORIAN".to_string());
    out.push(format!("X-WR-CALNAME:{}", escape_text(cal_name)));
    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
    for e in events {
        write_event(&mut out, e, &stamp);
    }
    out.push("END:VCALENDAR".to_string());
    let mut s = String::new();
    for line in out {
        s.push_str(&fold(&line));
    }
    s
}

fn uid_of(e: &Event) -> String {
    e.source.remote_id.clone().unwrap_or_else(|| format!("{}@acc0mplish-calendar", e.id))
}

fn write_event(out: &mut Vec<String>, e: &Event, stamp: &str) {
    let uid = uid_of(e);
    out.push("BEGIN:VEVENT".into());
    out.push(format!("UID:{}", escape_text(&uid)));
    out.push(format!("DTSTAMP:{stamp}"));
    push_when(out, &e.when);
    out.push(format!("SUMMARY:{}", escape_text(&e.title)));
    if let Some(l) = &e.location {
        out.push(format!("LOCATION:{}", escape_text(&l.display_name)));
    }
    if let Some(d) = e.description.as_deref().filter(|d| !d.is_empty()) {
        out.push(format!("DESCRIPTION:{}", escape_text(d)));
    }
    if let Some(r) = e.recurrence.as_ref().filter(|r| r.lunar) {
        // 음력 반복은 RRULE로 표현 불가 — 향후 30회를 RDATE로 펼친다.
        for d in lunar_dates(&e.when, r) {
            out.push(format!("RDATE{}", instance_ref(&e.when, d)));
        }
    } else if let Some(r) = &e.recurrence {
        out.push(format!("RRULE:{}", rrule(r)));
        let mut ex: Vec<NaiveDate> = r.exdates.clone();
        ex.extend(r.overrides.iter().filter(|o| o.cancelled).map(|o| o.original_date));
        ex.sort();
        ex.dedup();
        for d in ex {
            out.push(format!("EXDATE{}", instance_ref(&e.when, d)));
        }
    }
    for rem in &e.reminders {
        if let Reminder::BeforeStart { minutes } = rem {
            out.push("BEGIN:VALARM".into());
            out.push("ACTION:DISPLAY".into());
            out.push(format!("DESCRIPTION:{}", escape_text(&e.title)));
            out.push(format!("TRIGGER:-PT{}M", minutes.max(&0)));
            out.push("END:VALARM".into());
        }
    }
    out.push("END:VEVENT".into());
    // 수정 회차 — 같은 UID + RECURRENCE-ID.
    if let Some(r) = &e.recurrence {
        for o in r.overrides.iter().filter(|o| !o.cancelled) {
            let Some(when) = &o.when else { continue };
            out.push("BEGIN:VEVENT".into());
            out.push(format!("UID:{}", escape_text(&uid)));
            out.push(format!("DTSTAMP:{stamp}"));
            out.push(format!("RECURRENCE-ID{}", instance_ref(&e.when, o.original_date)));
            push_when(out, when);
            out.push(format!("SUMMARY:{}", escape_text(&e.title)));
            out.push("END:VEVENT".into());
        }
    }
}

fn push_when(out: &mut Vec<String>, when: &EventTime) {
    match when {
        EventTime::AllDay { start, end_exclusive } => {
            out.push(format!("DTSTART;VALUE=DATE:{}", start.format("%Y%m%d")));
            out.push(format!("DTEND;VALUE=DATE:{}", end_exclusive.format("%Y%m%d")));
        }
        EventTime::Timed { start, end, tz } => {
            out.push(format!("DTSTART;TZID={}:{}", tz.as_str(), local(start, tz)));
            out.push(format!("DTEND;TZID={}:{}", tz.as_str(), local(end, tz)));
        }
    }
}

fn local(t: &DateTime<FixedOffset>, tz: &domain::TzName) -> String {
    t.with_timezone(&tz.tz()).format("%Y%m%dT%H%M%S").to_string()
}

/// 회차 참조(EXDATE·RECURRENCE-ID) — 마스터 시작 시각을 그 날짜에 얹는다.
fn instance_ref(master: &EventTime, date: NaiveDate) -> String {
    match master {
        EventTime::AllDay { .. } => format!(";VALUE=DATE:{}", date.format("%Y%m%d")),
        EventTime::Timed { start, tz, .. } => {
            let t = start.with_timezone(&tz.tz()).time();
            format!(";TZID={}:{}", tz.as_str(), date.and_time(t).format("%Y%m%dT%H%M%S"))
        }
    }
}

fn lunar_dates(first: &EventTime, r: &Recurrence) -> Vec<NaiveDate> {
    let start = match first {
        EventTime::AllDay { start, .. } => *start,
        EventTime::Timed { start, tz, .. } => start.with_timezone(&tz.tz()).date_naive(),
    };
    let Some(l) = domain::lunar::to_lunar(start) else { return Vec::new() };
    (1..=30)
        .filter_map(|k| domain::lunar::from_lunar_anniversary(l.year + k, l.month, l.day, l.leap))
        .filter(|d| match r.until {
            Some(Until::Date(u)) => *d <= u,
            Some(Until::DateTime(u)) => *d <= u.date_naive(),
            None => true,
        })
        .collect()
}

fn rrule(r: &Recurrence) -> String {
    let freq = match r.freq {
        Frequency::Daily => "DAILY",
        Frequency::Weekly => "WEEKLY",
        Frequency::Monthly => "MONTHLY",
        Frequency::Yearly => "YEARLY",
    };
    let mut parts = vec![format!("FREQ={freq}")];
    if r.interval > 1 {
        parts.push(format!("INTERVAL={}", r.interval));
    }
    if !r.by_day.is_empty() {
        let days: Vec<&str> = r
            .by_day
            .iter()
            .map(|w| ["MO", "TU", "WE", "TH", "FR", "SA", "SU"][w.num_days_from_monday() as usize])
            .collect();
        parts.push(format!("BYDAY={}", days.join(",")));
    }
    if !r.by_month_day.is_empty() {
        let d: Vec<String> = r.by_month_day.iter().map(u32::to_string).collect();
        parts.push(format!("BYMONTHDAY={}", d.join(",")));
    }
    if let Some(n) = r.count {
        parts.push(format!("COUNT={n}"));
    }
    match r.until {
        Some(Until::Date(d)) => parts.push(format!("UNTIL={}", d.format("%Y%m%d"))),
        Some(Until::DateTime(t)) => {
            parts.push(format!("UNTIL={}", t.with_timezone(&Utc).format("%Y%m%dT%H%M%SZ")))
        }
        None => {}
    }
    parts.join(";")
}

/// TEXT 이스케이프(§3.3.11): `\` `;` `,` 개행.
pub fn escape_text(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            ';' => o.push_str("\\;"),
            ',' => o.push_str("\\,"),
            '\n' => o.push_str("\\n"),
            '\r' => {}
            c => o.push(c),
        }
    }
    o
}

/// 75옥텟 접기 — UTF-8 문자 경계에서 자르고 CRLF + 공백으로 잇는다.
fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    let mut limit = 75;
    for c in line.chars() {
        let n = c.len_utf8();
        if count + n > limit {
            out.push_str("\r\n ");
            count = 0;
            limit = 74; // 선행 공백 1옥텟 포함 75
        }
        out.push(c);
        count += n;
    }
    out.push_str("\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalize::{collect_vevents, group_events, normalize_group, parse_vevent};
    use crate::parser::{parse_components, ParseStats};
    use domain::chrono::Weekday;
    use domain::{AccountId, CalendarId, EventId, Location, RecurrenceOverride, SourceRef, TzName};

    fn seoul() -> TzName {
        TzName::new("Asia/Seoul").unwrap()
    }
    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    fn timed(title: &str) -> Event {
        let when = EventTime::from_wall_clock(
            d(2026, 9, 16).and_hms_opt(10, 0, 0).unwrap(),
            d(2026, 9, 16).and_hms_opt(11, 30, 0).unwrap(),
            seoul(),
        )
        .unwrap();
        Event::new(EventId::generate(), SourceRef::local(AccountId::generate()), CalendarId::generate(), title, when)
    }

    fn reparse(ics: &str) -> Vec<Event> {
        let mut stats = ParseStats::default();
        let comps = parse_components(ics, &mut stats);
        let mut vevents = Vec::new();
        collect_vevents(&comps, &mut vevents);
        let parsed: Vec<_> = vevents.iter().filter_map(|c| parse_vevent(c, &seoul(), &mut stats)).collect();
        group_events(parsed, &mut stats)
            .iter()
            .filter_map(|g| normalize_group(g, AccountId::generate(), CalendarId::generate(), &seoul(), &mut stats))
            .collect()
    }

    #[test]
    fn roundtrip_timed_recurring_with_exceptions() {
        let mut e = timed("주간 회의; 기획, 리뷰");
        e.location = Some(Location::new("회의실 A"));
        e.description = Some("안건\n1. 예산".into());
        e.reminders = vec![Reminder::BeforeStart { minutes: 10 }];
        let mut r = Recurrence::new(Frequency::Weekly, 1).unwrap();
        r.by_day = vec![Weekday::Wed, Weekday::Fri];
        r.until = Some(Until::Date(d(2026, 12, 31)));
        r.exdates = vec![d(2026, 9, 23)];
        let moved = EventTime::from_wall_clock(
            d(2026, 9, 30).and_hms_opt(14, 0, 0).unwrap(),
            d(2026, 9, 30).and_hms_opt(15, 0, 0).unwrap(),
            seoul(),
        )
        .unwrap();
        r.overrides = vec![RecurrenceOverride::modified(d(2026, 9, 25), moved.clone())];
        e.recurrence = Some(r.clone());

        let ics = export_calendar(&[e.clone()], "내 캘린더");
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(ics.contains("DTSTART;TZID=Asia/Seoul:20260916T100000\r\n"));
        assert!(ics.contains("RRULE:FREQ=WEEKLY;BYDAY=WE,FR;UNTIL=20261231\r\n"));
        assert!(ics.contains("EXDATE;TZID=Asia/Seoul:20260923T100000\r\n"));
        assert!(ics.contains("RECURRENCE-ID;TZID=Asia/Seoul:20260925T100000\r\n"));
        assert!(ics.lines().all(|l| l.len() <= 75), "75옥텟 접기");

        let back = reparse(&ics);
        assert_eq!(back.len(), 1, "예외 VEVENT는 마스터에 흡수");
        let b = &back[0];
        assert_eq!(b.title, e.title);
        assert_eq!(b.when, e.when);
        assert_eq!(b.location, e.location);
        assert_eq!(b.description, e.description);
        let br = b.recurrence.as_ref().unwrap();
        assert_eq!((br.freq, &br.by_day, br.until, &br.exdates), (r.freq, &r.by_day, r.until, &r.exdates));
        assert_eq!(br.overrides, r.overrides);
        assert_eq!(b.reminders, e.reminders);
    }

    #[test]
    fn roundtrip_all_day_and_long_korean_title_folds() {
        let long = "가".repeat(60);
        let e = Event::new(
            EventId::generate(),
            SourceRef::local(AccountId::generate()),
            CalendarId::generate(),
            long.clone(),
            EventTime::all_day(d(2026, 9, 24), d(2026, 9, 27)).unwrap(),
        );
        let ics = export_calendar(&[e.clone()], "x");
        assert!(ics.contains("DTSTART;VALUE=DATE:20260924\r\n"));
        assert!(ics.contains("DTEND;VALUE=DATE:20260927\r\n"));
        assert!(ics.lines().all(|l| l.len() <= 75));
        let back = reparse(&ics);
        assert_eq!(back[0].title, long);
        assert_eq!(back[0].when, e.when);
    }

    #[test]
    fn lunar_yearly_exports_rdates() {
        let mut e = Event::new(
            EventId::generate(),
            SourceRef::local(AccountId::generate()),
            CalendarId::generate(),
            "할머니 생신",
            EventTime::all_day(d(2026, 9, 25), d(2026, 9, 26)).unwrap(),
        );
        let mut r = Recurrence::new(Frequency::Yearly, 1).unwrap();
        r.lunar = true;
        e.recurrence = Some(r);
        let ics = export_calendar(&[e], "x");
        assert!(!ics.contains("RRULE"));
        assert!(ics.contains("RDATE;VALUE=DATE:20270915\r\n"));
        assert!(ics.contains("RDATE;VALUE=DATE:20281003\r\n"));
        assert_eq!(ics.matches("RDATE").count(), 30);
    }

    #[test]
    fn escapes() {
        assert_eq!(escape_text("a;b,c\\d\ne"), "a\\;b\\,c\\\\d\\ne");
    }
}
