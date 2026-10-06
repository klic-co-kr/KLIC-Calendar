//! 할 일 보드(칸반 3칸: 할 일 · 진행 중 · 완료).
//!
//! 정본은 `Task.status`(완료)와 `Task.in_progress`(진행 중) — 칸 이동은
//! [`viewmodel::board_move_commands`]가 만든 명령만 보낸다. 카드는 상위 할 일,
//! 하위 할 일(한 단계)은 카드 안 체크 목록이다. 끌기는 마우스 이벤트로 한다
//! (네이티브 HTML 드래그는 웹뷰가 가져가 mouseup이 오지 않는다). 키보드는 카드의
//! ◀ ▶ 버튼으로 같은 이동을 한다.

#![allow(non_snake_case)]

use application::{AppCommand, TaskId};
use dioxus::prelude::*;
use domain::task::TaskStatus;

use crate::components::task_panel::{create_task, reload_tasks};
use crate::context;
use crate::state::UiState;
use crate::viewmodel::{self, BoardCard, BoardCol};
use crate::views::dispatch_write;

/// 칸 이동 실행 — 명령을 차례로 보내고 목록을 다시 읽는다.
fn move_to(ui: &mut UiState, id: TaskId, to: BoardCol) {
    let Some(task) = ui.tasks.peek().iter().find(|t| t.id == id).cloned() else { return };
    let cmds = viewmodel::board_move_commands(&task, to);
    if cmds.is_empty() {
        return;
    }
    for cmd in cmds {
        if !dispatch_write(ui, cmd) {
            break;
        }
    }
    reload_tasks(ui);
}

pub fn TaskBoard() -> Element {
    let mut ui = use_context::<UiState>();
    // 보드 안 끌기 상태 — 붙잡은 카드와 지금 위에 있는 칸.
    let mut drag: Signal<Option<TaskId>> = use_signal(|| None);
    let mut over: Signal<Option<BoardCol>> = use_signal(|| None);
    // 첫 진입에 목록이 비어 있으면 한 번 읽는다(사이드바를 접은 채 들어온 경우).
    let mut fetched = use_signal(|| false);
    use_effect(move || {
        if *fetched.read() {
            return;
        }
        fetched.set(true);
        if ui.tasks.peek().is_empty() {
            reload_tasks(&mut ui);
        }
    });
    let tasks = ui.tasks.read().clone();
    let cols = viewmodel::board_columns(&tasks);
    let today = viewmodel::today(&context::ctx().view_tz);
    let dragging = drag.read().is_some();

    rsx! {
        div {
            class: if dragging { "board dragging-on" } else { "board" },
            "data-testid": "task-board",
            onmouseup: move |_| {
                drag.set(None);
                over.set(None);
            },
            onmouseleave: move |_| {
                drag.set(None);
                over.set(None);
            },
            for (ci, (col, cards)) in BoardCol::ALL.into_iter().zip(cols).enumerate() {
                BoardColumn { key: "{col.id()}", col, ci, cards, drag, over, today }
            }
        }
    }
}

#[component]
fn BoardColumn(
    col: BoardCol,
    ci: usize,
    cards: Vec<BoardCard>,
    drag: Signal<Option<TaskId>>,
    over: Signal<Option<BoardCol>>,
    today: application::chrono::NaiveDate,
) -> Element {
    let mut ui = use_context::<UiState>();
    let mut text = use_signal(String::new);
    let mut focused_here = use_signal(|| false);
    use_drop(move || {
        if *focused_here.peek() {
            ui.set_input_focused(false);
        }
    });
    let n = cards.len();
    let hot = drag.read().is_some() && *over.read() == Some(col);
    let text_value = text.read().clone();
    let empty_hint = match col {
        BoardCol::Todo => "새 할 일을 적어 보세요",
        BoardCol::Doing => "지금 하는 일을 이리로 끌어 놓으세요",
        BoardCol::Done => "끝낸 일을 이리로 끌어 놓으세요",
    };
    rsx! {
        section {
            class: if hot { "board-col drop-on" } else { "board-col" },
            "data-col": "{col.id()}",
            style: "--i:{ci}",
            "aria-label": "{col.label()} {n}개",
            onmouseenter: move |_| {
                if drag.peek().is_some() {
                    over.set(Some(col));
                }
            },
            onmousemove: move |_| {
                if drag.peek().is_some() && *over.peek() != Some(col) {
                    over.set(Some(col));
                }
            },
            onmouseup: move |_| {
                if let Some(id) = *drag.peek() {
                    move_to(&mut ui, id, col);
                }
            },
            header { class: "board-col-head",
                span { class: "board-dot {col.id()}" }
                h2 { class: "board-col-title", "{col.label()}" }
                span { class: "board-count", "{n}" }
            }
            div { class: "board-cards",
                for (k, card) in cards.into_iter().enumerate() {
                    BoardCardView { key: "{card.task.id}", card, col, k, drag, today }
                }
                if n == 0 {
                    div { class: "board-empty", "{empty_hint}" }
                }
            }
            if col != BoardCol::Done {
                input {
                    class: "board-add",
                    "data-testid": "board-add-{col.id()}",
                    placeholder: "+ 추가 · Enter",
                    "aria-label": "{col.label()}에 할 일 추가",
                    value: "{text_value}",
                    onfocus: move |_| {
                        focused_here.set(true);
                        ui.set_input_focused(true)
                    },
                    onblur: move |_| {
                        focused_here.set(false);
                        ui.set_input_focused(false)
                    },
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                    oninput: move |e| text.set(e.value()),
                    onkeydown: move |e| {
                        if e.key() != Key::Enter {
                            return;
                        }
                        let title = text.read().clone();
                        if create_task(&mut ui, &title, None, col == BoardCol::Doing) {
                            text.set(String::new());
                        }
                    },
                }
            }
        }
    }
}

#[component]
fn BoardCardView(
    card: BoardCard,
    col: BoardCol,
    k: usize,
    drag: Signal<Option<TaskId>>,
    today: application::chrono::NaiveDate,
) -> Element {
    let mut ui = use_context::<UiState>();
    let mut sub_open = use_signal(|| false);
    let mut sub_text = use_signal(String::new);
    // 이 카드의 입력이 포커스를 가진 채 카드가 사라지면(삭제·칸 이동) blur가 오지 않아
    // 전역 단축키가 막힌 채로 남았다 — 언마운트 때 되돌린다.
    let mut focused_here = use_signal(|| false);
    use_drop(move || {
        if *focused_here.peek() {
            ui.set_input_focused(false);
        }
    });
    let BoardCard { task, subs, sub_done } = card;
    let id = task.id;
    let done = task.status == TaskStatus::Completed;
    let title = task.title.clone();
    let (due, overdue) = task.due.map(|d| viewmodel::due_label(d, today, done)).unwrap_or_default();
    let total = subs.len();
    let pct = if total == 0 { 0.0 } else { sub_done as f64 / total as f64 * 100.0 };
    let lifted = *drag.read() == Some(id);
    let ci = BoardCol::ALL.iter().position(|c| *c == col).unwrap_or(0);
    let prev = ci.checked_sub(1).map(|i| BoardCol::ALL[i]);
    let next = BoardCol::ALL.get(ci + 1).copied();
    let sub_value = sub_text.read().clone();
    let delay = (k.min(8) as f64) * 0.035;
    rsx! {
        article {
            class: if lifted { "bcard lifted" } else { "bcard" },
            "data-task": "{title}",
            style: "animation-delay:{delay:.3}s",
            onmousedown: move |_| drag.set(Some(id)),
            div { class: "bcard-top",
                input {
                    r#type: "checkbox",
                    class: "bcard-check",
                    checked: done,
                    "aria-label": if done { "완료 해제" } else { "완료" },
                    onmousedown: move |e| e.stop_propagation(),
                    onchange: move |_| {
                        let cmd = if done { AppCommand::ReopenTask(id) } else { AppCommand::CompleteTask(id) };
                        if dispatch_write(&mut ui, cmd) {
                            reload_tasks(&mut ui);
                        }
                    },
                }
                span { class: if done { "bcard-title done" } else { "bcard-title" }, "{title}" }
                button {
                    class: "bcard-del",
                    title: "삭제(하위 포함)",
                    "aria-label": "삭제",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |_| {
                        if dispatch_write(&mut ui, AppCommand::DeleteTask(id)) {
                            reload_tasks(&mut ui);
                        }
                    },
                    "✕"
                }
            }
            if !due.is_empty() || total > 0 {
                div { class: "bcard-meta",
                    if !due.is_empty() {
                        span { class: if overdue { "bcard-due overdue" } else { "bcard-due" }, "{due}" }
                    }
                    if total > 0 {
                        span { class: "bcard-progress", style: "--p:{pct:.0}%",
                            span { class: "bcard-bar" }
                            span { class: "bcard-frac", "{sub_done}/{total}" }
                        }
                    }
                }
            }
            if total > 0 {
                ul { class: "bcard-subs",
                    for sub in subs {
                        BoardSub { key: "{sub.id}", task: sub }
                    }
                }
            }
            if *sub_open.read() {
                input {
                    class: "board-add bcard-subinput",
                    "data-testid": "bcard-sub-input",
                    placeholder: "하위 할 일 · Enter (Esc 닫기)",
                    autofocus: true,
                    value: "{sub_value}",
                    onmousedown: move |e| e.stop_propagation(),
                    onfocus: move |_| {
                        focused_here.set(true);
                        ui.set_input_focused(true)
                    },
                    onblur: move |_| {
                        focused_here.set(false);
                        ui.set_input_focused(false)
                    },
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                    oninput: move |e| sub_text.set(e.value()),
                    onkeydown: move |e| {
                        if e.key() == Key::Escape {
                            sub_open.set(false);
                            return;
                        }
                        if e.key() != Key::Enter {
                            return;
                        }
                        let t = sub_text.read().clone();
                        if create_task(&mut ui, &t, Some(id), false) {
                            sub_text.set(String::new());
                            // 추가 후 입력창 닫기 — "+ 하위"로만 다시 연다.
                            focused_here.set(false);
                            ui.set_input_focused(false);
                            sub_open.set(false);
                        }
                    },
                }
            }
            div { class: "bcard-actions",
                if !done {
                    button {
                        class: "bcard-act",
                        "data-testid": "bcard-sub-btn",
                        onmousedown: move |e| e.stop_propagation(),
                        onclick: move |_| {
                            let open = *sub_open.peek();
                            sub_open.set(!open);
                        },
                        "+ 하위"
                    }
                }
                span { class: "bcard-spacer" }
                if let Some(p) = prev {
                    button {
                        class: "bcard-act bcard-move",
                        title: "{p.label()}(으)로",
                        "aria-label": "{p.label()} 칸으로 이동",
                        onmousedown: move |e| e.stop_propagation(),
                        onclick: move |_| move_to(&mut ui, id, p),
                        "◀"
                    }
                }
                if let Some(nx) = next {
                    button {
                        class: "bcard-act bcard-move",
                        title: "{nx.label()}(으)로",
                        "aria-label": "{nx.label()} 칸으로 이동",
                        onmousedown: move |e| e.stop_propagation(),
                        onclick: move |_| move_to(&mut ui, id, nx),
                        "▶"
                    }
                }
            }
        }
    }
}

/// 카드 안 하위 할 일 한 줄 — 체크·삭제.
#[component]
fn BoardSub(task: application::Task) -> Element {
    let mut ui = use_context::<UiState>();
    let id = task.id;
    let done = task.status == TaskStatus::Completed;
    let title = task.title.clone();
    rsx! {
        li { class: "bcard-sub",
            onmousedown: move |e| e.stop_propagation(),
            input {
                r#type: "checkbox",
                checked: done,
                "aria-label": "{title} 완료",
                onchange: move |_| {
                    let cmd = if done { AppCommand::ReopenTask(id) } else { AppCommand::CompleteTask(id) };
                    if dispatch_write(&mut ui, cmd) {
                        reload_tasks(&mut ui);
                    }
                },
            }
            span { class: if done { "bcard-subtitle done" } else { "bcard-subtitle" }, "{title}" }
            button {
                class: "bcard-subdel",
                "aria-label": "{title} 삭제",
                onclick: move |_| {
                    if dispatch_write(&mut ui, AppCommand::DeleteTask(id)) {
                        reload_tasks(&mut ui);
                    }
                },
                "✕"
            }
        }
    }
}
