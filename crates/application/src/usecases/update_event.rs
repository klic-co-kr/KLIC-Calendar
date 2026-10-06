//! UpdateEvent 유스케이스 (PRD §6.1, §24 usecases/update_event.rs).
//!
//! ## 실행 순서 — create와 동일한 offline-first 쓰기
//!
//! 1. 기존 행 조회(없으면 NotFound) — 개정 사전조건·capability 원본.
//! 2. capability 게이트(원격 계정, `update`). 로컬 계정은 게이트 없이
//!    정본 갱신이다(§9.2).
//! 3. 저장소 즉시 쓰기.
//! 4. outbox 기록 — **참조 적재**라 최신 push는 drain이 현재 값을 읽어
//!    수행한다(`sync::outbox` 판정). 이미 create가 대기 중인 이벤트는
//!    enqueue가 억제되며, drain이 create 시점의 현재 값(수정 포함)을
//!    push한다 — stale 스냅샷 push가 존재하지 않는다.
//! 5. 알림 재계산(§32.1 — 변경 시 재계산, 빠진 항목 취소 포함).
//!
//! ## 개정(§8.2) 사전조건 보존
//!
//! 입력 이벤트가 무개정(`Unversioned`)이고 기존 행이 개정을 갖고 있으면
//! 기존 개정을 사전조건으로 유지한다 — 조건부 쓰기(If-Match/changeKey)의
//! 기준은 "마지막으로 본 원격 개정"이지 로컬 편집이 만든 값이 아니기
//! 때문이다. 입력이 개정을 명시하면 그 값을 존중한다.

use domain::{Event, ProviderKind};

use crate::error::{AppError, AppResult};
use crate::ports::provider_registry::{resolve_event_writer, ProviderCapabilities};
use crate::sync::OutboxOp;
use crate::usecases::create_event::display_window;
use crate::usecases::notifications;
use crate::usecases::{enqueue_op, Usecases};

/// 수정 입력 — `event.revision`은 사전조건이다(§8.2).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UpdateEventInput {
    pub event: Event,
}

/// 이벤트를 수정한다 — 저장소 즉시 쓰기 + outbox 기록(원격 계정 한정).
pub fn update_event(uc: &Usecases<'_>, input: UpdateEventInput) -> AppResult<Event> {
    let mut event = input.event;
    if event.title.trim().is_empty() {
        return Err(AppError::InvalidInput("제목이 비어 있다".to_string()));
    }
    let existing = uc
        .events
        .get(event.id)?
        .ok_or_else(|| AppError::NotFound(format!("events:{}", event.id)))?;

    // 개정 사전조건 보존(위 판정).
    if !event.revision.is_versioned() && existing.revision.is_versioned() {
        event.revision = existing.revision.clone();
    }

    let is_local = existing.source.provider == ProviderKind::Local;
    if !is_local {
        resolve_event_writer(
            uc.providers,
            existing.source.account_id,
            |caps: &ProviderCapabilities| caps.update,
        )?;
    }

    uc.events.upsert(&event)?;

    // 원격 반영 — remote가 이미 있으면 update, 없으면 drain이 create로
    // 승격 실행한다(OutboxOp::EventUpdate의 실행 규약).
    if !is_local {
        enqueue_op(uc, OutboxOp::EventUpdate { event_id: event.id })?;
    }

    notifications::schedule_for_event(uc.queue, &event, &display_window(uc), uc.view_tz)?;
    Ok(event)
}
