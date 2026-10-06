//! # application — use case·sync orchestration (PRD §6.1, Phase 4)
//!
//! UI(Dioxus)와 port 구현체들 사이의 유스케이스 계층이다. 이 crate이
//! 지키는 계약:
//!
//! ## 의존성 (PRD §7)
//! - 허용: domain + provider-api + storage + 자체 ports. 구현 crate
//!   (provider-*, platform-*)을 모른다 — app composition root만 조립한다.
//! - 금지: Dioxus, 구체 HWND/NSWindow, Provider SDK, async runtime.
//!   실행 모델은 **동기 API + std::thread**다 — async provider port는
//!   [`executor::block_on`]으로 구동한다(모듈 문서 판정).
//!
//! ## 모듈 지도 (PRD §24·§25·§26·§27)
//!
//! | 모듈 | 내용 |
//! |---|---|
//! | [`error`] | [`AppError`] — UI가 받는 유일한 오류 타입(§27) + provider·storage 변환 |
//! | [`ports`] | 유스케이스가 의존하는 경계 trait — event·task 저장소, provider registry, secure store, settings, notification, http transport |
//! | [`usecases`] | load_range(±120일·근접창)·sync_account·create/update/delete_event·respond_invite·sync_all·restore_overlay·update_settings·notifications(15초 폴링의 fire_due)·manage_tasks |
//! | [`sync`] | coordinator(계정별 독립 스레드, §10.4)·outbox drain(재시도 backoff·failed·reset)·conflict(감지·표시까지만, §27) |
//! | [`command`] | [`AppCommand`](command::AppCommand) + dispatcher 결과(§25) |
//! | [`tool_policy`] | 모든 명령의 AI·CLI·MCP 노출 분류 — 새 명령은 여기서 분류해야 컴파일된다 |
//! | [`state`] | [`AppState`](state::AppState) 스냅샷 — UI 구독 경계(§11.1) |
//! | [`overlay`] | §26 상태머신 — 전이 검증의 단일 원본 |
//! | [`executor`] | std 전용 block_on — async port 구동 경계 |
//!
//! ## 진입점
//!
//! [`service::ApplicationService::new`]([`ApplicationPorts`] 주입) →
//! [`dispatch`](service::ApplicationService::dispatch)([`AppCommand`]) →
//! [`snapshot`](service::ApplicationService::snapshot)([`AppState`]).
//!
//! ## 직렬화 캐리어 판정 기록
//!
//! `serde_json`을 의존에 추가했다 — settings 경계의 값 캐리어인
//! `serde_json::Value`는 storage 공개 API가 이미 노출하는 타입이고,
//! workspace 기존 의존(storage 직접 의존)이라 새 유입이 없다. PRD §7이
//! 금지하는 것은 경계 위반(Dioxus/SDK/OS/async runtime)이지 직렬화
//! 캐리어가 아니다. 상위 세션 승인 대상으로 보고한다.

pub mod command;
pub mod error;
pub mod executor;
pub mod overlay;
pub mod ports;
pub mod service;
pub mod state;
pub mod sync;
pub mod tool_policy;
pub mod usecases;

// ── 재수출: app과 테스트가 경계 타입을 이 crate에서 만나게 한다 ──

pub use command::{AppCommand, CommandEffect, DateRange, OverlayEffect, PurgeKey};
pub use error::{AppError, AppResult};
pub use overlay::{
    OverlayMode, OverlayPlacement, OverlayRestorePlan, OverlaySessionSnapshot,
    OVERLAY_SETTINGS_KEY,
};
pub use ports::{
    DynamicProviderRegistry, EventRepository, InMemoryNotificationQueue, InMemoryProviderRegistry, NotificationPayload,
    NotificationQueue, NotificationSink, ProviderInstance, ProviderRegistry, QueueEntry,
    QueueStatus, ScheduledNotification, SecretKey, SecretValue, SecureStore, SettingsStore,
    CategoryRepository, StoreCategoryRepository,
    StoreEventRepository, StoreNotificationQueue, StoreSettings, StoreTaskRepository,
    TaskRepository, NoteRepository, StoreNoteRepository,
    BillRepository, OccasionRepository, PersonRepository, SavingGoalRepository, StoreBillRepository,
    StoreOccasionRepository, StorePersonRepository, StoreSavingGoalRepository,
    StoreSubscriptionRepository, SubscriptionRepository,
    FolderCounts, FolderStore, FolderWrite, StoreFolderStore, StoreTagStore, TagStore,
    TransportConfigSource, CURSOR_KIND,
};
pub use service::{ApplicationPorts, ApplicationService, FOLDER_CYCLE, FOLDER_NAME_TAKEN};
pub use state::{AccountSyncState, AccountSyncStatus, AppState, ConflictRecord, OutboxState};
pub use sync::{AccountSyncOutcome, DrainReport, OutboxOp, SyncReport};
pub use usecases::create_event::CreateEventInput;
pub use usecases::insights::TimeInsightsReport;
pub use usecases::life_alerts::{LifeAlert, due_alerts};
pub use usecases::load_range::{LoadRangeResult, OccurrenceItem, PROXIMITY_WINDOW_DAYS};
pub use usecases::manage_calendars::{CreateCalendarInput, UpdateCalendarInput};
pub use usecases::manage_life::LoadLifeResult;
pub use usecases::manage_tasks::{CreateTaskInput, TaskSyncReport, UpdateTaskInput};
pub use usecases::notifications::{FireDueReport, NOTIFICATION_POLL_INTERVAL};
pub use usecases::respond_invite::{InviteResponse, RespondInviteInput};
pub use usecases::update_event::UpdateEventInput;
pub use usecases::update_settings::UpdateSettingsInput;

// storage 경계 타입 — tombstone GC command의 공개 재수출.
pub use storage::event_repository::TombstoneKey;

// domain 재수출 — 하위 소비자가 ID·시간 타입을 application 경유로 쓰게
// 한다(PRD §7 흐름: app → application → domain).
pub use domain::{
    AccountId, Attendee, Calendar, CalendarColor, CalendarId, Category, CategoryId, Event, EventColor, EventId,
    EventTime, Frequency, Note, NoteId, NoteKind, Occurrence, ProviderKind, Recurrence, Reminder, ResponseStatus,
    Revision, SourceRef, Task, TaskId, TzName,
    Folder, FolderEntry, FolderFilter, FolderId, FolderTree, NoteFilter, NoteMeta, TagCount, TrashEntry,
    normalize_folder_name, normalize_tag, normalize_tags,
};

/// chrono 재수출 — application 경유 소비자의 시간 타입 공급원 통일
/// (domain 선례 준거).
pub use domain::chrono;
pub use domain::chrono::NaiveDate;
