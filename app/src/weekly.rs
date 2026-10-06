//! 주간보고 초안 — 그 주 일정(이슈별 묶음)·회의 결정·업무일지 메모·완료/남은 할 일·
//! 다음 주 일정을 마크다운으로 엮는다. 결과는 주간보고 노트(`NoteKind::Weekly`)에
//! 들어가 사람이 다듬는다. 원본(저장본) 기준 — 화면 마스킹은 적용하지 않는다.

use application::chrono::{Datelike, Duration};
use application::{AppCommand, CommandEffect, NaiveDate, Note, NoteKind, OccurrenceItem, Task};

use crate::context;
use crate::issues;

/// 보고서에 쓰는 일정 한 줄.
#[derive(Debug, Clone, PartialEq)]
pub struct WeekEvent {
    pub date: NaiveDate,
    /// "10:00–12:00" 또는 "종일".
    pub time: String,
    pub title: String,
    pub minutes: i64,
    /// 첫 이슈 번호(묶음 기준).
    pub issue: Option<String>,
}

/// 생성 입력(순수).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WeekInput {
    pub start: NaiveDate,
    pub events: Vec<WeekEvent>,
    pub next_events: Vec<WeekEvent>,
    pub notes: Vec<Note>,
    pub done_tasks: Vec<String>,
    pub open_tasks: Vec<String>,
}

fn dow(d: NaiveDate) -> &'static str {
    ["월", "화", "수", "목", "금", "토", "일"][d.weekday().num_days_from_monday() as usize]
}

/// 노트의 `## 제목` 아래 항목 줄(다음 `#` 머리 전까지, 빈 항목 제외).
pub fn section_items(body: &str, heading: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in body.lines() {
        let t = line.trim();
        if t.starts_with('#') {
            inside = t.trim_start_matches('#').trim() == heading;
            continue;
        }
        if !inside {
            continue;
        }
        let item = t.trim_start_matches(['-', '*']).trim();
        let item = item.strip_prefix("[ ]").or_else(|| item.strip_prefix("[x]")).or_else(|| item.strip_prefix("[X]")).unwrap_or(item).trim();
        if !item.is_empty() {
            out.push(item.to_string());
        }
    }
    out
}

/// 주간보고 마크다운(순수).
pub fn build(input: &WeekInput) -> String {
    let end = input.start + Duration::days(6);
    let week = input.start.iso_week().week();
    let mut s = format!(
        "# 주간보고 {} ~ {} (W{week:02})\n\n",
        input.start.format("%Y-%m-%d"),
        end.format("%m-%d")
    );
    // 이슈별 진행 — 등장 순서 유지.
    let mut order: Vec<Option<String>> = Vec::new();
    for e in &input.events {
        if !order.contains(&e.issue) {
            order.push(e.issue.clone());
        }
    }
    order.sort_by_key(|k| k.is_none()); // 이슈 없는 일정은 맨 뒤
    let meetings: Vec<&Note> = input.notes.iter().filter(|n| n.kind == NoteKind::Meeting).collect();
    s.push_str("## 이번 주 진행\n");
    if input.events.is_empty() {
        s.push_str("- (일정 없음)\n");
    }
    for key in &order {
        let group: Vec<&WeekEvent> = input.events.iter().filter(|e| &e.issue == key).collect();
        let mins: i64 = group.iter().map(|e| e.minutes).sum();
        let titles: Vec<String> = group.iter().map(|e| e.title.clone()).collect();
        let head = match key {
            Some(id) => format!("#{id} {}", issues::most_common(&titles).unwrap_or_default()),
            None => "기타 일정".to_string(),
        };
        let time = if mins > 0 { format!(" · {}", issues::hours_label(mins)) } else { String::new() };
        s.push_str(&format!("\n### {head} — {}건{time}\n", group.len()));
        for e in &group {
            s.push_str(&format!("- {} ({}) {} {}\n", e.date.format("%m/%d"), dow(e.date), e.time, e.title));
        }
        // 이 이슈를 언급한 회의 노트의 결정.
        if let Some(id) = key {
            for n in meetings.iter().filter(|n| issues::mentions(&n.body, id)) {
                for d in section_items(&n.body, "결정") {
                    s.push_str(&format!("  - 결정({}): {d}\n", n.date.format("%m/%d")));
                }
            }
        }
    }
    // 이슈와 무관한 회의 결정.
    let loose: Vec<(&Note, String)> = meetings
        .iter()
        .filter(|n| issues::extract_issues(&n.body).is_empty())
        .flat_map(|n| section_items(&n.body, "결정").into_iter().map(move |d| (*n, d)))
        .collect();
    if !loose.is_empty() {
        s.push_str("\n## 회의 결정\n");
        for (n, d) in loose {
            s.push_str(&format!("- {} ({}): {d}\n", n.title, n.date.format("%m/%d")));
        }
    }
    // 업무일지의 이슈·메모.
    let memos: Vec<(NaiveDate, String)> = input
        .notes
        .iter()
        .filter(|n| n.kind == NoteKind::Daily)
        .flat_map(|n| section_items(&n.body, "이슈 · 메모").into_iter().map(move |m| (n.date, m)))
        .collect();
    if !memos.is_empty() {
        s.push_str("\n## 이슈 · 메모\n");
        for (d, m) in memos {
            s.push_str(&format!("- {} {m}\n", d.format("%m/%d")));
        }
    }
    if !input.done_tasks.is_empty() {
        s.push_str("\n## 완료한 할 일\n");
        for t in &input.done_tasks {
            s.push_str(&format!("- [x] {t}\n"));
        }
    }
    s.push_str("\n## 다음 주\n");
    for t in &input.open_tasks {
        s.push_str(&format!("- [ ] {t}\n"));
    }
    for e in &input.next_events {
        s.push_str(&format!("- {} ({}) {} {}\n", e.date.format("%m/%d"), dow(e.date), e.time, e.title));
    }
    if input.open_tasks.is_empty() && input.next_events.is_empty() {
        s.push_str("- \n");
    }
    s
}

/// 다음 주 일정 줄 상한(보고서가 길어지지 않게).
const NEXT_WEEK_MAX: usize = 15;

fn to_week_event(item: &OccurrenceItem, tz: &application::TzName) -> WeekEvent {
    let all_day = item.event.is_all_day();
    let minutes = match &item.occurrence.when {
        application::EventTime::Timed { start, end, .. } => (*end - *start).num_minutes().max(0),
        _ => 0,
    };
    let hay = format!("{}\n{}", item.event.title, item.event.description.as_deref().unwrap_or(""));
    WeekEvent {
        date: crate::viewmodel::occurrence_dates(&item.occurrence, tz).first().copied().unwrap_or(item.occurrence.original_date),
        time: if all_day { "종일".into() } else { crate::viewmodel::agenda_time_label(item, tz) },
        title: item.event.title.clone(),
        minutes,
        issue: issues::extract_issues(&hay).into_iter().next().map(|r| r.id),
    }
}

/// 주 시작(월요일 기준 — 설정 weekMon=false면 일요일).
pub fn week_start(anchor: NaiveDate, week_mon: bool) -> NaiveDate {
    crate::viewmodel::week_start_on(anchor, week_mon)
}

/// 저장소에서 그 주(와 다음 주) 데이터를 모아 초안을 만든다.
pub fn generate(start: NaiveDate, calendars: &[application::Calendar]) -> String {
    let ctx = context::ctx();
    let tz = ctx.view_tz.clone();
    let at = |d: NaiveDate| tz.resolve_wall_clock(d.and_hms_opt(0, 0, 0).expect("자정"));
    let load = |a: NaiveDate, b: NaiveDate| -> Vec<OccurrenceItem> {
        match ctx.service.dispatch(AppCommand::LoadRange(application::DateRange { start: at(a), end: at(b) })) {
            Ok(CommandEffect::Range(r)) => crate::viewmodel::filter_visible_calendars(r.items, calendars),
            _ => Vec::new(),
        }
    };
    let next = start + Duration::days(7);
    let mut this_week = load(start, next);
    this_week.sort_by_key(|i| i.occurrence.when.wall_start());
    let mut next_week = load(next, next + Duration::days(7));
    next_week.sort_by_key(|i| i.occurrence.when.wall_start());
    let notes = match ctx.service.dispatch(AppCommand::ListNotes { start, end: next }) {
        Ok(CommandEffect::Notes(n)) => n.into_iter().filter(|n| n.kind != NoteKind::Weekly).collect(),
        _ => Vec::new(),
    };
    let tasks: Vec<Task> = match ctx.service.dispatch(AppCommand::ListTasks) {
        Ok(CommandEffect::Tasks(t)) => t,
        _ => Vec::new(),
    };
    let in_week = |d: NaiveDate| d >= start && d < next;
    let done_tasks = tasks
        .iter()
        .filter(|t| t.completed_at.is_some_and(|c| in_week(c.with_timezone(&tz.tz()).date_naive())))
        .map(|t| t.title.clone())
        .collect();
    let next_end = next + Duration::days(7);
    let open_tasks = tasks
        .iter()
        .filter(|t| t.status != domain::task::TaskStatus::Completed && t.due.is_some_and(|d| d < next_end))
        .map(|t| match t.due {
            Some(d) if d < next => format!("{} (마감 {} 지남/이번 주)", t.title, d.format("%m/%d")),
            Some(d) => format!("{} (마감 {})", t.title, d.format("%m/%d")),
            None => t.title.clone(),
        })
        .collect();
    build(&WeekInput {
        start,
        events: this_week.iter().map(|i| to_week_event(i, &tz)).collect(),
        next_events: next_week.iter().take(NEXT_WEEK_MAX).map(|i| to_week_event(i, &tz)).collect(),
        notes,
        done_tasks,
        open_tasks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, day).unwrap()
    }
    fn ev(day: u32, time: &str, title: &str, mins: i64, issue: Option<&str>) -> WeekEvent {
        WeekEvent { date: d(day), time: time.into(), title: title.into(), minutes: mins, issue: issue.map(str::to_string) }
    }

    #[test]
    fn section_items_reads_under_heading_only() {
        let body = "# 제목\n## 결정\n- A안 채택\n- [ ] \n* [x] 일정 확정\n\n## 할 일\n- [ ] 견적\n";
        assert_eq!(section_items(body, "결정"), vec!["A안 채택", "일정 확정"]);
        assert_eq!(section_items(body, "할 일"), vec!["견적"]);
        assert!(section_items(body, "없음").is_empty());
    }

    #[test]
    fn builds_groups_by_issue_with_decisions_and_next_week() {
        let now = application::chrono::Utc::now().fixed_offset();
        let meeting = Note::new(
            NoteKind::Meeting,
            d(29),
            Some(application::EventId::generate()),
            "교육 회의",
            "- 관련: https://pms.x/issues/1002\n## 결정\n- 자료 v2로 진행\n",
            now,
        );
        let loose = Note::new(NoteKind::Meeting, d(30), Some(application::EventId::generate()), "주간회의", "## 결정\n- 금요일 배포", now);
        let daily = Note::new(NoteKind::Daily, d(30), None, "", "## 이슈 · 메모\n- SSL 만료 임박\n- \n", now);
        let input = WeekInput {
            start: d(28),
            events: vec![
                ev(28, "10:00–12:00", "운영자 교육 자료 작성", 120, Some("1002")),
                ev(29, "점심", "점심", 0, None),
                ev(30, "14:00–15:30", "운영자 교육 자료 작성", 90, Some("1002")),
            ],
            next_events: vec![ev(5 + 0, "09:00–10:00", "주간회의", 60, None)],
            notes: vec![meeting, loose, daily],
            done_tasks: vec!["견적 회신".into()],
            open_tasks: vec!["SSL 갱신 (마감 10/02)".into()],
        };
        let out = build(&input);
        assert!(out.starts_with("# 주간보고 2026-09-28 ~ 10-04 (W40)\n"), "{out}");
        assert!(out.contains("### #1002 운영자 교육 자료 작성 — 2건 · 3.5시간\n- 09/28 (월) 10:00–12:00 운영자 교육 자료 작성\n- 09/30 (수) 14:00–15:30 운영자 교육 자료 작성\n  - 결정(09/29): 자료 v2로 진행\n"), "{out}");
        assert!(out.contains("### 기타 일정 — 1건\n"), "이슈 없는 일정은 뒤");
        assert!(out.find("#1002").unwrap() < out.find("기타 일정").unwrap());
        assert!(out.contains("## 회의 결정\n- 주간회의 (09/30): 금요일 배포\n"));
        assert!(out.contains("## 이슈 · 메모\n- 09/30 SSL 만료 임박\n"));
        assert!(out.contains("## 완료한 할 일\n- [x] 견적 회신\n"));
        assert!(out.contains("## 다음 주\n- [ ] SSL 갱신 (마감 10/02)\n- 09/05 (토) 09:00–10:00 주간회의\n"));
    }

    #[test]
    fn empty_week() {
        let out = build(&WeekInput { start: d(28), ..Default::default() });
        assert!(out.contains("## 이번 주 진행\n- (일정 없음)\n"));
        assert!(out.ends_with("## 다음 주\n- \n"));
    }
}
