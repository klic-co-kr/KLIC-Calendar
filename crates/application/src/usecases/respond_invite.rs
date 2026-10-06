//! RespondInvite 유스케이스 (PRD §9.1 `respond_invite`, §17.1 Phase 5
//! attendee response, §24 usecases/tasks.rs 계열).
//!
//! ## port 슬롯 부재 판정 기록
//!
//! provider-api의 `EventWriter`에는 RSVP 전용 메서드가 없다(§9 — 읽기/
//! 쓰기 분리까지만). provider-microsoft도 RSVP를 구체 타입 메서드로
//! 밀어둔 바 있다("port 승격은 상위 조정 과제"). v1 application은
//! RSVP를 **참석자 상태 변경 + 이벤트 수정 push**로 수행한다:
//! Google/MS 모두 이벤트 패치로 자기 응답 상태를 반영할 수 있고, CalDAV
//! PARTSTAT/iTIP 승격이 필요해지면 drain의 push 경계가 확장 지점이
//! 된다. 그래서 이 유스케이스의 게이트는 `respond_invite` capability,
//! 실행은 `event.update` outbox op다.

use domain::{Attendee, EventId, ResponseStatus};

use crate::error::{AppError, AppResult};
use crate::usecases::update_event::{update_event, UpdateEventInput};
use crate::usecases::Usecases;

/// 초대 응답 (§9.1 — 수락·거절·미정).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum InviteResponse {
    Accepted,
    Declined,
    Tentative,
}

impl From<InviteResponse> for ResponseStatus {
    fn from(r: InviteResponse) -> Self {
        match r {
            InviteResponse::Accepted => ResponseStatus::Accepted,
            InviteResponse::Declined => ResponseStatus::Declined,
            InviteResponse::Tentative => ResponseStatus::Tentative,
        }
    }
}

/// 초대 응답 입력.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RespondInviteInput {
    pub event_id: EventId,
    /// 응답할 참석자 이메일(대소문자 무시 비교).
    pub attendee_email: String,
    pub response: InviteResponse,
}

/// 초대에 응답한다 — 참석자 상태를 바꾸고 원격 반영을 outbox에 기록한다.
pub fn respond_invite(uc: &Usecases<'_>, input: RespondInviteInput) -> AppResult<()> {
    let existing = uc
        .events
        .get(input.event_id)?
        .ok_or_else(|| AppError::NotFound(format!("events:{}", input.event_id)))?;

    // 초대 응답은 원격 초대에 대한 행위다 — 로컬 전용 이벤트엔 무의미하다.
    if existing.source.remote_id.is_none() {
        return Err(AppError::InvalidInput("원격 초대가 아닌 이벤트다".to_string()));
    }

    // capability 게이트 — respond_invite 선언 provider만 (ADR-008).
    {
        let instance = uc
            .providers
            .instance_for_account(existing.source.account_id)?
            .ok_or(AppError::ProviderUnavailable)?;
        if !instance.reader.capabilities().respond_invite {
            return Err(AppError::UnsupportedOperation);
        }
    }

    let email = input.attendee_email.trim().to_ascii_lowercase();
    if email.is_empty() {
        return Err(AppError::InvalidInput("참석자 이메일이 비어 있다".to_string()));
    }
    let mut event = existing;
    let attendee = event
        .attendees
        .iter_mut()
        .find(|a: &&mut Attendee| a.email.to_ascii_lowercase() == email)
        .ok_or_else(|| AppError::NotFound(format!("attendees:{email}")))?;
    attendee.status = input.response.into();

    update_event(uc, UpdateEventInput { event })?;
    // update_event가 이미 EventUpdate op을 적립한다 — 이 유스케이스는
    // 추가 op을 만들지 않는다(중복 억제와도 일치).
    Ok(())
}
