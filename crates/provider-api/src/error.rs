//! provider 오류 계약 (PRD §9, §27 — Phase 1).
//!
//! [`ProviderError`]는 provider-api가 소유하는 port 수준 오류이다. provider
//! adapter는 SDK/HTTP 원시 오류를 이 enum의 variant로 **정규화하는 것까지만**
//! 담당하고, `AppError`로의 매핑은 application의 변환 계층이 한다 (PRD §27 —
//! adapter가 AppError를 만들면 의존성 방향 위반이다).
//!
//! variant 설계의 원재료는 `docs/phase0/provider-api-contracts.md`의 6종
//! provider 오류 관측이다 (§0.1 네트워크 승격, §0.2 빈 응답 승격, §2.5
//! NEED_RECONSENT 규약, §4.5 CalDAV 401/412, §0.3 매핑 총괄).

use domain::AccountId;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// provider port의 표준 결과 별칭 (PRD §9).
pub type ProviderResult<T> = Result<T, ProviderError>;

/// provider가 상위(application)로 올릴 수 있는 유일한 오류 타입.
///
/// ## 정규화 계약 (계약 문서 관측 기반)
///
/// - **네트워크 단절은 승격이다** (§0.1): `ENOTFOUND`/`ETIMEDOUT`/`fetch
///   failed` 등 네트워크 계층 오류는 [`ProviderError::NetworkUnavailable`]로
///   승격해 조회 전체를 실패시킨다. 캘린더별·소스별 실패(403 등)만
///   스킵 대상이다. 단절을 빈 `Vec` 정상 응답처럼 반환하면 범위 병합이
///   일정을 지우고 그 상태가 캐시에 재저장되어 오염된다(레거시 실측 사고).
/// - **빈 응답도 승격이다** (§0.2): 계정별 실패를 조용히 스킵한 결과
///   "목록 0건"이 되면 ①전 계정이 재동의 필요면
///   [`ProviderError::ReconsentRequired`] 승격, ②그 외 모아둔 오류가
///   있으면 그 오류를 승격한다. "빈 목록 = 성공" 해석 금지 — 레거시에서
///   invalid_grant로 실제 발생한 "할 일이 없습니다" 오판 사고의 재발 방지.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderError {
    /// 인증이 필요하거나 자격증명이 만료됐다.
    ///
    /// 계약 문서 §4.5: CalDAV 401("앱 비밀번호 만료?") 관측. Google은
    /// refresh_token 자동 갱신이 있으나 토큰 폐기 시 401이 올라온다(§1.5).
    /// 사용자 안내는 "계정 다시 연결" — [`ProviderError::ReconsentRequired`]와
    /// 배너를 공유한다.
    AuthenticationRequired,

    /// 리소스 접근 권한이 없다.
    ///
    /// 계약 문서 §0.3: 캘린더별 403(Google 공유 캘린더 읽기 권한 상실,
    /// MS 그룹 스코프)은 해당 캘린더만 스킵하고 조회를 계속하는
    /// **degrade 대상**이다. 이 variant는 스킵할 수 없는 단위(계정 전체,
    /// 쓰기 요청)의 403에 쓴다.
    PermissionDenied,

    /// scope 부족 또는 토큰 사망 — 계정 재연결이 필요하다 (PRD §9.0.2).
    ///
    /// 계약 문서 §2.5 NEED_RECONSENT 규약: 403 insufficient scope
    /// (isScopeErr)과 invalid_grant·토큰 폐기(isAuthErr)를 **하나의
    /// variant로 정규화**한다 — 사용자가 할 일은 같기 때문이다(레거시
    /// main.js:424가 둘 다 `NEED_RECONSENT`로 정규화한 것 준거). 일반
    /// 오류로 흘리면 "빈 목록 = 성공" 사고가 재현된다.
    ReconsentRequired {
        /// 다시 연결할 계정.
        account_id: AccountId,
    },

    /// 요청 한도 초과 — 재시도 대기가 필요하다.
    ///
    /// 계약 문서 §0.3: Notion 429는 `Retry-After` 헤더 초 단위 준수 관측.
    /// 레거시는 Google/MS에 명시 429 처리가 없었으나(예방적 동시조회 상한 6
    /// — ms-graph.js:276) 일반화된 재시도·백오프는 PRD 요구다(§19.3).
    RateLimited {
        /// 서버가 제시한 재시도 대기 시간. 헤더가 없으면 `None`.
        retry_after: Option<Duration>,
    },

    /// 네트워크 계층 단절 (§0.1 승격 규칙의 승격형).
    ///
    /// 원시 오류 체인(`cause` 포함)을 정규식 판정해 이 variant로
    /// 통합한다. 반드시 전체 조회 실패로 이어져야 하며, adapter는 빈
    /// 컬렉션을 정상 반환해 이 오류를 삼키지 않는다.
    NetworkUnavailable,

    /// 원격 응답을 canonical 모델로 정규화할 수 없다 (§9.3 역방향 방어).
    ///
    /// 계약 문서 §0.3: 레거시 MS Graph는 JSON 파싱 실패를 빈 객체로
    /// 간주해 계속 갔다(ms-graph.js:236). 신구조는 빈 응답·스키마 불일치를
    /// 조용히 삼키지 않고 이 variant로 승격한다 — §9.3 원칙("UI는 raw DTO를
    /// 받지 않는다")의 오류 쪽 절반이다.
    InvalidRemoteData,

    /// 요청 시간 초과.
    ///
    /// 계약 문서 관측: ICS 15초(§5.5), CalDAV 60초(§4.5), 프록시 연결
    /// 테스트 8초(§0.4). [`crate::http::HttpRequest::timeout`]으로
    /// 요청별 주입도 가능하다.
    Timeout,

    /// provider 자체를 사용할 수 없다 (연결 안 됨·자격증명 부재·미지원).
    ///
    /// 계약 문서 §1.5: `NOT_CONNECTED`(연결된 계정 없음),
    /// `NO_CREDENTIALS`(client 자격증명 없음) 관측의 통합형.
    ProviderUnavailable,
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProviderError::AuthenticationRequired => write!(f, "인증이 필요합니다"),
            ProviderError::PermissionDenied => write!(f, "리소스 접근 권한이 없습니다"),
            ProviderError::ReconsentRequired { account_id } => {
                write!(f, "계정({account_id}) 재연결이 필요합니다")
            }
            ProviderError::RateLimited {
                retry_after: Some(d),
            } => write!(f, "요청 한도 초과 — {d:?} 후 재시도"),
            ProviderError::RateLimited { retry_after: None } => write!(f, "요청 한도 초과"),
            ProviderError::NetworkUnavailable => write!(f, "네트워크에 연결할 수 없습니다"),
            ProviderError::InvalidRemoteData => write!(f, "원격 응답을 해석할 수 없습니다"),
            ProviderError::Timeout => write!(f, "요청 시간이 초과됐습니다"),
            ProviderError::ProviderUnavailable => write!(f, "provider를 사용할 수 없습니다"),
        }
    }
}

impl std::error::Error for ProviderError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_roundtrips_through_json() {
        let e = ProviderError::ReconsentRequired {
            account_id: AccountId::generate(),
        };
        let json = serde_json::to_string(&e).expect("serialize");
        let back: ProviderError = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(e, back);
    }

    #[test]
    fn rate_limited_roundtrips_with_and_without_duration() {
        for e in [
            ProviderError::RateLimited {
                retry_after: Some(Duration::from_secs(30)),
            },
            ProviderError::RateLimited { retry_after: None },
        ] {
            let json = serde_json::to_string(&e).expect("serialize");
            let back: ProviderError = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(e, back);
        }
    }

    #[test]
    fn display_is_user_readable() {
        let msg = ProviderError::NetworkUnavailable.to_string();
        assert!(msg.contains("네트워크"));
    }
}
