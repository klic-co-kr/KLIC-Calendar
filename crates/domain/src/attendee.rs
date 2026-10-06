//! 참석자·응답 상태 (PRD §4.1, §8).

use serde::{Deserialize, Serialize};

/// 초대 응답 상태. Google `responseStatus` / MS Graph
/// `responseStatus.response`(`tentativelyAccepted`→`Tentative` 매핑) /
/// CalDAV `PARTSTAT`를 정규화한 canonical 표현 (계약 문서 §1.4, §3.4, §4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResponseStatus {
    Accepted,
    Declined,
    Tentative,
    NeedsAction,
}

/// 이벤트 참석자.
///
/// 주의 — 회의실·장비 같은 resource 참석자는 provider 정규화 단계에서
/// **제외하고** 이 타입에 넣지 않는다 (레거시 관측: Google `resource:true`
/// 제거 — 계약 문서 §1.4; MS `type === 'resource'` 제거 — §3.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attendee {
    pub email: String,
    pub name: Option<String>,
    pub status: ResponseStatus,
    /// 선택(optional) 참석자 여부 (CalDAV `ROLE=OPT-PARTICIPANT`,
    /// Google/MS `optional` 대응).
    #[serde(default)]
    pub optional: bool,
}

impl Attendee {
    pub fn new(email: impl Into<String>, status: ResponseStatus) -> Self {
        Self {
            email: email.into(),
            name: None,
            status,
            optional: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attendee_carries_email_and_response() {
        let a = Attendee::new("user@example.com", ResponseStatus::Tentative);
        assert_eq!(a.email, "user@example.com");
        assert_eq!(a.status, ResponseStatus::Tentative);
        assert!(!a.optional);
    }

    #[test]
    fn response_status_covers_all_provider_variants() {
        // 4 상태가 전 provider 관측치를 포괄하는지 (컴파일 수준 열거 확인).
        let all = [
            ResponseStatus::Accepted,
            ResponseStatus::Declined,
            ResponseStatus::Tentative,
            ResponseStatus::NeedsAction,
        ];
        assert_eq!(all.len(), 4);
        assert!(all.contains(&ResponseStatus::NeedsAction));
    }
}
