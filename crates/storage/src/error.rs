//! storage 오류 모델 — 이 crate의 유일한 오류 타입.
//!
//! rusqlite·serde_json 오류를 감싸고, storage 계약 위반(tombstone 부활 시도,
//! 버전 충돌)은 도메인 의미 오류로 노출한다. application 계층이 이 타입을
//! 받아 상위 오류 모델로 번역한다 (PRD §27).

use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("sqlite 오류: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("json 직렬화 오류: {0}")]
    Json(#[from] serde_json::Error),

    #[error("도메인 데이터 위반: {0}")]
    Domain(String),

    /// 삭제 확정된(tombstone) 이벤트를 동기화 데이터로 다시 쓰려 했다.
    /// 부활은 application이 명시적 복원 경로(`restore_event`)를 통해서만
    /// 가능하다 (PRD §10.3 `event_tombstones` — 재동기화 시 삭제 이벤트
    /// 부활 방지).
    #[error("삭제 확정된 이벤트는 upsert할 수 없다: {event_id}")]
    Tombstoned { event_id: String },

    /// settings CAS 실패 — versioned settings(§10.3)의 낙관적 동시성 제어.
    #[error("settings 버전 충돌: key={key}, expected={expected}, actual={actual}")]
    VersionConflict {
        key: String,
        expected: i64,
        actual: i64,
    },

    #[error("행을 찾을 수 없다: table={table}, id={id}")]
    NotFound { table: &'static str, id: String },

    #[error("열거형 문자열이 유효하지 않다: {ty}={value}")]
    InvalidEnum { ty: &'static str, value: String },
}

/// storage 공개 결과 별칭.
pub type StorageResult<T> = Result<T, StorageError>;
