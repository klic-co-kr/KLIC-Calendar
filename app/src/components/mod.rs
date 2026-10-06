//! 쓰기 UI 컴포넌트 (PRD §17.1 Phase 5 B-II — 팝오버·할 일 패널).
//!
//! 경계 준수(§11.2): 컴포넌트는 `context::ctx().service.dispatch()`와
//! `crate::views::dispatch_write`만 쓴다 — provider·저장소 직접 접근 금지.

pub mod calendar_list;
pub mod category_modal;
pub mod drag;
pub mod event_editor;
pub mod grid_drag;
pub mod mini_calendar;
pub mod notification_bell;
pub mod search_box;
pub mod status_bar;
pub mod task_board;
pub mod task_panel;
pub mod titlebar;
pub mod dday_panel;
pub mod accounts_panel;
pub mod privacy_panel;
pub mod ai_panel;
pub mod ai_settings_panel;
pub mod set_card;
pub mod note_editor;
pub mod note_panel;
pub mod note_workspace;
pub mod note_org;
pub mod note_rail;
pub mod folder_icon_dialog;
pub mod hover_card;
pub mod note_settings;
pub mod issue_hub;
pub mod life_dashboard;
