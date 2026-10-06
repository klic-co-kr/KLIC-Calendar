//! [`StoreNotificationQueue`] 영속 큐 통합 테스트 (PRD §19.8 재시작 복원·
//! 더블 발화 방지). 실제 SQLite 파일을 두 번 열어 프로세스 재시작을
//! 흉내 낸다.

use std::sync::Arc;

use application::{
    chrono::{Duration, Utc},
    EventId, NaiveDate, NotificationQueue, ScheduledNotification, StoreNotificationQueue,
};
use storage::Store;

/// 임시 DB 경로를 만든다. TempDir은 두 Store 오픈 사이에 살아 있어야 하므로
/// 테스트 수명으로 leak한다(storage 테스트 선례).
fn temp_db() -> std::path::PathBuf {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("queue.db");
    std::mem::forget(dir);
    path
}

fn queue_at(path: &std::path::Path) -> StoreNotificationQueue {
    StoreNotificationQueue::new(Arc::new(Store::open(path).expect("store 열기")))
}

#[test]
fn 재시작_후_큐가_복원된다() {
    let path = temp_db();
    let now = Utc::now().fixed_offset();
    let entry = ScheduledNotification {
        id: "ev1|2026-10-02|before-start|30".to_string(),
        event_id: EventId::generate(),
        original_date: NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(),
        fire_at: now - Duration::minutes(5),
    };

    // 첫 세션 — 적립 후 프로세스 종료에 해당하는 drop.
    let q1 = queue_at(&path);
    assert_eq!(q1.upsert_many(&[entry.clone()]).unwrap(), 1, "첫 적립");
    drop(q1);

    // 같은 DB를 새 Store로 재오픈 — §19.8 복원.
    let q2 = queue_at(&path);
    let due = q2.due(now + Duration::minutes(10)).unwrap();
    assert_eq!(due.len(), 1, "재시작 후 항목 생존");
    assert_eq!(due[0].id, entry.id);
    assert_eq!(due[0].event_id, entry.event_id);
    // storage utc_key가 마이크로초 포맷이라 나노초는 절사된다 — 정밀도
    // 경계까지의 등가를 검증한다.
    assert_eq!(due[0].fire_at.timestamp_micros(), entry.fire_at.timestamp_micros());
}

#[test]
fn 발화_완료_항목의_재적립은_흡수된다() {
    let path = temp_db();
    let now = Utc::now().fixed_offset();
    let q = queue_at(&path);
    let entry = ScheduledNotification {
        id: "ev2|2026-10-03|absolute".to_string(),
        event_id: EventId::generate(),
        original_date: NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
        fire_at: now - Duration::minutes(1),
    };
    assert_eq!(q.upsert_many(&[entry.clone()]).unwrap(), 1);
    q.mark_fired(&entry.id, now).unwrap();

    // 같은 결정적 id의 재스케줄(upsert)은 fired 행을 부활시키지 않는다(§19.8).
    assert_eq!(q.upsert_many(&[entry.clone()]).unwrap(), 0, "재적립 흡수");
    let due = q.due(now + Duration::minutes(1)).unwrap();
    assert!(
        due.iter().all(|e| e.id != entry.id),
        "fired 항목은 due에 없다"
    );
}

#[test]
fn snooze는_발화_시각을_미루고_만료에_다시_포함된다() {
    let path = temp_db();
    let now = Utc::now().fixed_offset();
    let q = queue_at(&path);
    let entry = ScheduledNotification {
        id: "ev3|2026-10-04|before-start|10".to_string(),
        event_id: EventId::generate(),
        original_date: NaiveDate::from_ymd_opt(2026, 10, 4).unwrap(),
        // 과거 시각으로 적립 — 스누즈 전에는 이미 만료 상태다.
        fire_at: now - Duration::minutes(1),
    };
    q.upsert_many(std::slice::from_ref(&entry)).unwrap();

    let until = now + Duration::hours(1);
    q.snooze(&entry.id, until).unwrap();

    // 스누즈 후 만료 시점 — until 전이므로 만료에 없다.
    let due = q.due(now).unwrap();
    assert!(
        due.iter().all(|e| e.id != entry.id),
        "스누즈된 항목은 until 전 만료에 없다"
    );

    // until이 지난 시점 — snoozed 행이 fire_at 기준으로 다시 집어 온다.
    let due = q.due(now + Duration::hours(2)).unwrap();
    assert_eq!(due.len(), 1, "until이 지나면 다시 만료에 포함된다");
    assert_eq!(due[0].id, entry.id);
    assert_eq!(due[0].fire_at.timestamp_micros(), until.timestamp_micros());
}

#[test]
fn 없는_id_스누즈는_notfound다() {
    let path = temp_db();
    let q = queue_at(&path);
    let now = Utc::now().fixed_offset();
    assert!(q.snooze("없는-id", now).is_err());
}
