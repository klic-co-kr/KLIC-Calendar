//! 통합 테스트 공용 harness — 임시 SQLite Store + 수동 구현 mock provider
//! (provider-microsoft 선례: async-trait 의존 없이 desugared 시그니처로
//! port trait 구현).

#![allow(dead_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use application::chrono::{DateTime, Duration, FixedOffset, Utc};
use application::{
    AccountId, ApplicationPorts, ApplicationService, Calendar, CalendarColor, CalendarId, Event,
    EventId, EventRepository, EventTime, InMemoryNotificationQueue, InMemoryProviderRegistry,
    ProviderInstance, ProviderKind, Reminder, Revision, SourceRef, StoreEventRepository,
    StoreSettings, StoreTaskRepository, TzName,
};
use provider_api::{
    Account, CreateEvent, CreateTask, DeleteEvent, EventReader, EventWriter, ProviderCapabilities,
    ProviderDescriptor, ProviderError, ProviderResult, SyncPage, SyncRequest, TaskList, TaskListId,
    TaskPage, TaskProvider, TaskRef, UpdateEvent, UpdateTask,
};
use storage::Store;

/// Asia/Seoul 표시 존 — 한국 로케일 1차 시장(§30.7) 기준 fixture.
pub fn kst() -> TzName {
    TzName::new("Asia/Seoul").unwrap()
}

/// 지금(UTC 고정 오프셋) — fixture는 상대 시각으로 구성해 어떤 날 실행돼도
/// 통과한다.
pub fn now() -> DateTime<FixedOffset> {
    Utc::now().fixed_offset()
}

/// 임시 SQLite Store — 테스트 끝에 TempDir와 함께 사라진다.
pub struct TestStore {
    _dir: tempfile::TempDir,
    pub store: Arc<Store>,
}

impl TestStore {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Arc::new(Store::open(dir.path().join("calendar.db")).expect("open store"));
        Self { _dir: dir, store }
    }
}

/// mock provider의 공유 상태 — reader·writer가 함께 본다.
pub struct SharedProvider {
    pub account_id: AccountId,
    pub provider: ProviderKind,
    pub title: String,
    pub capabilities: ProviderCapabilities,
    /// calendars()가 항상 같은 id를 돌려준다 — sync 이벤트의 FK 원본.
    pub calendar_id: CalendarId,
    /// sync() 호출 시 순서대로 소비한다. 빈 큐면
    /// `ProviderError::ProviderUnavailable`(테스트 시나리오 누락 신호).
    pub sync_results: Mutex<Vec<Result<SyncPage, ProviderError>>>,
    /// create/update/delete 호출 기록.
    pub writes: Mutex<Vec<String>>,
    /// create 실패 주입 — `None`이면 성공(remote_id·개정 자동 부여).
    pub create_errors: Mutex<Vec<Option<ProviderError>>>,
    pub update_errors: Mutex<Vec<Option<ProviderError>>>,
    pub delete_errors: Mutex<Vec<Option<ProviderError>>>,
    pub counter: AtomicUsize,
}

impl SharedProvider {
    pub fn new(account_id: AccountId, provider: ProviderKind, capabilities: ProviderCapabilities) -> Self {
        Self {
            account_id,
            provider,
            title: "user@example.com".to_string(),
            capabilities,
            calendar_id: CalendarId::generate(),
            sync_results: Mutex::new(Vec::new()),
            writes: Mutex::new(Vec::new()),
            create_errors: Mutex::new(Vec::new()),
            update_errors: Mutex::new(Vec::new()),
            delete_errors: Mutex::new(Vec::new()),
            counter: AtomicUsize::new(1),
        }
    }

    pub fn push_page(&self, events: Vec<Event>, next_cursor: Option<&str>) {
        self.sync_results.lock().unwrap().push(Ok(SyncPage {
            events,
            next_cursor: next_cursor.map(|c| provider_api::SyncCursor(c.to_string())),
        }));
    }

    pub fn push_sync_error(&self, error: ProviderError) {
        self.sync_results.lock().unwrap().push(Err(error));
    }

    fn next_remote_id(&self) -> String {
        format!("remote-{}", self.counter.fetch_add(1, Ordering::SeqCst))
    }

    fn pop_create_error(&self) -> Option<ProviderError> {
        self.create_errors.lock().unwrap().pop().flatten()
    }
}

/// reader mock — async-trait desugared 시그니처 수동 구현.
pub struct MockReader(pub Arc<SharedProvider>);

impl EventReader for MockReader {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor {
            provider: self.0.provider,
            display_name: self.0.title.clone(),
        }
    }

    fn capabilities(&self) -> ProviderCapabilities {
        self.0.capabilities
    }

    fn accounts<'life0, 'async_trait>(
        &'life0 self,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ProviderResult<Vec<Account>>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        let account_id = self.0.account_id;
        let provider = self.0.provider;
        let title = self.0.title.clone();
        Box::pin(async move {
            Ok(vec![Account { account_id, provider, title }])
        })
    }

    fn calendars<'life0, 'async_trait>(
        &'life0 self,
        account: AccountId,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ProviderResult<Vec<Calendar>>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        let shared = self.0.clone();
        Box::pin(async move {
            if account != shared.account_id {
                return Ok(Vec::new());
            }
            Ok(vec![Calendar {
                id: shared.calendar_id,
                source: SourceRef::new(shared.provider, account, Some("cal-1".to_string())),
                title: "기본 캘린더".to_string(),
                color: CalendarColor::default_palette(),
                visible: true,
            }])
        })
    }

    fn sync<'life0, 'async_trait>(
        &'life0 self,
        _request: SyncRequest,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ProviderResult<SyncPage>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        let shared = self.0.clone();
        Box::pin(async move {
            let mut queue = shared.sync_results.lock().unwrap();
            // FIFO — push한 시나리오 순서대로 소비한다.
            if queue.is_empty() {
                return Err(ProviderError::ProviderUnavailable);
            }
            queue.remove(0)
        })
    }
}

/// writer mock — 성공 시 remote_id·개정을 부여한 이벤트를 되돌린다.
pub struct MockWriter(pub Arc<SharedProvider>);

impl EventWriter for MockWriter {
    fn create_event<'life0, 'async_trait>(
        &'life0 self,
        request: CreateEvent,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ProviderResult<Event>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        let shared = self.0.clone();
        Box::pin(async move {
            shared.writes.lock().unwrap().push("create".to_string());
            if let Some(err) = shared.pop_create_error() {
                return Err(err);
            }
            let mut event = request.event;
            event.source.remote_id = Some(shared.next_remote_id());
            event.revision = Revision::ETag("\"created-1\"".to_string());
            Ok(event)
        })
    }

    fn update_event<'life0, 'async_trait>(
        &'life0 self,
        request: UpdateEvent,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ProviderResult<Event>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        let shared = self.0.clone();
        Box::pin(async move {
            shared.writes.lock().unwrap().push("update".to_string());
            let error = shared.update_errors.lock().unwrap().pop().flatten();
            if let Some(err) = error {
                return Err(err);
            }
            let mut event = request.event;
            event.revision = Revision::ETag("\"updated-1\"".to_string());
            Ok(event)
        })
    }

    fn delete_event<'life0, 'async_trait>(
        &'life0 self,
        _request: DeleteEvent,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ProviderResult<()>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        let shared = self.0.clone();
        Box::pin(async move {
            shared.writes.lock().unwrap().push("delete".to_string());
            let error = shared.delete_errors.lock().unwrap().pop().flatten();
            if let Some(err) = error {
                return Err(err);
            }
            Ok(())
        })
    }
}

/// tasks mock — 메모리 목록을 응답하고 성공 시 remote_id를 부여한다.
pub struct MockTaskProvider(pub Arc<SharedTaskState>);

pub struct SharedTaskState {
    pub account_id: AccountId,
    pub provider: ProviderKind,
    pub remote: Mutex<Vec<domain::Task>>,
    pub counter: AtomicUsize,
}

impl SharedTaskState {
    pub fn new(account_id: AccountId, provider: ProviderKind) -> Self {
        Self { account_id, provider, remote: Mutex::new(Vec::new()), counter: AtomicUsize::new(1) }
    }

    pub fn push_remote(&self, title: &str, remote_id: &str, due: Option<domain::chrono::NaiveDate>) {
        self.remote.lock().unwrap().push(domain::Task {
            id: domain::TaskId::generate(),
            title: title.to_string(),
            notes: None,
            status: domain::TaskStatus::NeedsAction,
            due,
            completed_at: None,
            origin: domain::TaskOrigin::Remote(SourceRef::new(
                self.provider,
                self.account_id,
                Some(remote_id.to_string()),
            )),
            tasklist: Some("list-1".to_string()),
            position: None,
            revision: Revision::Opaque("t1".to_string()),
            in_progress: false,
            parent: None,
        });
    }
}

impl TaskProvider for MockTaskProvider {
    fn tasklists<'life0, 'async_trait>(
        &'life0 self,
        _account: AccountId,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ProviderResult<Vec<TaskList>>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Ok(vec![TaskList {
                id: TaskListId("list-1".to_string()),
                account_id: self.0.account_id,
                title: "기본".to_string(),
                revision: Revision::Opaque("t".to_string()),
            }])
        })
    }

    fn list<'life0, 'async_trait>(
        &'life0 self,
        _account: AccountId,
        _list: Option<TaskListId>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ProviderResult<TaskPage>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        let shared = self.0.clone();
        Box::pin(async move {
            Ok(TaskPage { tasks: shared.remote.lock().unwrap().clone(), next_cursor: None })
        })
    }

    fn create_task<'life0, 'async_trait>(
        &'life0 self,
        request: CreateTask,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ProviderResult<domain::Task>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        let shared = self.0.clone();
        Box::pin(async move {
            let mut task = request.task;
            let n = shared.counter.fetch_add(1, Ordering::SeqCst);
            task.origin = domain::TaskOrigin::Remote(SourceRef::new(
                shared.provider,
                shared.account_id,
                Some(format!("task-{n}")),
            ));
            task.revision = Revision::Opaque("created".to_string());
            Ok(task)
        })
    }

    fn update_task<'life0, 'async_trait>(
        &'life0 self,
        request: UpdateTask,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ProviderResult<domain::Task>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { Ok(request.task) })
    }

    fn delete_task<'life0, 'async_trait>(
        &'life0 self,
        _request: TaskRef,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ProviderResult<()>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { Ok(()) })
    }
}

/// 발화 기록 sink.
#[derive(Default)]
pub struct RecordingSink {
    pub fired: Mutex<Vec<application::ports::NotificationPayload>>,
}

impl application::ports::NotificationSink for RecordingSink {
    fn fire(&self, payload: &application::ports::NotificationPayload) -> application::AppResult<()> {
        self.fired.lock().unwrap().push(payload.clone());
        Ok(())
    }
}

/// 실패하는 sink — 폴백까지 실패한 경우 재시도 경로 검증용.
#[derive(Default)]
pub struct FailingSink;

impl application::ports::NotificationSink for FailingSink {
    fn fire(&self, _payload: &application::ports::NotificationPayload) -> application::AppResult<()> {
        Err(application::AppError::OverlayUnavailable)
    }
}

/// 조립 완료된 service + port 핸들.
pub struct TestApp {
    pub service: ApplicationService,
    /// 임시 디렉터리 수명 소유 — drop하면 reader 연결이 열리지 않는다.
    pub test_store: TestStore,
    pub store: Arc<Store>,
    pub events: Arc<StoreEventRepository>,
    pub tasks: Arc<StoreTaskRepository>,
    pub provider: Arc<SharedProvider>,
    pub task_state: Arc<SharedTaskState>,
    pub sink: Arc<RecordingSink>,
    pub queue: Arc<InMemoryNotificationQueue>,
    pub tz: TzName,
}

impl TestApp {
    /// 원격(Google Calendar류) 계정 1개 + task provider가 붙은 조립.
    pub fn with_writable_remote() -> Self {
        let account = AccountId::generate();
        let provider = Arc::new(SharedProvider::new(
            account,
            ProviderKind::GoogleCalendar,
            ProviderCapabilities::read_write_full(),
        ));
        let task_state = Arc::new(SharedTaskState::new(account, ProviderKind::GoogleTasks));
        Self::assemble(provider, task_state)
    }

    /// 읽기 전용(ICS류) 계정 1개.
    pub fn with_read_only() -> Self {
        let account = AccountId::generate();
        let provider = Arc::new(SharedProvider::new(
            account,
            ProviderKind::Ics,
            ProviderCapabilities::read_only(),
        ));
        let task_state = Arc::new(SharedTaskState::new(account, ProviderKind::GoogleTasks));
        Self::assemble(provider, task_state)
    }

    pub fn assemble(provider: Arc<SharedProvider>, task_state: Arc<SharedTaskState>) -> Self {
        let test_store = TestStore::new();
        let store = test_store.store.clone();
        let events = Arc::new(StoreEventRepository::new(store.clone()));
        let tasks = Arc::new(StoreTaskRepository::new(store.clone()));
        let settings = Arc::new(StoreSettings::new(store.clone()));
        let queue = Arc::new(InMemoryNotificationQueue::new());
        let sink = Arc::new(RecordingSink::default());

        let reader = Arc::new(MockReader(provider.clone()));
        let instance = ProviderInstance {
            descriptor: ProviderDescriptor {
                provider: provider.provider,
                display_name: provider.title.clone(),
            },
            reader: reader.clone(),
            writer: Some(Arc::new(MockWriter(provider.clone()))),
            task_provider: Some(Arc::new(MockTaskProvider(task_state.clone()))),
        };
        let registry = Arc::new(InMemoryProviderRegistry::new(vec![instance]));

        let service = ApplicationService::new(ApplicationPorts {
            events: events.clone(),
            categories: Arc::new(application::StoreCategoryRepository::new(store.clone())),
            tasks: tasks.clone(),
            bills: Arc::new(application::StoreBillRepository::new(store.clone())),
            subs: Arc::new(application::StoreSubscriptionRepository::new(store.clone())),
            people: Arc::new(application::StorePersonRepository::new(store.clone())),
            occasions: Arc::new(application::StoreOccasionRepository::new(store.clone())),
            savings: Arc::new(application::StoreSavingGoalRepository::new(store.clone())),
            notes: Arc::new(application::StoreNoteRepository::new(store.clone())),
            folders: Arc::new(application::StoreFolderStore::new(store.clone())),
            tags: Arc::new(application::StoreTagStore::new(store.clone())),
            providers: registry,
            settings,
            queue: queue.clone(),
            sink: sink.clone(),
            outbox: Arc::new(application::sync::OutboxQueue::new(store.clone())),
            view_tz: kst(),
        });

        Self {
            service,
            test_store,
            store,
            events,
            tasks,
            provider,
            task_state,
            sink,
            queue,
            tz: kst(),
        }
    }

    /// 로컬 캘린더를 준비한다 — (캘린더 id, 소유 계정) 쌍 반환.
    pub fn local_calendar(&self) -> (CalendarId, AccountId) {
        let account = AccountId::generate();
        self.events
            .ensure_account(account, ProviderKind::Local, Some("로컬"))
            .expect("account");
        let calendar = Calendar {
            id: CalendarId::generate(),
            source: SourceRef::local(account),
            title: "로컬".to_string(),
            color: CalendarColor::default_palette(),
            visible: true,
        };
        self.events.upsert_calendars(std::slice::from_ref(&calendar)).expect("calendar");
        (calendar.id, account)
    }

    /// 원격 provider 계정 캘린더를 준비한다(sync 없이 게이트 검증용) —
    /// mock의 calendars()와 같은 id를 쓴다.
    pub fn remote_calendar(&self) -> CalendarId {
        let calendar = Calendar {
            id: self.provider.calendar_id,
            source: SourceRef::new(
                self.provider.provider,
                self.provider.account_id,
                Some("cal-1".to_string()),
            ),
            title: "원격".to_string(),
            color: CalendarColor::default_palette(),
            visible: true,
        };
        self.events
            .ensure_account(
                self.provider.account_id,
                self.provider.provider,
                Some(&self.provider.title),
            )
            .expect("account");
        self.events.upsert_calendars(std::slice::from_ref(&calendar)).expect("calendar");
        calendar.id
    }
}

/// timed 이벤트 fixture — `start`부터 1시간.
pub fn timed_event(calendar: CalendarId, account: AccountId, provider: ProviderKind, start: DateTime<FixedOffset>, title: &str) -> Event {
    Event::new(
        EventId::generate(),
        SourceRef::new(provider, account, None),
        calendar,
        title,
        EventTime::timed(start, start + Duration::hours(1), kst()).unwrap(),
    )
}

/// 원격 이벤트 fixture — remote_id·개정 부여.
pub fn remote_event(calendar: CalendarId, account: AccountId, provider: ProviderKind, remote_id: &str, revision: &str, start: DateTime<FixedOffset>) -> Event {
    let mut event = timed_event(calendar, account, provider, start, "원격 일정");
    event.source.remote_id = Some(remote_id.to_string());
    event.revision = Revision::ETag(revision.to_string());
    event
}

/// 리마인더 붙은 timed 이벤트.
pub fn reminded_event(calendar: CalendarId, account: AccountId, start: DateTime<FixedOffset>, minutes_before: i64) -> Event {
    let mut event = timed_event(calendar, account, ProviderKind::Local, start, "알림 일정");
    event.reminders.push(Reminder::BeforeStart { minutes: minutes_before });
    event
}
