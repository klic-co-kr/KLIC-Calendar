//! 시간 통계 usecase(계획 docs/plans/2026-09-09-time-insights) — 로컬
//! 저장소 재사용, 신규 쿼리 없음. Google Time Insights(Workspace 유료
//! 전용)의 무료·오프라인 대응.
//!
//! v1 집계 규칙(계획 판정):
//! - timed 이벤트만(종일 제외 — 시간 배분이 정의되지 않는다).
//! - 반복 일정은 원본 1회(회차 미전개) — 전개 통계는 후속 과제.
//! - 창 경계는 뷰 존 자정 기준 `now - days일 .. now`.

use domain::chrono::{DateTime, Duration, FixedOffset};
use domain::{Event, TzName};

/// 집계 리포트 — `CommandEffect::Insights` 페이로드.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeInsightsReport {
    /// 집계 기간(일).
    pub days: u32,
    /// timed 이벤트 수.
    pub timed_event_count: usize,
    /// 회의(이벤트) 총 시간(분).
    pub total_meeting_min: i64,
    /// 캘린더별 시간(분, 내림차순) — id 문자열.
    pub by_calendar: Vec<(String, i64)>,
    /// 상위 참석자(이름, 분, 분 내림차순 최대 5).
    pub top_attendees: Vec<(String, i64)>,
}

/// 이벤트 목록을 집계한다(순수). `now`는 뷰 존 현재 시각.
pub fn summarize(
    events: &[Event],
    days: u32,
    view_tz: &TzName,
    now: DateTime<FixedOffset>,
) -> TimeInsightsReport {
    // resolve_wall_clock은 무결(모호한 순간은 이른 쪽) — 판정 기록 참조.
    let window_start = view_tz.resolve_wall_clock(
        (now.with_timezone(&view_tz.tz()).date_naive() - Duration::days(days as i64))
            .and_hms_opt(0, 0, 0)
            .expect("자정은 유효"),
    );
    let mut total = 0i64;
    let mut count = 0usize;
    let mut per_calendar: std::collections::BTreeMap<String, i64> = Default::default();
    let mut per_attendee: std::collections::BTreeMap<String, i64> = Default::default();
    for event in events {
        let domain::EventTime::Timed { start, end, .. } = &event.when else {
            continue;
        };
        if *start < window_start || *start > now {
            continue;
        }
        let minutes = (*end - *start).num_minutes().max(0);
        total += minutes;
        count += 1;
        *per_calendar.entry(event.calendar_id.to_string()).or_insert(0) += minutes;
        for attendee in &event.attendees {
            // 이름 없는 참석자는 email로 표기(빈 키 방지).
            let who = attendee
                .name
                .clone()
                .unwrap_or_else(|| attendee.email.clone());
            *per_attendee.entry(who).or_insert(0) += minutes;
        }
    }
    let mut by_calendar: Vec<(String, i64)> = per_calendar.into_iter().collect();
    by_calendar.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut top_attendees: Vec<(String, i64)> = per_attendee.into_iter().collect();
    top_attendees.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    top_attendees.truncate(5);
    TimeInsightsReport { days, timed_event_count: count, total_meeting_min: total, by_calendar, top_attendees }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tz() -> TzName {
        TzName::new("Asia/Seoul").expect("고정 표시 존")
    }

    fn timed(day_off: i64, hour: u32, dur_min: i64, attendees: &[&str]) -> Event {
        let t = tz();
        let base = t.resolve_wall_clock(
            domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 8)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        );
        let date = (base + Duration::days(day_off)).date_naive();
        let start = t.resolve_wall_clock(date.and_hms_opt(hour, 0, 0).unwrap());
        let end = start + Duration::minutes(dur_min);
        let when = domain::EventTime::timed(start, end, t.clone()).expect("유효 시간 범위");
        let mut ev = Event::new(
            domain::EventId::generate(),
            domain::SourceRef::local(domain::AccountId::generate()),
            domain::CalendarId::generate(),
            "집계 대상",
            when,
        );
        ev.attendees = attendees
            .iter()
            .map(|n| domain::Attendee {
                email: format!("{n}@example.test"),
                name: Some(n.to_string()),
                status: domain::ResponseStatus::Accepted,
                optional: false,
            })
            .collect();
        ev
    }

    fn now() -> DateTime<FixedOffset> {
        tz().resolve_wall_clock(
            domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 9)
                .unwrap()
                .and_hms_opt(12, 0, 0)
                .unwrap(),
        )
    }

    #[test]
    fn summarize는_기간내_timed_시간을_합산한다() {
        let in_a = timed(0, 10, 60, &[]);
        let in_b = timed(-1, 14, 90, &[]);
        let out = timed(-30, 9, 45, &[]); // 30일 창 밖.
        let allday = {
            let mut e = timed(0, 8, 120, &[]);
            e.when = domain::EventTime::all_day(
                domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 9).unwrap(),
                domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            )
            .unwrap();
            e
        };
        let r = summarize(&[in_a, in_b, out, allday], 7, &tz(), now());
        assert_eq!(r.total_meeting_min, 150);
        assert_eq!(r.timed_event_count, 2);
    }

    #[test]
    fn summarize는_캘린더별로_묶고_참석자_상위를_뽑는다() {
        let a = timed(0, 10, 60, &["김", "이"]);
        let b = timed(0, 14, 90, &["김"]);
        // 캘린더 분리 — new로 각각 생성돼 id가 다르다.
        let r = summarize(&[a, b], 7, &tz(), now());
        assert_eq!(r.by_calendar.len(), 2);
        assert_eq!(r.by_calendar[0].1, 90, "분 내림차순");
        assert_eq!(r.top_attendees[0], ("김".to_string(), 150));
    }
}
