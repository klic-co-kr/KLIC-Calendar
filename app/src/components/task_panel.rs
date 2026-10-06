//! 할 일 패널 (PRD §9.0.2, §11 AppShell 하위, §17.1 Phase 5 B-II).
//!
//! 데이터 경로는 dispatch 경계만(§11.2): 마운트 시 ListTasks 1회 →
//! `ui.tasks` signal. quick-add Enter는 CreateTask(로컬 계정), 체크 토글은
//! CompleteTask/ReopenTask, 삭제는 DeleteTask — 성공 시 ListTasks로 목록만
//! 다시 읽는다. 목록 순서는 port 계약 그대로(미완료→완료, due asc) 소비한다
//! — 패널은 재정렬하지 않는다.

#![allow(non_snake_case)]

use application::{
    AccountId, AppCommand, CommandEffect, CreateTaskInput, ProviderKind, Task, TaskId,
};
use dioxus::prelude::*;

use crate::context;
use crate::state::UiState;
use crate::viewmodel;
use crate::views::dispatch_write;
// `TaskStatus`는 application 루트 재수출 목록에 없어 domain 경유로 가져온다
// (app은 domain 의존이 고정돼 있다 — viewmodel.rs 선례).
use domain::task::TaskStatus;

/// 로컬 계정 id 획득 — EnsureLocalCalendar는 Quiet effect라 계정 id를
/// 반환하지 않는다(B-I 리뷰 확정). ListCalendars 결과에서 provider==Local
/// 캘린더(`SourceRef::local` variant — domain source.rs:74)을 찾아 그
/// 소유 계정을 쓴다. 이래야 tasks의 계정 FK가 성립한다. 결과가 **빈
/// 목록**이면(부팅 시딩 경합 — B-II 리뷰 MEDIUM) EnsureLocalCalendar 1회
/// dispatch 후 재조회 1회로 복구한다 — 1회 한정, 무한 재시도 없음.
pub(crate) fn local_account_id() -> Option<AccountId> {
    let list = match context::ctx().service.dispatch(AppCommand::ListCalendars) {
        Ok(CommandEffect::Calendars(list)) => list,
        _ => return None,
    };
    let list = if list.is_empty() {
        let _ = context::ctx().service.dispatch(AppCommand::EnsureLocalCalendar);
        match context::ctx().service.dispatch(AppCommand::ListCalendars) {
            Ok(CommandEffect::Calendars(re)) => re,
            _ => Vec::new(),
        }
    } else {
        list
    };
    list.into_iter()
        .find(|c| c.source.provider == ProviderKind::Local)
        .map(|c| c.source.account_id)
}

/// ListTasks 재조회 — 쓰기 성공 직후의 패널 갱신 경로(보드·편집기도 쓴다).
pub(crate) fn reload_tasks(ui: &mut UiState) {
    match context::ctx().service.dispatch(AppCommand::ListTasks) {
        Ok(CommandEffect::Tasks(mut tasks)) => {
            viewmodel::sort_tasks(&mut tasks);
            ui.tasks.set(tasks)
        }
        Ok(_) => {}
        Err(e) => context::log(&format!("LIST_TASKS_ERR {e:?}")),
    }
}

/// 할 일 생성(패널·보드 공용) — 로컬 계정 확보 후 CreateTask, `doing`이면 곧바로
/// 진행 중 칸으로. 성공 시 목록 재조회.
pub(crate) fn create_task(ui: &mut UiState, title: &str, parent: Option<TaskId>, doing: bool) -> bool {
    let title = title.trim();
    if title.is_empty() {
        return false;
    }
    let Some(account_id) = local_account_id() else {
        context::log("TASK_CREATE_BLOCKED 로컬 계정 미확보 — 기본 캘린더 시딩 대기");
        ui.error.set(Some("기본 캘린더 초기화 대기 중입니다. 잠시 후 다시 시도해 주세요.".to_string()));
        return false;
    };
    let cmd = AppCommand::CreateTask(CreateTaskInput {
        account_id,
        title: title.to_string(),
        notes: None,
        due: None,
        tasklist: None,
        parent,
    });
    let created = match context::ctx().service.dispatch(cmd) {
        Ok(CommandEffect::TaskCreated(t)) => t,
        Ok(_) => return false,
        Err(e) => {
            context::log(&format!("TASK_CREATE_ERR {e:?}"));
            ui.error.set(Some(format!("{e:?}")));
            return false;
        }
    };
    if doing {
        let mut t = created;
        t.in_progress = true;
        let _ = dispatch_write(ui, AppCommand::UpdateTask(application::UpdateTaskInput { task: t }));
    }
    reload_tasks(ui);
    true
}

/// 할 일 패널 — Sidebar 하단(AppShell §11).
pub fn TaskPanel() -> Element {
    let mut ui = use_context::<UiState>();

    // 마운트 1회 — ListTasks + 로컬 계정 확보. use_effect는 읽은 signal
    // 추적 재실행 모델(0.6)이라 `fetched` 가드로 재발행을 막는다.
    let mut account: Signal<Option<AccountId>> = use_signal(|| None);
    let mut fetched = use_signal(|| false);
    use_effect(move || {
        if *fetched.read() {
            return;
        }
        fetched.set(true);
        match context::ctx().service.dispatch(AppCommand::ListTasks) {
            Ok(CommandEffect::Tasks(mut tasks)) => {
            viewmodel::sort_tasks(&mut tasks);
            ui.tasks.set(tasks)
        }
            Ok(_) => {}
            Err(e) => context::log(&format!("LIST_TASKS_ERR {e:?}")),
        }
        account.set(local_account_id());
    });

    let mut text = use_signal(|| String::new());
    // 하위 할 일 입력이 열린 상위(한 번에 하나).
    let sub_for: Signal<Option<TaskId>> = use_signal(|| None);
    // 인라인 제목 편집 대상(호버 ✎) — 1행만 편집, 패널 전체 공유.
    let editing: Signal<Option<TaskId>> = use_signal(|| None);
    let tasks = ui.tasks.read().clone();
    let count = tasks.len();
    let empty = tasks.is_empty();
    let text_value = text.read().clone();
    let today = viewmodel::today(&context::ctx().view_tz);
    let overdue = viewmodel::overdue_tasks(&tasks, today);
    let overdue_n = overdue.len();

    rsx! {
        div { class: "taskpanel",
            div { class: "side-title", "할 일 ({count})" }
            input {
                class: "task-add",
                onfocus: move |_| ui.set_input_focused(true),
                onblur: move |_| ui.set_input_focused(false),
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                placeholder: "할 일 추가 · Enter",
                value: "{text_value}",
                oninput: move |e| text.set(e.value()),
                onkeydown: move |e| {
                    if e.key() != Key::Enter {
                        return;
                    }
                    let title = text.read().clone();
                    if create_task(&mut ui, &title, None, false) {
                        text.set(String::new());
                    }
                },
            }
            if overdue_n > 0 {
                // 미완료 이월(Deskcal) — 지난 마감을 오늘로 한 번에.
                div { class: "task-rollover", "data-testid": "task-rollover",
                    span { "지난 할 일 {overdue_n}개" }
                    button { class: "task-rollover-btn",
                        onclick: move |_| {
                            let mut ok = true;
                            for mut t in overdue.clone() {
                                t.due = Some(today);
                                ok &= dispatch_write(&mut ui, AppCommand::UpdateTask(application::UpdateTaskInput { task: t }));
                            }
                            reload_tasks(&mut ui);
                            if ok {
                                ui.notice.set(Some(format!("지난 할 일 {overdue_n}개를 오늘로 옮겼습니다.")));
                            }
                        },
                        "오늘로 옮기기"
                    }
                }
            }
            if empty {
                div { class: "task-empty", "할 일이 없습니다." }
            }
            for (task, child) in viewmodel::task_tree(&tasks) {
                TaskRow { key: "{task.id}", task: task.clone(), child, sub_for, editing }
                if !child && *sub_for.read() == Some(task.id) {
                    SubTaskInput { key: "sub-{task.id}", parent: task.id, sub_for }
                }
            }
        }
    }
}

/// 사이드바 하위 할 일 입력 — 상위 행 바로 아래. 포커스를 가진 채 사라지면(상위 삭제)
/// blur가 오지 않으므로 언마운트 때 전역 입력 표식을 되돌린다.
#[component]
fn SubTaskInput(parent: TaskId, sub_for: Signal<Option<TaskId>>) -> Element {
    let mut ui = use_context::<UiState>();
    let mut sub_text = use_signal(String::new);
    let mut focused_here = use_signal(|| false);
    use_drop(move || {
        if *focused_here.peek() {
            ui.set_input_focused(false);
        }
    });
    let value = sub_text.read().clone();
    rsx! {
        input {
            class: "task-add task-sub-add",
            "data-testid": "task-sub-add",
            placeholder: "하위 할 일 · Enter (Esc 취소)",
            autofocus: true,
            value: "{value}",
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
                    sub_for.set(None);
                    return;
                }
                if e.key() != Key::Enter {
                    return;
                }
                let title = sub_text.read().clone();
                if create_task(&mut ui, &title, Some(parent), false) {
                    sub_text.set(String::new());
                    // 추가 후 입력창 닫기 — 더 넣으려면 + 버튼으로 다시 연다.
                    ui.set_input_focused(false);
                    sub_for.set(None);
                }
            },
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct TaskRowProps {
    task: Task,
    /// 하위 할 일 행(들여 쓰기, 하위 추가 버튼 없음).
    child: bool,
    sub_for: Signal<Option<TaskId>>,
    /// 인라인 제목 편집 대상 행 — 패널 소유(행끼리 공유, 1행만 편집).
    editing: Signal<Option<TaskId>>,
}

/// 할 일 행 — 체크 토글·삭제·하위 추가, 끌어서 시간 그리드(타임블로킹)나 월 칸(마감 이동)으로.
/// 네이티브 HTML 드래그(`draggable`)는 쓰지 않는다 — 웹뷰가 드래그를 가져가면 그리드의
/// mouseup이 오지 않는다. 대신 mousedown→`ui.task_drag`→그리드 mouseup.
fn TaskRow(props: TaskRowProps) -> Element {
    let mut ui = use_context::<UiState>();
    let TaskRowProps { task, child, mut sub_for, mut editing } = props;
    let id = task.id;
    let done = task.status == TaskStatus::Completed;
    let doing = task.in_progress && !done;
    let title = task.title.clone();
    let today = viewmodel::today(&context::ctx().view_tz);
    let (due, overdue) = task
        .due
        .map(|d| viewmodel::due_label(d, today, done))
        .unwrap_or_default();
    let blocking_on = ui
        .settings
        .read()
        .as_ref()
        .map_or(true, |v| v.blocking_enabled);
    let dragging = *use_memo(move || {
        matches!(&*ui.task_drag.read(), Some(crate::state::TaskDrag::Active { id: x, .. }) if *x == id)
    })
    .read();
    // 인라인 제목 편집 중인 행 — 편집 중에는 드래그 시작·버튼 숨김.
    let is_editing = *editing.read() == Some(id);
    // 훅은 무조건 실행(조건 분기 안 use_signal 금지) — 편집 아닌 행은 미사용.
    let mut edit_text = use_signal(String::new);
    let orig_title = title.clone();
    let drag_title = title.clone();
    let mut cls = String::from("task-row");
    if child {
        cls.push_str(" sub");
    }
    if blocking_on && !done {
        cls.push_str(" grab");
    }
    if dragging {
        cls.push_str(" dragging");
    }
    rsx! {
        div { class: "{cls}",
            "data-task": "{title}",
            title: if blocking_on && !done { "끌어서 주·일 보기 시간에 놓으면 일정으로, 월 칸에 놓으면 마감 이동" } else { "" },
            onmousedown: move |e| {
                if is_editing || !blocking_on || done {
                    return;
                }
                e.stop_propagation();
                ui.task_drag.set(Some(crate::state::TaskDrag::Active {
                    id,
                    title: drag_title.clone(),
                    hover: None,
                }));
            },
            input {
                r#type: "checkbox",
                checked: done,
                title: if done { "완료 해제" } else { "완료" },
                onmousedown: move |e| e.stop_propagation(),
                onchange: move |_| {
                    let cmd = if done {
                        AppCommand::ReopenTask(id)
                    } else {
                        AppCommand::CompleteTask(id)
                    };
                    if dispatch_write(&mut ui, cmd) {
                        reload_tasks(&mut ui);
                    }
                },
            }
            if is_editing {
                // 제목 인라인 편집 — 비제어 input(CJK 조합 보호, category_modal
                // 선례). Enter=저장(제목만 교체), Esc/blur=취소. 입력값은
                // oninput→시그널(키보드 이벤트엔 값이 없다). edit_text·orig_title는
                // 컴포넌트 상단(훅 규칙).
                input {
                    class: "task-edit-input",
                    r#type: "text",
                    initial_value: "{title}",
                    autofocus: true,
                    "data-testid": "task-edit-input",
                    onfocus: move |_| ui.set_input_focused(true),
                    onblur: move |_| {
                        ui.set_input_focused(false);
                        ui.set_composing(false);
                        editing.set(None);
                    },
                    oninput: move |e| edit_text.set(e.value()),
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                    onmousedown: move |e| e.stop_propagation(),
                    onkeydown: move |e| {
                        if e.is_composing() {
                            return;
                        }
                        match e.key() {
                            Key::Enter => {
                                let new_title = edit_text.read().trim().to_string();
                                if new_title.is_empty() || new_title == orig_title {
                                    editing.set(None);
                                    return;
                                }
                                let mut updated = task.clone();
                                updated.title = new_title;
                                if dispatch_write(
                                    &mut ui,
                                    AppCommand::UpdateTask(application::UpdateTaskInput {
                                        task: updated,
                                    }),
                                ) {
                                    reload_tasks(&mut ui);
                                }
                                editing.set(None);
                            }
                            Key::Escape => editing.set(None),
                            _ => {}
                        }
                    },
                }
            } else {
                span { class: if done { "task-title done" } else { "task-title" }, "{title}" }
            }
            if doing {
                span { class: "task-doing", role: "img", title: "진행 중", "aria-label": "진행 중" }
            }
            if !due.is_empty() {
                span { class: if overdue { "task-due overdue" } else { "task-due" }, "{due}" }
            }
            if !is_editing && !child && !done {
                button {
                    class: "task-subbtn",
                    "data-testid": "task-sub-btn",
                    title: "하위 할 일 추가",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |_| {
                        let open = *sub_for.peek() == Some(id);
                        sub_for.set(if open { None } else { Some(id) });
                    },
                    "+"
                }
            }
            if !is_editing {
                button {
                    class: "task-subbtn",
                    "data-testid": "task-edit-btn",
                    title: "할 일 수정",
                    "aria-label": "할 일 수정",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |_| editing.set(Some(id)),
                    "✎"
                }
                button {
                    class: "task-del",
                    title: if child { "삭제" } else { "삭제(하위 포함)" },
                    onmousedown: move |e| e.stop_propagation(),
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
}
