//! Conflict 감지 (PRD §27 `Conflict`, §10.4 "conflict 발생 시 사용자에게
//! 상태를 노출").
//!
//! ## v1 정책 — 감지·표시까지만, 자동해결 없음
//!
//! 배경(계약 문서·provider-microsoft 판정 기록): `ProviderError`에
//! Conflict variant가 없어 조건부 쓰기(If-Match 412)를 port가 정직하게
//! 표현하지 못한다 — provider 계약 확장은 상위 과제로 남아 있다. 따라서
//! v1의 충돌 신호는 **동기화 경로**다:
//!
//! > 원격 이벤트가 도착했는데, 그 이벤트에 아직 전송되지 않은 로컬 변경
//! > (outbox pending op)이 있고 원격 개정이 로컬 개정과 다르다.
//!
//! 이 경우 원격 값을 조용히 받아들이면(원격 우선) 사용자의 미전송 변경이
//! 손실되고, 반대로 덮어쓰기를 거부하면(로컬 우선) 원격 변경이 보이지
//! 않는다 — 어느 쪽이든 자동해결이다. v1은 **양쪽 다 하지 않는다**:
//! 원격 upsert를 보류하고 [`ConflictRecord`](crate::state::ConflictRecord)
//! 로 사용자 노출 상태를 만든다. 해결(어느 쪽을 살릴지)은 사용자 액션으로
//! 이후 명시 경로를 만든다.
//!
//! pending op가 없는 일반 재동기화에서 개정이 달라도 충돌이 아니다 —
//! 원격이 정본을 갱신한 것이므로 원격 값으로 upsert한다(§10.4 병합).

use domain::chrono::{DateTime, FixedOffset};
use domain::Event;

use crate::state::ConflictRecord;

/// 원격 이벤트의 반영 방식.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncomingDecision {
    /// 그대로 upsert한다(충돌 아님 — 원격 정본 갱신 또는 멱등 재수신).
    Upsert,
    /// upsert를 보류하고 충돌로 기록한다(로컬 미전송 변경 보호).
    HoldAsConflict,
}

/// 원격 이벤트의 반영 방식을 판정한다.
///
/// `local`은 같은 원격 항목(remote_id 일치)에 매핑된 로컬 이벤트,
/// `has_pending_local_change`는 그 이벤트에 전송 대기 outbox op가 있는지다.
pub fn decide_incoming(
    local: &Event,
    incoming: &Event,
    has_pending_local_change: bool,
    now: DateTime<FixedOffset>,
) -> (IncomingDecision, Option<ConflictRecord>) {
    if !has_pending_local_change {
        return (IncomingDecision::Upsert, None);
    }
    if local.revision == incoming.revision {
        // 로컬 개정과 원격 개정이 같다 — 진행 중 로컬 변경의 개정이 아직
        // 서버에 반영되지 않았다 해도 원격에 새 정보가 없다. 보류할
        // 이유가 없다(멱등 재수신).
        return (IncomingDecision::Upsert, None);
    }
    let record = ConflictRecord {
        event_id: local.id,
        source: local.source.clone(),
        local_change: "로컬 변경 전송 대기".to_string(),
        remote_revision: Some(incoming.revision.clone()).filter(|r| r.is_versioned()),
        detected_at: now,
    };
    (IncomingDecision::HoldAsConflict, Some(record))
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::chrono::Utc;
    use domain::{AccountId, EventId, EventTime, ProviderKind, Revision, SourceRef};

    /// 충돌 판정 검증용 최소 원격 이벤트.
    fn make_event(remote_id: &str, revision: &str) -> Event {
        let mut event = Event::new(
            EventId::generate(),
            SourceRef::new(
                ProviderKind::GoogleCalendar,
                AccountId::generate(),
                Some(remote_id.to_string()),
            ),
            domain::CalendarId::generate(),
            remote_id.to_string(),
            EventTime::all_day(
                domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
                domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(),
            )
            .unwrap(),
        );
        event.revision = Revision::ETag(revision.to_string());
        event
    }

    #[test]
    fn pending이_없으면_원격을_받아들이고_충돌이_아니다() {
        let local = make_event("e1", "\"v1\"");
        let incoming = make_event("e1", "\"v1\"");
        let (decision, record) = decide_incoming(&local, &incoming, false, Utc::now().fixed_offset());
        assert_eq!(decision, IncomingDecision::Upsert);
        assert!(record.is_none());
    }

    #[test]
    fn pending이_있고_개정이_다르면_보류한다() {
        let local = make_event("e1", "\"v1\"");
        let incoming = make_event("e1", "\"v2\"");

        let (decision, record) = decide_incoming(&local, &incoming, true, Utc::now().fixed_offset());
        assert_eq!(decision, IncomingDecision::HoldAsConflict);
        let record = record.expect("conflict 기록");
        assert_eq!(record.event_id, local.id);
        assert_eq!(record.remote_revision, Some(Revision::ETag("\"v2\"".to_string())));
    }

    #[test]
    fn pending이_있어도_개정이_같으면_멱등_수신이다() {
        let local = make_event("e1", "\"v1\"");
        let incoming = make_event("e1", "\"v1\"");

        let (decision, record) = decide_incoming(&local, &incoming, true, Utc::now().fixed_offset());
        assert_eq!(decision, IncomingDecision::Upsert);
        assert!(record.is_none());
    }
}
