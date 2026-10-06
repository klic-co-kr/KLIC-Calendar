//! 월 그리드 드래그 상태머신 (PRD §17.1 Phase 5 B5 — §3.3 "기존→변경").
//!
//! DOM 이벤트(onmousedown/onmouseenter/onmouseup/ondblclick)와
//! `ui.drag: Signal<Option<DragState>>`로 운용한다:
//! - 칩 mousedown → [`DragState::ChipDrag`] — 셀 hover로 드롭 후보를 따라가고,
//!   다른 날 드롭(mouseup) 시 확인 다이얼로그([`DragState::ChipDropConfirm`])
//!   → 확정 시 `UpdateEvent`(`viewmodel::shift_event_time`), 취소 시 원본 유지.
//! - 빈 셀 mousedown → [`DragState::RangeSelect`] — 날짜 범위 드래그, 드롭 시
//!   [`EventDraft`] 프리필로 에디터를 연다(B-II `ui.editor` 경로 재사용).
//! - 더블클릭 → 해당 날짜 생성 프리필 에디터.
//! - 그리드 밖(오버레이·사이드바 등) 릴리스는 셀 onmouseup이 발화하지 않는다
//!   — `.app` 수준 mouseup과 hover의 held-button 게이트가 잔존 상태를 폐기한다
//!   ([`release_outside`], B-III 리뷰 MEDIUM #2).
//!
//! 합성 클릭 차단(B-II 리뷰 확정분): 칩 mousedown에서 `stop_propagation`으로
//! 셀 press를 막고, 드래그 종료 직후의 합성 click은 [`synthetic_click`]
//! 판정으로 폐기한다 — 셀 onclick(생성 팝오버) 오발 방지.
//!
//! 경계 준수(§11.2): dispatch는 `crate::views::dispatch_write`만 사용한다.
//! 드래그는 월 그리드 날짜 단위만 — 15분 스냅은 C 이후 범위 밖.

#![allow(non_snake_case)]

use application::chrono::NaiveDate;
use application::{AppCommand, Event, UpdateEventInput};
// `MouseButton`은 dioxus 0.6 prelude 밖이다(input_data 모듈).
use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;

use crate::state::{DragState, EventDraft, UiState};
use crate::viewmodel;
use crate::views::dispatch_write;

/// 왼쪽 버튼으로 시작한 입력만 드래그로 받는다(우클릭 등 제외).
fn primary_press(e: &MouseEvent) -> bool {
    e.data().trigger_button() == Some(MouseButton::Primary)
}

/// 드래그 중 hover 추적 게이트 — 왼쪽 버튼이 눌려 있을 때만.
fn primary_held(e: &MouseEvent) -> bool {
    e.data().held_buttons().contains(MouseButton::Primary)
}

/// 빈 셀 mousedown — 범위 선택 시작. 칩 mousedown은 stop_propagation으로
/// 여기에 도달하지 않는다.
pub fn cell_press(ui: &mut UiState, e: MouseEvent, date: NaiveDate) {
    if !primary_press(&e) {
        return;
    }
    ui.drag.set(Some(DragState::RangeSelect { anchor_date: date, hover_date: date }));
}

/// 칩 mousedown — 칩 드래그 시작. 전파를 차단해 셀 press가 발화하지 않고
/// (B-II 리뷰 확정분), 이후 칩 click은 상세로 간다(기존 규약 유지).
pub fn chip_press(ui: &mut UiState, e: MouseEvent, event: Event, from_date: NaiveDate) {
    if !primary_press(&e) {
        return;
    }
    e.stop_propagation();
    ui.drag.set(Some(DragState::ChipDrag { event, from_date, hover_date: from_date }));
}

/// 셀 hover — 드래그 중일 때만 드롭 후보 날짜를 따라간다. 버튼이 이미
/// 떨어져 있는데 드래그가 남아 있다면(그리드 밖·창 밖 릴리스 후 복귀)
/// 잔존 상태를 폐기한다(B-III 리뷰 MEDIUM #2).
pub fn cell_hover(ui: &mut UiState, e: MouseEvent, date: NaiveDate) {
    if !primary_held(&e) {
        release_outside(ui);
        return;
    }
    let state = ui.drag.read().clone();
    match state {
        Some(DragState::RangeSelect { anchor_date, .. }) => {
            ui.drag.set(Some(DragState::RangeSelect { anchor_date, hover_date: date }));
        }
        Some(DragState::ChipDrag { event, from_date, .. }) => {
            ui.drag.set(Some(DragState::ChipDrag { event, from_date, hover_date: date }));
        }
        _ => {}
    }
}

/// 셀 mouseup — 드래그 종료 판정. 같은 날이면 원래의 click 흐름(칩=상세,
/// 빈 셀=생성)으로 돌려놓고, 다른 날이면 각 드래그의 결과를 확정한다.
pub fn cell_release(ui: &mut UiState, date: NaiveDate) {
    let state = ui.drag.read().clone();
    match state {
        Some(DragState::RangeSelect { anchor_date, .. }) => {
            if date == anchor_date {
                // 클릭 — 셀 onclick이 생성 팝오버를 연다(B-II 기존 경로).
                ui.drag.set(None);
                return;
            }
            let (start, end) =
                if date < anchor_date { (date, anchor_date) } else { (anchor_date, date) };
            // 범위 프리필 에디터(B-II 경로) — 뒤따르는 합성 클릭은 Consumed로 폐기.
            ui.editor.set(Some(EventDraft::new_range(start, end)));
            ui.drag.set(Some(DragState::Consumed));
        }
        Some(DragState::ChipDrag { event, from_date, .. }) => {
            if date == from_date {
                // 클릭 — 칩 onclick이 상세를 연다(기존 경로).
                ui.drag.set(None);
                return;
            }
            // §3.3 "기존→변경" — 드롭 전 확인 다이얼로그.
            ui.drag
                .set(Some(DragState::ChipDropConfirm { event, from_date, to_date: date }));
        }
        _ => {}
    }
}

/// 그리드 밖 릴리스 취소(B-III 리뷰 MEDIUM #2) — 오버레이·사이드바 등 셀
/// 밖에서 mouseup하면 셀 `onmouseup`이 발화하지 않아 [`DragState::RangeSelect`]·
/// [`DragState::ChipDrag`]가 잔존하고 drag-target 하이라이트가 고정된다.
/// `.app` 수준 mouseup(views.rs)에서 호출해 진행 중인 드래그만 폐기한다 —
/// 확인 다이얼로그(`ChipDropConfirm`)와 종료 표식(`Consumed`)은 이미
/// 확정·대기 중이므로 건드리지 않는다.
pub fn release_outside(ui: &mut UiState) {
    if matches!(
        *ui.drag.peek(),
        Some(DragState::RangeSelect { .. }) | Some(DragState::ChipDrag { .. })
    ) {
        ui.drag.set(None);
    }
}

/// 드래그 직후의 합성 click 판정 — `true`면 호출부 onclick를 무시한다.
/// `Consumed`(범위 드래그 종료)는 여기서 소비하고, 확인 다이얼로그
/// (`ChipDropConfirm`)는 유지해 사용자의 확정을 기다린다.
pub fn synthetic_click(ui: &mut UiState) -> bool {
    let pending = ui.drag.read().is_some();
    if pending && matches!(*ui.drag.peek(), Some(DragState::Consumed)) {
        ui.drag.set(None);
    }
    pending
}

/// 드롭 확인 다이얼로그(§3.3 "기존→변경") — `ChipDropConfirm`이 열렸을 때
/// views.rs app()이 마운트한다. 확정 시 [`viewmodel::shift_event_time`]로
/// 옮긴 이벤트를 `UpdateEvent`로 발행하고, 취소 시 원본을 유지한다.
pub fn DropConfirm() -> Element {
    let mut ui = use_context::<UiState>();
    let state = ui.drag.read().clone();
    let Some(DragState::ChipDropConfirm { event, from_date, to_date }) = state else {
        return rsx! {};
    };
    let title = event.title.clone();
    let from = from_date.format("%m/%d").to_string();
    let to = to_date.format("%m/%d").to_string();
    // 드롭 지점 옆 팝오버 — mouseup에서 기록한 last_pointer(에디터 앵커와
    // 같은 방식, 1500ms 필터). 없으면 기존 우상단 고정.
    let anchor = ui
        .last_pointer
        .peek()
        .filter(|(_, _, t)| t.elapsed() < std::time::Duration::from_millis(1500))
        .map(|(x, y, _)| (x, y));
    let pos_style = match anchor {
        Some((x, y)) => format!("left:{}px;top:{}px;right:auto;", x + 16.0, (y - 30.0).max(8.0)),
        None => String::new(),
    };
    if let Some((x, _)) = anchor {
        document::eval(&format!(
            "requestAnimationFrame(() => {{ const el = document.querySelector('.drag-confirm'); if (!el) return; \
             const r = el.getBoundingClientRect(); \
             if (r.right > innerWidth - 8) el.style.left = Math.max(8, {x} - r.width - 16) + 'px'; \
             if (r.bottom > innerHeight - 30) el.style.top = Math.max(8, innerHeight - 30 - r.height) + 'px'; }})"
        ));
    }
    rsx! {
        div { class: "drag-confirm",
            style: "{pos_style}",
            div { class: "editor-head",
                strong { "일정 이동" }
                button {
                    class: "detail-close",
                    title: "취소",
                    onclick: move |_| ui.drag.set(None),
                    "✕"
                }
            }
            div { class: "drag-confirm-msg", "{title}: {from} → {to}" }
            div { class: "editor-actions",
                button {
                    class: "btn",
                    onclick: move |_| ui.drag.set(None),
                    "취소"
                }
                button {
                    class: "btn primary",
                    onclick: move |_| {
                        let moved = viewmodel::shift_event_time(&event, from_date, to_date);
                        if dispatch_write(
                            &mut ui,
                            AppCommand::UpdateEvent(UpdateEventInput { event: moved }),
                        ) {
                            ui.drag.set(None);
                        }
                    },
                    "이동"
                }
            }
        }
    }
}
