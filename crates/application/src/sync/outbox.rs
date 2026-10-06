//! Outbox drain — 오프라인 쓰기의 재시도 큐 소비 (PRD §10.3 `outbox`,
//! §10.4 "outbox에는 retry backoff를 적용", §24 sync/outbox.rs).
//!
//! ## payload 설계 판정 — 스냅샷이 아니라 **참조 적재**
//!
//! outbox payload는 이벤트·할 일 스냅샷이 아니라 **로컬 id 참조**다.
//! drain이 실행 시점에 저장소에서 현재 값을 다시 읽어 push한다:
//!
//! 1. create 이후 사용자가 수정해도 뒤늦게 push되는 것은 stale 스냅샷이
//!    아니라 현재 값이다 — "stale create + 최신 update" 순서 문제가
//!    사라진다.
//! 2. 동일 (종류, 대상) op의 재큐를 억제해도 데이터 손실이 없다 — payload가
//!    최신값을 저장소에서 다시 읽기 때문이다. 억제는 outbox 행의 PK
//!    충돌(storage enqueue 계약 "application이 id로 멱등 제어")을 피하는
//!    길이기도 하다.
//! 3. delete만 예외적으로 `SourceRef`+revision을 스냅샷한다 — drain
//!    시점에는 로컬 행이 이미 tombstone으로 지워져 읽을 수 없기 때문이다
//!    (§10.3).
//!
//! 실행 모델: drain은 동기 함수다. provider port 호출은
//! [`crate::executor::block_on`]으로 구동되며, 실패 시 storage의 지수
//! backoff(`outbox_repository::record_failure`)로 재스케줄된다. 최대
//! 시도 도달 시 `failed`로 확정하고 — 재개는
//! [`OutboxQueue::retry_failed`](사용자 노출 상태, §10.4)뿐이다.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use domain::chrono::{DateTime, FixedOffset};
use domain::{Event, EventId, Revision, SourceRef, Task, TaskId};
use provider_api::{
    CreateEvent, CreateTask, DeleteEvent, ProviderCapabilities, TaskListId, TaskRef, UpdateEvent,
    UpdateTask,
};
use serde::{Deserialize, Serialize};
use storage::outbox_repository::{self, OutboxEntry, OutboxStatus};
use storage::Store;

use crate::error::AppResult;
use crate::executor::block_on;
use crate::ports::event_repository::EventRepository;
use crate::ports::provider_registry::{
    resolve_event_writer, resolve_task_provider, ProviderRegistry,
};
use crate::ports::task_repository::TaskRepository;
use crate::state::OpKey;

/// outbox 한 번에 소비할 최대 항목 — drain 1회 상한(v1 보수값).
pub const DRAIN_BATCH_LIMIT: i64 = 64;

/// outbox op. `EventCreate`/`EventUpdate`/`TaskCreate`/`TaskUpdate`는
/// 참조 적재 — drain이 저장소에서 현재 값을 읽는다(모듈 문서 판정).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum OutboxOp {
    /// 원격 생성(아직 remote_id가 없는 이벤트).
    EventCreate { event_id: EventId },
    /// 원격 수정(remote가 있으면 update, 없으면 create로 승격 실행).
    EventUpdate { event_id: EventId },
    /// 원격 삭제 — 유일한 스냅샷 필드 보유(로컬 행이 이미 지워졌다).
    EventDelete {
        event_id: EventId,
        source: SourceRef,
        revision: Option<Revision>,
    },
    /// 원격 할 일 생성.
    TaskCreate { task_id: TaskId, tasklist: Option<String> },
    /// 원격 할 일 수정(remote가 있으면 update, 없으면 create로 승격).
    TaskUpdate { task_id: TaskId },
    /// 원격 할 일 삭제.
    TaskDelete {
        task_id: TaskId,
        source: SourceRef,
        tasklist: Option<String>,
    },
}

impl OutboxOp {
    /// op 종류 식별자 — outbox `op` 컬럼값.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            OutboxOp::EventCreate { .. } => "event.create",
            OutboxOp::EventUpdate { .. } => "event.update",
            OutboxOp::EventDelete { .. } => "event.delete",
            OutboxOp::TaskCreate { .. } => "task.create",
            OutboxOp::TaskUpdate { .. } => "task.update",
            OutboxOp::TaskDelete { .. } => "task.delete",
        }
    }

    /// 대상 로컬 id 문자열.
    #[must_use]
    pub fn entity(&self) -> String {
        match self {
            OutboxOp::EventCreate { event_id }
            | OutboxOp::EventUpdate { event_id }
            | OutboxOp::EventDelete { event_id, .. } => event_id.to_string(),
            OutboxOp::TaskCreate { task_id, .. }
            | OutboxOp::TaskUpdate { task_id }
            | OutboxOp::TaskDelete { task_id, .. } => task_id.to_string(),
        }
    }

    /// 중복 억제 키.
    #[must_use]
    pub fn op_key(&self) -> OpKey {
        (self.kind().to_string(), self.entity())
    }
}

/// drain이 port에 접근할 때 쓰는 주입 묶음 — [`ApplicationService`]
/// (`crate::service`)가 보유한 것과 동일한 port 참조다.
pub struct DrainContext {
    pub events: Arc<dyn EventRepository>,
    pub tasks: Arc<dyn TaskRepository>,
    pub providers: Arc<dyn ProviderRegistry>,
    /// 실행 대기 op 키 — done/failed 확정 시 제거된다.
    pub pending_ops: Arc<Mutex<HashSet<OpKey>>>,
    /// 최대 시도 초과 op의 outbox id — retry 경로가 읽는다.
    pub failed_ops: Arc<Mutex<Vec<String>>>,
}

/// drain 결과 요약.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DrainReport {
    /// 실행한 항목 수.
    pub executed: usize,
    /// push 성공.
    pub succeeded: usize,
    /// push 실패 — backoff 재스케줄 또는 failed 확정.
    pub failed: usize,
    /// 대상 소실·이미 반영 등 실행 불요 스킵.
    pub skipped: usize,
}

/// outbox 테이블 접근 경계 — storage `Store`를 감싼다.
///
/// 판정 기록: task의 port 목록에 outbox port가 없어(§24와 동일) storage
/// 직접 접근을 이 struct 한 곳으로 좁혔다. 이벤트·할 일 본체 접근은
/// port([`EventRepository`]/[`TaskRepository`])로만 한다.
pub struct OutboxQueue {
    store: Arc<Store>,
}

impl OutboxQueue {
    /// `Store`를 주입받아 만든다.
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }

    /// op을 적립하고 outbox id를 반환한다. 동일 (종류, 대상)이 이미 대기
    /// 중이면 저장소에 쓰지 않고 `None`을 반환한다 — 참조 적재 덕에
    /// 재큐 억제가 데이터 손실을 만들지 않는다(모듈 문서 판정).
    pub fn enqueue_op(
        &self,
        pending_ops: &Mutex<HashSet<OpKey>>,
        op: &OutboxOp,
        at: DateTime<FixedOffset>,
    ) -> AppResult<Option<String>> {
        let key = op.op_key();
        let mut pending = pending_ops.lock().expect("pending 잠금");
        if !pending.insert(key) {
            return Ok(None);
        }
        let id = format!("{}|{}|{}", op.kind(), op.entity(), fresh_token());
        outbox_repository::enqueue_at(&self.store, &id, op.kind(), op, at)?;
        Ok(Some(id))
    }

    /// 실행 가능한 항목을 소비한다 (§10.4).
    pub fn drain(
        &self,
        ctx: &DrainContext,
        now: DateTime<FixedOffset>,
        limit: i64,
    ) -> AppResult<DrainReport> {
        let entries: Vec<OutboxEntry<OutboxOp>> =
            outbox_repository::due(&self.store, now, limit)?;
        let mut report = DrainReport::default();
        for entry in entries {
            report.executed += 1;
            let outcome = self.execute(ctx, &entry.payload);
            match outcome {
                Ok(()) => {
                    outbox_repository::mark_done(&self.store, &entry.id)?;
                    ctx.pending_ops.lock().expect("pending 잠금").remove(&entry.payload.op_key());
                    report.succeeded += 1;
                }
                Err(err) => {
                    let status = outbox_repository::record_failure(
                        &self.store,
                        &entry.id,
                        &err.to_string(),
                    )?;
                    {
                        let mut pending = ctx.pending_ops.lock().expect("pending 잠금");
                        pending.remove(&entry.payload.op_key());
                    }
                    if status == OutboxStatus::Failed {
                        ctx.failed_ops.lock().expect("failed 잠금").push(entry.id.clone());
                    }
                    report.failed += 1;
                }
            }
        }
        Ok(report)
    }

    /// 최대 시도 초과(`failed`) 항목을 재개한다 — 사용자 노출 상태의
    /// 명시 해제 경로(§10.4). 재개 수를 반환한다.
    ///
    /// 판정 기록(A-2 후속 — review-pr-high MEDIUM): 기존 구현은 in-memory
    /// `failed_ops` 목록만 drain해 **재시작 후 영속 failed 행을 재개하지
    /// 못했다**(메모리 목록은 프로세스 수명). 저장소 `failed` 전체 재개
    /// (`reset_all_failed`)가 정본 경로이고, 메모리 목록 drain은
    /// discard↔drain 경합으로 생긴 고아 id의 스냅샷 카운트 정합 보조다
    /// (reset은 멱등 — 메모리 고아가 이미 discard됐어도 무해).
    pub fn retry_failed(&self, failed_ops: &Mutex<Vec<String>>) -> AppResult<usize> {
        failed_ops.lock().expect("failed 잠금").clear();
        Ok(outbox_repository::reset_all_failed(&self.store)?)
    }

    /// op 1건 실행 — 성공(`Ok(())`), 정상 스킵(`Ok(())`), 실패(`Err`).
    fn execute(&self, ctx: &DrainContext, op: &OutboxOp) -> AppResult<()> {
        match op {
            OutboxOp::EventCreate { event_id } => self.push_event_create(ctx, event_id),
            OutboxOp::EventUpdate { event_id } => {
                match ctx.events.get(*event_id)? {
                    None => Ok(()),
                    Some(event) if event.source.remote_id.is_some() => {
                        self.push_event_update(ctx, event)
                    }
                    // update가 create보다 먼저 남은 경우 — 참조 적재라
                    // 현재 값으로 생성하면 된다(모듈 문서 판정 1).
                    Some(_) => self.push_event_create(ctx, event_id),
                }
            }
            OutboxOp::EventDelete { source, revision, .. } => {
                let writer = resolve_event_writer(
                    ctx.providers.as_ref(),
                    source.account_id,
                    |caps: &ProviderCapabilities| caps.delete,
                )?;
                block_on(writer.delete_event(DeleteEvent {
                    source: source.clone(),
                    revision: revision.clone(),
                }))?;
                Ok(())
            }
            OutboxOp::TaskCreate { task_id, tasklist } => {
                self.push_task_create(ctx, task_id, tasklist.as_deref())
            }
            OutboxOp::TaskUpdate { task_id } => match ctx.tasks.get(*task_id)? {
                None => Ok(()),
                Some(task) if task.origin.as_source_ref().remote_id.is_some() => {
                    self.push_task_update(ctx, task)
                }
                Some(task) => {
                    let tasklist = task.tasklist.clone();
                    self.push_task_create(ctx, task_id, tasklist.as_deref())
                }
            },
            OutboxOp::TaskDelete { task_id: _, source, tasklist } => {
                let provider = resolve_task_provider(ctx.providers.as_ref(), source.account_id)?;
                block_on(provider.delete_task(TaskRef {
                    source: source.clone(),
                    tasklist: tasklist.clone().map(TaskListId),
                }))?;
                Ok(())
            }
        }
    }

    /// 현재 값을 읽어 원격 생성하고 반환 이벤트(remote_id·revision 포함)를
    /// 저장소에 되적는다.
    fn push_event_create(&self, ctx: &DrainContext, event_id: &EventId) -> AppResult<()> {
        let Some(event) = ctx.events.get(*event_id)? else {
            return Ok(()); // 대상 소실 — 할 일 없음(스킵).
        };
        if event.source.remote_id.is_some() {
            return Ok(()); // 이미 생성됨 — 멱등 스킵.
        }
        let writer = resolve_event_writer(
            ctx.providers.as_ref(),
            event.source.account_id,
            |caps: &ProviderCapabilities| caps.create,
        )?;
        let created = block_on(writer.create_event(CreateEvent { event: event.clone() }))?;
        ctx.events.upsert(&created)?;
        Ok(())
    }

    /// 현재 값을 읽어 원격 수정하고 반환 이벤트를 되적는다.
    fn push_event_update(&self, ctx: &DrainContext, event: Event) -> AppResult<()> {
        let account = event.source.account_id;
        let writer =
            resolve_event_writer(ctx.providers.as_ref(), account, |caps: &ProviderCapabilities| {
                caps.update
            })?;
        let updated = block_on(writer.update_event(UpdateEvent { event }))?;
        ctx.events.upsert(&updated)?;
        Ok(())
    }

    fn push_task_create(
        &self,
        ctx: &DrainContext,
        task_id: &TaskId,
        tasklist: Option<&str>,
    ) -> AppResult<()> {
        let Some(task) = ctx.tasks.get(*task_id)? else {
            return Ok(());
        };
        if task.origin.as_source_ref().remote_id.is_some() {
            return Ok(());
        }
        let provider = crate::ports::provider_registry::resolve_task_provider(
            ctx.providers.as_ref(),
            task.origin.as_source_ref().account_id,
        )?;
        let mut created = block_on(provider.create_task(CreateTask {
            tasklist: tasklist.map(str::to_string).map(TaskListId),
            task: task.clone(),
        }))?;
        created.in_progress = task.in_progress;
        created.parent = task.parent;
        ctx.tasks.upsert(&created)?;
        Ok(())
    }

    fn push_task_update(&self, ctx: &DrainContext, task: Task) -> AppResult<()> {
        let account = task.origin.as_source_ref().account_id;
        let provider = resolve_task_provider(ctx.providers.as_ref(), account)?;
        let (in_progress, parent) = (task.in_progress, task.parent);
        let mut updated = block_on(provider.update_task(UpdateTask { task }))?;
        updated.in_progress = in_progress && !updated.is_completed();
        updated.parent = parent;
        ctx.tasks.upsert(&updated)?;
        Ok(())
    }
}

/// failed 항목의 영속 조회·폐기 — 사용자 노출 상태(§10.4)의 정본 경로.
/// 기존 drain·retry 경로를 건드리지 않는 별도 블록이다.
impl OutboxQueue {
    /// `failed`로 확정된 항목을 최근 갱신순으로 조회한다 — 재시작 후에도
    /// 목록이 유지되는 storage 정본을 그대로 돌려준다.
    pub fn list_failed(&self, limit: i64) -> AppResult<Vec<OutboxEntry<OutboxOp>>> {
        Ok(outbox_repository::list_failed(&self.store, limit.max(0) as usize)?)
    }

    /// 요청한 id 중 `failed`인 행만 삭제하고 실삭제 수를 반환한다 —
    /// pending·done은 status 가드로 절대 지워지지 않는다.
    pub fn discard_failed(&self, ids: &[&str]) -> AppResult<usize> {
        Ok(outbox_repository::discard_failed(&self.store, ids)?)
    }
}

/// enqueue id의 고유 접미 토큰 — 나노초 시각 문자열. ULID 의존 추가 없이
/// 고유성을 확보하기 위한 판정(의존 고정 준수).
fn fresh_token() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos().to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn op_kind과_entity가_계약대로_나온다() {
        let event_id = EventId::generate();
        let task_id = TaskId::generate();
        let account = domain::AccountId::generate();

        let create = OutboxOp::EventCreate { event_id };
        assert_eq!(create.kind(), "event.create");
        assert_eq!(create.entity(), event_id.to_string());
        assert_eq!(create.op_key(), ("event.create".to_string(), event_id.to_string()));

        let delete = OutboxOp::EventDelete {
            event_id,
            source: SourceRef::new(
                domain::ProviderKind::GoogleCalendar,
                account,
                Some("remote-1".to_string()),
            ),
            revision: Some(Revision::ETag("\"1\"".to_string())),
        };
        assert_eq!(delete.kind(), "event.delete");

        let task_del = OutboxOp::TaskDelete {
            task_id,
            source: SourceRef::local(account),
            tasklist: Some("l1".to_string()),
        };
        assert_eq!(task_del.kind(), "task.delete");
        assert_eq!(task_del.entity(), task_id.to_string());
    }

    #[test]
    fn op은_직렬화_왕복이_된다() {
        let op = OutboxOp::TaskCreate {
            task_id: TaskId::generate(),
            tasklist: Some("list-1".to_string()),
        };
        let json = serde_json::to_string(&op).expect("serialize");
        let back: OutboxOp = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(op, back);
    }
}
