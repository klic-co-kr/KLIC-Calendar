//! 오류 모델 — [`AppError`]는 application이 소유하는 최상위 오류 계약이다
//! (PRD §27). UI가 받는 유일한 오류 타입이며, provider·storage의 원시
//! 오류는 이 계층에서 매핑된다.
//!
//! 변환 규약(PRD §27):
//! - `ProviderError`(provider-api) → `AppError` — adapter가 아니라
//!   application이 매핑한다.
//! - `StorageError`(storage) → `AppError` — ports 경유로 매핑한다.
//! - UI는 variant별 사용자 메시지·재시도 정책을 ViewModel이 갖는다.

use std::time::Duration;

use domain::{AccountId, EventId};
use serde::{Deserialize, Serialize};

use provider_api::ProviderError;
use storage::StorageError;

/// application 공개 결과 별칭.
pub type AppResult<T> = Result<T, AppError>;

/// application이 UI로 올리는 유일한 오류 타입 (PRD §27 variant 전부).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppError {
    // ── provider 계열 (ProviderError에서 변환) ──
    /// 인증이 필요하거나 자격증명이 만료됐다.
    AuthenticationRequired,
    /// scope 부족 — 계정 재연결 배너로 안내한다 (PRD §9.0.2 NEED_RECONSENT
    /// 규약. 빈 목록으로 위장하지 않는다).
    ReconsentRequired {
        /// 다시 연결할 계정.
        account_id: AccountId,
    },
    /// 리소스 접근 권한이 없다.
    PermissionDenied,
    /// 네트워크 계층 단절 — 캐시를 보존하고 전체 실패로 승격한다
    /// (레거시 net-error 규약, 계약 문서 §0.1).
    NetworkUnavailable,
    /// 요청 한도 초과 — 재시도 대기가 필요하다.
    RateLimited {
        /// 서버가 제시한 재시도 대기 시간.
        retry_after: Option<Duration>,
    },
    /// 409/changeKey 충돌 — 사용자 노출 상태다. v1은 감지·표시까지만이며
    /// 자동해결이 없다 (PRD §27, §10.4).
    Conflict {
        /// 충돌한 이벤트.
        event_id: EventId,
    },
    /// provider 자체를 사용할 수 없다(연결 안 됨·자격증명 부재·미등록).
    ProviderUnavailable,
    /// 원격 응답을 canonical 모델로 정규화할 수 없다.
    InvalidRemoteData,
    // ── 입력·탐색 ──
    /// 입력이 계약을 위반했다(빈 제목, 비어 있는 창, 전이 표 밖 값 등).
    InvalidInput(String),
    /// 대상을 찾을 수 없다. 메시지는 "table:id" 형식의 식별 정보다.
    NotFound(String),
    // ── 사용자 취소 ──
    Cancelled,
    // ── 저장소·이관 ──
    /// 저장소 계층 실패(tombstone 위반, settings 버전 충돌, SQLite 오류 포함).
    StorageFailure,
    /// 스키마·데이터 마이그레이션 실패 (PRD §28 — version 기록과 함께).
    MigrationFailure {
        /// 실패한 migration 버전.
        version: u32,
        /// 원인 요약.
        cause: String,
    },
    // ── 플랫폼 ──
    /// overlay 부착·복구가 platform 계층에서 실패했다 (§12–§14).
    OverlayUnavailable,
    /// capability·전이표가 허용하지 않는 동작 (ADR-008).
    UnsupportedOperation,
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AppError::AuthenticationRequired => write!(f, "인증이 필요합니다"),
            AppError::ReconsentRequired { account_id } => {
                write!(f, "계정({account_id}) 재연결이 필요합니다")
            }
            AppError::PermissionDenied => write!(f, "리소스 접근 권한이 없습니다"),
            AppError::NetworkUnavailable => write!(f, "네트워크에 연결할 수 없습니다"),
            AppError::RateLimited { retry_after: Some(d) } => {
                write!(f, "요청 한도 초과 — {d:?} 후 재시도")
            }
            AppError::RateLimited { retry_after: None } => write!(f, "요청 한도 초과"),
            AppError::Conflict { event_id } => {
                write!(f, "원격 변경 충돌 — 사용자 확인이 필요합니다: {event_id}")
            }
            AppError::ProviderUnavailable => write!(f, "provider를 사용할 수 없습니다"),
            AppError::InvalidRemoteData => write!(f, "원격 응답을 해석할 수 없습니다"),
            AppError::InvalidInput(msg) => write!(f, "입력이 올바르지 않습니다: {msg}"),
            AppError::NotFound(what) => write!(f, "찾을 수 없습니다: {what}"),
            AppError::Cancelled => write!(f, "취소되었습니다"),
            AppError::StorageFailure => write!(f, "저장소 작업이 실패했습니다"),
            AppError::MigrationFailure { version, cause } => {
                write!(f, "마이그레이션(v{version}) 실패: {cause}")
            }
            AppError::OverlayUnavailable => write!(f, "오버레이를 사용할 수 없습니다"),
            AppError::UnsupportedOperation => write!(f, "지원하지 않는 동작입니다"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<ProviderError> for AppError {
    /// provider port 오류 → UI 오류 매핑 (PRD §27 — application이 매핑한다).
    ///
    /// 판정 기록: `ProviderError::Timeout`은 §27에 대응 variant가 없어
    /// 같은 전송 계층 가변 실패인 [`AppError::NetworkUnavailable`]로
    /// 흡수한다. 재시도 정책이 동일(백오프 후 재시도)하기 때문이다.
    fn from(e: ProviderError) -> Self {
        match e {
            ProviderError::AuthenticationRequired => AppError::AuthenticationRequired,
            ProviderError::PermissionDenied => AppError::PermissionDenied,
            ProviderError::ReconsentRequired { account_id } => {
                AppError::ReconsentRequired { account_id }
            }
            ProviderError::RateLimited { retry_after } => AppError::RateLimited { retry_after },
            ProviderError::NetworkUnavailable | ProviderError::Timeout => {
                AppError::NetworkUnavailable
            }
            ProviderError::InvalidRemoteData => AppError::InvalidRemoteData,
            ProviderError::ProviderUnavailable => AppError::ProviderUnavailable,
        }
    }
}

impl From<StorageError> for AppError {
    /// storage 오류 → UI 오류 매핑 (PRD §27).
    ///
    /// 판정 기록: §27은 저장소 쪽 단일 variant([`AppError::StorageFailure`])
    /// 만 둔다. `NotFound`만 식별 정보를 살려 [`AppError::NotFound`]로
    /// 올린다 — "없는 대상 편집"은 사용자가 고칠 수 있는 입력 오류다.
    /// `VersionConflict`(settings CAS)와 `Tombstoned`는 동시성·계약 위반
    /// 으로 StorageFailure다 — Conflict{event_id}는 원격 409/changeKey
    /// 전용이라 여기로 흘리지 않는다.
    fn from(e: StorageError) -> Self {
        match e {
            StorageError::NotFound { table, id } => {
                AppError::NotFound(format!("{table}:{id}"))
            }
            _ => AppError::StorageFailure,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_오류는_계약대로_매핑된다() {
        let account_id = AccountId::generate();
        assert_eq!(
            AppError::from(ProviderError::ReconsentRequired { account_id }),
            AppError::ReconsentRequired { account_id }
        );
        assert_eq!(
            AppError::from(ProviderError::Timeout),
            AppError::NetworkUnavailable,
            "Timeout은 NetworkUnavailable로 흡수한다(§27 대응 variant 부재)"
        );
        assert_eq!(
            AppError::from(ProviderError::RateLimited { retry_after: Some(Duration::from_secs(3)) }),
            AppError::RateLimited { retry_after: Some(Duration::from_secs(3)) }
        );
        assert_eq!(
            AppError::from(ProviderError::InvalidRemoteData),
            AppError::InvalidRemoteData
        );
    }

    #[test]
    fn storage_오류는_notfound만_식별을_살린다() {
        assert_eq!(
            AppError::from(StorageError::NotFound { table: "events", id: "e1".into() }),
            AppError::NotFound("events:e1".to_string())
        );
        assert_eq!(
            AppError::from(StorageError::VersionConflict {
                key: "k".into(),
                expected: 1,
                actual: 2,
            }),
            AppError::StorageFailure,
            "settings CAS 충돌은 Conflict(원격 409 전용)로 흘리지 않는다"
        );
    }

    #[test]
    fn 오류는_직렬화_왕복이_된다() {
        let e = AppError::ReconsentRequired { account_id: AccountId::generate() };
        let json = serde_json::to_string(&e).expect("serialize");
        let back: AppError = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(e, back);
    }
}
