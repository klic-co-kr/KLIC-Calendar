//! DeleteEvent 유스케이스 (PRD §10.3 `event_tombstones`, §24
//! usecases/delete_event.rs).
//!
//! ## 실행 순서
//!
//! 1. 기존 행 조회(없으면 NotFound).
//! 2. capability 게이트(원격 계정, `delete`).
//! 3. 저장소 삭제 + **tombstone 표식** — 재동기화 시 삭제 이벤트 부활
//!    방지(§10.3). 별도 `deleted_at` 플래그가 아니라 명시 테이블이다.
//! 4. 원격 계정이면 outbox에 `event.delete` 기록 — **유일한 스냅샷
//!    op**다: drain 시점엔 로컬 행이 지워져 SourceRef·개정을 다시 읽을
//!    수 없기 때문이다(`sync::outbox` 판정 3).
//! 5. 알림 취소(§32.1 — 삭제 시 큐 정리).
//!
//! tombstone GC(§10.3 "GC는 원본 provider가 영구 삭제를 확인한 뒤에만")는
//! [`crate::service::ApplicationService`]의 `purge_tombstones` 명시
//! 경로로만 수행된다 — port에 삭제 리포트 슬롯이 없어 자동 확인이
//! 불가능하기 때문이다(coordinator 판정 기록).

use domain::{EventId, ProviderKind};

use crate::error::{AppError, AppResult};
use crate::ports::provider_registry::{resolve_event_writer, ProviderCapabilities};
use crate::sync::OutboxOp;
use crate::usecases::{enqueue_op, Usecases};

/// 이벤트를 삭제한다 — tombstone 표식 + outbox 기록(원격 계정 한정).
/// 행을 실제로 지웠으면 `true`.
pub fn delete_event(uc: &Usecases<'_>, id: EventId) -> AppResult<bool> {
    let existing = uc
        .events
        .get(id)?
        .ok_or_else(|| AppError::NotFound(format!("events:{id}")))?;
    let is_local = existing.source.provider == ProviderKind::Local;
    let had_remote = existing.source.remote_id.is_some();

    if !is_local {
        resolve_event_writer(
            uc.providers,
            existing.source.account_id,
            |caps: &ProviderCapabilities| caps.delete,
        )?;
    }

    // 삭제 + tombstone(§10.3) — 저장소가 한 트랜잭션으로 처리한다.
    let deleted = uc.events.delete(id)?;

    // 원격 반영 — 스냅샷 op(모듈 문서 판정 4).
    if !is_local && had_remote {
        let revision = existing.revision.is_versioned().then(|| existing.revision.clone());
        enqueue_op(
            uc,
            OutboxOp::EventDelete {
                event_id: id,
                source: existing.source.clone(),
                revision,
            },
        )?;
    }

    // 알림 정리(§32.1).
    uc.queue.cancel_for_event(&id)?;

    Ok(deleted)
}
