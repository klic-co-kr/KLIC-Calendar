//! 이벤트·할 일의 출처 표현 (PRD §8.1).

use crate::id::AccountId;
use serde::{Deserialize, Serialize};

/// 이 항목을 소유한 provider 종류 (PRD §9.2 v1 컷오프 + 후속).
///
/// - `Local`은 provider에 연결되지 않은 단말 고유 데이터(로컬 캘린더·로컬 할 일)를
///   나타낸다 (PRD §8.1, §9.0.2 — provider 연결 없이도 할 일 생성·완료가 동작).
/// - CalDAV는 v1.x, Notion은 v2+ 예약 (PRD §9.2) — 열거형에 미리 포함해
///   스키마 파괴를 방지한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderKind {
    Local,
    /// 읽기 전용 ICS 구독 feed — v1 첫 contract provider.
    Ics,
    GoogleCalendar,
    GoogleTasks,
    MicrosoftGraph,
    CalDav,
    Notion,
}

impl ProviderKind {
    /// 사람이 읽는 식별자 (저장·로그용).
    pub fn as_str(&self) -> &'static str {
        match self {
            ProviderKind::Local => "local",
            ProviderKind::Ics => "ics",
            ProviderKind::GoogleCalendar => "google-calendar",
            ProviderKind::GoogleTasks => "google-tasks",
            ProviderKind::MicrosoftGraph => "microsoft-graph",
            ProviderKind::CalDav => "caldav",
            ProviderKind::Notion => "notion",
        }
    }
}

impl std::fmt::Display for ProviderKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// canonical 항목이 어느 provider·계정·원격 자원에서 왔는지 (PRD §8.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRef {
    pub provider: ProviderKind,
    pub account_id: AccountId,
    /// `None` = 로컬 전용(아직 어느 provider에도 없는 이벤트).
    ///
    /// 빈 문자열 센티널은 쓰지 않는다 — DB UNIQUE 제약·매핑 버그의 온상이
    /// 되기 때문이다 (PRD §8.1). 생성자 [`SourceRef::new`]가 빈 문자열을
    /// 거부한다.
    pub remote_id: Option<String>,
}

impl SourceRef {
    /// 빈 remote_id를 `None`으로 정규화하며 생성한다.
    /// trim 결과가 빈 문자열이면 `None`으로 취급한다(센티널 금지, §8.1).
    pub fn new(
        provider: ProviderKind,
        account_id: AccountId,
        remote_id: Option<String>,
    ) -> Self {
        Self {
            provider,
            account_id,
            remote_id: remote_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        }
    }

    /// 로컬 계정 전용 `SourceRef` (PRD §8.1 — `ProviderKind::Local` + 로컬 AccountId).
    pub fn local(account_id: AccountId) -> Self {
        Self {
            provider: ProviderKind::Local,
            account_id,
            remote_id: None,
        }
    }

    /// 아직 어느 provider에도 존재하지 않는(로컬에서 생성된) 항목인가.
    pub fn is_local_only(&self) -> bool {
        self.remote_id.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_remote_id_is_normalized_to_none() {
        // 빈 문자열 센티널 금지 (PRD §8.1).
        let s = SourceRef::new(
            ProviderKind::GoogleCalendar,
            AccountId::generate(),
            Some("   ".to_string()),
        );
        assert_eq!(s.remote_id, None);
        assert!(s.is_local_only());
    }

    #[test]
    fn local_source_has_no_remote_id() {
        let s = SourceRef::local(AccountId::generate());
        assert_eq!(s.provider, ProviderKind::Local);
        assert_eq!(s.remote_id, None);
        assert!(s.is_local_only());
    }

    #[test]
    fn remote_id_is_trimmed_but_preserved() {
        let s = SourceRef::new(
            ProviderKind::Ics,
            AccountId::generate(),
            Some("  abc@server  ".to_string()),
        );
        assert_eq!(s.remote_id.as_deref(), Some("abc@server"));
        assert!(!s.is_local_only());
    }
}
