//! 카테고리 편집 모달 — 생성·수정·삭제 (v9 — 계획 2026-10-04).
//!
//! 열림 관리는 `ui.category_modal: Signal<Option<Option<CategoryId>>>`
//! (None=닫힘, Some(None)=신규, Some(Some(id))=편집)이며 이 컴포넌트는
//! `Some(..)`일 때만 렌더된다(calendar_list 카테고리 섹션의 if 게이트) —
//! 열림마다 다시 마운트되므로 로컬 폼 signal은 열림 시점 값으로 초기화된다.
//! 데이터 경로는 dispatch 경계만(§11.2): 저장 CreateCategory/UpdateCategory,
//! 삭제 DeleteCategory — 전부 `dispatch_write`(성공 errorbar 클리어 +
//! version bump, 실패 errorbar 승격 규약). 카테고리 쓰기의 목록 재조회는
//! `dispatch_write` 계약(dispatch_write_inner → `views::refresh_categories`,
//! Task 11)이 담당하고, 성공 시 모달을 닫는다.

#![allow(non_snake_case)]

use application::usecases::manage_categories::{CreateCategoryInput, UpdateCategoryInput};
use application::{AppCommand, CategoryId};
use dioxus::prelude::*;

use crate::icons::{CategoryIcon, CATEGORY_ICON_KEYS};
use crate::state::UiState;
use crate::views::dispatch_write;

use super::calendar_list::CALENDAR_PALETTE;

/// 신규 카테고리 초안 기본값 — 아이콘 tag·포인트 블루.
const DEFAULT_ICON: &str = "tag";
const DEFAULT_COLOR: &str = "#3B82F6";

/// 카테고리 편집 모달 — 이름(≤60)·아이콘 그리드·색 스와치, 편집이면 삭제.
pub fn CategoryModal() -> Element {
    let mut ui = use_context::<UiState>();
    // 이 컴포넌트는 모달이 열려 있을 때만 마운트되므로 flatten 해도
    // "닫힘(None)"과 "신규(Some(None))"이 충돌하지 않는다.
    let editing: Option<CategoryId> = (*ui.category_modal.read()).flatten();

    // 폼 상태 — 열림 시점 값으로 1회 초기화(이후 재렌더는 사용자 입력 유지).
    // 이름 input은 **비제어**(initial_value) — value 바인딩이 매 재렌더 DOM을
    // 덮어써 한글 IME 조합이 깨진다(note_org 태그 입력 선례, 2026-10-04).
    // 모달은 열림마다 리마운트되므로 initial_value 1회 설정으로 충분하다.
    let initial = match editing {
        Some(id) => ui
            .categories
            .read()
            .iter()
            .find(|c| c.id == id)
            .map(|c| (c.name.clone(), c.icon.clone(), c.color.clone()))
            .unwrap_or_else(|| {
                (String::new(), DEFAULT_ICON.to_string(), DEFAULT_COLOR.to_string())
            }),
        None => (String::new(), DEFAULT_ICON.to_string(), DEFAULT_COLOR.to_string()),
    };
    let mut name = use_signal(|| initial.0.clone());
    let mut icon = use_signal(|| initial.1.clone());
    let mut color = use_signal(|| initial.2.clone());
    // 삭제 2차 확인 — 첫 [삭제…] 눌림 후에만 확정 문구·[삭제]가 나온다.
    let mut confirm_del = use_signal(|| false);

    // 닫힘(언마운트) 시 입력 포커스 게이트 해제(event_editor 선례 — 포커스된
    // 입력이 DOM에서 사라지면 blur가 오지 않아 단축키가 계속 막히던 결함).
    use_drop(move || {
        ui.set_input_focused(false);
        ui.set_composing(false);
    });

    let icon_val = icon.read().clone();
    let color_val = color.read().clone();
    let confirming = *confirm_del.read();
    // 이 카테고리에 배정된 일정 수(로드 창 기준) — 삭제 확인 문구의 N.
    let assigned_n = editing
        .map(|id| {
            ui.items
                .read()
                .clone()
                .map(|r| r.items)
                .unwrap_or_default()
                .iter()
                .filter(|i| i.event.category_id == Some(id))
                .count()
        })
        .unwrap_or(0);

    // 저장 — 신규 Create, 편집 Update(전체 교체). 실패는 dispatch_write가
    // ui.error(errorbar)로 올리므로 모달은 닫지 않는다.
    let mut save = move |_: ()| {
        let n = name.read().trim().to_string();
        if n.is_empty() {
            return;
        }
        let (i, c) = (icon.read().clone(), color.read().clone());
        let ok = match editing {
            Some(id) => dispatch_write(
                &mut ui,
                AppCommand::UpdateCategory(UpdateCategoryInput { id, name: n, icon: i, color: c }),
            ),
            None => dispatch_write(
                &mut ui,
                AppCommand::CreateCategory(CreateCategoryInput { name: n, icon: i, color: c }),
            ),
        };
        if ok {
            // 목록 재조회는 dispatch_write 계약(views.rs dispatch_write_inner →
            // refresh_categories)이 담당 — 여기서 이중 조회하지 않는다.
            ui.category_modal.set(None);
        }
    };

    rsx! {
        div { class: "cat-modal-backdrop",
            div { class: "cat-modal", role: "dialog",
                "aria-label": if editing.is_some() { "카테고리 편집" } else { "카테고리 추가" },
                "data-testid": "cat-modal",
                div { class: "side-title", if editing.is_some() { "카테고리 편집" } else { "카테고리 추가" } }
                input {
                    class: "cal-add-input",
                    r#type: "text",
                    placeholder: "카테고리 이름",
                    maxlength: "60",
                    "data-testid": "cat-name-input",
                    autofocus: true,
                    initial_value: "{initial.0}",
                    onfocus: move |_| ui.set_input_focused(true),
                    onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                    oninput: move |e| name.set(e.value()),
                    onkeydown: move |e| {
                        // IME 조합 중 Enter(한글 등 확정 입력)는 저장하지 않는다
                        // — ai_panel 선례. 조합 상태는 위 set_composing 경로가
                        // 관리한다.
                        if e.key() == Key::Enter && !*ui.composing.read() {
                            save(());
                        }
                    },
                }
                // 아이콘 그리드 — 세트 전수(15종), 선택 셀에 테두리.
                div { class: "cat-icon-grid",
                    for (key, label) in CATEGORY_ICON_KEYS.iter() {
                        {
                            let k = key.to_string();
                            let on = icon_val == *key;
                            rsx! {
                                button {
                                    key: "{key}",
                                    class: if on { "cat-icon-cell sel" } else { "cat-icon-cell" },
                                    "data-testid": "cat-icon-{key}",
                                    title: "{label}",
                                    "aria-label": "{label}",
                                    "aria-pressed": "{on}",
                                    onclick: move |_| icon.set(k.clone()),
                                    { CategoryIcon(key, "#666", 18) }
                                }
                            }
                        }
                    }
                }
                // 색 스와치 — 캘린더 팔레트 재사용(calendar_list).
                div { class: "cal-palette cat-swatch",
                    for (hex, cname) in CALENDAR_PALETTE {
                        button {
                            key: "{hex}",
                            class: if color_val == hex { "cal-color active" } else { "cal-color" },
                            style: "background:{hex}",
                            title: "{cname}",
                            "aria-label": "{cname}",
                            onclick: move |_| color.set(hex.to_string()),
                        }
                    }
                }
                div { class: "cal-add-actions",
                    button { class: "btn", onclick: move |_| ui.category_modal.set(None), "취소" }
                    button {
                        class: "btn primary",
                        disabled: name.read().trim().is_empty(),
                        "data-testid": "cat-save",
                        onclick: move |_| save(()),
                        "저장"
                    }
                }
                // 삭제(편집만) — 2차 확인: 배정된 일정 N건의 배정이 풀린다.
                if editing.is_some() {
                    if confirming {
                        div { class: "cat-del-confirm", role: "alert",
                            "이 카테고리를 지우면 배정된 일정 {assigned_n}건의 배정이 풀립니다"
                            div { class: "cal-add-actions",
                                button { class: "btn", onclick: move |_| confirm_del.set(false), "취소" }
                                button {
                                    class: "btn danger",
                                    "data-testid": "cat-delete-confirm",
                                    onclick: move |_| {
                                        if let Some(id) = editing {
                                            if dispatch_write(&mut ui, AppCommand::DeleteCategory(id)) {
                                                // 목록 재조회는 dispatch_write 계약이 담당한다.
                                                // 필터에 남은 id 제거 — 지워진 카테고리로
                                                // 화면이 비는 것을 막는다.
                                                ui.category_filter.write().remove(&id);
                                                ui.category_modal.set(None);
                                            }
                                        }
                                    },
                                    "삭제"
                                }
                            }
                        }
                    } else {
                        button {
                            class: "cat-del",
                            "data-testid": "cat-delete",
                            onclick: move |_| confirm_del.set(true),
                            "삭제…"
                        }
                    }
                }
            }
        }
    }
}
