//! provider 요청 입력 타입 (PRD §9.0.1, §9 — Phase 1).
//!
//! 입력은 domain canonical 타입을 재사용한다 — raw DTO는 이 계약을
//! 통과하지 못한다 (PRD §9.3: UI는 Provider raw DTO를 절대 받지 않고,
//! provider adapter는 정규화를 내부에서 해결한다).

use domain::chrono::{DateTime, FixedOffset};
use domain::{AccountId, Event, Revision};
use serde::{Deserialize, Serialize};

/// 증분 동기화 커서 — Google syncToken/deltaLink, MS deltaLink, CalDAV
/// getctag 등 provider별 토큰의 불투명 래퍼 (PRD §9.0.1, 계약 문서 §4.5
/// 관측: CalDAV는 ctag를 cursor로 쓴다).
///
/// provider 간 커서 재사용은 금지다. 이 타입은 불투명 문자열일 뿐이며
/// 해석은 발급한 provider adapter만 한다.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SyncCursor(pub String);

impl SyncCursor {
    /// trim 후 생성. 빈 문자열(센티널 금지 원칙 — PRD §8.1과 같은 온상)은
    /// `None`으로 거부한다.
    pub fn new(value: impl Into<String>) -> Option<Self> {
        let v = value.into();
        let v = v.trim();
        if v.is_empty() {
            None
        } else {
            Some(Self(v.to_string()))
        }
    }
}

/// 동기화 요청 (PRD §9.0.1 구조 그대로).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncRequest {
    /// 동기화 대상 계정.
    pub account_id: AccountId,
    /// 동기화 창 시작(포함). 부팅·주기 동기화는 표시 창(±120일, PRD §10.4),
    /// 네비게이션 트리거는 뷰포트 ± 근접창.
    pub time_min: DateTime<FixedOffset>,
    /// 동기화 창 끝(제외).
    pub time_max: DateTime<FixedOffset>,
    /// 증분 cursor(syncToken/deltaLink). `None`이면 창 전체 동기화.
    pub cursor: Option<SyncCursor>,
    /// 창 밖 로컬 데이터 trim 여부 (PRD §10.4 보존 정책).
    pub trim_window: bool,
}

/// [`crate::provider::EventReader::sync`]의 한 페이지 결과.
///
/// 이벤트는 이미 provider adapter가 §9.3 정규화(Remote DTO parsing,
/// timezone 변환, recurrence parsing, color/attendee/reminder
/// normalization, revision 추출)를 끝낸 canonical [`Event`]다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncPage {
    /// 정규화를 마친 canonical 이벤트 목록.
    pub events: Vec<Event>,
    /// 다음 증분 동기화에 쓸 cursor. `None`이면 provider가 증분을
    /// 지원하지 않거나 더 이상 페이지가 없다는 뜻이다 — 두 경우 모두
    /// 다음 동기화는 창 전체로 폴백한다.
    pub next_cursor: Option<SyncCursor>,
}

/// 이벤트 생성 입력 (PRD §9 `EventWriter::create_event`).
///
/// `event.source.remote_id`는 로컬 드래프트라 `None`이어야 한다
/// (PRD §8.1: 빈 문자열 센티널 금지). adapter가 원격 생성에 성공하면
/// remote_id와 revision을 채운 [`Event`]를 반환한다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateEvent {
    pub event: Event,
}

/// 이벤트 수정 입력 (PRD §9 `EventWriter::update_event`).
///
/// `event.revision`은 조건부 쓰기 사전조건이다 — CalDAV If-Match(412 충돌
/// 관측, 계약 문서 §4.5), MS changeKey, Google ETag (PRD §8.2). 충돌은
/// adapter가 [`crate::error::ProviderError`]로 정규화하고
/// `AppError::Conflict` 매핑은 application이 한다 (PRD §27).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateEvent {
    pub event: Event,
}

/// 이벤트 삭제 입력 (PRD §9 `EventWriter::delete_event`).
///
/// 계약 문서 §4.5 관측: CalDAV 삭제는 404를 멱등 성공으로 허용한다
/// (caldav.js:544) — adapter는 이 경우 `Ok(())`를 반환한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteEvent {
    /// 삭제 대상의 출처 — provider·account_id·remote_id (PRD §8.1).
    pub source: domain::SourceRef,
    /// 사전조건 개정 정보. `Some`이면 adapter가 조건부 삭제(If-Match 등)를
    /// 시도한다.
    pub revision: Option<Revision>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_request() -> SyncRequest {
        let offset = FixedOffset::east_opt(9 * 3600).expect("KST offset");
        let start = DateTime::from_timestamp(1_770_000_000, 0)
            .expect("timestamp")
            .with_timezone(&offset);
        SyncRequest {
            account_id: AccountId::generate(),
            time_min: start,
            time_max: start + domain::chrono::Duration::days(240),
            cursor: Some(SyncCursor::new("sync-token-1").expect("non-empty")),
            trim_window: true,
        }
    }

    #[test]
    fn sync_request_roundtrips_through_json() {
        let req = sample_request();
        let json = serde_json::to_string(&req).expect("serialize");
        let back: SyncRequest = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(req, back);
    }

    #[test]
    fn sync_request_without_cursor_serializes_cursor_as_null() {
        let req = SyncRequest {
            cursor: None,
            ..sample_request()
        };
        let json = serde_json::to_string(&req).expect("serialize");
        assert!(json.contains("\"cursor\":null"), "cursor 필드 직렬화: {json}");
        let back: SyncRequest = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.cursor, None);
    }

    #[test]
    fn empty_cursor_is_rejected() {
        // 빈 문자열 센티널 금지 (PRD §8.1 계열 원칙).
        assert!(SyncCursor::new("").is_none());
        assert!(SyncCursor::new("   ").is_none());
        assert!(SyncCursor::new(" ctag-42 ").is_some());
    }
}
