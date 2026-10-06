//! Phase 4 application 통합 테스트 — 임시 SQLite Store + mock provider로
//! 행동 계약을 검증한다(feature-inventory §4, PRD §10.4·§19.3·§19.8·§26).
//!
//! 필수 시나리오(task 지정): load_range 창 질의, sync_account
//! upsert·tombstone·cursor, outbox 재시도·failed·reset, capability 게이트,
//! sync_all 부분 실패 격리, fire_due 발화, 상태머신 전이 검증.

mod common;

use std::sync::Arc;

use common::*;
use domain::chrono::{Duration, Timelike};

use application::{
    AccountId, AppCommand, AppError, ApplicationPorts, ApplicationService, Calendar,
    CalendarColor, CalendarId, CommandEffect, CreateEventInput, EventRepository,
    InMemoryNotificationQueue, InMemoryProviderRegistry, InviteResponse, NaiveDate,
    NotificationQueue, OverlayMode, ProviderInstance, ProviderKind, RespondInviteInput, SourceRef,
    StoreEventRepository, StoreSettings, StoreTaskRepository, TaskRepository, UpdateEventInput,
    OVERLAY_SETTINGS_KEY,
};
use domain::{TaskOrigin, TaskStatus};

/// 오늘 KST 자정 — 뷰포트 fixture 기준점.
fn today_kst_midnight(
    tz: &application::TzName,
) -> domain::chrono::DateTime<domain::chrono::FixedOffset> {
    let today = application::chrono::Utc::now().with_timezone(&tz.tz()).date_naive();
    tz.resolve_wall_clock(today.and_hms_opt(0, 0, 0).unwrap())
}

// ---------------------------------------------------------------------------
// load_range — 창 질의(§10.1, §10.4)
// ---------------------------------------------------------------------------

#[test]
fn load_range는_창안_회차만_전개해_돌려준다() {
    let app = TestApp::with_writable_remote();
    let (cal, account) = app.local_calendar();
    let tz = kst();
    let midnight = today_kst_midnight(&tz);

    // 창 안: 오늘 10:00.
    let inside = timed_event(cal, account, ProviderKind::Local, midnight + Duration::hours(10), "안");
    // 창 밖: 200일 뒤.
    let outside = timed_event(cal, account, ProviderKind::Local, midnight + Duration::days(200), "밖");
    // 창 경계 반복: 오늘 시작 매일 반복 — 오늘 회차 1개.
    let mut recurring =
        timed_event(cal, account, ProviderKind::Local, midnight + Duration::hours(9), "반복");
    recurring.recurrence = Some(domain::Recurrence::new(domain::Frequency::Daily, 1).unwrap());

    for event in [&inside, &outside, &recurring] {
        app.events.upsert(event).unwrap();
    }

    // 뷰포트 = 오늘 하루.
    let viewport = domain::TimeRange { start: midnight, end: midnight + Duration::days(1) };
    let effect = app.service.dispatch(AppCommand::LoadRange(viewport)).expect("load");

    let CommandEffect::Range(result) = effect else { panic!("Range 효과") };
    let titles: Vec<&str> = result.items.iter().map(|i| i.event.title.as_str()).collect();
    assert!(titles.contains(&"안"), "{titles:?}");
    assert!(
        titles.contains(&"반복"),
        "창 경계 반복은 규칙 전개로 판정한다(§10.4): {titles:?}"
    );
    assert!(!titles.contains(&"밖"), "창 밖 이벤트는 제외된다: {titles:?}");
    assert_eq!(result.items.len(), 2);

    // 결정적 정렬 — 절대 시작 순(EC-KST-05).
    assert_eq!(result.items[0].event.title, "반복");
    assert_eq!(result.items[1].event.title, "안");

    // 첫 로드는 근접창 동기화 제안을 동반한다(§10.4 네비게이션 트리거).
    let proposal = result.sync_required.expect("근접창 제안");
    assert_eq!(
        proposal.start,
        viewport.start - Duration::days(application::PROXIMITY_WINDOW_DAYS)
    );

    // 같은 창 재요청 — 제안 억제(확보 창은 확장 전용, §10.4).
    let effect = app.service.dispatch(AppCommand::LoadRange(viewport)).unwrap();
    let CommandEffect::Range(result) = effect else { panic!() };
    assert!(result.sync_required.is_none(), "이미 확보한 창은 재제안하지 않는다");
}

// ---------------------------------------------------------------------------
// sync_account — upsert·cursor·중복 병합(§10.2, §10.4)
// ---------------------------------------------------------------------------

#[test]
fn sync_account는_이벤트를_적립하고_cursor를_기록한다() {
    let app = TestApp::with_writable_remote();
    let tz = kst();
    let start = today_kst_midnight(&tz) + Duration::hours(15);
    let remote = remote_event(
        app.provider.calendar_id,
        app.provider.account_id,
        ProviderKind::GoogleCalendar,
        "remote-1",
        "\"v1\"",
        start,
    );
    app.provider.push_page(vec![remote], Some("cursor-1"));

    let outcome = app
        .service
        .dispatch(AppCommand::SyncAccount(app.provider.account_id))
        .unwrap();
    let CommandEffect::Synced(outcomes) = outcome else { panic!() };
    assert_eq!(outcomes.len(), 1);
    let report = outcomes[0].result.as_ref().expect("동기화 성공");
    assert_eq!(report.upserted, 1);
    assert!(report.cursor_updated);
    assert_eq!(report.calendars, 1, "캘린더도 반영된다(FK 원본)");

    // 저장소 반영.
    let window = domain::TimeRange::default_display_window(now());
    let stored = app.events.query_range(&window).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].source.remote_id.as_deref(), Some("remote-1"));
    assert_eq!(stored[0].revision, domain::Revision::ETag("\"v1\"".to_string()));

    // cursor 기록(§10.3 sync_cursors).
    assert_eq!(
        app.events.get_cursor(app.provider.account_id).unwrap().as_deref(),
        Some("cursor-1")
    );

    // 계정 상태 Synced(§11.1).
    let snap = app.service.snapshot();
    let state = snap
        .accounts
        .iter()
        .find(|a| a.account_id == app.provider.account_id)
        .unwrap();
    assert!(matches!(state.status, application::AccountSyncStatus::Synced { .. }));

    // 재동기화(개정 동일) — 로컬 id 재사용으로 행이 늘지 않는다(§10.4).
    let local_id = stored[0].id;
    let mut same = remote_event(
        app.provider.calendar_id,
        app.provider.account_id,
        ProviderKind::GoogleCalendar,
        "remote-1",
        "\"v1\"",
        start,
    );
    same.id = local_id;
    app.provider.push_page(vec![same], None);
    let outcome = app
        .service
        .dispatch(AppCommand::SyncAccount(app.provider.account_id))
        .unwrap();
    let CommandEffect::Synced(outcomes) = outcome else { panic!() };
    let report = outcomes[0].result.as_ref().unwrap();
    assert_eq!(report.upserted, 1);
    let stored2 = app.events.query_range(&window).unwrap();
    assert_eq!(stored2.len(), 1, "재수신은 행을 늘리지 않는다");
    assert_eq!(stored2[0].id, local_id);
}

#[test]
fn sync_account는_cursor_만료시_창_전체로_폴백한다() {
    let app = TestApp::with_writable_remote();
    let tz = kst();
    let start = today_kst_midnight(&tz) + Duration::hours(8);

    // 1회차: cursor 발급.
    app.provider.push_page(Vec::new(), Some("cursor-1"));
    app.service.dispatch(AppCommand::SyncAccount(app.provider.account_id)).unwrap();

    // 2회차: cursor 만료 정규화형(InvalidRemoteData) → 폴백 1회 성공.
    let remote = remote_event(
        app.provider.calendar_id,
        app.provider.account_id,
        ProviderKind::GoogleCalendar,
        "remote-2",
        "\"v2\"",
        start,
    );
    app.provider.push_sync_error(provider_api::ProviderError::InvalidRemoteData);
    app.provider.push_page(vec![remote], Some("cursor-2"));

    let outcome = app
        .service
        .dispatch(AppCommand::SyncAccount(app.provider.account_id))
        .unwrap();
    let CommandEffect::Synced(outcomes) = outcome else { panic!() };
    let report = outcomes[0].result.clone().expect("폴백 성공");
    assert!(report.full_resync_fallback, "cursor 만료는 창 전체로 폴백한다(§10.4)");
    assert!(report.cursor_updated);
    assert_eq!(
        app.events.get_cursor(app.provider.account_id).unwrap().as_deref(),
        Some("cursor-2")
    );
}

// ---------------------------------------------------------------------------
// tombstone — 부활 방지·GC(§10.3)
// ---------------------------------------------------------------------------

#[test]
fn 삭제된_이벤트의_재수신은_tombstone으로_막는다() {
    let app = TestApp::with_writable_remote();
    let tz = kst();
    let start = today_kst_midnight(&tz) + Duration::hours(11);
    let remote = remote_event(
        app.provider.calendar_id,
        app.provider.account_id,
        ProviderKind::GoogleCalendar,
        "remote-del",
        "\"v1\"",
        start,
    );
    app.provider.push_page(vec![remote], None);
    app.service.dispatch(AppCommand::SyncAccount(app.provider.account_id)).unwrap();

    let window = domain::TimeRange::default_display_window(now());
    let local_id = app.events.query_range(&window).unwrap()[0].id;

    // 로컬 삭제 — tombstone 표식 + outbox delete 예약.
    app.service.dispatch(AppCommand::DeleteEvent(local_id)).unwrap();
    assert!(app.events.tombstones().unwrap().iter().any(|t| t.event_id == local_id));

    // 재동기화 — 같은 원격 항목 수신은 부활하지 않는다(§10.3, §19.3).
    let again = remote_event(
        app.provider.calendar_id,
        app.provider.account_id,
        ProviderKind::GoogleCalendar,
        "remote-del",
        "\"v1\"",
        start,
    );
    app.provider.push_page(vec![again], None);
    let outcome = app
        .service
        .dispatch(AppCommand::SyncAccount(app.provider.account_id))
        .unwrap();
    let CommandEffect::Synced(outcomes) = outcome else { panic!() };
    let report = outcomes[0].result.clone().unwrap();
    assert_eq!(report.suppressed_tombstones, 1);
    assert!(app.events.query_range(&window).unwrap().is_empty());
    assert!(app.events.get(local_id).unwrap().is_none());

    // GC — provider 영구삭제 확인(테스트가 확인자) 후 purge(§10.3).
    app.service
        .dispatch(AppCommand::PurgeTombstones(vec![application::PurgeKey {
            account_id: app.provider.account_id,
            provider: ProviderKind::GoogleCalendar,
            remote_id: "remote-del".to_string(),
        }]))
        .unwrap();
    assert!(app.events.tombstones().unwrap().is_empty());
}

// ---------------------------------------------------------------------------
// capability 게이트(ADR-008) — 읽기 전용 provider 쓰기 거부
// ---------------------------------------------------------------------------

#[test]
fn 읽기전용_provider의_쓰기는_거부되고_흔적을_남기지_않는다() {
    let app = TestApp::with_read_only();
    let cal = app.remote_calendar();
    let input = CreateEventInput {
        event: timed_event(cal, app.provider.account_id, ProviderKind::Ics, now(), "ICS에 생성"),
    };

    let err = app.service.dispatch(AppCommand::CreateEvent(input)).unwrap_err();
    assert_eq!(err, AppError::UnsupportedOperation, "capability 게이트(ADR-008)");

    // 거부는 사이드 이펙트가 없다 — 저장소·outbox 모두 무흔적.
    let window = domain::TimeRange::default_display_window(now());
    assert!(app.events.query_range(&window).unwrap().is_empty());
    assert_eq!(app.service.snapshot().outbox.pending, 0);
}

#[test]
fn read_only_캘린더의_삭제도_게이트에_막힌다() {
    let app = TestApp::with_read_only();
    let tz = kst();
    let start = today_kst_midnight(&tz) + Duration::hours(6);
    let remote = remote_event(
        app.provider.calendar_id,
        app.provider.account_id,
        ProviderKind::Ics,
        "ics-1",
        "\"ics-v1\"",
        start,
    );
    app.provider.push_page(vec![remote], None);
    app.service.dispatch(AppCommand::SyncAccount(app.provider.account_id)).unwrap();

    let window = domain::TimeRange::default_display_window(now());
    let event = app.events.query_range(&window).unwrap().remove(0);
    let err = app.service.dispatch(AppCommand::DeleteEvent(event.id)).unwrap_err();
    assert_eq!(err, AppError::UnsupportedOperation, "읽기 전용 소스는 삭제할 수 없다");
    // 데이터는 그대로 — offline-first(§4.6).
    assert!(app.events.get(event.id).unwrap().is_some());
}

// ---------------------------------------------------------------------------
// outbox — 재시도 backoff·failed·reset(§10.3, §10.4)
// ---------------------------------------------------------------------------

#[test]
fn outbox는_지수_backoff로_재시도하고_한도도달시_failed가_된다() {
    let app = TestApp::with_writable_remote();
    let cal = app.remote_calendar();
    let account = app.provider.account_id;
    let event =
        timed_event(cal, account, ProviderKind::GoogleCalendar, now() + Duration::hours(2), "푸시 대상");

    // 8회 실패 주입 → reset 후 9번째 성공.
    for _ in 0..8 {
        app.provider
            .create_errors
            .lock()
            .unwrap()
            .push(Some(provider_api::ProviderError::NetworkUnavailable));
    }

    // 생성 — 원격 계정이므로 outbox 적립.
    app.service
        .dispatch(AppCommand::CreateEvent(CreateEventInput { event }))
        .unwrap();
    assert_eq!(app.service.snapshot().outbox.pending, 1);
    let t0 = now(); // enqueue 시각 이후를 기준으로 삼는다.

    // backoff 경계 검증 — 실패 직후 재drain은 실행 대상이 없다.
    let report = app.service.drain_outbox_at(t0).unwrap();
    assert_eq!(report.failed, 1, "첫 실패");
    assert_eq!(
        app.service.drain_outbox_at(t0 + Duration::seconds(1)).unwrap().executed,
        0,
        "첫 재시도는 30s 후다(백오프 기저)"
    );

    // 총 8회 실패까지 시간을 전진시키며 drain — attempts=8에서 failed 확정.
    // 각 단계는 backoff 지연(+1s 마진 — utc_key micro 해상도 경계 방어)을
    // 두고 drain한다.
    let steps = [0i64, 31, 92, 213, 454, 935, 1896, 3697];
    for &sec in &steps[1..] {
        app.service.drain_outbox_at(t0 + Duration::seconds(sec)).unwrap();
    }
    let snap = app.service.snapshot();
    assert_eq!(snap.outbox.failed, 1, "최대 시도 도달은 failed로 확정된다(§10.4)");
    assert_eq!(snap.outbox.pending, 0);
    assert_eq!(app.provider.writes.lock().unwrap().len(), 8, "8회 시도 기록");

    // 사용자 재개(reset) → drain 성공 → 원격 반영 + 저장소 되적.
    app.service.retry_failed_outbox().unwrap();
    let report = app.service.drain_outbox_at(t0 + Duration::seconds(3690)).unwrap();
    assert_eq!(report.succeeded, 1);
    let window = domain::TimeRange::default_display_window(now());
    let stored = app.events.query_range(&window).unwrap();
    assert_eq!(stored.len(), 1);
    assert!(stored[0].source.remote_id.is_some(), "drain 성공은 remote_id를 되적는다");
    assert_eq!(stored[0].revision, domain::Revision::ETag("\"created-1\"".to_string()));
    assert_eq!(app.service.snapshot().outbox.failed, 0);
}

/// A-2 후속(review-pr-high MEDIUM) — RetryFailedOutbox의 재시작-재개.
/// 기존 구현은 in-memory failed_ops만 drain해 프로세스 재시작 후 영속
/// failed 행을 재개하지 못했다. 저장소 failed 전체 재개가 정본이다.
#[test]
fn retry_failed는_재시작_후에도_저장소_failed를_재개한다() {
    let app = TestApp::with_writable_remote();
    let cal = app.remote_calendar();
    let account = app.provider.account_id;
    let event = timed_event(
        cal,
        account,
        ProviderKind::GoogleCalendar,
        now() + Duration::hours(2),
        "재개 대상",
    );
    for _ in 0..8 {
        app.provider
            .create_errors
            .lock()
            .unwrap()
            .push(Some(provider_api::ProviderError::NetworkUnavailable));
    }
    app.service
        .dispatch(AppCommand::CreateEvent(CreateEventInput { event }))
        .unwrap();
    let t0 = now();
    for &sec in &[0i64, 31, 92, 213, 454, 935, 1896, 3697] {
        app.service.drain_outbox_at(t0 + Duration::seconds(sec)).unwrap();
    }
    assert_eq!(app.service.snapshot().outbox.failed, 1, "8회 실패 → failed 확정");

    // "재시작" — 같은 저장소·provider 위의 새 service(메모리 failed_ops는 빈).
    let reader = Arc::new(MockReader(app.provider.clone()));
    let instance = ProviderInstance {
        descriptor: provider_api::ProviderDescriptor {
            provider: app.provider.provider,
            display_name: app.provider.title.clone(),
        },
        reader: reader.clone(),
        writer: Some(Arc::new(MockWriter(app.provider.clone()))),
        task_provider: Some(Arc::new(MockTaskProvider(app.task_state.clone()))),
    };
    let registry = Arc::new(InMemoryProviderRegistry::new(vec![instance]));
    let restarted = ApplicationService::new(ApplicationPorts {
        events: app.events.clone(),
        categories: Arc::new(application::StoreCategoryRepository::new(app.store.clone())),
        tasks: app.tasks.clone(),
        bills: Arc::new(application::StoreBillRepository::new(app.store.clone())),
        subs: Arc::new(application::StoreSubscriptionRepository::new(app.store.clone())),
        people: Arc::new(application::StorePersonRepository::new(app.store.clone())),
        occasions: Arc::new(application::StoreOccasionRepository::new(app.store.clone())),
        savings: Arc::new(application::StoreSavingGoalRepository::new(app.store.clone())),
        notes: Arc::new(application::StoreNoteRepository::new(app.store.clone())),
        folders: Arc::new(application::StoreFolderStore::new(app.store.clone())),
        tags: Arc::new(application::StoreTagStore::new(app.store.clone())),
        providers: registry,
        settings: Arc::new(StoreSettings::new(app.store.clone())),
        queue: Arc::new(InMemoryNotificationQueue::new()),
        sink: Arc::new(RecordingSink::default()),
        outbox: Arc::new(application::sync::OutboxQueue::new(app.store.clone())),
        view_tz: kst(),
    });

    // 기존 구현이었다면 메모리 목록이 비어 0건(결함) — 저장소 재개는 1건.
    let resumed = restarted.retry_failed_outbox().unwrap();
    assert_eq!(resumed, 1, "재시작 후에도 저장소 failed 행을 재개한다");

    // 재개 행은 다시 drain된다(원격 정상화 — create_errors 소진).
    let report = restarted.drain_outbox_at(t0 + Duration::seconds(3700)).unwrap();
    assert_eq!(report.succeeded, 1, "재개 후 drain 성공");
}

/// 시간 통계(계획 time-insights Task 2) — GetInsights dispatch가 저장소
/// 이벤트를 집계해 Insights 페이로드로 돌려준다. timed_event는 1시간
/// 고정이라 2건 = 120분.
#[test]
fn get_insights는_timed_집계를_돌려준다() {
    let app = TestApp::with_writable_remote();
    let cal = app.remote_calendar();
    let account = app.provider.account_id;
    for (i, title) in ["회의A", "회의B"].iter().enumerate() {
        let event = timed_event(
            cal,
            account,
            ProviderKind::GoogleCalendar,
            now() - Duration::hours(24 + i as i64),
            title,
        );
        app.service
            .dispatch(AppCommand::CreateEvent(CreateEventInput { event }))
            .unwrap();
    }
    match app.service.dispatch(AppCommand::GetInsights { days: 7 }) {
        Ok(CommandEffect::Insights(r)) => {
            assert_eq!(r.days, 7);
            assert_eq!(r.total_meeting_min, 120, "1시간 이벤트 2건");
            assert_eq!(r.timed_event_count, 2);
        }
        other => panic!("Insights 페이로드 예상, 실제 {other:?}"),
    }
}

/// 전수 검색(계획 search-events Task 2) — 창 밖 과거 이벤트도 적중.
#[test]
fn search_events는_창_밖_과거도_적중한다() {
    use application::chrono::Datelike;
    let app = TestApp::with_writable_remote();
    let cal = app.remote_calendar();
    let account = app.provider.account_id;
    // 1년 전 과거 — 어떤 뷰포트 창에도 없다.
    let past = timed_event(
        cal,
        account,
        ProviderKind::GoogleCalendar,
        now() - Duration::days(365),
        "작년 회고",
    );
    let near = timed_event(cal, account, ProviderKind::GoogleCalendar, now(), "오늘 회의");
    for event in [past, near] {
        app.service
            .dispatch(AppCommand::CreateEvent(CreateEventInput { event }))
            .unwrap();
    }
    match app.service.dispatch(AppCommand::SearchEvents { query: "회".into(), limit: 50 }) {
        Ok(CommandEffect::SearchResults(items)) => {
            let titles: Vec<&str> = items.iter().map(|i| i.event.title.as_str()).collect();
            assert!(titles.contains(&"작년 회고"), "전수 — 과거 적중: {titles:?}");
            assert!(titles.contains(&"오늘 회의"));
            // 회차 라벨 근거 — original_date가 wall_start 날짜.
            assert!(items.iter().all(|i| i.occurrence.original_date.year() == 2025
                || i.occurrence.original_date.year() == 2026));
        }
        other => panic!("SearchResults 예상, 실제 {other:?}"),
    }
}

#[test]
fn create후_update하면_drain이_최신값을_push한다() {
    let app = TestApp::with_writable_remote();
    let cal = app.remote_calendar();
    let account = app.provider.account_id;

    let event =
        timed_event(cal, account, ProviderKind::GoogleCalendar, now() + Duration::hours(3), "v1");
    app.service
        .dispatch(AppCommand::CreateEvent(CreateEventInput { event: event.clone() }))
        .unwrap();

    // 수정 — 아직 원격 생성 전(드래프트).
    let mut updated = event;
    updated.title = "v2".to_string();
    app.service
        .dispatch(AppCommand::UpdateEvent(UpdateEventInput { event: updated }))
        .unwrap();

    // drain — create 먼저 실행, 뒤이은 update op은 원격 생성 완료 후라
    // update push로 나간다. 최종 상태는 항상 최신 로컬 값이다.
    app.service.drain_outbox_at(now()).unwrap();
    let writes = app.provider.writes.lock().unwrap().clone();
    assert_eq!(
        writes,
        vec!["create".to_string(), "update".to_string()],
        "create → update 순으로 push된다(참조 적재 — 최종값 보장)"
    );

    let window = domain::TimeRange::default_display_window(now());
    let stored = app.events.query_range(&window).unwrap();
    assert_eq!(stored[0].title, "v2", "원격 생성 결과는 최신 로컬 값이다");
    assert!(stored[0].source.remote_id.is_some());
}

// ---------------------------------------------------------------------------
// sync_all — 부분 실패 격리(§10.4)
// ---------------------------------------------------------------------------

#[test]
fn sync_all은_한_계정_실패가_다른_계정을_막지_않는다() {
    let account_a = AccountId::generate();
    let account_b = AccountId::generate();
    let provider_a = Arc::new(SharedProvider::new(
        account_a,
        ProviderKind::GoogleCalendar,
        provider_api::ProviderCapabilities::read_write_full(),
    ));
    let provider_b = Arc::new(SharedProvider::new(
        account_b,
        ProviderKind::MicrosoftGraph,
        provider_api::ProviderCapabilities::read_write_full(),
    ));

    let test_store = TestStore::new();
    let events = Arc::new(StoreEventRepository::new(test_store.store.clone()));
    let tasks = Arc::new(StoreTaskRepository::new(test_store.store.clone()));
    let settings = Arc::new(StoreSettings::new(test_store.store.clone()));
    let queue = Arc::new(InMemoryNotificationQueue::new());
    let sink = Arc::new(RecordingSink::default());

    let instances = vec![
        ProviderInstance {
            descriptor: provider_api::ProviderDescriptor {
                provider: ProviderKind::GoogleCalendar,
                display_name: "A".to_string(),
            },
            reader: Arc::new(MockReader(provider_a.clone())),
            writer: Some(Arc::new(MockWriter(provider_a.clone()))),
            task_provider: None,
        },
        ProviderInstance {
            descriptor: provider_api::ProviderDescriptor {
                provider: ProviderKind::MicrosoftGraph,
                display_name: "B".to_string(),
            },
            reader: Arc::new(MockReader(provider_b.clone())),
            writer: Some(Arc::new(MockWriter(provider_b.clone()))),
            task_provider: None,
        },
    ];
    let registry = Arc::new(InMemoryProviderRegistry::new(instances));
    let service = ApplicationService::new(ApplicationPorts {
        events: events.clone(),
        categories: Arc::new(application::StoreCategoryRepository::new(test_store.store.clone())),
        tasks,
        bills: Arc::new(application::StoreBillRepository::new(test_store.store.clone())),
        subs: Arc::new(application::StoreSubscriptionRepository::new(test_store.store.clone())),
        people: Arc::new(application::StorePersonRepository::new(test_store.store.clone())),
        occasions: Arc::new(application::StoreOccasionRepository::new(test_store.store.clone())),
        savings: Arc::new(application::StoreSavingGoalRepository::new(test_store.store.clone())),
        notes: Arc::new(application::StoreNoteRepository::new(test_store.store.clone())),
        folders: Arc::new(application::StoreFolderStore::new(test_store.store.clone())),
        tags: Arc::new(application::StoreTagStore::new(test_store.store.clone())),
        providers: registry,
        settings,
        queue,
        sink,
        outbox: Arc::new(application::sync::OutboxQueue::new(test_store.store.clone())),
        view_tz: kst(),
    });

    // A 성공 데이터, B 네트워크 단절.
    let start = today_kst_midnight(&kst()) + Duration::hours(13);
    provider_a.push_page(
        vec![remote_event(
            provider_a.calendar_id,
            account_a,
            ProviderKind::GoogleCalendar,
            "a-1",
            "\"va\"",
            start,
        )],
        None,
    );
    provider_b.push_sync_error(provider_api::ProviderError::NetworkUnavailable);

    let outcome = service.dispatch(AppCommand::SyncAll).unwrap();
    let CommandEffect::Synced(outcomes) = outcome else { panic!() };
    assert_eq!(outcomes.len(), 2, "계정별 독립 실행(§10.4)");

    let a = outcomes.iter().find(|o| o.account_id == Some(account_a)).unwrap();
    let b = outcomes.iter().find(|o| o.account_id == Some(account_b)).unwrap();
    assert!(a.result.is_ok(), "A는 성공");
    assert_eq!(
        b.result.as_ref().unwrap_err(),
        &AppError::NetworkUnavailable,
        "B는 승격된 네트워크 오류 — 빈 결과로 위장하지 않는다(§0.2)"
    );

    // A의 데이터는 살아 있다 — offline-first(§4.6).
    let window = domain::TimeRange::default_display_window(now());
    let stored = events.query_range(&window).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].source.account_id, account_a);

    // 상태: A Synced, B Failed(§11.1).
    let snap = service.snapshot();
    let sa = snap.accounts.iter().find(|s| s.account_id == account_a).unwrap();
    let sb = snap.accounts.iter().find(|s| s.account_id == account_b).unwrap();
    assert!(matches!(sa.status, application::AccountSyncStatus::Synced { .. }));
    assert!(matches!(sb.status, application::AccountSyncStatus::Failed { .. }));
}

// ---------------------------------------------------------------------------
// fire_due — 발화·더블 발화 방지(§19.8, §32.1)
// ---------------------------------------------------------------------------

#[test]
fn fire_due는_만료_알림을_한번만_발화한다() {
    let app = TestApp::with_writable_remote();
    let (cal, account) = app.local_calendar();

    // 시작이 10분 전, 알림은 시작 15분 전 = 25분 전(만료 상태).
    let event = reminded_event(cal, account, now() - Duration::minutes(10), 15);
    app.service
        .dispatch(AppCommand::CreateEvent(CreateEventInput { event }))
        .unwrap();

    // 아직 만료 전(fire_at = now-25분보다 이른 기준 시각) — 발화 없음.
    let report = app.service.fire_due_at(now() - Duration::minutes(30)).unwrap();
    assert_eq!(report.fired, 0);

    // 만료 후 발화.
    let report = app.service.fire_due_at(now()).unwrap();
    assert_eq!(report.fired, 1, "schedule→fire(§32.1)");
    let fired = app.sink.fired.lock().unwrap();
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].title, "알림 일정");
    drop(fired);

    // 재폴링 — fired 상태가 재발화를 막는다(§19.8 더블 발화 방지).
    let report = app.service.fire_due_at(now()).unwrap();
    assert_eq!(report.fired, 0);
    assert_eq!(app.sink.fired.lock().unwrap().len(), 1);
}

#[test]
fn 알림_끄기는_만료_알림을_억제한다() {
    let app = TestApp::with_writable_remote();
    let (cal, account) = app.local_calendar();
    let event = reminded_event(cal, account, now() - Duration::minutes(10), 15);
    app.service
        .dispatch(AppCommand::CreateEvent(CreateEventInput { event }))
        .unwrap();
    // alertsEnabled=false 저장(기존 UpdateSettings 경로).
    app.service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: "alertsEnabled".to_string(),
            value: serde_json::json!(false),
            expected_version: None,
        }))
        .unwrap();

    let report = app.service.fire_due_at(now()).unwrap();
    assert_eq!(report.fired, 0, "끈 알림은 발화하지 않는다");
    assert_eq!(report.suppressed, 1, "억제 카운트");
    assert_eq!(app.sink.fired.lock().unwrap().len(), 0);
    // 억제 후 재폴링 — cancelled로 재발화하지 않는다.
    let again = app.service.fire_due_at(now()).unwrap();
    assert_eq!(again.fired + again.suppressed, 0, "취소 정리");
}

#[test]
fn dnd_구간은_알림을_억제한다() {
    let app = TestApp::with_writable_remote();
    let (cal, account) = app.local_calendar();
    let event = reminded_event(cal, account, now() - Duration::minutes(10), 15);
    app.service
        .dispatch(AppCommand::CreateEvent(CreateEventInput { event }))
        .unwrap();
    // 폴링 시각 = 실제 now + 1시간(만료 보장) — DND 창을 그 시각 하루로.
    let target = now() + Duration::hours(1);
    let local = target.with_timezone(&kst().tz());
    let (sh, sm) = (local.hour(), local.minute());
    let (eh, em) = ((local.hour() + 1) % 24, local.minute());
    for (k, v) in [
        ("dndEnabled", serde_json::json!(true)),
        ("dndStart", serde_json::json!(format!("{sh:02}:{sm:02}"))),
        ("dndEnd", serde_json::json!(format!("{eh:02}:{em:02}"))),
    ] {
        app.service
            .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
                key: k.to_string(),
                value: v,
                expected_version: None,
            }))
            .unwrap();
    }

    let report = app.service.fire_due_at(target).unwrap();
    assert_eq!(report.fired, 0, "DND 구간 발화 억제");
    assert_eq!(report.suppressed, 1);
    assert_eq!(app.sink.fired.lock().unwrap().len(), 0);
}

#[test]
fn 발화_실패는_다음_폴링이_재시도한다() {
    // 실패 sink 조립 — 폴백까지 실패한 경우의 재시도 경로(§19.8).
    let test_store = TestStore::new();
    let events = Arc::new(StoreEventRepository::new(test_store.store.clone()));
    let tasks = Arc::new(StoreTaskRepository::new(test_store.store.clone()));
    let settings = Arc::new(StoreSettings::new(test_store.store.clone()));
    let queue = Arc::new(InMemoryNotificationQueue::new());
    let service = ApplicationService::new(ApplicationPorts {
        events: events.clone(),
        categories: Arc::new(application::StoreCategoryRepository::new(test_store.store.clone())),
        tasks,
        bills: Arc::new(application::StoreBillRepository::new(test_store.store.clone())),
        subs: Arc::new(application::StoreSubscriptionRepository::new(test_store.store.clone())),
        people: Arc::new(application::StorePersonRepository::new(test_store.store.clone())),
        occasions: Arc::new(application::StoreOccasionRepository::new(test_store.store.clone())),
        savings: Arc::new(application::StoreSavingGoalRepository::new(test_store.store.clone())),
        notes: Arc::new(application::StoreNoteRepository::new(test_store.store.clone())),
        folders: Arc::new(application::StoreFolderStore::new(test_store.store.clone())),
        tags: Arc::new(application::StoreTagStore::new(test_store.store.clone())),
        providers: Arc::new(InMemoryProviderRegistry::new(Vec::new())),
        settings,
        queue: queue.clone(),
        sink: Arc::new(FailingSink),
        outbox: Arc::new(application::sync::OutboxQueue::new(test_store.store.clone())),
        view_tz: kst(),
    });

    // 대상 이벤트 + 만료 항목을 직접 적립.
    let (cal_id, account) = {
        let local = AccountId::generate();
        events.ensure_account(local, ProviderKind::Local, None).unwrap();
        let calendar = Calendar {
            id: CalendarId::generate(),
            source: SourceRef::local(local),
            title: "로컬".to_string(),
            color: CalendarColor::default_palette(),
            visible: true,
        };
        events.upsert_calendars(std::slice::from_ref(&calendar)).unwrap();
        (calendar.id, local)
    };
    let event = timed_event(cal_id, account, ProviderKind::Local, now(), "재시도 대상");
    events.upsert(&event).unwrap();
    queue
        .upsert_many(&[application::ports::ScheduledNotification {
            id: "n1".to_string(),
            event_id: event.id,
            original_date: NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
            fire_at: now() - Duration::minutes(1),
        }])
        .unwrap();

    // 실패 — 항목이 scheduled로 남는다.
    let report = service.fire_due_at(now()).unwrap();
    assert_eq!(report.failed, 1);
    assert_eq!(queue.due(now()).unwrap().len(), 1, "실패 항목은 재시도 대상으로 남는다");
}

// ---------------------------------------------------------------------------
// overlay 상태머신(§26)
// ---------------------------------------------------------------------------

#[test]
fn 전이_표_밖_목표는_거부되고_상태가_유지된다() {
    let app = TestApp::with_writable_remote();

    // Disabled → DesktopLocked — §26 전이 표 위반(위젯 없이 직접 진입).
    let err = app
        .service
        .dispatch(AppCommand::SetOverlayMode(OverlayMode::DesktopLocked))
        .unwrap_err();
    assert_eq!(err, AppError::UnsupportedOperation);
    assert_eq!(app.service.snapshot().overlay, OverlayMode::Disabled, "거부 시 현재 상태 유지");

    // 정상 경로 전체 — Disabled → Widget → Locked → Editing → Locked → Widget → Disabled.
    for target in [
        OverlayMode::Widget,
        OverlayMode::DesktopLocked,
        OverlayMode::DesktopEditing,
        OverlayMode::DesktopLocked,
        OverlayMode::Widget,
        OverlayMode::Disabled,
    ] {
        app.service.dispatch(AppCommand::SetOverlayMode(target)).unwrap();
        assert_eq!(app.service.snapshot().overlay, target);
    }
}

#[test]
fn 부팅_복원은_편집_세션을_locked로_clamp한다() {
    let app = TestApp::with_writable_remote();
    // 저장 세션 주입 — DesktopEditing으로 저장돼 있었다고 가정.
    let session = application::OverlaySessionSnapshot {
        mode: OverlayMode::DesktopEditing,
        placement: Some(application::OverlayPlacement {
            display_id: "\\\\.\\DISPLAY1".to_string(),
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 300.0,
            scale_factor: 1.25,
            opacity: 0.85,
        }),
    };
    storage::settings_repository::set(&app.store, OVERLAY_SETTINGS_KEY, &session).unwrap();

    let effect = app.service.dispatch(AppCommand::RestoreOverlay).unwrap();
    let CommandEffect::Overlay(effect) = effect else { panic!() };
    assert_eq!(effect.mode, OverlayMode::DesktopLocked, "§26 — 편집 세션 복원 금지");
    assert_eq!(app.service.snapshot().overlay, OverlayMode::DesktopLocked);
    assert!(effect.placement.is_some(), "배치도 함께 복원된다");
}

#[test]
fn 세션_없는_placement_저장은_widget_세션을_영속하고_상태는_disabled를_유지한다() {
    let app = TestApp::with_writable_remote();
    // 초기 상태 — Disabled, 저장 세션 없음(첫 실행).
    assert_eq!(app.service.snapshot().overlay, OverlayMode::Disabled);
    assert!(
        storage::settings_repository::get::<application::OverlaySessionSnapshot>(
            &app.store,
            OVERLAY_SETTINGS_KEY,
        )
        .unwrap()
        .is_none(),
        "세션 없는 초기 상태 전제"
    );

    let placement = application::OverlayPlacement {
        display_id: "\\\\.\\DISPLAY1".to_string(),
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 300.0,
        scale_factor: 1.25,
        opacity: 0.85,
    };
    let effect = app
        .service
        .dispatch(AppCommand::SetOverlayPlacement(placement.clone()))
        .unwrap();
    let CommandEffect::Overlay(effect) = effect else { panic!() };
    assert_eq!(effect.mode, OverlayMode::Disabled, "§26 — placement 저장은 전이가 아니다");
    assert_eq!(effect.placement, Some(placement.clone()));

    // 상태머신은 건드리지 않고, 세션만 mode=Widget으로 영속된다(§12.1).
    assert_eq!(app.service.snapshot().overlay, OverlayMode::Disabled);
    let saved = storage::settings_repository::get::<application::OverlaySessionSnapshot>(
        &app.store,
        OVERLAY_SETTINGS_KEY,
    )
    .unwrap()
    .expect("placement 저장으로 세션이 생긴다")
    .value;
    assert_eq!(saved.mode, OverlayMode::Widget, "모드 없는 좌표는 Widget 기록");
    assert_eq!(saved.placement, Some(placement));
}

#[test]
fn widget_활성화는_저장된_placement를_effect로_반환한다() {
    let app = TestApp::with_writable_remote();
    let placement = application::OverlayPlacement {
        display_id: "\\\\.\\DISPLAY1".to_string(),
        x: 10.0,
        y: 20.0,
        width: 320.0,
        height: 240.0,
        scale_factor: 1.0,
        opacity: 0.9,
    };

    // Disabled 상태에서 placement만 먼저 저장(§12.1 — Widget 기본 기록).
    app.service
        .dispatch(AppCommand::SetOverlayPlacement(placement.clone()))
        .unwrap();
    assert_eq!(app.service.snapshot().overlay, OverlayMode::Disabled);

    let effect = app
        .service
        .dispatch(AppCommand::SetOverlayMode(OverlayMode::Widget))
        .unwrap();
    let CommandEffect::Overlay(effect) = effect else { panic!() };
    assert_eq!(effect.mode, OverlayMode::Widget);
    assert_eq!(
        effect.placement,
        Some(placement),
        "활성화는 저장된 배치를 그대로 실어 반환한다"
    );
    assert_eq!(app.service.snapshot().overlay, OverlayMode::Widget);
}

// ---------------------------------------------------------------------------
// settings CAS(§10.3)
// ---------------------------------------------------------------------------

#[test]
fn 설정은_versioned_cas로_갱신된다() {
    let app = TestApp::with_writable_remote();
    let key = "ui.theme";

    // CAS — 없는 키의 기대버전은 NotFound로 번역된다(§27).
    let err = app
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: key.to_string(),
            value: serde_json::json!("dark"),
            expected_version: Some(1),
        }))
        .unwrap_err();
    assert_eq!(err, AppError::NotFound("settings:ui.theme".to_string()));

    // 무조건 쓰기 → version 1.
    let effect = app
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: key.to_string(),
            value: serde_json::json!("dark"),
            expected_version: None,
        }))
        .unwrap();
    let CommandEffect::Settings { version } = effect else { panic!() };
    assert_eq!(version, 1);

    // CAS 성공 → version 2.
    let effect = app
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: key.to_string(),
            value: serde_json::json!("light"),
            expected_version: Some(1),
        }))
        .unwrap();
    let CommandEffect::Settings { version } = effect else { panic!() };
    assert_eq!(version, 2);

    // 오래된 기대버전 → StorageFailure(낙관적 동시성 제어).
    let err = app
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: key.to_string(),
            value: serde_json::json!("system"),
            expected_version: Some(1),
        }))
        .unwrap_err();
    assert_eq!(err, AppError::StorageFailure);
}

// ---------------------------------------------------------------------------
// 할 일 — 로컬 정본 CRUD + Google Tasks 동기(§9.0.2)
// ---------------------------------------------------------------------------

#[test]
fn 로컬_할일은_provider_없이_crud된다() {
    let app = TestApp::with_writable_remote();
    // storage 계정 행은 있지만 provider에 등록되지 않은 계정 — 로컬 정본.
    let (_cal, unknown_account) = app.local_calendar();

    let effect = app
        .service
        .dispatch(AppCommand::CreateTask(application::CreateTaskInput {
            account_id: unknown_account,
            title: "로컬 할 일".to_string(),
            notes: Some("메모".to_string()),
            due: Some(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()),
            tasklist: None,
            parent: None,
        }))
        .unwrap();
    let CommandEffect::TaskCreated(task) = effect else { panic!() };
    assert!(matches!(task.origin, TaskOrigin::Local(_)));
    assert_eq!(app.service.snapshot().outbox.pending, 0, "로컬 정본은 outbox에 들지 않는다");

    // 완료 전이 — completed_at 기록(§30.2).
    app.service.dispatch(AppCommand::CompleteTask(task.id)).unwrap();
    let stored = app.tasks.get(task.id).unwrap().unwrap();
    assert_eq!(stored.status, TaskStatus::Completed);
    assert!(stored.completed_at.is_some());

    // 완료 해제 — completed_at 청소(계약 문서 §2.7-5).
    app.service.dispatch(AppCommand::ReopenTask(task.id)).unwrap();
    let stored = app.tasks.get(task.id).unwrap().unwrap();
    assert_eq!(stored.status, TaskStatus::NeedsAction);
    assert!(stored.completed_at.is_none(), "완료 해제 시 completed_at 잔류 금지");
}

/// 하위 할 일 — 한 단계만 허용, 상위 삭제 시 함께 삭제, 완료는 진행 중 표식을 끈다.
#[test]
fn 하위_할일은_한_단계만_두고_상위와_함께_지운다() {
    let app = TestApp::with_writable_remote();
    let (_cal, account) = app.local_calendar();
    let mk = |title: &str, parent: Option<domain::TaskId>| {
        app.service.dispatch(AppCommand::CreateTask(application::CreateTaskInput {
            account_id: account,
            title: title.to_string(),
            notes: None,
            due: None,
            tasklist: None,
            parent,
        }))
    };
    let Ok(CommandEffect::TaskCreated(top)) = mk("상위", None) else { panic!() };
    let Ok(CommandEffect::TaskCreated(sub)) = mk("하위", Some(top.id)) else { panic!() };
    assert_eq!(sub.parent, Some(top.id));
    assert!(mk("손자", Some(sub.id)).is_err(), "두 단계는 거부");

    let mut doing = app.tasks.get(top.id).unwrap().unwrap();
    doing.in_progress = true;
    app.service.dispatch(AppCommand::UpdateTask(application::UpdateTaskInput { task: doing })).unwrap();
    assert!(app.tasks.get(top.id).unwrap().unwrap().in_progress);
    app.service.dispatch(AppCommand::CompleteTask(top.id)).unwrap();
    assert!(!app.tasks.get(top.id).unwrap().unwrap().in_progress, "완료는 진행 중을 끈다");

    app.service.dispatch(AppCommand::DeleteTask(top.id)).unwrap();
    assert!(app.tasks.get(sub.id).unwrap().is_none(), "하위도 함께 삭제");
}

#[test]
fn google_tasks_동기화는_재수신을_병합한다() {
    let app = TestApp::with_writable_remote();
    app.remote_calendar(); // 계정 FK 선행 확보.
    let account = app.provider.account_id;

    app.task_state.push_remote("구글 할 일", "gt-1", Some(NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()));
    let report = app.service.sync_tasks(account).expect("sync");
    assert_eq!(report.upserted, 1);
    assert_eq!(app.tasks.list().unwrap().len(), 1);

    // 재sync — 같은 remote_id는 기존 행 재사용(§10.4 중복 억제).
    let report = app.service.sync_tasks(account).expect("sync 2");
    assert_eq!(report.merged, 1);
    assert_eq!(app.tasks.list().unwrap().len(), 1, "재수신은 행을 늘리지 않는다");

    // 로컬 전용 보드 칸은 재수신에도 보존된다.
    let mut t = app.tasks.list().unwrap().remove(0);
    t.in_progress = true;
    app.tasks.upsert(&t).unwrap();
    app.service.sync_tasks(account).expect("sync 3");
    assert!(app.tasks.get(t.id).unwrap().unwrap().in_progress, "진행 중 보존");
}

// ---------------------------------------------------------------------------
// respond_invite(§9.1)
// ---------------------------------------------------------------------------

#[test]
fn 초대_응답은_참석자_상태를_바꾸고_원격반영을_예약한다() {
    let app = TestApp::with_writable_remote();
    let tz = kst();
    let start = today_kst_midnight(&tz) + Duration::hours(16);

    // 참석자 포함 원격 이벤트 동기화.
    let mut remote = remote_event(
        app.provider.calendar_id,
        app.provider.account_id,
        ProviderKind::GoogleCalendar,
        "invite-1",
        "\"v1\"",
        start,
    );
    remote.attendees.push(domain::Attendee {
        email: "me@example.com".to_string(),
        name: None,
        status: domain::ResponseStatus::NeedsAction,
        optional: false,
    });
    app.provider.push_page(vec![remote], None);
    app.service.dispatch(AppCommand::SyncAccount(app.provider.account_id)).unwrap();

    let window = domain::TimeRange::default_display_window(now());
    let event = app.events.query_range(&window).unwrap().remove(0);
    let pending_before = app.service.snapshot().outbox.pending;

    app.service
        .dispatch(AppCommand::RespondInvite(RespondInviteInput {
            event_id: event.id,
            attendee_email: "ME@example.com".to_string(),
            response: InviteResponse::Accepted,
        }))
        .unwrap();

    // 상태 변경(대소문자 무시 매칭) + outbox 예약.
    let updated = app.events.get(event.id).unwrap().unwrap();
    let me = updated.attendees.iter().find(|a| a.email == "me@example.com").unwrap();
    assert_eq!(me.status, domain::ResponseStatus::Accepted);
    assert_eq!(app.service.snapshot().outbox.pending, pending_before + 1);

    // drain — update push로 나간다.
    app.service.drain_outbox_at(now()).unwrap();
    assert!(app.provider.writes.lock().unwrap().contains(&"update".to_string()));
}

// ---------------------------------------------------------------------------
// 보조 — cursor port의 set/get/clear 계약
// ---------------------------------------------------------------------------

#[test]
fn cursor는_set_get_clear_계약을_지킨다() {
    let app = TestApp::with_writable_remote();
    app.remote_calendar(); // 계정 FK 선행 확보.
    assert!(app.events.get_cursor(app.provider.account_id).unwrap().is_none());
    app.events.set_cursor(app.provider.account_id, "c-1").unwrap();
    assert_eq!(app.events.get_cursor(app.provider.account_id).unwrap().as_deref(), Some("c-1"));
    app.events.clear_cursor(app.provider.account_id).unwrap();
    assert!(app.events.get_cursor(app.provider.account_id).unwrap().is_none());
}

// ---------------------------------------------------------------------------
// GetEvent·ListCalendars — 읽기 경로(§10.1, §17.1)
// ---------------------------------------------------------------------------

#[test]
fn get_event는_단일_행을_돌려주고_없으면_NotFound다() {
    let app = TestApp::with_writable_remote();
    let (cal, account) = app.local_calendar();

    let event =
        timed_event(cal, account, ProviderKind::GoogleCalendar, now() + Duration::hours(3), "v1");
    let id = event.id;
    app.service
        .dispatch(AppCommand::CreateEvent(CreateEventInput { event }))
        .unwrap();

    let effect = app.service.dispatch(AppCommand::GetEvent(id)).unwrap();
    let CommandEffect::Event(e) = effect else { panic!("Event 효과") };
    assert_eq!(e.id, id, "단일 행은 요청한 id와 같다");

    let missing = application::EventId::generate();
    let err = app.service.dispatch(AppCommand::GetEvent(missing)).unwrap_err();
    assert_eq!(err, AppError::NotFound(format!("events:{missing}")), "없는 행은 NotFound(§27)");
}

#[test]
fn list_calendars는_시드된_캘린더를_돌려준다() {
    let app = TestApp::with_writable_remote();
    let (local_cal, _account) = app.local_calendar();

    let effect = app.service.dispatch(AppCommand::ListCalendars).unwrap();
    let CommandEffect::Calendars(v) = effect else { panic!("Calendars 효과") };
    assert!(!v.is_empty(), "시드된 캘린더는 비어 있지 않다");
    assert!(
        v.iter().any(|c| c.id == local_cal),
        "로컬 캘린더가 목록에 포함된다: {:?}",
        v.iter().map(|c| c.id).collect::<Vec<_>>()
    );
}

// ---------------------------------------------------------------------------
// outbox failed — 영속 조회·폐기(§10.4 사용자 노출 상태, A-2)
// ---------------------------------------------------------------------------

#[test]
fn list_failed_outbox는_한도도달_항목을_영속_정본으로_돌려준다() {
    let app = TestApp::with_writable_remote();
    let cal = app.remote_calendar();
    let account = app.provider.account_id;
    let event =
        timed_event(cal, account, ProviderKind::GoogleCalendar, now() + Duration::hours(2), "조회 대상");
    let event_id = event.id;

    // 8회 실패 주입 — backoff 테스트와 같은 경로로 failed 확정.
    for _ in 0..8 {
        app.provider
            .create_errors
            .lock()
            .unwrap()
            .push(Some(provider_api::ProviderError::NetworkUnavailable));
    }
    app.service
        .dispatch(AppCommand::CreateEvent(CreateEventInput { event }))
        .unwrap();
    let t0 = now();
    let steps = [0i64, 31, 92, 213, 454, 935, 1896, 3697];
    for &sec in &steps {
        app.service.drain_outbox_at(t0 + Duration::seconds(sec)).unwrap();
    }
    assert_eq!(app.service.snapshot().outbox.failed, 1, "사전 조건: failed 확정");

    let effect = app.service.dispatch(AppCommand::ListFailedOutbox).unwrap();
    let CommandEffect::OutboxFailed(entries) = effect else { panic!("OutboxFailed 효과") };
    assert_eq!(entries.len(), 1, "failed 항목 1건이 영속 조회된다");
    let e = &entries[0];
    assert!(
        e.id.starts_with(&format!("event.create|{event_id}|")),
        "outbox id는 enqueue 계약형이다: {}",
        e.id
    );
    assert_eq!(e.op, "event.create");
    assert_eq!(e.entity, event_id.to_string());
    assert_eq!(e.attempts, 8, "최대 시도 횟수까지 기록된다");
    assert_eq!(e.max_attempts, 8);
    assert!(
        e.last_error.as_deref().is_some_and(|msg| !msg.is_empty()),
        "마지막 실패 사유가 사용자 노출용으로 남는다: {:?}",
        e.last_error
    );
}

#[test]
fn discard_failed_outbox는_failed만_지우고_실삭제_수를_보고한다() {
    let app = TestApp::with_writable_remote();
    let cal = app.remote_calendar();
    let account = app.provider.account_id;

    // done 잔존 확인용 — 오류 없이 생성하고 drain해 done 확정.
    let done_event =
        timed_event(cal, account, ProviderKind::GoogleCalendar, now() + Duration::hours(1), "done 대상");
    app.service
        .dispatch(AppCommand::CreateEvent(CreateEventInput { event: done_event }))
        .unwrap();
    app.service.drain_outbox_at(now()).unwrap();

    // failed 대상 — 8회 실패 주입.
    let failed_event =
        timed_event(cal, account, ProviderKind::GoogleCalendar, now() + Duration::hours(2), "폐기 대상");
    for _ in 0..8 {
        app.provider
            .create_errors
            .lock()
            .unwrap()
            .push(Some(provider_api::ProviderError::NetworkUnavailable));
    }
    app.service
        .dispatch(AppCommand::CreateEvent(CreateEventInput { event: failed_event }))
        .unwrap();
    let t0 = now();
    let steps = [0i64, 31, 92, 213, 454, 935, 1896, 3697];
    for &sec in &steps {
        app.service.drain_outbox_at(t0 + Duration::seconds(sec)).unwrap();
    }

    // pending 잔존 확인용 — 생성만 하고 drain하지 않는다.
    let pending_event =
        timed_event(cal, account, ProviderKind::GoogleCalendar, now() + Duration::hours(3), "pending 대상");
    app.service
        .dispatch(AppCommand::CreateEvent(CreateEventInput { event: pending_event }))
        .unwrap();

    // command 계약은 outbox 행 id다 — 상태별 실제 행 id를 정본에서 읽는다.
    let conn = app.store.reader().unwrap();
    let failed_row_id: String = conn
        .query_row("SELECT id FROM outbox WHERE status='failed'", [], |r| r.get(0))
        .unwrap();
    let done_row_id: String = conn
        .query_row("SELECT id FROM outbox WHERE status='done'", [], |r| r.get(0))
        .unwrap();
    let pending_row_id: String = conn
        .query_row("SELECT id FROM outbox WHERE status='pending'", [], |r| r.get(0))
        .unwrap();
    drop(conn);

    // status 가드 — failed·done·pending 행 id를 모두 요청해도 failed 1건만 삭제된다.
    let effect = app
        .service
        .dispatch(AppCommand::DiscardFailedOutbox(vec![
            failed_row_id,
            done_row_id,
            pending_row_id,
        ]))
        .unwrap();
    let CommandEffect::OutboxDiscarded(discarded) = effect else { panic!("OutboxDiscarded 효과") };
    assert_eq!(discarded, 1, "status='failed'만 삭제된다(§10.4 가드)");

    // 재조회 — failed 목록은 비고, in-memory 카운트도 정합을 유지한다.
    let effect = app.service.dispatch(AppCommand::ListFailedOutbox).unwrap();
    let CommandEffect::OutboxFailed(entries) = effect else { panic!("OutboxFailed 효과") };
    assert!(entries.is_empty(), "폐기 후 재조회는 빈 목록이다");
    assert_eq!(app.service.snapshot().outbox.failed, 0);

    // storage counts — done·pending 잔존(폐기 대상 아님), failed 0.
    let (pending, failed) = storage::outbox_repository::counts(&app.store).unwrap();
    assert_eq!(pending, 1, "pending 항목은 폐기되지 않는다");
    assert_eq!(failed, 0);
    let done_count: i64 = app
        .store
        .reader()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM outbox WHERE status='done'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(done_count, 1, "done 항목도 폐기되지 않는다");

    // 폐기 후 재시도 경로 — 남은 failed가 없으므로 재개 0건.
    assert_eq!(app.service.retry_failed_outbox().unwrap(), 0);
}

// ---------------------------------------------------------------------------
// EnsureLocalCalendar — 기본 캘린더 시딩(§9.2:691 기본 캘린더 v1 필수)
// ---------------------------------------------------------------------------

#[test]
fn ensure_local_calendar는_빈_저장소에_기본_캘린더를_시딩하고_멱등이다() {
    let app = TestApp::with_writable_remote();
    assert!(
        app.events.list_calendars().unwrap().is_empty(),
        "사전 조건: 캘린더 0행"
    );

    app.service.dispatch(AppCommand::EnsureLocalCalendar).unwrap();
    let seeded = app.events.list_calendars().unwrap();
    assert_eq!(seeded.len(), 1, "빈 저장소에는 기본 캘린더 1행이 시딩된다");
    assert_eq!(seeded[0].title, "기본");
    assert!(seeded[0].visible);

    // 멱등 — 재호출은 행을 늘리지 않는다.
    app.service.dispatch(AppCommand::EnsureLocalCalendar).unwrap();
    assert_eq!(app.events.list_calendars().unwrap().len(), 1, "재호출도 1행");
}

#[test]
fn read_settings는_빈_키는_빈_스냅샷을_미존재_키는_None을_돌려준다() {
    let app = TestApp::with_writable_remote();

    // (a) 빈 키 목록 — 빈 스냅샷.
    let effect = app.service.dispatch(AppCommand::ReadSettings(vec![])).unwrap();
    let CommandEffect::SettingsSnapshot(snapshot) = effect else { panic!() };
    assert!(snapshot.is_empty(), "빈 키 목록은 빈 스냅샷을 돌려준다");

    // 존재 키 1개 — 먼저 써 둔다.
    app.service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: "ui.theme".to_string(),
            value: serde_json::json!("dark"),
            expected_version: None,
        }))
        .unwrap();

    // (b) 존재 키는 Some(값), 미존재 키는 None — 요청 순서 유지.
    let effect = app
        .service
        .dispatch(AppCommand::ReadSettings(vec![
            "nope.missing".to_string(),
            "ui.theme".to_string(),
        ]))
        .unwrap();
    let CommandEffect::SettingsSnapshot(snapshot) = effect else { panic!() };
    assert_eq!(snapshot.len(), 2);
    assert_eq!(snapshot[0], ("nope.missing".to_string(), None));
    assert_eq!(
        snapshot[1],
        ("ui.theme".to_string(), Some(serde_json::json!("dark")))
    );
}

// ---------------------------------------------------------------------------
// CreateCalendar / UpdateCalendar — 사이드바 캘린더 추가·표시 토글·색 변경
// ---------------------------------------------------------------------------

#[test]
fn create_calendar는_로컬_계정을_재사용하고_검증한다() {
    let app = TestApp::with_writable_remote();
    app.service.dispatch(AppCommand::EnsureLocalCalendar).unwrap();
    let base = app.events.list_calendars().unwrap()[0].clone();

    let effect = app
        .service
        .dispatch(AppCommand::CreateCalendar(application::CreateCalendarInput {
            title: "  업무  ".into(),
            color: "3F51B5".into(),
        }))
        .unwrap();
    let CommandEffect::Calendar(cal) = effect else { panic!("Calendar 효과") };
    assert_eq!(cal.title, "업무", "trim");
    assert_eq!(cal.color.background, "#3F51B5", "# 정규화");
    assert_eq!(cal.source.account_id, base.source.account_id, "로컬 계정 재사용");
    assert_eq!(app.events.list_calendars().unwrap().len(), 2);

    for (title, color) in [("", "#3F51B5"), ("x", "blue"), (&"가".repeat(61)[..], "#000000")] {
        let err = app
            .service
            .dispatch(AppCommand::CreateCalendar(application::CreateCalendarInput {
                title: title.into(),
                color: color.into(),
            }))
            .unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)), "{title:?}/{color}: {err:?}");
    }
    assert_eq!(app.events.list_calendars().unwrap().len(), 2, "거부는 저장 없음");
}

#[test]
fn update_calendar는_표시_제목_색을_바꾸고_원격은_표시만_허용한다() {
    let app = TestApp::with_writable_remote();
    app.service.dispatch(AppCommand::EnsureLocalCalendar).unwrap();
    let base = app.events.list_calendars().unwrap()[0].clone();
    let upd = |id, title: Option<&str>, color: Option<&str>, visible| {
        AppCommand::UpdateCalendar(application::UpdateCalendarInput {
            id,
            title: title.map(Into::into),
            color: color.map(Into::into),
            visible,
        })
    };
    let CommandEffect::Calendar(c) =
        app.service.dispatch(upd(base.id, Some("개인"), Some("#E67C73"), Some(false))).unwrap()
    else {
        panic!()
    };
    assert_eq!((c.title.as_str(), c.color.background.as_str(), c.visible), ("개인", "#E67C73", false));
    assert_eq!(app.events.get_calendar(base.id).unwrap().unwrap(), c, "영속");

    let err = app.service.dispatch(upd(CalendarId::generate(), None, None, Some(true))).unwrap_err();
    assert!(matches!(err, AppError::NotFound(_)));

    // 원격 캘린더 — 제목·색 거부, 표시만 허용.
    let remote = app.remote_calendar();
    let err = app.service.dispatch(upd(remote, Some("x"), None, None)).unwrap_err();
    assert!(matches!(err, AppError::UnsupportedOperation), "{err:?}");
    assert!(app.service.dispatch(upd(remote, None, None, Some(false))).is_ok());
}

#[test]
fn restore_event는_로컬_삭제를_같은_id로_되살리고_원격은_거부한다() {
    let app = TestApp::with_writable_remote();
    let (cal, account) = app.local_calendar();
    let event = timed_event(cal, account, ProviderKind::Local, now() + Duration::hours(2), "되살릴 일정");
    app.service.dispatch(AppCommand::CreateEvent(CreateEventInput { event: event.clone() })).unwrap();
    app.service.dispatch(AppCommand::DeleteEvent(event.id)).unwrap();
    assert!(app.service.dispatch(AppCommand::GetEvent(event.id)).is_err(), "삭제됨");
    app.service.dispatch(AppCommand::RestoreEvent(event.clone())).unwrap();
    match app.service.dispatch(AppCommand::GetEvent(event.id)).unwrap() {
        CommandEffect::Event(e) => assert_eq!(e.title, "되살릴 일정"),
        other => panic!("{other:?}"),
    }
    let remote = timed_event(cal, account, ProviderKind::GoogleCalendar, now(), "원격");
    assert!(app.service.dispatch(AppCommand::RestoreEvent(remote)).is_err());
}

#[test]
fn save_note는_같은_슬롯을_갱신하고_빈_본문은_삭제한다() {
    use application::{Note, NoteKind};
    let app = TestApp::with_writable_remote();
    let d = application::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    let now = application::chrono::Utc::now().fixed_offset();
    let saved = |e| match e {
        CommandEffect::Note(n) => n,
        other => panic!("Note 효과가 아님: {other:?}"),
    };
    // 업무일지 생성 → 다른 id의 새 Note로 다시 저장해도 같은 행 갱신.
    let first = saved(app.service.dispatch(AppCommand::SaveNote(Note::new(NoteKind::Daily, d, None, "", "a", now))).unwrap()).unwrap();
    let second = saved(app.service.dispatch(AppCommand::SaveNote(Note::new(NoteKind::Daily, d, None, "", "b", now))).unwrap()).unwrap();
    assert_eq!(first.id, second.id, "슬롯당 1개 — 기존 id 재사용");
    assert_eq!(saved(app.service.dispatch(AppCommand::GetDailyNote(d)).unwrap()).unwrap().body, "b");

    // 회의 노트 — 회차 날짜별 분리, 일정 없으면 거부.
    let ev = application::EventId::generate();
    app.service.dispatch(AppCommand::SaveNote(Note::new(NoteKind::Meeting, d, Some(ev), "회의", "결정", now))).unwrap();
    assert!(saved(app.service.dispatch(AppCommand::GetMeetingNote { event_id: ev, date: d }).unwrap()).is_some());
    assert!(app.service.dispatch(AppCommand::SaveNote(Note::new(NoteKind::Meeting, d, None, "", "x", now))).is_err());

    // 범위 조회.
    match app.service.dispatch(AppCommand::ListNotes { start: d, end: d + application::chrono::Duration::days(1) }).unwrap() {
        CommandEffect::Notes(v) => assert_eq!(v.len(), 2),
        other => panic!("{other:?}"),
    }

    // 빈 본문 저장 = 삭제.
    assert!(saved(app.service.dispatch(AppCommand::SaveNote(Note::new(NoteKind::Daily, d, None, "", "  ", now))).unwrap()).is_none());
    assert!(saved(app.service.dispatch(AppCommand::GetDailyNote(d)).unwrap()).is_none(), "빈 본문 저장은 삭제");
}

#[test]
fn delete_calendar는_마지막_로컬_캘린더를_거부하고_원격은_지운다() {
    let app = TestApp::with_writable_remote();
    app.service.dispatch(AppCommand::EnsureLocalCalendar).unwrap();
    let local = app.events.list_calendars().unwrap()[0].clone();
    assert!(app.service.dispatch(AppCommand::DeleteCalendar(local.id)).is_err(), "마지막 로컬 거부");
    // 로컬 하나 더 만들면 지울 수 있다.
    let extra = match app.service.dispatch(AppCommand::CreateCalendar(application::CreateCalendarInput {
        title: "임시".into(),
        color: "#039BE5".into(),
    })).unwrap() {
        CommandEffect::Calendar(c) => c,
        other => panic!("{other:?}"),
    };
    app.service.dispatch(AppCommand::DeleteCalendar(extra.id)).unwrap();
    assert!(app.events.list_calendars().unwrap().iter().all(|c| c.id != extra.id));
    assert!(app.service.dispatch(AppCommand::DeleteCalendar(extra.id)).is_err(), "없는 캘린더 NotFound");
}

fn note_of(e: CommandEffect) -> Option<application::Note> {
    match e {
        CommandEffect::Note(n) => n,
        other => panic!("Note 효과가 아님: {other:?}"),
    }
}

#[test]
fn save_note_draft는_빈_본문을_삭제하지_않는다() {
    use application::{Note, NoteKind};
    let app = TestApp::with_writable_remote();
    let d = application::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    let now = application::chrono::Utc::now().fixed_offset();
    let memo = Note::new(NoteKind::Memo, d, None, "제목", "내용", now);
    let saved = note_of(app.service.dispatch(AppCommand::SaveNoteDraft(memo.clone())).unwrap()).unwrap();
    let mut cleared = saved.clone();
    cleared.body = String::new();
    let kept = note_of(app.service.dispatch(AppCommand::SaveNoteDraft(cleared)).unwrap()).expect("초안은 삭제하지 않음");
    assert_eq!(kept.id, memo.id);
    assert_eq!(kept.body, "");
    assert!(note_of(app.service.dispatch(AppCommand::GetNote(memo.id)).unwrap()).is_some());
    // 확정(SaveNote)은 빈 본문이면 삭제 — 기존 계약 유지(memo 포함).
    let mut empty = kept.clone();
    empty.body = "  ".into();
    assert!(note_of(app.service.dispatch(AppCommand::SaveNote(empty)).unwrap()).is_none());
    assert!(note_of(app.service.dispatch(AppCommand::GetNote(memo.id)).unwrap()).is_none(), "확정 삭제");
}

#[test]
fn save_note_draft는_같은_id면_한_행만_만든다() {
    use application::{Note, NoteKind};
    let app = TestApp::with_writable_remote();
    let d = application::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    let now = application::chrono::Utc::now().fixed_offset();
    let memo = Note::new(NoteKind::Memo, d, None, "", "a", now);
    app.service.dispatch(AppCommand::SaveNoteDraft(memo.clone())).unwrap();
    let mut again = memo.clone();
    again.body = "ab".into();
    app.service.dispatch(AppCommand::SaveNoteDraft(again)).unwrap();
    let list = match app.service.dispatch(AppCommand::ListRecentNotes { kinds: vec![NoteKind::Memo], limit: 10, offset: 0, folder: application::FolderFilter::All, tag: None }).unwrap() {
        CommandEffect::Notes(n) => n,
        other => panic!("{other:?}"),
    };
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].body, "ab");
}

#[test]
fn save_note_draft는_슬롯_노트를_기존_id로_갱신하고_시각은_utc다() {
    use application::{Note, NoteKind};
    let app = TestApp::with_writable_remote();
    let d = application::NaiveDate::from_ymd_opt(2026, 10, 2).unwrap();
    let now = application::chrono::Utc::now().fixed_offset();
    let first = note_of(app.service.dispatch(AppCommand::SaveNoteDraft(Note::new(NoteKind::Daily, d, None, "", "a", now))).unwrap()).unwrap();
    let other = note_of(app.service.dispatch(AppCommand::SaveNoteDraft(Note::new(NoteKind::Daily, d, None, "", "b", now))).unwrap()).unwrap();
    assert_eq!(other.id, first.id, "같은 슬롯 → 같은 행");
    assert_eq!(other.updated_at.offset().local_minus_utc(), 0, "UTC 불변");
}

#[test]
fn set_note_pinned은_고정하고_없는_id는_none() {
    use application::{Note, NoteKind};
    let app = TestApp::with_writable_remote();
    let d = application::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    let now = application::chrono::Utc::now().fixed_offset();
    let memo = note_of(app.service.dispatch(AppCommand::SaveNoteDraft(Note::new(NoteKind::Memo, d, None, "", "x", now))).unwrap()).unwrap();
    let pinned = note_of(app.service.dispatch(AppCommand::SetNotePinned { id: memo.id, pinned: true }).unwrap()).unwrap();
    assert!(pinned.pinned);
    assert!(note_of(app.service.dispatch(AppCommand::SetNotePinned { id: application::NoteId::generate(), pinned: true }).unwrap()).is_none());
}

mod note_org {
    use super::*;
    use application::{FolderFilter, FolderId, Note, NoteKind};

    fn memo_saved(app: &TestApp, body: &str) -> Note {
        let d = application::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let now = application::chrono::Utc::now().fixed_offset();
        note_of(app.service.dispatch(AppCommand::SaveNoteDraft(Note::new(NoteKind::Memo, d, None, "", body, now))).unwrap()).unwrap()
    }

    fn create(app: &TestApp, name: &str, parent: Option<FolderId>) -> FolderId {
        match app.service.dispatch(AppCommand::CreateFolder { name: name.into(), parent }).unwrap() {
            CommandEffect::Folder(f) => f.id,
            other => panic!("{other:?}"),
        }
    }

    fn applied(e: CommandEffect) -> bool {
        match e {
            CommandEffect::Applied(b) => b,
            other => panic!("Applied 아님: {other:?}"),
        }
    }

    fn recent(app: &TestApp, folder: FolderFilter, tag: Option<&str>) -> Vec<Note> {
        match app.service.dispatch(AppCommand::ListRecentNotes { kinds: vec![NoteKind::Memo], limit: 50, offset: 0, folder, tag: tag.map(Into::into) }).unwrap() {
            CommandEffect::Notes(n) => n,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn 폴더_명령은_검증하고_순환과_중복을_입력오류로_돌린다() {
        let app = TestApp::with_writable_remote();
        let a = create(&app, " 업무 ", None);
        let err = app.service.dispatch(AppCommand::CreateFolder { name: "업무".into(), parent: None }).unwrap_err();
        assert_eq!(err, application::AppError::InvalidInput(application::FOLDER_NAME_TAKEN.into()));
        assert!(matches!(app.service.dispatch(AppCommand::CreateFolder { name: "  ".into(), parent: None }), Err(application::AppError::InvalidInput(_))));
        let b = create(&app, "하위", Some(a));
        let err = app.service.dispatch(AppCommand::MoveFolder { id: a, new_parent: Some(b) }).unwrap_err();
        assert_eq!(err, application::AppError::InvalidInput(application::FOLDER_CYCLE.into()));
        assert!(!applied(app.service.dispatch(AppCommand::RenameFolder { id: FolderId::generate(), name: "x".into() }).unwrap()));
        match app.service.dispatch(AppCommand::ListFolders).unwrap() {
            CommandEffect::Folders(t) => {
                assert_eq!(t.entries.iter().map(|e| (e.folder.name.as_str(), e.depth)).collect::<Vec<_>>(), [("업무", 0), ("하위", 1)]);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn 배정은_수정시각과_목록순서를_바꾸지_않는다() {
        let app = TestApp::with_writable_remote();
        let old = memo_saved(&app, "옛");
        std::thread::sleep(std::time::Duration::from_millis(5));
        let new = memo_saved(&app, "새");
        let f = create(&app, "f", None);
        assert!(applied(app.service.dispatch(AppCommand::SetNoteFolder { id: old.id, folder: Some(f) }).unwrap()));
        assert!(applied(app.service.dispatch(AppCommand::SetNoteTags { id: old.id, tags: vec!["#a".into(), "A".into()] }).unwrap()));
        let all: Vec<_> = recent(&app, FolderFilter::All, None).into_iter().map(|n| n.id).collect();
        assert_eq!(all, [new.id, old.id], "배정 후에도 수정순 그대로");
        assert_eq!(recent(&app, FolderFilter::Folder(f), Some("a")).len(), 1);
        match app.service.dispatch(AppCommand::GetNoteMeta { id: old.id }).unwrap() {
            CommandEffect::NoteMeta(Some(m)) => {
                assert_eq!(m.folder_id, Some(f));
                assert_eq!(m.tags, ["a"], "정규화·중복 제거");
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            app.service.dispatch(AppCommand::SetNoteTags { id: old.id, tags: vec!["bad tag".into()] }),
            Err(application::AppError::InvalidInput(_))
        ));
        assert!(!applied(app.service.dispatch(AppCommand::SetNoteFolder { id: application::NoteId::generate(), folder: None }).unwrap()));
    }

    #[test]
    fn 초안_재저장은_폴더를_유지하고_새_메모는_상속_폴더로_들어간다() {
        let app = TestApp::with_writable_remote();
        let f = create(&app, "f", None);
        let d = application::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let now = application::chrono::Utc::now().fixed_offset();
        let mut fresh = Note::new(NoteKind::Memo, d, None, "", "상속", now);
        fresh.folder_id = Some(f);
        let saved = note_of(app.service.dispatch(AppCommand::SaveNoteDraft(fresh.clone())).unwrap()).unwrap();
        assert_eq!(saved.folder_id, Some(f));
        let mut stale = fresh.clone();
        stale.folder_id = None;
        stale.body = "수정".into();
        let again = note_of(app.service.dispatch(AppCommand::SaveNoteDraft(stale)).unwrap()).unwrap();
        assert_eq!(again.folder_id, Some(f), "효과의 노트도 DB의 폴더를 반영");
        assert!(applied(app.service.dispatch(AppCommand::DeleteFolder { id: f }).unwrap()));
        let mut orphan = Note::new(NoteKind::Memo, d, None, "", "고아", now);
        orphan.folder_id = Some(f); // 이미 삭제된 폴더
        let o = note_of(app.service.dispatch(AppCommand::SaveNoteDraft(orphan)).unwrap()).unwrap();
        assert_eq!(o.folder_id, None, "효과도 DB 값(NULL)");
        assert_eq!(note_of(app.service.dispatch(AppCommand::GetNote(o.id)).unwrap()).unwrap().folder_id, None);
    }

    #[test]
    fn 검색은_필터를_받고_fts와_like_경로_모두_동작한다() {
        let app = TestApp::with_writable_remote();
        let f = create(&app, "f", None);
        let a = memo_saved(&app, "서버 인증서 갱신");
        memo_saved(&app, "서버 인증서 폐기");
        app.service.dispatch(AppCommand::SetNoteFolder { id: a.id, folder: Some(f) }).unwrap();
        let search = |q: &str, folder| match app.service.dispatch(AppCommand::SearchNotes { query: q.into(), limit: 10, folder, tag: None }).unwrap() {
            CommandEffect::Notes(n) => n.len(),
            other => panic!("{other:?}"),
        };
        assert_eq!(search("인증서", FolderFilter::All), 2);
        assert_eq!(search("인증서", FolderFilter::Folder(f)), 1);
        assert_eq!(search("서버", FolderFilter::Unfiled), 1, "2글자 LIKE + 미분류");
        match app.service.dispatch(AppCommand::ListTags).unwrap() {
            CommandEffect::Tags(t) => assert!(t.is_empty()),
            other => panic!("{other:?}"),
        }
    }
}

// ---------------------------------------------------------------------------
// 생활 쓰기 — 효과 타입 구동 재로딩(스펙 2026-10-04 §5)
// ---------------------------------------------------------------------------

/// 생활 쓰기 dispatch는 `CommandEffect::Life`로 최신 스냅샷을 돌려준다 —
/// UI(app dispatch_write)가 명령 나열 대신 효과 타입만 보고 재로딩하게
/// 하는 계약. 새 생활 쓰기 변형이 추가돼도 effect만 돌리면 재로딩된다.
#[test]
fn 생활_쓰기는_life_효과로_최신_스냅샷을_돌려준다() {
    let app = TestApp::with_writable_remote();

    // 쓰기 1 — 납기 생성. 효과 스냅샷에 생성 행이 보인다.
    let bill = domain::Bill {
        id: domain::BillId::generate(),
        name: "전기".into(),
        due_day: 25,
        amount_hint: Some(39_800),
        memo: None,
        archived: false,
        tracked_on: None,
    };
    let effect = app
        .service
        .dispatch(AppCommand::LifeUpsertBill(bill.clone()))
        .expect("납기 생성 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다: {effect:?}") };
    assert_eq!(snap.bills.len(), 1, "스냅샷에 생성된 납기 1건");
    assert_eq!(snap.bills[0].id, bill.id);

    // 쓰기 2 — 당월 완납. 효과 스냅샷에 payments가 반영된다(재조회 불필요).
    let today = today_kst_midnight(&kst()).date_naive();
    let period = today.format("%Y-%m").to_string();
    let effect = app
        .service
        .dispatch(AppCommand::LifePayBill {
            bill_id: bill.id,
            period,
            amount: Some(41_200),
        })
        .expect("당월 완납 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    assert_eq!(snap.payments.len(), 1, "스냅샷에 완납 1건");
    assert_eq!(snap.payments[0].bill_id, bill.id);
    assert_eq!(snap.payments[0].amount, Some(41_200), "실납부액 왕복 — amount_hint 아님");

    // 읽기(LoadLife)도 같은 효과 — 쓰기 효과와 스냅샷이 일치한다.
    let CommandEffect::Life(fresh) = app.service.dispatch(AppCommand::LoadLife).expect("조회")
    else {
        panic!("LoadLife는 Life 효과")
    };
    assert_eq!(fresh, snap, "쓰기 효과 스냅샷 == 재조회 스냅샷");
}

/// 경조사(v13) 쓰기도 같은 F2 계약이다 — upsert·delete가 `CommandEffect::
/// Life`로 최신 스냅샷을 돌려 UI 재로딩이 효과 타입만으로 끝난다.
#[test]
fn 경조사_쓰기도_life_효과로_스냅샷을_돌려준다() {
    let app = TestApp::with_writable_remote();

    let occasion = domain::Occasion {
        id: domain::OccasionId::generate(),
        kind: domain::OccasionKind::Wedding,
        name: "김철수".into(),
        date: domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
        amount: Some(50_000),
        memo: Some("회사 동기".into()),
        direction: domain::OccasionDirection::Sent,
        remind_days: None,
        relation: None,
    };

    // upsert — 스냅샷의 occasions에 생성 행이 보인다.
    let effect = app
        .service
        .dispatch(AppCommand::LifeUpsertOccasion(occasion.clone()))
        .expect("경조사 생성 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다: {effect:?}") };
    assert_eq!(snap.occasions.len(), 1, "스냅샷에 생성된 경조사 1건");
    assert_eq!(snap.occasions[0].id, occasion.id);
    assert_eq!(snap.occasions[0].amount, Some(50_000));

    // delete — 스냅샷에서 사라진다.
    let effect = app
        .service
        .dispatch(AppCommand::LifeDeleteOccasion(occasion.id))
        .expect("경조사 삭제 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    assert!(snap.occasions.is_empty(), "삭제 후 스냅샷 0건");
}

/// 구독 결제 이력·저축 목표(v14) 쓰기도 같은 F2 계약 — 4 변형이 `CommandEffect::
/// Life`로 최신 스냅샷을 돌려 UI 재로딩이 효과 타입만으로 끝난다.
#[test]
fn 생활_확장_쓰기도_life_효과로_스냅샷을_돌려준다() {
    let app = TestApp::with_writable_remote();

    // 구독 결제 기록 — 스냅샷의 sub_payments에 로그가 보인다.
    let sub = domain::Subscription {
        id: domain::SubscriptionId::generate(),
        name: "넷플릭스".into(),
        amount: 17_000,
        cycle: domain::SubCycle::Monthly,
        anchor_on: domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
        status: domain::SubStatus::Active,
        started_on: None,
        cancelled_on: None,
        memo: None,
        icon: None,
        trial_end: None,
        category: None,
        paused_until: None,
        sort_order: 0,
    };
    app.service
        .dispatch(AppCommand::LifeUpsertSubscription(sub.clone()))
        .expect("구독 생성 dispatch");
    let effect = app
        .service
        .dispatch(AppCommand::LifePaySubscription {
            sub_id: sub.id,
            paid_on: domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
            amount: 15_500,
        })
        .expect("구독 결제 기록 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다: {effect:?}") };
    assert_eq!(snap.sub_payments.len(), 1, "스냅샷에 결제 1건");
    assert_eq!(snap.sub_payments[0].sub_id, sub.id);
    assert_eq!(snap.sub_payments[0].amount, 15_500, "실납부액 그대로");
    let got_sub = snap.subs.iter().find(|x| x.id == sub.id).unwrap();
    assert_eq!(got_sub.anchor_on, sub.anchor_on, "앵커 불변 — next_due 파생 유지");

    // 저축 목표 — upsert → 가산(목표 불변) → 과출금 클램프 → 소프트삭제.
    let goal = domain::SavingGoal {
        id: domain::SavingGoalId::generate(),
        name: "비상금".into(),
        target_amount: 1_000_000,
        current_amount: 0,
        archived: false,
    };
    let effect = app
        .service
        .dispatch(AppCommand::LifeUpsertSaving(goal.clone()))
        .expect("저축 목표 생성 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    assert_eq!(snap.savings.len(), 1, "스냅샷에 저축 목표 1건");
    assert_eq!(snap.savings[0].id, goal.id);

    let effect = app
        .service
        .dispatch(AppCommand::LifeAddSavingAmount { id: goal.id, delta: 300_000 })
        .expect("저축 가산 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    assert_eq!(snap.savings[0].current_amount, 300_000);
    assert_eq!(snap.savings[0].target_amount, 1_000_000, "목표 금액 불변");

    let effect = app
        .service
        .dispatch(AppCommand::LifeAddSavingAmount { id: goal.id, delta: -500_000 })
        .expect("과출금 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    assert_eq!(snap.savings[0].current_amount, 0, "0 미만 금지 — 0에서 클램프");

    let effect = app
        .service
        .dispatch(AppCommand::LifeDeleteSaving(goal.id))
        .expect("저축 목표 삭제 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    assert!(snap.savings.is_empty(), "삭제 후 활성 목록 0건(소프트삭제)");
}

/// 생활 3차 확장(v16) 쓰기도 같은 F2 계약이다 — 기념일·선물·즐겨찾기·
/// 일시중지·기여 로그·재정렬이 `CommandEffect::Life`로 최신 스냅샷을 돌려
/// UI 재로딩이 효과 타입만으로 끝난다.
#[test]
fn 생활_3차_쓰기도_life_효과로_스냅샷을_돌려준다() {
    let app = TestApp::with_writable_remote();

    // 인물 생성 → 추가 기념일 — 스냅샷의 person_dates에 보인다.
    let person = domain::Person {
        id: domain::PersonId::generate(),
        name: "엄마".into(),
        relation: "가족".into(),
        cycle_days: 7,
        memo: None,
        archived: false,
        birthday: None,
        favorite: false,
    };
    app.service
        .dispatch(AppCommand::LifeUpsertPerson(person.clone()))
        .expect("인물 생성 dispatch");
    let effect = app
        .service
        .dispatch(AppCommand::LifeAddPersonDate {
            person_id: person.id,
            kind: "결혼기념일".into(),
            date: domain::chrono::NaiveDate::from_ymd_opt(2015, 10, 17).unwrap(),
        })
        .expect("기념일 추가 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다: {effect:?}") };
    assert_eq!(snap.person_dates.len(), 1, "스냅샷에 기념일 1건");
    assert_eq!(snap.person_dates[0].person_id, person.id);
    assert_eq!(snap.person_dates[0].kind, "결혼기념일");
    let person_date_id = snap.person_dates[0].id;

    // 즐겨찾기 반전 — 스냅샷 people에 반영된다.
    let effect = app
        .service
        .dispatch(AppCommand::LifeTogglePersonFavorite(person.id))
        .expect("즐겨찾기 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    assert!(snap.people.iter().find(|p| p.id == person.id).unwrap().favorite);

    // 선물 — id는 dispatch가 생성한다(빈 id로 보내도 발급된다).
    let effect = app
        .service
        .dispatch(AppCommand::LifeAddGift(domain::Gift {
            id: domain::GiftId::generate(),
            person_id: person.id,
            direction: domain::GiftDirection::Given,
            item: "커피 원두".into(),
            amount: Some(35_000),
            on_date: domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 15).unwrap(),
            is_idea: false,
        }))
        .expect("선물 추가 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    assert_eq!(snap.gifts.len(), 1, "스냅샷에 선물 1건");
    assert_eq!(snap.gifts[0].item, "커피 원두");

    // 구독 일시중지 — status와 paused_until이 함께 바뀐다.
    let sub = domain::Subscription {
        id: domain::SubscriptionId::generate(),
        name: "넷플릭스".into(),
        amount: 17_000,
        cycle: domain::SubCycle::Monthly,
        anchor_on: domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
        status: domain::SubStatus::Active,
        started_on: None,
        cancelled_on: None,
        memo: None,
        icon: None,
        trial_end: None,
        category: None,
        paused_until: None,
        sort_order: 0,
    };
    app.service
        .dispatch(AppCommand::LifeUpsertSubscription(sub.clone()))
        .expect("구독 생성 dispatch");
    let effect = app
        .service
        .dispatch(AppCommand::LifeSetSubPaused {
            sub_id: sub.id,
            paused_until: Some(domain::chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()),
        })
        .expect("일시중지 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    let got = snap.subs.iter().find(|x| x.id == sub.id).unwrap();
    assert_eq!(got.status, domain::SubStatus::Paused, "진입은 paused");
    assert_eq!(got.paused_until, Some(domain::chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()));
    let effect = app
        .service
        .dispatch(AppCommand::LifeSetSubPaused { sub_id: sub.id, paused_until: None })
        .expect("일시중지 복귀 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    let got = snap.subs.iter().find(|x| x.id == sub.id).unwrap();
    assert_eq!(got.status, domain::SubStatus::Active, "복귀는 active");
    assert_eq!(got.paused_until, None, "재개 예정일 제거");

    // 재정렬 — 스냅샷 subs가 sort_order 순으로 돌아온다.
    let other = domain::Subscription {
        id: domain::SubscriptionId::generate(),
        name: "아이클라우드".into(),
        ..sub.clone()
    };
    app.service
        .dispatch(AppCommand::LifeUpsertSubscription(other.clone()))
        .expect("구독 생성 2 dispatch");
    let effect = app
        .service
        .dispatch(AppCommand::LifeReorderSubscriptions { ordered_ids: vec![other.id, sub.id] })
        .expect("재정렬 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    let orders: Vec<_> = snap.subs.iter().map(|x| (x.name.as_str(), x.sort_order)).collect();
    assert!(orders.contains(&("아이클라우드", 0)) && orders.contains(&("넷플릭스", 1)),
        "재정렬이 스냅샷에 반영된다: {orders:?}");

    // 저축 기여 — 로그 append + 클램프가 스냅샷에 보인다.
    let goal = domain::SavingGoal {
        id: domain::SavingGoalId::generate(),
        name: "비상금".into(),
        target_amount: 1_000_000,
        current_amount: 0,
        archived: false,
    };
    app.service
        .dispatch(AppCommand::LifeUpsertSaving(goal.clone()))
        .expect("저축 목표 생성 dispatch");
    let effect = app
        .service
        .dispatch(AppCommand::LifeAddSavingContribution {
            saving_id: goal.id,
            amount: -50_000,
            on_date: domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
        })
        .expect("기여 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    assert_eq!(snap.saving_contributions.len(), 1, "로그는 append");
    assert_eq!(snap.saving_contributions[0].amount, -50_000, "로그는 요청 금액 그대로");
    assert_eq!(snap.savings[0].current_amount, 0, "과출금은 0에서 클램프");

    // 삭제 계열 — 기념일·선물이 스냅샷에서 사라진다.
    let effect = app
        .service
        .dispatch(AppCommand::LifeDeletePersonDate(person_date_id))
        .expect("기념일 삭제 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    assert!(snap.person_dates.is_empty(), "삭제 후 기념일 0건");
    let gift_id = snap.gifts[0].id;
    let effect = app
        .service
        .dispatch(AppCommand::LifeDeleteGift(gift_id))
        .expect("선물 삭제 dispatch");
    let CommandEffect::Life(snap) = effect else { panic!("Life 효과여야 한다") };
    assert!(snap.gifts.is_empty(), "삭제 후 선물 0건");
}

/// 생활 가져오기(v15)도 같은 F2 계약이다 — 병합 업서트(payload에 없는 행은
/// 유지)가 `CommandEffect::LifeImported`(보고 + 최신 스냅샷)를 돌려준다.
/// 건너뜀 행은 오류가 아니라 계약이라 보고가 없으면 무음 스킵이 된다.
#[test]
fn 생활_가져오기는_보고와_스냅샷을_돌려준다() {
    let app = TestApp::with_writable_remote();

    // 기존 행 — 가져온 payload에 없어 유지된다.
    let kept = domain::Bill {
        id: domain::BillId::generate(),
        name: "가스".into(),
        due_day: 15,
        amount_hint: None,
        memo: None,
        archived: false,
        tracked_on: None,
    };
    app.service
        .dispatch(AppCommand::LifeUpsertBill(kept.clone()))
        .expect("기존 납기 dispatch");

    // payload — 기존 납기 1행(변경) + 구독 1행(신규) + 고아 완납 1행.
    let imported = domain::Bill {
        id: domain::BillId::generate(),
        name: "전기".into(),
        due_day: 25,
        amount_hint: None,
        memo: None,
        archived: false,
        tracked_on: None,
    };
    let payload = serde_json::json!({
        "bills": [imported],
        "subscriptions": [{
            "id": domain::SubscriptionId::generate().to_string(),
            "name": "넷플릭스", "amount": 17000, "cycle": "Monthly",
            "anchor_on": "2026-09-17", "status": "Active",
            "started_on": null, "cancelled_on": null, "memo": null,
            "category": "video"
        }],
        "payments": [{
            "id": "orphan-pay",
            "bill_id": domain::BillId::generate().to_string(),
            "period": "2026-10", "paid_on": "2026-10-05", "amount": null
        }],
    })
    .to_string();

    let effect = app
        .service
        .dispatch(AppCommand::LifeImportLife { payload })
        .expect("가져오기 dispatch");
    let CommandEffect::LifeImported { report, snapshot: snap } = effect else {
        panic!("LifeImported 효과여야 한다: {effect:?}")
    };
    assert_eq!(report.bills, 1, "보고는 적용 건수 — payload 행만 센다");
    assert_eq!(report.subs, 1);
    assert_eq!(report.payments, 0, "고아 완납은 삽입되지 않는다");
    assert_eq!(report.skipped, 1, "고아 로그는 건너뜀 합산 — 무음 스킵이 아니다");
    assert_eq!(snap.bills.len(), 2, "병합 — payload에 없는 행은 유지");
    assert!(snap.bills.iter().any(|b| b.id == kept.id), "기존 행 무영향");
    assert!(snap.bills.iter().any(|b| b.name == "전기"), "payload 행 추가");
    assert_eq!(snap.subs.len(), 1);
    assert_eq!(snap.subs[0].category.as_deref(), Some("video"), "v15 카테고리 왕복");
    assert!(snap.payments.is_empty(), "고아 로그 미적용");

    // JSON이 아니면 dispatch 오류 — 부분 적용 없음.
    let err = app
        .service
        .dispatch(AppCommand::LifeImportLife { payload: "아니다".into() })
        .expect_err("해석 실패는 오류");
    assert!(matches!(err, AppError::InvalidInput(_)), "{err:?}");
}
