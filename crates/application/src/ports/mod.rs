//! application ports — 유스케이스가 의존하는 외부 경계의 trait 모음
//! (PRD §24). 구현체는 같은 파일의 storage 기반 어댑터 또는 app
//! composition root가 제공한다.
//!
//! | port | 내용 |
//! |---|---|
//! | [`event_repository`] | storage Store 래핑 경계 — 이벤트·캘린더·계정·cursor |
//! | [`category_repository`] | 카테고리 저장 경계(v9, 로컬 전용 주석) |
//! | [`task_repository`] | 할 일 정본(`tasks`) 경계 |
//! | [`life_repository`] | 생활 정본(v10) 경계 — 납기·구독·인간관계 |
//! | [`provider_registry`] | provider 인스턴스 등록·조회 — port trait만 노출 |
//! | [`secure_store`] | 토큰 저장 — **trait만**(구현은 platform) |
//! | [`settings`] | versioned 설정 읽기/쓰기 |
//! | [`notification`] | 발화 추상(sink) + 발화 예정 큐(queue) |
//! | [`folder_store`] | 노트 폴더 경계(v7) |
//! | [`tag_store`] | 노트 태그 경계(v7) |
//! | [`http_transport`] | transport 조립 — 프록시 결정 우선순위 |

pub mod category_repository;
pub mod event_repository;
pub mod folder_store;
pub mod http_transport;
pub mod life_repository;
pub mod note_repository;
pub mod notification;
pub mod provider_registry;
pub mod secure_store;
pub mod settings;
pub mod tag_store;
pub mod task_repository;

pub use category_repository::{CategoryRepository, StoreCategoryRepository};
pub use event_repository::{EventRepository, StoreEventRepository, CURSOR_KIND};
pub use http_transport::{
    resolve_transport_options, HttpTransportAssembly, TransportConfigSource,
};
pub use notification::{
    InMemoryNotificationQueue, NotificationPayload, NotificationQueue, NotificationSink,
    QueueEntry, QueueStatus, ScheduledNotification, StoreNotificationQueue,
};
pub use provider_registry::{DynamicProviderRegistry, InMemoryProviderRegistry, ProviderInstance, ProviderRegistry};
pub use secure_store::{SecretKey, SecureStore, SecretValue};
pub use settings::{SettingsStore, StoreSettings};
pub use task_repository::{StoreTaskRepository, TaskRepository};
pub use life_repository::{
    BillRepository, OccasionRepository, PersonRepository, SavingGoalRepository,
    StoreBillRepository, StoreOccasionRepository, StorePersonRepository,
    StoreSavingGoalRepository, StoreSubscriptionRepository, SubscriptionRepository,
};
pub use note_repository::{NoteRepository, StoreNoteRepository};
pub use folder_store::{FolderCounts, FolderStore, FolderWrite, StoreFolderStore};
pub use tag_store::{StoreTagStore, TagStore};
