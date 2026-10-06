//! migration — Phase 8 레거시 이관(PRD §28).
//!
//! 이 크레이트는 **계층 없음** — 파서(legacy)·변환·storage 재사용만.
//! 안전 규칙 7종의 코드 계약:
//! 1. 원본 미삭제(읽기 전용) 2. 기존값 보존(마커 존재 시 스킵)
//! 3. 세대 기록 5. 전체 1트랜잭션 6. 개수 검증 리포트
//! 7. 재이관 금지(마커 조건).

pub mod audit;
pub mod legacy;
pub mod overlay;
pub mod settings;
pub mod todos;

pub use legacy::{
    files_named, parse_app_data, sanitize_feed_url, sanitize_feed_url as _sanitize_alias,
    LegacyFile, LegacyInventory, LegacyTodo, ParsedTodos, SanitizedUrl, LEGACY_STORE_FILES,
};
pub use audit::{audit_legacy, EventCache, IcsAudit, IcsSub, IcsSubscriptions, LegacyAudit, WidgetsFile};
pub use overlay::{collect_overlay_instances, overlay_mode_for, RawBounds, RawOverlayInstance, WidgetsData};
pub use settings::{map_ui_settings, MappedSettings, UiSettings};
pub use todos::{migrate_todos, MigrationError, TodosMigrationReport, TODOS_MARKER_KEY};
