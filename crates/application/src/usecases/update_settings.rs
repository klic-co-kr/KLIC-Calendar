//! UpdateSettings 유스케이스 (PRD §10.3 `settings`, §11.1 Persisted
//! preferences, §24 ports/settings_repository.rs).
//!
//! versioned CAS(낙관적 동시성 제어)를 기본 경로로 노출한다 — 다중
//! writer(UI 설정 vs sync·overlay 상태)가 서로를 조용히 덮어쓰지 않게
//! 하는 storage 계약(`set_if_version`)의 유스케이스 버전이다.
//! `expected_version`이 `None`이면 무조건 쓴다(마지막 쓰기 승리).

use serde_json::Value;

use crate::error::{AppError, AppResult};
use crate::usecases::Usecases;

/// 설정 갱신 입력.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UpdateSettingsInput {
    /// 설정 키 — 스키마(29키 whitelist 등)는 app ViewModel이 소유한다.
    pub key: String,
    pub value: Value,
    /// 기대 버전 — `Some`이면 CAS 쓰기다. 불일치면 오류(현재 버전은
    /// 저장소 오류에 기록되어 StorageFailure로 번역된다).
    pub expected_version: Option<i64>,
}

/// 설정을 갱신하고 새 버전을 반환한다.
pub fn update_settings(uc: &Usecases<'_>, input: UpdateSettingsInput) -> AppResult<i64> {
    if input.key.trim().is_empty() {
        return Err(AppError::InvalidInput("설정 키가 비어 있다".to_string()));
    }
    match input.expected_version {
        // CAS — 버전 불일치(VersionConflict)는 StorageFailure로, 대상
        // 부재(NotFound)는 식별 정보를 살려 NotFound로 번역된다(§27).
        Some(expected) => uc.settings.set_if_version(&input.key, expected, &input.value),
        None => Ok(uc.settings.set(&input.key, &input.value)?),
    }
}

/// 설정을 읽는다 — UI hydrate 경로(§2.6 레거시 부팅 hydrate 계승).
pub fn read_setting(uc: &Usecases<'_>, key: &str) -> AppResult<Option<Value>> {
    if key.trim().is_empty() {
        return Err(AppError::InvalidInput("설정 키가 비어 있다".to_string()));
    }
    uc.settings.get(key)
}
