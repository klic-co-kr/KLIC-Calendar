//! 주·일 시간 그리드 드래그 (계획 2026-09-30-oss-calendar-insights #1·#2).
//!
//! Fantastical·Google·schedule-x 관례를 따른다:
//! - 빈 시간 누름 → 끌기 → 놓기: 15분 칸 범위로 에디터를 연다. 제자리
//!   클릭은 30분 스냅 1시간(기존 일 뷰 클릭 생성과 동일).
//! - 블록 잡고 끌기: 다른 시각·다른 날 열로 이동, 놓으면 즉시 `UpdateEvent`.
//!   움직이지 않고 놓으면 기존 클릭(상세) 그대로.
//! - 블록 하단 손잡이 끌기: 끝 시각 조정(최소 15분).
//!
//! 좌표계: `.wtimegrid` = 24h × 시간 칸 높이(설정 `hourHeight`, 기본 42px). 드래그 중에는 컨테이너에
//! `.gdrag` 클래스를 달아 블록의 pointer-events를 끈다 — mousemove가 늘
//! 그리드 자신에게 떨어져 `element_coordinates`가 그리드 기준이 되게 한다.
//! 반복 일정은 회차/시리즈 선택 UI가 없어 이동·리사이즈하지 않는다.

#![allow(non_snake_case)]

use application::chrono::NaiveDate;
use application::{AppCommand, OccurrenceItem, UpdateEventInput};
use dioxus::html::input_data::MouseButton;
use dioxus::prelude::*;

use crate::context;
use crate::state::{EventDraft, GridDrag, UiState};
use crate::viewmodel::{self, WeekEventRender};
use crate::views::dispatch_write;

fn primary_press(e: &MouseEvent) -> bool {
    e.data().trigger_button() == Some(MouseButton::Primary)
}

fn primary_held(e: &MouseEvent) -> bool {
    e.data().held_buttons().contains(MouseButton::Primary)
}

/// 블록 픽셀 y → 블록 시작부터의 분(시간 칸 높이 설정 반영).
fn px_to_min(y: f64, hour_px: f64) -> u32 {
    (y.max(0.0) * 60.0 / hour_px) as u32
}

fn hour_of(ui: &UiState) -> f64 {
    ui.settings.peek().as_ref().map_or(viewmodel::DEFAULT_HOUR_PX as f64, viewmodel::hour_px)
}

/// 컨테이너 클래스 — 블록 통과가 필요한 드래그 단계에서만 켠다(이동은
/// 실제로 움직인 뒤부터 — 그 전 mouseup은 블록 click으로 가야 한다).
pub fn active_class(ui: &UiState) -> &'static str {
    match &*ui.grid_drag.read() {
        Some(GridDrag::Create { .. }) | Some(GridDrag::Resize { .. }) => " gdrag",
        Some(GridDrag::Move { moved: true, .. }) => " gdrag",
        _ => "",
    }
}

/// 빈 그리드 mousedown — 범위 생성 시작.
pub fn grid_press(ui: &mut UiState, e: MouseEvent, date: NaiveDate) {
    if !primary_press(&e) {
        return;
    }
    let m = viewmodel::grid_minute_at(e.element_coordinates().y, hour_of(ui));
    ui.hover.set(None);
    ui.grid_drag.set(Some(GridDrag::Create { date, anchor_min: m, cur_min: m }));
}

/// 블록 mousedown — 이동 대기. 그리드 생성이 시작되지 않게 전파를 막는다.
pub fn block_press(ui: &mut UiState, e: MouseEvent, r: &WeekEventRender, date: NaiveDate) {
    if !primary_press(&e) {
        return;
    }
    e.stop_propagation();
    if !viewmodel::grid_draggable(&r.item.event) {
        return;
    }
    let grab = px_to_min(e.element_coordinates().y, hour_of(ui)).min(r.duration_min.saturating_sub(1));
    ui.grid_drag.set(Some(GridDrag::Move {
        item: r.item.clone(),
        from_date: date,
        from_start_min: r.start_min,
        duration_min: r.duration_min,
        grab_min: grab,
        cur_date: date,
        cur_start_min: r.start_min,
        moved: false,
    }));
}

/// 블록 위 mousemove — 이동 대기 중 문턱(8분 ≈ 5.6px)을 넘으면 드래그로 승격.
/// 승격 뒤엔 블록이 포인터를 통과시키므로 이 핸들러는 다시 오지 않는다.
pub fn block_hover(ui: &mut UiState, e: MouseEvent, r: &WeekEventRender) {
    let state = ui.grid_drag.read().clone();
    let Some(GridDrag::Move { moved: false, grab_min, .. }) = state else {
        return;
    };
    if !primary_held(&e) {
        ui.grid_drag.set(None);
        return;
    }
    let at = px_to_min(e.element_coordinates().y, hour_of(ui));
    if at.abs_diff(grab_min) >= 8 {
        let cursor = r.start_min + at;
        if let Some(GridDrag::Move { moved, cur_start_min, .. }) = ui.grid_drag.write().as_mut() {
            *moved = true;
            *cur_start_min = viewmodel::grid_move_start(cursor, grab_min);
        }
        ui.hover.set(None);
    }
}

/// 하단 손잡이 mousedown — 리사이즈 시작.
pub fn resize_press(ui: &mut UiState, e: MouseEvent, r: &WeekEventRender, date: NaiveDate) {
    if !primary_press(&e) {
        return;
    }
    e.stop_propagation();
    if !viewmodel::grid_draggable(&r.item.event) {
        return;
    }
    ui.hover.set(None);
    ui.grid_drag.set(Some(GridDrag::Resize {
        item: r.item.clone(),
        date,
        start_min: r.start_min,
        cur_end_min: r.start_min + r.duration_min,
    }));
}

/// 그리드 mousemove — 진행 중 드래그의 현재 지점 갱신. 버튼이 이미
/// 떨어졌으면(창 밖 릴리스 후 복귀) 잔존 상태를 버린다.
pub fn grid_hover(ui: &mut UiState, e: MouseEvent, date: NaiveDate) {
    if ui.grid_drag.read().is_none() {
        return;
    }
    if !primary_held(&e) {
        ui.grid_drag.set(None);
        return;
    }
    let m = viewmodel::grid_minute_at(e.element_coordinates().y, hour_of(ui));
    let mut w = ui.grid_drag.write();
    match w.as_mut() {
        Some(GridDrag::Create { date: d, cur_min, .. }) if *d == date => *cur_min = m,
        Some(GridDrag::Move { moved: true, grab_min, cur_date, cur_start_min, .. }) => {
            *cur_date = date;
            *cur_start_min = viewmodel::grid_move_start(m, *grab_min);
        }
        Some(GridDrag::Resize { date: d, start_min, cur_end_min, .. }) if *d == date => {
            *cur_end_min = viewmodel::grid_resize_end(*start_min, m);
        }
        _ => {}
    }
}

/// 컨테이너 mouseup — 확정. 상태는 항상 비운다.
pub fn release(ui: &mut UiState) {
    let Some(state) = ui.grid_drag.read().clone() else {
        return;
    };
    ui.grid_drag.set(None);
    match state {
        GridDrag::Create { date, anchor_min, cur_min } => {
            // 끌지 않은 클릭은 설정 `newEventOn`(기본 더블클릭)을 따른다. 끌어서
            // 범위를 정했으면 바로 연다.
            if viewmodel::is_grid_click(anchor_min, cur_min)
                && !crate::views::blank_click_should_open(ui, date, anchor_min)
            {
                return;
            }
            let (s, e) = viewmodel::grid_create_range(anchor_min, cur_min);
            let mut draft = EventDraft::new_event(date);
            // 클릭(끌지 않음)만 기본 길이 적용 — 끌어서 정한 범위는 그대로.
            draft.auto_len = anchor_min == cur_min;
            draft.start = viewmodel::fmt_grid_min(s);
            // 에디터는 HH:MM만 받는다 — 자정 끝은 23:59로 표기.
            draft.end = if e >= 1440 { "23:59".into() } else { viewmodel::fmt_grid_min(e) };
            ui.selected.set(None);
            ui.editor.set(Some(draft));
        }
        GridDrag::Move { item, from_date, from_start_min, cur_date, cur_start_min, moved, .. } => {
            if !moved || (cur_date == from_date && cur_start_min == from_start_min) {
                return;
            }
            let ev = viewmodel::move_timed_event(
                &item.event,
                from_date,
                from_start_min,
                cur_date,
                cur_start_min,
            );
            dispatch_write(ui, AppCommand::UpdateEvent(UpdateEventInput { event: ev }));
        }
        GridDrag::Resize { item, date, start_min, cur_end_min } => {
            let _ = start_min;
            let tz = context::ctx().view_tz.clone();
            if let Some(ev) = viewmodel::resize_timed_event(&item.event, date, cur_end_min, &tz) {
                if ev.when != item.event.when {
                    dispatch_write(ui, AppCommand::UpdateEvent(UpdateEventInput { event: ev }));
                }
            }
        }
    }
}

/// 이동 중인 원본 블록인지 — 원본은 흐리게 남긴다.
pub fn is_lifted(ui: &UiState, item: &OccurrenceItem) -> bool {
    matches!(&*ui.grid_drag.read(),
        Some(GridDrag::Move { item: i, moved: true, .. }) | Some(GridDrag::Resize { item: i, .. })
            if i.event.id == item.event.id)
}

/// 이 열의 미리보기(시작 분, 끝 분, 라벨, 제목) — 없으면 None.
fn ghost_for(state: &Option<GridDrag>, date: NaiveDate) -> Option<(u32, u32, String, Option<application::Event>)> {
    match state {
        Some(GridDrag::Create { date: d, anchor_min, cur_min }) if *d == date => {
            let (s, e) = viewmodel::grid_create_range(*anchor_min, *cur_min);
            Some((s, e, String::from("새 일정"), None))
        }
        Some(GridDrag::Move { item, cur_date, cur_start_min, duration_min, moved: true, .. })
            if *cur_date == date =>
        {
            let e = (*cur_start_min + *duration_min).min(1440);
            Some((*cur_start_min, e, item.event.title.clone(), Some(item.event.clone())))
        }
        Some(GridDrag::Resize { item, date: d, start_min, cur_end_min }) if *d == date => {
            Some((*start_min, *cur_end_min, item.event.title.clone(), Some(item.event.clone())))
        }
        _ => None,
    }
}

#[derive(Props, Clone, PartialEq)]
pub struct GridGhostProps {
    date: NaiveDate,
}

/// 드래그 미리보기 블록 — 열의 `.wtimegrid` 안에 둔다.
pub fn GridGhost(props: GridGhostProps) -> Element {
    let ui = use_context::<UiState>();
    let state = ui.grid_drag.read().clone();
    let Some((s, e, title, event)) = ghost_for(&state, props.date) else {
        return rsx! {};
    };
    // 이동·리사이즈는 일정 자신의 색, 새 일정은 강조색.
    let ev_style = event
        .map(|ev| format!("; --gh:{}", viewmodel::event_color(&ev, &ui.calendars.read())))
        .unwrap_or_default();
    let top = s as f64 / 1440.0 * 100.0;
    let height = (e.saturating_sub(s)).max(1) as f64 / 1440.0 * 100.0;
    let label = format!("{} – {}", viewmodel::fmt_grid_min(s), viewmodel::fmt_grid_min(e));
    rsx! {
        div { class: "wghost", style: "top:{top:.4}%; height:{height:.4}%{ev_style}",
            span { class: "wghost-time", "{label}" }
            span { class: "wghost-title", "{title}" }
        }
    }
}
