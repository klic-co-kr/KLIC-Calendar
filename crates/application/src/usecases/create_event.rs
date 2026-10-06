//! CreateEvent 유스케이스 (PRD §6.1, §17.1 Phase 5 쓰기 흐름, §24
//! usecases/create_event.rs).
//!
//! ## 실행 순서 — offline-first 쓰기 (§4.6, §10.4)
//!
//! 1. 입력 검증(빈 제목·이미 원격에 있는 이벤트의 생성 거부).
//! 2. **capability 게이트**(ADR-008) — 쓰기 가능 provider만 통과. 읽기
//!    전용(ICS)은 저장조차 하지 않고 거부한다: 거부가 사이드 이펙트를
//!    남기지 않아야 "버튼이 비활성인 것과 행동이 거부되는 것"이
//!    일치하기 때문이다(§19.5 capability 기반 button state의 반대편).
//! 3. **저장소 즉시 쓰기** — SQLite가 정본이다. 네트워크 결과와 무관하게
//!    로컬 상태가 먼저 성립한다.
//! 4. **outbox 기록** — 원격 반영은 drain이 수행한다(§10.3). 로컬
//!    계정(`ProviderKind::Local`)은 provider가 없는 정본이라 outbox에
//!    들지 않는다(§9.2 Local 행).
//! 5. 알림 재계산(§32.1 — 저장 시 스케줄 반영).

use domain::{Event, ProviderKind};

use crate::error::{AppError, AppResult};
use crate::ports::provider_registry::resolve_event_writer;
use crate::ports::provider_registry::ProviderCapabilities;
use crate::sync::OutboxOp;
use crate::usecases::notifications;
use crate::usecases::{enqueue_op, Usecases};

/// 생성 입력 — 원격 반영은 outbox 경유다.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CreateEventInput {
    /// 생성할 이벤트(드래프트). `source.remote_id`는 `None`이어야 한다
    /// (PRD §8.1 — 이미 원격에 있으면 생성이 아니라 수정이다).
    pub event: Event,
}

/// 이벤트를 생성한다 — 저장소 즉시 쓰기 + outbox 기록(원격 계정 한정).
pub fn create_event(uc: &Usecases<'_>, input: CreateEventInput) -> AppResult<Event> {
    let event = input.event;
    if event.title.trim().is_empty() {
        return Err(AppError::InvalidInput("제목이 비어 있다".to_string()));
    }
    if event.source.remote_id.is_some() {
        return Err(AppError::InvalidInput(
            "remote_id가 있는 이벤트는 생성할 수 없다 — 수정 유스케이스를 쓴다".to_string(),
        ));
    }

    // 소유 캘린더 판정 — 이벤트가 속할 캘린더가 저장소에 있어야 한다
    // (FK 무결성 §10.3, capability 게이트의 계정 원본이기도 하다).
    let calendar = uc
        .events
        .get_calendar(event.calendar_id)?
        .ok_or_else(|| AppError::NotFound(format!("calendars:{}", event.calendar_id)))?;

    if calendar.source.provider != ProviderKind::Local {
        // capability 게이트 — 원격 계정 캘린더는 쓰기 가능 provider만.
        // 실제 push는 drain이 하므로 여기선 계약 해석만 통과한다.
        resolve_event_writer(
            uc.providers,
            calendar.source.account_id,
            |caps: &ProviderCapabilities| caps.create,
        )?;
        // 게이트 통과 후에만 저장소에 쓴다(위 판정 — 거부는 무효 없음).
        uc.events.upsert(&event)?;
        enqueue_op(uc, OutboxOp::EventCreate { event_id: event.id })?;
    } else {
        uc.events.upsert(&event)?;
    }

    // 알림 재계산(§32.1). 실패는 생성 실패로 승격 — 알림이 조용히 빠지면
    // "저장했는데 알림이 없다"는 사용자 관측 버그가 된다.
    notifications::schedule_for_event(uc.queue, &event, &display_window(uc), uc.view_tz)?;

    Ok(event)
}

/// 표시 창(±120일, §10.4) — 알림 스케줄 계산의 기본 창.
pub(crate) fn display_window(uc: &Usecases<'_>) -> domain::TimeRange {
    domain::TimeRange::default_display_window(uc.now)
}
