//! 이슈 허브 패널 — 이슈 번호에 걸린 일정·노트·할 일을 시간순으로(모달),
//! 그리고 메모·노트 안의 이슈 번호를 허브로 여는 칩.

#![allow(non_snake_case)]

use application::{NaiveDate, NoteKind};
use dioxus::prelude::*;

use crate::issues::{self, IssueRef};
use crate::notes::NoteTarget;
use crate::state::UiState;

/// 허브 타임라인 한 줄.
#[derive(Clone, PartialEq)]
enum Row {
    Event { date: NaiveDate, time: String, title: String, color: String, item: application::OccurrenceItem },
    Note { date: NaiveDate, label: String, line: String, target: NoteTarget },
    Task { title: String, done: bool, due: Option<NaiveDate> },
}

#[derive(Props, Clone, PartialEq)]
pub struct IssueHubPanelProps {
    issue: IssueRef,
}

pub fn IssueHubPanel(p: IssueHubPanelProps) -> Element {
    let mut ui = use_context::<UiState>();
    let issue = p.issue;
    let hub = use_hook(move || issues::gather(&issue));
    let tz = crate::context::ctx().view_tz.clone();
    let cals = ui.calendars.read().clone();
    let pcfg = crate::privacy::load();

    let mut rows: Vec<(NaiveDate, u8, Row)> = Vec::new();
    for it in &hub.events {
        let date = crate::viewmodel::occurrence_dates(&it.occurrence, &tz).first().copied().unwrap_or(it.occurrence.original_date);
        let time = if it.event.is_all_day() { "종일".into() } else { crate::viewmodel::agenda_time_label(it, &tz) };
        let title = if it.event.is_recurring() { format!("{} (반복)", it.event.title) } else { it.event.title.clone() };
        rows.push((date, 0, Row::Event { date, time, title, color: crate::viewmodel::event_color(&it.event, &cals), item: it.clone() }));
    }
    for n in &hub.notes {
        let label = match n.kind {
            NoteKind::Daily => "업무일지".to_string(),
            NoteKind::Weekly => "주간보고".to_string(),
            NoteKind::Meeting => format!("회의 노트 · {}", crate::privacy::mask_text(&n.title, &pcfg)),
            NoteKind::Memo => format!("메모 · {}", crate::privacy::mask_text(&n.title, &pcfg)),
        };
        let line = n
            .body
            .lines()
            .map(str::trim)
            .find(|l| issues::mentions(l, &hub.issue.id))
            .unwrap_or("")
            .to_string();
        let target = crate::notes::NoteTarget::from_note(n);
        rows.push((n.date, 1, Row::Note { date: n.date, label, line: crate::privacy::mask_text(&line, &pcfg), target }));
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let task_rows: Vec<Row> = hub
        .tasks
        .iter()
        .map(|t| Row::Task { title: crate::privacy::mask_text(&t.title, &pcfg), done: t.status == domain::task::TaskStatus::Completed, due: t.due })
        .collect();
    let done = hub.tasks.iter().filter(|t| t.status == domain::task::TaskStatus::Completed).count();
    let mut stats = vec![format!("일정 {}건", hub.events.len())];
    if hub.minutes > 0 {
        stats.push(issues::hours_label(hub.minutes));
    }
    if !hub.notes.is_empty() {
        stats.push(format!("노트 {}", hub.notes.len()));
    }
    if !hub.tasks.is_empty() {
        stats.push(format!("할 일 {done}/{} 완료", hub.tasks.len()));
    }
    if let Some((a, b)) = issues::span(&hub) {
        stats.push(if a == b { a.format("%Y-%m-%d").to_string() } else { format!("{} ~ {}", a.format("%Y-%m-%d"), b.format("%m-%d")) });
    }
    let stats = stats.join(" · ");
    let label = hub.issue.label();
    let title = hub.title.clone();
    let url = hub.issue.url.clone();
    let empty = rows.is_empty() && task_rows.is_empty();

    rsx! {
        div { class: "modal-overlay", onclick: move |_| ui.issue.set(None),
            div { class: "help notepanel issuehub", role: "dialog", "aria-label": "이슈 {label}", "data-testid": "issue-hub",
                onclick: move |e| e.stop_propagation(),
                div { class: "settings-head",
                    div { class: "np-headtext",
                        span { class: "settings-title", "🔗 이슈 {label} {title}" }
                        span { class: "set-hint", "{stats}" }
                    }
                    if let Some(u) = url {
                        button { class: "btn", title: "{u}", "data-testid": "issue-open-link",
                            onclick: move |_| {
                                if let Err(e) = crate::external::open_url(&u) {
                                    ui.error.set(Some(format!("링크 열기 실패: {e}")));
                                }
                            },
                            "PMS 열기" }
                    }
                    button { class: "settings-close", title: "닫기 (Esc)", "aria-label": "닫기", onclick: move |_| ui.issue.set(None), "✕" }
                }
                div { class: "ih-body",
                    if empty {
                        div { class: "set-empty", strong { "이 이슈를 언급한 일정·노트·할 일이 없습니다" } }
                    }
                    if !task_rows.is_empty() {
                        div { class: "ih-section", "할 일" }
                        for (i, r) in task_rows.into_iter().enumerate() {
                            if let Row::Task { title, done, due } = r {
                                div { key: "t-{i}", class: if done { "ih-row done" } else { "ih-row" },
                                    span { class: "ih-icon", if done { "☑" } else { "☐" } }
                                    span { class: "ih-title", "{title}" }
                                    if let Some(d) = due {
                                        span { class: "ih-meta", "마감 {d.format(\"%m/%d\")}" }
                                    }
                                }
                            }
                        }
                    }
                    if !rows.is_empty() {
                        div { class: "ih-section", "타임라인" }
                    }
                    for (i, (_, _, r)) in rows.into_iter().enumerate() {
                        match r {
                            Row::Event { date, time, title, color, item } => rsx! {
                                div { key: "e-{i}", class: "ih-row clickable", style: "--ev:{color}", "data-testid": "issue-row-event",
                                    onclick: move |_| {
                                        ui.issue.set(None);
                                        crate::views::open_event(&mut ui, &item);
                                    },
                                    span { class: "ih-date", "{date.format(\"%m/%d\")}" }
                                    span { class: "ih-dot" }
                                    span { class: "ih-meta", "{time}" }
                                    span { class: "ih-title", "{title}" }
                                }
                            },
                            Row::Note { date, label, line, target } => rsx! {
                                div { key: "n-{i}", class: "ih-row clickable", "data-testid": "issue-row-note",
                                    // 단일 진입점 — 모달 문서 등록은 open_target이(open 전에) 한다.
                                    onclick: move |_| crate::notes::open_target(&mut ui, target.clone()),
                                    span { class: "ih-date", "{date.format(\"%m/%d\")}" }
                                    span { class: "ih-icon", "📝" }
                                    span { class: "ih-title", "{label}" }
                                    if !line.is_empty() {
                                        span { class: "ih-meta ih-line", "{line}" }
                                    }
                                }
                            },
                            Row::Task { .. } => rsx! {},
                        }
                    }
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
pub struct IssueChipsProps {
    text: String,
}

/// 텍스트 안 이슈 번호 칩 — 누르면 허브.
pub fn IssueChips(p: IssueChipsProps) -> Element {
    let mut ui = use_context::<UiState>();
    let refs = issues::extract_issues(&p.text);
    rsx! {
        if !refs.is_empty() {
            div { class: "issue-chips", "data-testid": "issue-chips",
                span { class: "set-hint", "이슈" }
                for r in refs {
                    button { key: "{r.id}", class: "issue-chip", r#type: "button",
                        title: "이슈 #{r.id} — 관련 일정·노트·할 일 모아 보기",
                        onclick: move |e| {
                            e.stop_propagation();
                            ui.issue.set(Some(r.clone()));
                        },
                        "#{r.id}" }
                }
            }
        }
    }
}
