//! Notification port — 발화 추상과 발화 예정 큐 (PRD §32.1, §10.3
//! `notifications`, §24 ports/notification.rs).
//!
//! 책임 분리 (§32.1 "발화 판단·중복 억제는 application이, 창 생성·OS API
//! 호출은 platform이"):
//! - [`NotificationQueue`] — 발화 예정 큐의 영속화. 스키마(§10.3
//!   `notifications`)는 storage에 이미 존재하지만 repository가 없어, app
//!   계층이 이 port의 SQLite 구현을 제공한다(테스트는 메모리 구현). 판정
//!   기록: application은 rusqlite 의존이 고정 외 금지라 SQLite 어댑터를
//!   이 crate에 둘 수 없다 — storage 확장 또는 app 구현 과제다.
//! - [`NotificationSink`] — 발화. 커스텀 토스트가 기본 경로이고 OS 알림
//!   폴백 전환은 **구현체 내부** 책임이다(§32.1 v1.2 확정) — Err는
//!   폴백까지 실패한 경우만 올라온다.
//! - 15초 폴링 주기는 app 루프 책임이다 — 유스케이스는
//!   [`crate::usecases::notifications::fire_due`]만 제공한다.

use domain::chrono::{DateTime, FixedOffset, NaiveDate};
use domain::EventId;
use serde::{Deserialize, Serialize};

use crate::error::AppResult;

/// 큐 항목 상태 (§10.3 `notifications.status`와 1:1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueueStatus {
    /// 발화 예정.
    Scheduled,
    /// 사용자가 미뤘다(스누즈).
    Snoozed,
    /// 발화 완료 — 재발화 금지의 근거(§19.8 더블 발화 방지).
    Fired,
    /// 취소(이벤트 삭제·재계산에서 제외).
    Cancelled,
}

/// 큐에 적립할 발화 예정 항목. `id`는 결정적이어야 한다 —
/// `"{event_id}|{original_date}|{kind}|{minutes}"` 규약으로 재스케줄이
/// 같은 항목을 만들어 중복 스케줄을 억제한다(§19.8).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduledNotification {
    pub id: String,
    pub event_id: EventId,
    /// 반복 회차 식별(RECURRENCE-ID 상당, §10.3).
    pub original_date: NaiveDate,
    /// 발화 시각(절대).
    pub fire_at: DateTime<FixedOffset>,
}

/// 큐에서 꺼낸 항목 — 발화 판정·상태 표시용.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueEntry {
    pub id: String,
    pub event_id: EventId,
    pub original_date: NaiveDate,
    pub fire_at: DateTime<FixedOffset>,
    pub status: QueueStatus,
}

/// 발화 예정 큐의 영속화 경계.
pub trait NotificationQueue: Send + Sync {
    /// 항목을 적립한다. **fired/cancelled를 포함한 기존 존재 id는 상태와
    /// 무관하게 무조건 흡수한다**(storage `INSERT OR IGNORE` 시맨틱 정렬,
    /// §19.8 중복 스케줄·재발화 억제) — 실제 새로 추가한 수를 반환한다.
    fn upsert_many(&self, entries: &[ScheduledNotification]) -> AppResult<usize>;

    /// 이벤트의 scheduled 항목 중 `keep`에 없는 id를 취소하고 취소 수를
    /// 반환한다 — 재계산(수정) 경로다.
    fn cancel_missing(&self, event_id: &EventId, keep: &[String]) -> AppResult<usize>;

    /// 이벤트의 scheduled 항목을 전부 취소한다 — 삭제 경로.
    fn cancel_for_event(&self, event_id: &EventId) -> AppResult<usize>;

    /// 발화 시각이 만료된 scheduled/snoozed 항목 (§32.1 fire_due 입력).
    /// 반환 항목의 `status` 신뢰도는 구현마다 다르다 — Store 어댑터는
    /// storage `due`가 status 컬럼을 반환하지 않아 **항상
    /// [`QueueStatus::Scheduled`]** 로 보고하고(snoozed 구분 소실 — 아래
    /// `From<DueEntry>` 변환 주석 판정 기록), InMemory는 실제 상태를
    /// 반환한다. status로 분기하는 소비자는 두 구현의 이 차이를 알아야
    /// 한다(D-IV-app 리뷰 MEDIUM 정정). fire_due가 fire_at만 근거로 삼으므로
    /// 발화 판정에는 무영향이다.
    fn due(&self, now: DateTime<FixedOffset>) -> AppResult<Vec<QueueEntry>>;

    /// 발화 완료 표시 — 상태 전이 scheduled→fired (더블 발화 방지).
    fn mark_fired(&self, id: &str, at: DateTime<FixedOffset>) -> AppResult<()>;

    /// 대상 소실(이벤트 삭제·GC) 항목의 정리 표시.
    fn mark_cancelled(&self, id: &str) -> AppResult<()>;

    /// 스누즈 — 상태를 snoozed로 바꾸고 발화 시각을 `until`로 민다(§10.3
    /// snoozed_until_utc). due는 snoozed 행을 `fire_at` 기준으로 다시
    /// 집어 올린다 — 토스트 스누즈 버튼의 재발화 경로다. 없는 id·
    /// fired/cancelled 항목은 Err다.
    fn snooze(&self, id: &str, until: DateTime<FixedOffset>) -> AppResult<()>;
}

/// 발화 페이로드 — UI 표시용 최소 정보. 시각 포맷·색·이모지 조립은
/// ViewModel 몫이다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotificationPayload {
    pub id: String,
    pub event_id: EventId,
    pub title: String,
    pub fire_at: DateTime<FixedOffset>,
    pub original_date: NaiveDate,
}

/// 발화 경계 — 커스텀 토스트 창이 기본, OS 알림 폴백은 구현체 내부에서
/// 전환한다(§32.1). 구현은 app·platform 계층 소유.
pub trait NotificationSink: Send + Sync {
    /// 발화한다. `Err`는 폴백까지 실패한 경우만 — 유스케이스는 항목을
    /// scheduled로 남겨 다음 폴링이 재시도하게 한다.
    fn fire(&self, payload: &NotificationPayload) -> AppResult<()>;
}

/// 메모리 기반 큐 — 테스트·초기 app 조립용. 프로세스 수명을 넘지 못하므로
/// §19.8 "재시작 후 복원"이 필요해지면 SQLite 구현으로 교체한다.
#[derive(Default)]
pub struct InMemoryNotificationQueue {
    entries: std::sync::Mutex<Vec<QueueEntry>>,
}

impl InMemoryNotificationQueue {
    /// 빈 큐로 만든다.
    pub fn new() -> Self {
        Self::default()
    }
}

impl NotificationQueue for InMemoryNotificationQueue {
    fn upsert_many(&self, entries: &[ScheduledNotification]) -> AppResult<usize> {
        let mut all = self.entries.lock().expect("queue 잠금");
        let mut added = 0;
        for entry in entries {
            // fired/cancelled를 포함한 기존 id는 무조건 흡수 — storage
            // `INSERT OR IGNORE` 시맨틱과의 정렬(D-1 리뷰 F1 판정분).
            let exists = all.iter().any(|e| e.id == entry.id);
            if !exists {
                all.push(QueueEntry {
                    id: entry.id.clone(),
                    event_id: entry.event_id,
                    original_date: entry.original_date,
                    fire_at: entry.fire_at,
                    status: QueueStatus::Scheduled,
                });
                added += 1;
            }
        }
        Ok(added)
    }

    fn cancel_missing(&self, event_id: &EventId, keep: &[String]) -> AppResult<usize> {
        let mut all = self.entries.lock().expect("queue 잠금");
        let mut cancelled = 0;
        for entry in all.iter_mut() {
            if entry.event_id == *event_id
                && entry.status == QueueStatus::Scheduled
                && !keep.contains(&entry.id)
            {
                entry.status = QueueStatus::Cancelled;
                cancelled += 1;
            }
        }
        Ok(cancelled)
    }

    fn cancel_for_event(&self, event_id: &EventId) -> AppResult<usize> {
        self.cancel_missing(event_id, &[])
    }

    fn due(&self, now: DateTime<FixedOffset>) -> AppResult<Vec<QueueEntry>> {
        let all = self.entries.lock().expect("queue 잠금");
        Ok(all
            .iter()
            .filter(|e| {
                matches!(e.status, QueueStatus::Scheduled | QueueStatus::Snoozed)
                    && e.fire_at <= now
            })
            .cloned()
            .collect())
    }

    fn mark_fired(&self, id: &str, _at: DateTime<FixedOffset>) -> AppResult<()> {
        // 발화 시각 기록은 SQLite 구현의 fired_at_utc 컬럼 몫이다 — 메모리
        // 구현은 상태 전이만 담당한다.
        let mut all = self.entries.lock().expect("queue 잠금");
        if let Some(entry) = all.iter_mut().find(|e| e.id == id) {
            entry.status = QueueStatus::Fired;
        }
        Ok(())
    }

    fn mark_cancelled(&self, id: &str) -> AppResult<()> {
        let mut all = self.entries.lock().expect("queue 잠금");
        if let Some(entry) = all.iter_mut().find(|e| e.id == id) {
            entry.status = QueueStatus::Cancelled;
        }
        Ok(())
    }

    fn snooze(&self, id: &str, until: DateTime<FixedOffset>) -> AppResult<()> {
        let mut all = self.entries.lock().expect("queue 잠금");
        let entry = all
            .iter_mut()
            .find(|e| e.id == id)
            .filter(|e| matches!(e.status, QueueStatus::Scheduled | QueueStatus::Snoozed))
            .ok_or_else(|| crate::error::AppError::NotFound(format!("notifications:{id}")))?;
        entry.status = QueueStatus::Snoozed;
        entry.fire_at = until;
        Ok(())
    }
}

// ── SQLite 영속 큐 (§19.8 "재시작 후 복원") ──

use std::sync::Arc;

use storage::Store;

impl From<&ScheduledNotification> for storage::notification_repository::ScheduledEntry {
    fn from(n: &ScheduledNotification) -> Self {
        storage::notification_repository::ScheduledEntry {
            id: n.id.clone(),
            event_id: n.event_id,
            original_date: n.original_date,
            fire_at: n.fire_at,
        }
    }
}

impl From<storage::notification_repository::DueEntry> for QueueEntry {
    fn from(d: storage::notification_repository::DueEntry) -> Self {
        QueueEntry {
            id: d.id,
            event_id: d.event_id,
            original_date: d.original_date,
            fire_at: d.fire_at,
            // storage `due`는 status 컬럼을 돌려주지 않는다(scheduled/snoozed
            // 행만 조회). 발화 경로([`crate::usecases::notifications::fire_due`])
            // 는 fire_at만 근거로 삼으므로 scheduled로 채운다 — 상태 표시
            // 정밀도(snoozed 구분)보다 경계 단순성을 택한 판정 기록.
            status: QueueStatus::Scheduled,
        }
    }
}

/// storage `Store` 기반 영속 구현. 메서드는 storage
/// `notification_repository` 자유함수로 위임하고 저장소 오류는 이 경계에서
/// [`AppError`](crate::error::AppError)로 번역된다(PRD §27,
/// [`crate::ports::StoreEventRepository`] 선례). 스키마는 §10.3
/// `notifications`다.
pub struct StoreNotificationQueue {
    store: Arc<Store>,
}

impl StoreNotificationQueue {
    /// `Store`를 주입받아 만든다.
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl NotificationQueue for StoreNotificationQueue {
    fn upsert_many(&self, entries: &[ScheduledNotification]) -> AppResult<usize> {
        let mapped: Vec<storage::notification_repository::ScheduledEntry> =
            entries.iter().map(Into::into).collect();
        Ok(storage::notification_repository::upsert_many(&self.store, &mapped)?)
    }

    fn cancel_missing(&self, event_id: &EventId, keep: &[String]) -> AppResult<usize> {
        Ok(storage::notification_repository::cancel_missing(
            &self.store, event_id, keep,
        )?)
    }

    fn cancel_for_event(&self, event_id: &EventId) -> AppResult<usize> {
        Ok(storage::notification_repository::cancel_for_event(
            &self.store, event_id,
        )?)
    }

    fn due(&self, now: DateTime<FixedOffset>) -> AppResult<Vec<QueueEntry>> {
        Ok(storage::notification_repository::due(&self.store, now)?
            .into_iter()
            .map(QueueEntry::from)
            .collect())
    }

    fn mark_fired(&self, id: &str, at: DateTime<FixedOffset>) -> AppResult<()> {
        Ok(storage::notification_repository::mark_fired(&self.store, id, at)?)
    }

    fn mark_cancelled(&self, id: &str) -> AppResult<()> {
        Ok(storage::notification_repository::mark_cancelled(&self.store, id)?)
    }

    fn snooze(&self, id: &str, until: DateTime<FixedOffset>) -> AppResult<()> {
        Ok(storage::notification_repository::snooze(&self.store, id, until)?)
    }
}
