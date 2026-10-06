//! Storage 통합 테스트 — PRD §19.4 요구 목록의 전수 대응.
//!
//! | §19.4 항목 | 테스트 |
//! |---|---|
//! | migration | `migration은_재개_파일에서_버전과_데이터를_보존한다` |
//! | transaction rollback | `실패_주입시_upsert는_전체를_롤백한다` |
//! | corruption handling | `integrity_check는_정상을_반환한다` (db.rs) |
//! | outbox retry | `outbox는_실패시_지수_backoff로_재스케줄한다` |
//! | crash recovery | `재오픈은_커밋된_데이터를_복원한다` (WAL 재생 경로) |
//! | concurrent read/write | `동시_reader_writer는_BUSY_없이_통과한다` |
//!
//! 그 외 오프라인 CRUD·tombstone 부활 방지·조회창 스크리닝 계약.

use std::sync::Arc;
use std::thread;

use domain::chrono::{Duration, FixedOffset, TimeZone, Utc};
use domain::{
    AccountId, Calendar, CalendarColor, Event, EventId, EventTime, Frequency, ProviderKind,
    Recurrence, RecurrenceOverride, SourceRef, Task, TaskOrigin, TaskStatus, TimeRange, TzName,
};
use storage::calendar_repository::{self};
use storage::category_repository::{self};
use storage::cursor_repository::{self, CursorScope};
use storage::event_repository::{self, TombstoneKey};
use storage::outbox_repository::{self};
use storage::settings_repository;
use storage::task_repository;
use storage::{StorageError, Store};

// ---------------------------------------------------------------------------
// 헬퍼
// ---------------------------------------------------------------------------

struct Env {
    _dir: tempfile::TempDir,
    store: Store,
    db_path: std::path::PathBuf,
    account: AccountId,
    calendar: domain::CalendarId,
}

fn env() -> Env {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("calendar.db");
    let store = Store::open(&db_path).expect("open");
    let account = AccountId::generate();
    let calendar = domain::CalendarId::generate();

    calendar_repository::upsert_account(&store, account, ProviderKind::Local, Some("로컬"))
        .expect("account");
    calendar_repository::upsert(
        &store,
        &Calendar {
            id: calendar,
            source: SourceRef::local(account),
            title: "기본".into(),
            color: CalendarColor::default_palette(),
            visible: true,
        },
    )
    .expect("calendar");
    Env { _dir: dir, store, db_path, account, calendar }
}

impl Env {
    fn source(&self) -> SourceRef {
        SourceRef::local(self.account)
    }

    fn timed_event(&self, title: &str, start: domain::chrono::DateTime<FixedOffset>) -> Event {
        let tz = TzName::new("Asia/Seoul").unwrap();
        Event::new(
            EventId::generate(),
            self.source(),
            self.calendar,
            title,
            EventTime::timed(start, start + Duration::hours(1), tz).unwrap(),
        )
    }

    /// 고정 시각 timed 이벤트 — 카테고리 배정 테스트용 최소 헬퍼
    /// (기존 `timed_event`가 만드는 Event를 그대로 쓴다).
    fn event(&self, title: &str) -> Event {
        self.timed_event(title, utc(2026, 10, 1, 9))
    }
}

fn utc(y: i32, m: u32, d: u32, h: u32) -> domain::chrono::DateTime<FixedOffset> {
    Utc.with_ymd_and_hms(y, m, d, h, 0, 0).unwrap().fixed_offset()
}

// ---------------------------------------------------------------------------
// 오프라인 CRUD — timed / 종일 / 반복
// ---------------------------------------------------------------------------

/// 전수 제목 검색(계획 search-events Task 1) — 일치·이스케이프·빈 쿼리.
#[test]
fn search_events는_제목_부분일치로_전체를_찾는다() {
    let e = env();
    let a = e.timed_event("주간 회의", utc(2026, 9, 8, 10));
    let b = e.timed_event("회의실 예약", utc(2026, 8, 1, 9)); // 창 개념 없음 — 과거도 적중.
    let c = e.timed_event("가족 여행", utc(2026, 9, 9, 9));
    for ev in [&a, &b, &c] {
        event_repository::upsert(&e.store, ev).expect("upsert");
    }

    let hits = event_repository::search_events(&e.store, "회의", 50).expect("search");
    assert_eq!(hits.len(), 2, "부분 일치 2건 — 과거도 포함(전수)");

    // 와일드카드 문자 그대로 — '%' 포함 제목.
    let wild = e.timed_event("100% 할인", utc(2026, 9, 10, 12));
    event_repository::upsert(&e.store, &wild).expect("upsert");
    let hits = event_repository::search_events(&e.store, "100%", 50).expect("search");
    assert_eq!(hits.len(), 1, "%는 리터럴로 취급");

    // 빈 쿼리·limit 0 — 빈 결과.
    assert!(event_repository::search_events(&e.store, "  ", 50).unwrap().is_empty());
    assert!(event_repository::search_events(&e.store, "회의", 0).unwrap().is_empty());
}

#[test]
fn timed_이벤트는_원본_오프셋과_왕복한다() {
    let e = env();
    // KST(+09:00) 원본 오프셋을 가진 이벤트.
    let tz = TzName::new("Asia/Seoul").unwrap();
    let wall = domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 8)
        .unwrap()
        .and_hms_opt(9, 30, 0)
        .unwrap();
    let start = tz.resolve_wall_clock(wall);
    let mut event = e.timed_event("회의", start);
    event.location = Some(domain::Location::new("회의실 B"));
    event.description = Some("안건: 예산\n- 2분기 결산".into());
    event.color = Some(domain::EventColor::Hex("#5AB98B".into()));
    event.reminders = vec![domain::Reminder::BeforeStart { minutes: 10 }];

    event_repository::upsert(&e.store, &event).expect("upsert");
    let got = event_repository::get(&e.store, event.id).expect("get").expect("존재");
    assert_eq!(got, event, "왕복 동일성");

    // UTC로 다시 읽어도 같은 절대 시각 — 원본 오프셋은 start_rfc3339에 보존.
    match got.when {
        EventTime::Timed { start, tz, .. } => {
            assert_eq!(tz.as_str(), "Asia/Seoul");
            assert_eq!(start.offset().local_minus_utc(), 9 * 3600);
        }
        other => panic!("timed여야 한다: {other:?}"),
    }
}

#[test]
fn 종일_이벤트는_배타적_end로_왕복한다() {
    let e = env();
    let event = Event::new(
        EventId::generate(),
        e.source(),
        e.calendar,
        "연휴",
        EventTime::all_day(
            domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
            domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 4).unwrap(),
        )
        .unwrap(),
    );
    event_repository::upsert(&e.store, &event).expect("upsert");
    let got = event_repository::get(&e.store, event.id).expect("get").expect("존재");
    assert_eq!(got.when, event.when);
    assert!(got.is_all_day());
}

#[test]
fn 반복_예외_회차는_event_exceptions가_정본이다() {
    let e = env();
    let mut event = e.timed_event("주간회의", utc(2026, 9, 7, 9, ));
    let mut rule = Recurrence::new(Frequency::Weekly, 1).unwrap();
    let d3 = domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 28).unwrap();
    let d4 = domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
    rule.overrides = vec![
        RecurrenceOverride::cancelled(d3),
        RecurrenceOverride::modified(
            d4,
            EventTime::timed(utc(2026, 10, 5, 14, ), utc(2026, 10, 5, 15, ), TzName::new("Asia/Seoul").unwrap())
                .unwrap(),
        ),
    ];
    rule.validate().unwrap();
    event.recurrence = Some(rule);

    event_repository::upsert(&e.store, &event).expect("upsert");
    let got = event_repository::get(&e.store, event.id).expect("get").expect("존재");
    let rule = got.recurrence.expect("반복");
    assert_eq!(rule.overrides.len(), 2, "예외 회차 2건 재조립");
    assert!(rule.overrides.iter().any(|o| o.cancelled && o.original_date == d3));
    assert!(rule.overrides.iter().any(|o| !o.cancelled && o.original_date == d4));

    // 행 정본 직접 확인 — JSON이 아니라 행으로 존재한다(§29).
    e.store.write(|conn| {
        let n: i64 = conn
            .query_row(
                "SELECT count(*) FROM event_exceptions WHERE event_id = ?1",
                [serde_json::to_string(&event.id).unwrap()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 2, "예외 회차는 행 2건");
        Ok(())
    })
    .unwrap();
}

// ---------------------------------------------------------------------------
// 조회창 스크리닝 (§10.4)
// ---------------------------------------------------------------------------

#[test]
fn 조회창은_timed_비반복을_정확히_걸러낸다() {
    let e = env();
    let inside = e.timed_event("안", utc(2026, 9, 10, 5, )); // UTC 05:00 = KST 14:00
    let before = e.timed_event("전", utc(2026, 8, 1, 0, ));
    let touching_start = e.timed_event("접촉시작", utc(2026, 9, 15, 0, ));
    let touching_end = e.timed_event("접촉끝", utc(2026, 9, 5, 0, ));
    for ev in [&inside, &before, &touching_start, &touching_end] {
        event_repository::upsert(&e.store, ev).expect("upsert");
    }

    // 창: [09-05 12:00, 09-15 00:00) — 접촉(끝=창 시작, 시작=창 끝)은 제외(EC-LG-06).
    let window = TimeRange::new(utc(2026, 9, 5, 12, ), utc(2026, 9, 15, 0, )).unwrap();
    let got = event_repository::query_range(&e.store, &window).expect("query");
    let ids: Vec<_> = got.iter().map(|ev| ev.id).collect();
    assert!(ids.contains(&inside.id), "창 안 이벤트는 후보다");
    assert!(!ids.contains(&before.id), "창 전 이벤트는 제외");
    assert!(!ids.contains(&touching_start.id), "시작=창끝 접촉은 제외");
    assert!(!ids.contains(&touching_end.id), "끝=창시작 접촉은 제외");
}

#[test]
fn 무한_반복은_창_이후여도_후보에서_빠지지_않는다() {
    let e = env();
    let mut recurring = e.timed_event("매일", utc(2026, 1, 1, 9, ));
    let mut rule = Recurrence::new(Frequency::Daily, 1).unwrap();
    rule.validate().unwrap();
    recurring.recurrence = Some(rule);
    event_repository::upsert(&e.store, &recurring).expect("upsert");

    let window = TimeRange::new(utc(2027, 6, 1, 0, ), utc(2027, 6, 2, 0, )).unwrap();
    let got = event_repository::query_range(&e.store, &window).expect("query");
    assert!(
        got.iter().any(|ev| ev.id == recurring.id),
        "UNTIL 없는 반복은 규칙이 아직 살아있으므로 후보다"
    );
}

#[test]
fn until로_끝난_반복은_창에서_제외된다() {
    let e = env();
    let mut recurring = e.timed_event("매일_끝남", utc(2026, 1, 1, 9, ));
    let mut rule = Recurrence::new(Frequency::Daily, 1).unwrap();
    rule.until = Some(domain::Until::Date(
        domain::chrono::NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
    ));
    recurring.recurrence = Some(rule);
    event_repository::upsert(&e.store, &recurring).expect("upsert");

    let window = TimeRange::new(utc(2027, 6, 1, 0, ), utc(2027, 6, 2, 0, )).unwrap();
    let got = event_repository::query_range(&e.store, &window).expect("query");
    assert!(!got.iter().any(|ev| ev.id == recurring.id), "UNTIL 종료 반복은 제외");
}

// ---------------------------------------------------------------------------
// migration / crash recovery / rollback
// ---------------------------------------------------------------------------

#[test]
fn migration은_재개_파일에서_버전과_데이터를_보존한다() {
    let e = env();
    let event = e.timed_event("영속", utc(2026, 9, 8, 1, ));
    event_repository::upsert(&e.store, &event).expect("upsert");
    drop(e.store); // 연결 종료

    // 같은 파일 재오픈 — migration 재실행(멱등) + WAL 재생(크래시 복구 경로).
    let store = Store::open(&e.db_path).expect("재오픈");
    let conn = store.reader().expect("reader");
    let version = storage::migrations::current_version(&conn).expect("version");
    assert_eq!(version, 17, "재오픈 후에도 v17 — 마이그레이션 중복 기록 없음");
    drop(conn);

    let got = event_repository::get(&store, event.id).expect("get").expect("존재");
    assert_eq!(got.title, "영속", "커밋된 데이터는 재오픈 후에도 복원된다");
}

#[test]
fn 실패_주입시_upsert는_전체를_롤백한다() {
    let e = env();
    // 존재하지 않는 캘린더 → FK 위반이 트랜잭션 중간에 터진다.
    let mut event = e.timed_event("유령", utc(2026, 9, 8, 1, ));
    event.calendar_id = domain::CalendarId::generate();

    let result = event_repository::upsert(&e.store, &event);
    let Err(err) = result else { panic!("FK 위반이어야 한다") };
    assert!(matches!(err, StorageError::Sqlite(_)), "FK 오류: {err:?}");

    // 부분 기록이 남지 않았음을 직접 확인 — 트랜잭션 경계(§29).
    assert!(event_repository::get(&e.store, event.id).expect("get").is_none());
    e.store
        .write(|conn| {
            let refs: i64 = conn
                .query_row("SELECT count(*) FROM event_remote_refs", [], |r| r.get(0))
                .unwrap();
            assert_eq!(refs, 0, "원격 참조도 롤백돼야 한다");
            let exceptions: i64 = conn
                .query_row("SELECT count(*) FROM event_exceptions", [], |r| r.get(0))
                .unwrap();
            assert_eq!(exceptions, 0);
            Ok(())
        })
        .unwrap();
}

// ---------------------------------------------------------------------------
// 동시성 (§7.1 + §19.4)
// ---------------------------------------------------------------------------

#[test]
fn 동시_reader_writer는_BUSY_없이_통과한다() {
    let e = env();
    // 시드 — reader가 읽을 대상.
    for i in 0..5u32 {
        let ev = e.timed_event(&format!("시드{i}"), utc(2026, 9, 10, i));
        event_repository::upsert(&e.store, &ev).expect("seed");
    }

    // ID newtype은 Copy — 스레드로 값 복사.
    let account = e.account;
    let calendar = e.calendar;
    let store = Arc::new(e.store);

    let writer = Arc::clone(&store);
    let w = thread::spawn(move || {
        for i in 0..60 {
            let ev = Event::new(
                EventId::generate(),
                SourceRef::local(account),
                calendar,
                format!("동시쓰기{i}"),
                EventTime::all_day(
                    domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 1).unwrap(),
                    domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 2).unwrap(),
                )
                .unwrap(),
            );
            event_repository::upsert(&writer, &ev).expect("동시 쓰기");
        }
    });

    let reader = Arc::clone(&store);
    let r = thread::spawn(move || {
        for _ in 0..60 {
            let conn = reader.reader().expect("reader 연결");
            let n: i64 = conn
                .query_row("SELECT count(*) FROM events", [], |r| r.get(0))
                .expect("동시 읽기");
            assert!(n >= 5);
        }
    });

    w.join().expect("writer 스레드");
    r.join().expect("reader 스레드");
    // SQLITE_BUSY로 인한 실패가 하나도 없으면 통과다(busy_timeout+WAL).
}

// ---------------------------------------------------------------------------
// tombstone — 삭제 표식·부활 방지·GC (§10.3)
// ---------------------------------------------------------------------------

#[test]
fn 삭제된_이벤트는_동기화_upsert로_부활하지_않는다() {
    let e = env();
    let mut remote = e.timed_event("원격", utc(2026, 9, 8, 1, ));
    remote.source = SourceRef {
        provider: ProviderKind::GoogleCalendar,
        account_id: e.account,
        remote_id: Some("google-evt-1".into()),
    };
    event_repository::upsert(&e.store, &remote).expect("upsert");

    // 로컬 삭제 → tombstone.
    assert!(event_repository::delete(&e.store, remote.id).expect("delete"));
    let tombs = event_repository::tombstones(&e.store).expect("tombstones");
    assert_eq!(tombs.len(), 1);
    assert_eq!(tombs[0].remote_id.as_deref(), Some("google-evt-1"));

    // 재동기화가 같은 데이터를 다시 내려오면 거부된다(부활 방지).
    let err = event_repository::upsert(&e.store, &remote).unwrap_err();
    assert!(matches!(err, StorageError::Tombstoned { .. }), "{err:?}");

    // 다른 로컬 ID로 같은 원격 항목을 재매핑하는 것도 거부된다.
    let mut remapped = remote.clone();
    remapped.id = EventId::generate();
    let err = event_repository::upsert(&e.store, &remapped).unwrap_err();
    assert!(matches!(err, StorageError::Tombstoned { .. }), "{err:?}");

    // provider가 영구 삭제를 확인했다 → GC(§10.3) → 이후 upsert 가능.
    let n = event_repository::purge_tombstones_confirmed(
        &e.store,
        &[TombstoneKey {
            account_id: e.account,
            provider: ProviderKind::GoogleCalendar,
            remote_id: "google-evt-1".into(),
        }],
    )
    .expect("purge");
    assert_eq!(n, 1);
    event_repository::upsert(&e.store, &remote).expect("GC 후 upsert");
}

#[test]
fn 명시_복원은_tombstone을_정리하고_살린다() {
    let e = env();
    let event = e.timed_event("복원", utc(2026, 9, 8, 1, ));
    event_repository::upsert(&e.store, &event).expect("upsert");
    event_repository::delete(&e.store, event.id).expect("delete");
    assert!(event_repository::upsert(&e.store, &event).is_err());

    event_repository::restore(&e.store, &event).expect("restore");
    let got = event_repository::get(&e.store, event.id).expect("get").expect("존재");
    assert_eq!(got.id, event.id);
    assert!(event_repository::tombstones(&e.store).expect("tombs").is_empty());
}

// ---------------------------------------------------------------------------
// outbox retry backoff (§10.4)
// ---------------------------------------------------------------------------

#[test]
fn outbox는_실패시_지수_backoff로_재스케줄한다() {
    let e = env();
    let now = utc(2026, 9, 8, 0, );
    let id = format!("{}", EventId::generate());
    outbox_repository::enqueue_at(&e.store, &id, "event.push", &serde_json::json!({ "a": 1 }), now)
        .expect("enqueue");

    let due = outbox_repository::due::<serde_json::Value>(&e.store, now, 10).expect("due");
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].attempts, 0);

    // 1회 실패 → 30s 후 재시도 스케줄(시각 주입으로 결정화).
    outbox_repository::record_failure_at(&e.store, &id, "네트워크 오류", now).expect("fail");
    let still_due =
        outbox_repository::due::<serde_json::Value>(&e.store, now + Duration::seconds(29), 10)
            .expect("due");
    assert!(still_due.is_empty(), "backoff 중에는 due가 아니다");
    let due_again =
        outbox_repository::due::<serde_json::Value>(&e.store, now + Duration::seconds(30), 10)
            .expect("due");
    assert_eq!(due_again.len(), 1);
    assert_eq!(due_again[0].attempts, 1);
    assert_eq!(due_again[0].last_error.as_deref(), Some("네트워크 오류"));

    // 성공 → done.
    outbox_repository::mark_done(&e.store, &id).expect("done");
    let none = outbox_repository::due::<serde_json::Value>(&e.store, utc(2027, 1, 1, 0, ), 10)
        .expect("due");
    assert!(none.is_empty());
}

#[test]
fn outbox는_한도_도달시_failed로_확정한다() {
    let e = env();
    let id = format!("{}", EventId::generate());
    outbox_repository::enqueue(&e.store, &id, "event.push", &serde_json::json!(null))
        .expect("enqueue");

    let mut status = None;
    for i in 0..storage::outbox_repository::DEFAULT_MAX_ATTEMPTS {
        status = Some(
            outbox_repository::record_failure(&e.store, &id, &format!("실패{i}"))
                .expect("record_failure"),
        );
    }
    assert_eq!(status, Some(outbox_repository::OutboxStatus::Failed));

    // failed는 due에 안 들어온다 — 무한 재시도 차단.
    let due = outbox_repository::due::<serde_json::Value>(&e.store, utc(2030, 1, 1, 0, ), 10)
        .expect("due");
    assert!(due.is_empty());

    // 명시 재개(§10.4 사용자 노출 상태) 후 다시 pending.
    outbox_repository::reset(&e.store, &id).expect("reset");
    let due = outbox_repository::due::<serde_json::Value>(&e.store, utc(2030, 1, 1, 0, ), 10)
        .expect("due");
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].attempts, 0);
}

/// A-2 후속(review-pr-high MEDIUM) — poison 행(payload 디코드 불가 등)이
/// `due`·`list_failed` 경로 전체를 에러로 봉쇄하지 않고 스킵된다.
#[test]
fn outbox는_poison_행을_스킵하고_경로를_막지_않는다() {
    let e = env();
    let good = format!("{}", EventId::generate());
    outbox_repository::enqueue(&e.store, &good, "event.push", &serde_json::json!({ "a": 1 }))
        .expect("enqueue");
    // poison — 스키마 진화로 해석 불가능한 payload_json을 원시 INSERT로.
    let poison = format!("{}", EventId::generate());
    e.store
        .write(|conn| {
            conn.execute(
                "INSERT INTO outbox (id, op, payload_json, status, attempts, max_attempts, \
                 next_attempt_at, created_at, updated_at) \
                 VALUES (?1,'event.push','not-json{','failed',8,8,?2,?2,?2)",
                rusqlite::params![poison, "2026-09-08T00:00:00+00:00"],
            )?;
            Ok(())
        })
        .expect("poison insert");

    // due — poison은 failed라 애초에 대상이 아니고 에러 없이 good만.
    let due = outbox_repository::due::<serde_json::Value>(&e.store, utc(2030, 1, 1, 0, ), 10)
        .expect("due");
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].id, good);

    // list_failed — poison failed 행이 있어도 경로가 살아있다(빈 목록,
    // 에러 아님 — poison은 노출 대상에서도 스킵, 정리는 후속 과제).
    let failed = outbox_repository::list_failed::<serde_json::Value>(&e.store, 10)
        .expect("list_failed");
    assert!(failed.is_empty(), "디코드 가능한 failed 행이 없다 — poison은 스킵");

    // 대조 — 유효 failed 행이 있으면 노출된다(스킵이 전량 은폐가 아님).
    let valid_failed = format!("{}", EventId::generate());
    outbox_repository::enqueue(&e.store, &valid_failed, "event.push", &serde_json::json!(null))
        .expect("enqueue");
    for i in 0..storage::outbox_repository::DEFAULT_MAX_ATTEMPTS {
        outbox_repository::record_failure(&e.store, &valid_failed, &format!("실패{i}"))
            .expect("record_failure");
    }
    let failed = outbox_repository::list_failed::<serde_json::Value>(&e.store, 10)
        .expect("list_failed");
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].id, valid_failed);
}

// ---------------------------------------------------------------------------
// settings / cursors / tasks
// ---------------------------------------------------------------------------

#[test]
fn settings는_버전을_증가시키고_CAS로_충돌을_노출한다() {
    let e = env();
    assert_eq!(settings_repository::set(&e.store, "theme", &"dark").expect("set"), 1);
    assert_eq!(settings_repository::set(&e.store, "theme", &"light").expect("set"), 2);

    let entry = settings_repository::get::<String>(&e.store, "theme")
        .expect("get")
        .expect("존재");
    assert_eq!(entry.value, "light");
    assert_eq!(entry.version, 2);

    // 낡은 버전으로의 쓰기는 충돌로 거부된다(versioned, §10.3).
    let err = settings_repository::set_if_version(&e.store, "theme", 1, &"ocean").unwrap_err();
    assert!(
        matches!(err, StorageError::VersionConflict { actual: 2, .. }),
        "{err:?}"
    );
    // 현재 버전으로는 성공.
    assert_eq!(
        settings_repository::set_if_version(&e.store, "theme", 2, &"ocean").expect("cas"),
        3
    );
}

#[test]
fn cursor는_스코프별로_기록되고_무효화된다() {
    let e = env();
    let scope = CursorScope { account_id: e.account, calendar_id: Some(e.calendar) };
    let global = CursorScope { account_id: e.account, calendar_id: None };

    cursor_repository::set(&e.store, &scope, "sync-token", "tok-1").expect("set");
    cursor_repository::set(&e.store, &global, "delta-link", "dl-1").expect("set");
    assert_eq!(
        cursor_repository::get(&e.store, &scope, "sync-token").expect("get").as_deref(),
        Some("tok-1")
    );
    assert_eq!(
        cursor_repository::get(&e.store, &global, "delta-link").expect("get").as_deref(),
        Some("dl-1")
    );
    // 갱신(upsert).
    cursor_repository::set(&e.store, &scope, "sync-token", "tok-2").expect("set");
    assert_eq!(
        cursor_repository::get(&e.store, &scope, "sync-token").expect("get").as_deref(),
        Some("tok-2")
    );

    // §10.4 cursor invalidation → full resync fallback의 전제.
    assert_eq!(cursor_repository::clear(&e.store, &scope, None).expect("clear"), 1);
    assert_eq!(cursor_repository::get(&e.store, &scope, "sync-token").expect("get"), None);
    assert_eq!(
        cursor_repository::get(&e.store, &global, "delta-link").expect("get").as_deref(),
        Some("dl-1"),
        "다른 스코프는 영향 없다"
    );
}

#[test]
fn task는_날짜_전용_due로_왕복한다() {
    let e = env();
    let task = Task {
        id: domain::TaskId::generate(),
        title: "보고서".into(),
        notes: Some("월간 보고".into()),
        status: TaskStatus::NeedsAction,
        due: Some(domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 30).unwrap()),
        completed_at: None,
        origin: TaskOrigin::Local(e.account),
        tasklist: None,
        position: None,
        revision: domain::Revision::Unversioned,
        in_progress: false,
        parent: None,
    };
    task_repository::upsert(&e.store, &task).expect("upsert");
    let got = task_repository::get(&e.store, task.id).expect("get").expect("존재");
    assert_eq!(got, task);
    assert!(got.is_overdue(domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap()));

    // 완료 전환 → 저장 → 목록 순서(미완료 우선).
    let mut done = got;
    done.complete(utc(2026, 9, 8, 1, ));
    task_repository::upsert(&e.store, &done).expect("upsert");

    let mut later = task.clone();
    later.id = domain::TaskId::generate();
    later.due = Some(domain::chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
    task_repository::upsert(&e.store, &later).expect("upsert");

    let list = task_repository::list(&e.store).expect("list");
    assert_eq!(list.len(), 2);
    assert!(!list[0].is_completed(), "미완료가 먼저다");
    assert!(list[1].is_completed());

    assert!(task_repository::delete(&e.store, task.id).expect("delete"));
    assert!(!task_repository::delete(&e.store, task.id).expect("delete"));
}

/// v3 — 보드 진행 중 표식·상위 할 일이 저장·조회를 왕복한다.
#[test]
fn task_진행중과_상위가_왕복한다() {
    let e = env();
    let parent = Task {
        id: domain::TaskId::generate(),
        title: "상위".into(),
        notes: None,
        status: TaskStatus::NeedsAction,
        due: None,
        completed_at: None,
        origin: TaskOrigin::Local(e.account),
        tasklist: None,
        position: None,
        revision: domain::Revision::Unversioned,
        in_progress: true,
        parent: None,
    };
    let mut child = parent.clone();
    child.id = domain::TaskId::generate();
    child.title = "하위".into();
    child.in_progress = false;
    child.parent = Some(parent.id);
    task_repository::upsert(&e.store, &parent).expect("upsert");
    task_repository::upsert(&e.store, &child).expect("upsert");
    assert_eq!(task_repository::get(&e.store, parent.id).unwrap().unwrap(), parent);
    assert_eq!(task_repository::get(&e.store, child.id).unwrap().unwrap(), child);
}

#[test]
fn daily_backup은_하루_1회_만들고_최근_n개만_남긴다() {
    let e = env();
    let tz = TzName::new("Asia/Seoul").unwrap();
    let wall = domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 8).unwrap().and_hms_opt(9, 0, 0).unwrap();
    let ev = e.timed_event("백업 대상", tz.resolve_wall_clock(wall));
    event_repository::upsert(&e.store, &ev).expect("upsert");
    let dir = tempfile::tempdir().unwrap();
    for day in ["20260901", "20260902", "20260903"] {
        assert!(e.store.daily_backup(dir.path(), day, 2).unwrap().is_some());
    }
    assert!(e.store.daily_backup(dir.path(), "20260903", 2).unwrap().is_none(), "같은 날 재실행은 건너뜀");
    let mut names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|x| x.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    assert_eq!(names, vec!["calendar-20260902.db", "calendar-20260903.db"]);
    // 백업본은 열리고 이벤트가 들어 있다.
    let restored = Store::open(dir.path().join("calendar-20260903.db")).unwrap();
    let got = event_repository::get(&restored, ev.id).unwrap().expect("백업에 이벤트 존재");
    assert_eq!(got.title, "백업 대상");
}

#[test]
fn search_events는_메모와_장소도_찾는다() {
    let e = env();
    let tz = TzName::new("Asia/Seoul").unwrap();
    let wall = domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 8).unwrap().and_hms_opt(9, 0, 0).unwrap();
    let mut ev = e.timed_event("주간 회의", tz.resolve_wall_clock(wall));
    ev.description = Some("안건: 예산 50%_확정".into());
    ev.location = Some(domain::Location::new("그린팩토리 3층"));
    event_repository::upsert(&e.store, &ev).unwrap();
    assert_eq!(event_repository::search_events(&e.store, "예산", 10).unwrap().len(), 1);
    assert_eq!(event_repository::search_events(&e.store, "그린팩토리", 10).unwrap().len(), 1);
    assert_eq!(event_repository::search_events(&e.store, "50%_", 10).unwrap().len(), 1, "와일드카드 문자 그대로");
    assert_eq!(event_repository::search_events(&e.store, "없는말", 10).unwrap().len(), 0);
}

#[test]
fn purge_account는_그_계정만_지운다() {
    let e = env();
    // 두 번째(원격) 계정 + 캘린더 + 일정.
    let remote = AccountId::generate();
    let rcal = domain::CalendarId::generate();
    calendar_repository::upsert_account(&e.store, remote, ProviderKind::CalDav, Some("naver")).unwrap();
    calendar_repository::upsert(&e.store, &Calendar {
        id: rcal,
        source: SourceRef::new(ProviderKind::CalDav, remote, Some("/cal/".into())),
        title: "네이버".into(),
        color: CalendarColor::default_palette(),
        visible: true,
    }).unwrap();
    let mut rev = e.timed_event("원격 일정", utc(2026, 9, 16, 1));
    rev.calendar_id = rcal;
    rev.source = SourceRef::new(ProviderKind::CalDav, remote, Some("uid-1".into()));
    event_repository::upsert(&e.store, &rev).unwrap();
    let local = e.timed_event("로컬 일정", utc(2026, 9, 16, 2));
    event_repository::upsert(&e.store, &local).unwrap();

    assert_eq!(calendar_repository::purge_account(&e.store, remote).unwrap(), 1);
    assert!(event_repository::get(&e.store, rev.id).unwrap().is_none());
    assert!(event_repository::get(&e.store, local.id).unwrap().is_some(), "다른 계정 무사");
    let cals = calendar_repository::list(&e.store).unwrap();
    assert!(cals.iter().all(|c| c.id != rcal) && cals.iter().any(|c| c.id == e.calendar));
    let conn = e.store.reader().unwrap();
    assert!(!calendar_repository::account_exists(&conn, remote).unwrap());
}

#[test]
fn purge_calendar는_그_캘린더만_지운다() {
    let e = env();
    let gone = domain::CalendarId::generate();
    calendar_repository::upsert(&e.store, &Calendar {
        id: gone,
        source: SourceRef::local(e.account),
        title: "삭제 대상".into(),
        color: CalendarColor::default_palette(),
        visible: true,
    }).unwrap();
    let keep_ev = e.timed_event("남음", utc(2026, 9, 16, 1));
    let mut gone_ev = e.timed_event("사라짐", utc(2026, 9, 16, 2));
    gone_ev.calendar_id = gone;
    event_repository::upsert(&e.store, &keep_ev).unwrap();
    event_repository::upsert(&e.store, &gone_ev).unwrap();
    assert_eq!(calendar_repository::purge_calendar(&e.store, gone).unwrap(), 1);
    assert!(event_repository::get(&e.store, gone_ev.id).unwrap().is_none());
    assert!(event_repository::get(&e.store, keep_ev.id).unwrap().is_some(), "다른 캘린더 무사");
    let cals = calendar_repository::list(&e.store).unwrap();
    assert!(cals.iter().all(|c| c.id != gone) && cals.iter().any(|c| c.id == e.calendar));
}

#[test]
fn v6_마이그레이션은_v5_노트를_보존하고_memo를_허용한다() {
    use domain::{Note, NoteKind};
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("v5.db");
    let d = domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    let now = domain::chrono::Utc::now().fixed_offset();
    let note_id = domain::NoteId::generate();

    {
        let conn = rusqlite::Connection::open(&path).expect("open");
        storage::migrations::run_migrations_to(&conn, 5).expect("v5까지");
        conn.execute(
            "INSERT INTO notes (id, kind, date, event_id, title, body, created_at, updated_at) \
             VALUES (?1, ?2, ?3, NULL, ?4, ?5, ?6, ?7)",
            rusqlite::params![
                serde_json::to_string(&note_id).unwrap(),
                "daily",
                "2026-10-01",
                "업무일지",
                "본문",
                "2026-10-01T00:00:00Z",
                "2026-10-01T00:00:00Z"
            ],
        )
        .expect("v5 행");
    }
    let store = Store::open(&path).expect("v6 적용");
    let conn = store.reader().expect("reader");
    assert_eq!(storage::migrations::current_version(&conn).unwrap(), 17);
    drop(conn);

    let kept = storage::note_repository::find_dated(&store, NoteKind::Daily, d).unwrap().expect("보존");
    assert_eq!(kept.body, "본문");
    assert!(!kept.pinned);

    // 같은 날짜 memo 여러 개 허용.
    storage::note_repository::upsert(&store, &Note::new(NoteKind::Memo, d, None, "a", "a", now)).expect("memo 1");
    storage::note_repository::upsert(&store, &Note::new(NoteKind::Memo, d, None, "b", "b", now)).expect("memo 2");

    // 업무일지 유니크는 유지.
    assert!(storage::note_repository::upsert(&store, &Note::new(NoteKind::Daily, d, None, "", "x", now)).is_err());

    // memo에 event_id 금지(CHECK).
    let mut bad = Note::new(NoteKind::Memo, d, None, "", "x", now);
    bad.event_id = Some(domain::EventId::generate());
    assert!(storage::note_repository::upsert(&store, &bad).is_err());
}

#[test]
fn 휴지통_삭제는_목록과_검색에서_빠지고_복원_비우기가_된다() {
    use domain::{Note, NoteKind};
    let dir = tempfile::tempdir().expect("tempdir");
    let store = storage::Store::open(dir.path().join("t.db")).expect("open");
    let d = domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    let now = domain::chrono::Utc::now().fixed_offset();
    let m1 = Note::new(NoteKind::Memo, d, None, "메모", "본문", now);
    storage::note_repository::upsert(&store, &m1).expect("memo");
    let daily = Note::new(NoteKind::Daily, d, None, "", "일지", now);
    storage::note_repository::upsert(&store, &daily).expect("daily");
    let filter = domain::NoteFilter::default();

    // 휴지통으로 — 목록·검색·범위에서 빠지고, 슬롯 조회(GetNote)는 그대로 보인다.
    assert!(storage::note_repository::trash(&store, m1.id, now).expect("trash"));
    assert!(storage::note_repository::list_recent(&store, &[NoteKind::Memo], 10, 0, &filter).expect("recent").is_empty());
    assert!(storage::note_repository::search(&store, "본문", 10, &filter).expect("search").is_empty());
    assert!(!storage::note_repository::list_range(&store, d, d + domain::chrono::Duration::days(1)).expect("range").iter().any(|n| n.id == m1.id), "휴지통 행만 빠진다");
    assert!(storage::note_repository::find_dated(&store, NoteKind::Daily, d).expect("find").is_some(), "살아 있는 일지는 그대로");
    let trash = storage::note_repository::list_trash(&store, 10, 0).expect("trash list");
    assert_eq!(trash.len(), 1);
    assert_eq!(trash[0].note.id, m1.id);
    assert!(storage::note_repository::get(&store, m1.id).expect("get").is_some(), "GetNote은 휴지통 행도 반환");
    assert!(!storage::note_repository::trash(&store, m1.id, now).expect("재삭제는 false"));

    // 같은 날짜 새 업무일지 — 휴지통 행이 unique를 막지 않는다.
    assert!(storage::note_repository::trash(&store, daily.id, now).expect("daily 휴지통"));
    let daily2 = Note::new(NoteKind::Daily, d, None, "", "새 일지", now);
    storage::note_repository::upsert(&store, &daily2).expect("daily2");

    // 복원 — 메모는 그대로, 슬롯 충돌(살아 있는 같은 날짜)은 제약 오류.
    assert!(storage::note_repository::restore(&store, m1.id).expect("메모 복원"));
    assert!(storage::note_repository::restore(&store, daily.id).is_err(), "일지 슬롯 충돌");

    // 비우기 — 완전 삭제 행 수.
    assert!(storage::note_repository::trash(&store, m1.id, now).expect("m1 재휴지통"));
    assert_eq!(storage::note_repository::empty_trash(&store).expect("empty"), 2, "m1+daily");

    // 휴지통 행은 폴더·태그 개수에도 세지 않는다.
    let memo2 = Note::new(NoteKind::Memo, d, None, "표시", "본문2", now);
    storage::note_repository::upsert(&store, &memo2).expect("memo2");
    let counts = storage::folder_repository::note_counts(&store).expect("folder counts");
    assert_eq!(counts.unfiled, 2, "살아 있는 노트만 — daily2+memo2");
    storage::note_repository::trash(&store, memo2.id, now).expect("memo2 휴지통");
    let counts = storage::folder_repository::note_counts(&store).expect("folder counts");
    assert_eq!(counts.unfiled, 1, "휴지통 행은 빠지고 daily2만");
    assert!(storage::tag_repository::list_counts(&store).expect("tag counts").iter().all(|t| t.count == 0), "휴지통만 달린 태그는 0");
    assert!(storage::note_repository::get(&store, m1.id).expect("get").is_none());
    assert!(storage::note_repository::get(&store, daily2.id).expect("get").is_some(), "살아 있는 행은 남는다");
}

#[test]
fn 휴지통_자동_비우기는_보존기간_지난_행만_지운다() {
    use domain::{Note, NoteKind};
    let dir = tempfile::tempdir().expect("tempdir");
    let store = storage::Store::open(dir.path().join("t.db")).expect("open");
    let d = domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    let now = domain::chrono::Utc::now().fixed_offset();
    let old_note = Note::new(NoteKind::Memo, d, None, "오래된", "본문", now);
    storage::note_repository::upsert(&store, &old_note).expect("memo");
    let new_note = Note::new(NoteKind::Memo, d, None, "새 메모", "본문", now);
    storage::note_repository::upsert(&store, &new_note).expect("memo2");

    // 오래된 것은 40일 전 삭제, 새 것은 지금 삭제.
    let old_deleted_at = now - domain::chrono::Duration::days(40);
    assert!(storage::note_repository::trash(&store, old_note.id, old_deleted_at).expect("trash old"));
    assert!(storage::note_repository::trash(&store, new_note.id, now).expect("trash new"));

    let cutoff = now - domain::chrono::Duration::days(30);
    assert_eq!(storage::note_repository::purge_before(&store, old_deleted_at).expect("경계"), 0, "deleted_at == cutoff는 미포함(엄밀 <)");
    assert_eq!(storage::note_repository::purge_before(&store, cutoff).expect("purge"), 1);
    assert!(storage::note_repository::get(&store, old_note.id).expect("get old").is_none(), "오래된 행은 완전 삭제");
    assert!(storage::note_repository::get(&store, new_note.id).expect("get new").is_some(), "보존기간 안 행은 남는다");
    let after = now + domain::chrono::Duration::seconds(1);
    assert_eq!(storage::note_repository::purge_before(&store, after).expect("재실행"), 1, "cutoff이 지나면 나머지도");
    assert_eq!(storage::note_repository::purge_before(&store, after).expect("빈 휴지통"), 0);
}

#[test]
fn 태그_이름_바꾸기와_삭제는_전_노트에_적용된다() {
    use domain::{Note, NoteId, NoteKind};
    use std::collections::HashMap;
    let dir = tempfile::tempdir().expect("tempdir");
    let store = storage::Store::open(dir.path().join("t.db")).expect("open");
    let d = domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    let now = domain::chrono::Utc::now().fixed_offset();
    let m1 = Note::new(NoteKind::Memo, d, None, "하나", "본문", now);
    let m2 = Note::new(NoteKind::Memo, d, None, "둘", "본문", now);
    storage::note_repository::upsert(&store, &m1).expect("m1");
    storage::note_repository::upsert(&store, &m2).expect("m2");
    storage::tag_repository::set_note_tags(&store, m1.id, &["업무".into()]).expect("t1");
    storage::tag_repository::set_note_tags(&store, m2.id, &["업무".into(), "집".into()]).expect("t2");

    // 바꾸기 — 두 노트가 다 바뀐다.
    assert_eq!(storage::tag_repository::rename(&store, "업무", "일").expect("rename"), 2);
    let got = storage::tag_repository::tags_for(&store, &[m1.id, m2.id]).expect("tags");
    assert_eq!(got.get(&m1.id).map(Vec::as_slice), Some(&["일".to_string()][..]));
    assert!(got.get(&m2.id).expect("m2").contains(&"일".to_string()));

    // 겹침 — m2가 이미 '일'을 단 상태라 '집'→'일'로 바꾸면 m2는 건너뛴다(중복 방지).
    assert_eq!(storage::tag_repository::rename(&store, "집", "일").expect("rename2"), 0);
    // 삭제 — '일' 전부와, 겹침으로 남은 '집'도.
    let removed_jip = storage::tag_repository::delete(&store, "집").expect("delete 집");
    assert_eq!(removed_jip, 1, "m2만 갖고 있던 집");

    // 삭제 — 남은 연결을 전부 떼고 tags 행도 사라진다.
    let removed = storage::tag_repository::delete(&store, "일").expect("delete");
    assert_eq!(storage::tag_repository::list_counts(&store).expect("counts"), Vec::<domain::TagCount>::new());
    assert_eq!(removed, 2, "m1·m2의 일");
    let got2: HashMap<NoteId, Vec<String>> = storage::tag_repository::tags_for(&store, &[m1.id, m2.id]).expect("after");
    assert!(got2.values().all(Vec::is_empty));
}

// ---------------------------------------------------------------------------
// 카테고리 (v9)
// ---------------------------------------------------------------------------

fn sample_category(name: &str) -> domain::Category {
    domain::Category::new(domain::CategoryId::generate(), name, "briefcase", "#3B82F6")
}

#[test]
fn 카테고리_crud와_삭제시_배정해제() {
    let e = env();
    let cat = sample_category("업무");
    category_repository::insert(&e.store, &cat).unwrap();

    let listed = category_repository::list(&e.store).unwrap();
    assert_eq!(listed, vec![cat.clone()]);

    let mut renamed = cat.clone();
    renamed.name = "회사".into();
    assert!(category_repository::update(&e.store, &renamed).unwrap());
    assert!(!category_repository::update(&e.store, &sample_category("없음")).unwrap());

    // 배정 → 삭제 → 배정 해제 확인
    let ev = e.event("대상");
    event_repository::upsert(&e.store, &ev).unwrap();
    assert!(category_repository::assign(&e.store, ev.id, Some(cat.id)).unwrap());
    assert_eq!(category_repository::count_events(&e.store, cat.id).unwrap(), 1);

    assert_eq!(category_repository::delete(&e.store, cat.id).unwrap(), 1);
    assert_eq!(category_repository::count_events(&e.store, cat.id).unwrap(), 0);
    let after = event_repository::get(&e.store, ev.id).unwrap().expect("이벤트 잔존");
    assert_eq!(after.category_id, None, "삭제된 카테고리 배정은 해제된다");
    assert!(category_repository::list(&e.store).unwrap().is_empty());
}

#[test]
fn assign은_upsert를_우회해_배정을_바꾼다() {
    let e = env();
    let ev = e.event("우회");
    event_repository::upsert(&e.store, &ev).unwrap();
    let a = sample_category("A");
    category_repository::insert(&e.store, &a).unwrap();

    assert!(category_repository::assign(&e.store, ev.id, Some(a.id)).unwrap());
    assert!(
        !category_repository::assign(&e.store, domain::EventId::generate(), None).unwrap(),
        "없는 이벤트 false"
    );
    let got = event_repository::get(&e.store, ev.id).unwrap().unwrap();
    assert_eq!(got.category_id, Some(a.id));
}

#[test]
fn upsert는_category_id를_보존한다() {
    let e = env();
    let ev = e.event("보존");
    event_repository::upsert(&e.store, &ev).unwrap();
    let cat = sample_category("업무");
    category_repository::insert(&e.store, &cat).unwrap();

    // 배정 전용 경로로 배정
    assert!(category_repository::assign(&e.store, ev.id, Some(cat.id)).unwrap());

    // 동기화·로컬 편집 재현: category_id=None인 같은 id Event로 재 upsert
    let mut again = ev.clone();
    again.title = "원격에서 제목 바뀜".into();
    assert_eq!(again.category_id, None);
    event_repository::upsert(&e.store, &again).unwrap();

    let got = event_repository::get(&e.store, ev.id).unwrap().unwrap();
    assert_eq!(got.title, "원격에서 제목 바뀜", "본문 필드는 갱신");
    assert_eq!(got.category_id, Some(cat.id), "category_id는 보존 — 보존 계약");

    // 신규 INSERT 경로: 최초 저장 시 Some이면 그대로 들어간다
    let mut fresh = e.event("신규");
    fresh.category_id = Some(cat.id);
    event_repository::upsert(&e.store, &fresh).unwrap();
    assert_eq!(
        event_repository::get(&e.store, fresh.id).unwrap().unwrap().category_id,
        Some(cat.id),
    );

    // 소프트 삭제→복원 동일 행 — 배정 유지
    event_repository::delete(&e.store, ev.id).unwrap();
    event_repository::restore(&e.store, &got).unwrap();
    assert_eq!(
        event_repository::get(&e.store, ev.id).unwrap().unwrap().category_id,
        Some(cat.id),
    );
}
