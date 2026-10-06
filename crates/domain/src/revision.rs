//! 원본 개정(revision) 추상화 (PRD §8.2).
//!
//! Google ETag, Microsoft changeKey, CalDAV ETag, ICS(없음) 등 provider별
//! 개정 토큰을 하나의 enum으로 추상화한다. `Option::None`이 아님 —
//! "개정 정보가 없는 원본"도 하나의 상태(`Unversioned`)로 표현한다.

use serde::{Deserialize, Serialize};

/// provider 개정 토큰 (PRD §8.2).
///
/// - `ETag` — Google Calendar 이벤트 `etag`, CalDAV `getetag`
///   (계약 문서 §0.5 참조. CalDAV 캘린더 `getctag`는 Revision이 아니라
///   SyncCursor로 분류한다).
/// - `ChangeKey` — Microsoft Graph `changeKey`.
/// - `Sequence` — iCalendar `SEQUENCE` 정수.
/// - `Opaque` — provider 고유 불투명 토큰 (Google Tasks `updated`,
///   Notion `last_edited_time`).
/// - `Unversioned` — 개정 정보가 없는 원본(ICS feed 등). 구버전 명칭
///   `None`은 `Option::None`과 혼동되어 개명했다 (PRD §8.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Revision {
    ETag(String),
    ChangeKey(String),
    Sequence(u64),
    Opaque(String),
    Unversioned,
}

impl Revision {
    /// 개정 정보가 존재하는가 (동기화 충돌 판정에 사용 가능한가).
    pub fn is_versioned(&self) -> bool {
        !matches!(self, Revision::Unversioned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unversioned_is_not_none_but_a_state() {
        // PRD §8.2: 개정 없음은 None이 아니라 Unversioned 상태다.
        let r = Revision::Unversioned;
        assert!(!r.is_versioned());
        assert_ne!(r, Revision::Opaque("x".to_string()));
    }

    #[test]
    fn provider_tokens_map_to_distinct_variants() {
        // 계약 문서 §0.5 매핑 표 준거.
        assert!(Revision::ETag("\"etag33\"".to_string()).is_versioned());
        assert!(Revision::ChangeKey("key==".to_string()).is_versioned());
        assert!(Revision::Sequence(2).is_versioned());
        assert!(Revision::Opaque("2026-09-07T00:00:00Z".to_string()).is_versioned());
    }
}
