//! Settings port — versioned application 설정의 읽기/쓰기 경계
//! (PRD §10.3 `settings`, §11.1 Persisted preferences).
//!
//! versioned 의미: 쓰기마다 version이 1씩 증가하고 [`SettingsStore::
//! set_if_version`]이 기대 버전과 다르면 거부한다 — application 계층의
//! 다중 writer(UI 설정 vs sync·overlay 상태)가 서로를 조용히 덮어쓰지
//! 않게 하는 낙관적 동시성 제어(storage settings_repository 계약).
//! 값은 `serde_json::Value`로 스키마 없는 키-값이다 — 스키마(29키
//! whitelist 등)는 ViewModel·app이 소유한다.

use std::sync::Arc;

use serde_json::Value;
use storage::Store;

use crate::error::AppResult;

/// 설정 읽기/쓰기 경계.
pub trait SettingsStore: Send + Sync {
    /// 설정 조회. 없으면 `None`.
    fn get(&self, key: &str) -> AppResult<Option<Value>>;

    /// 설정 쓰기 — 새 버전을 반환한다(새 키는 1에서 시작).
    fn set(&self, key: &str, value: &Value) -> AppResult<i64>;

    /// CAS 쓰기 — 현재 version이 `expected`일 때만 쓴다. 불일치면
    /// 오류(실제 버전은 storage 오류에 기록된다).
    fn set_if_version(&self, key: &str, expected: i64, value: &Value) -> AppResult<i64>;
}

/// storage `Store` 기반 기본 구현.
pub struct StoreSettings {
    store: Arc<Store>,
}

impl StoreSettings {
    /// `Store`를 주입받아 만든다.
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl SettingsStore for StoreSettings {
    fn get(&self, key: &str) -> AppResult<Option<Value>> {
        Ok(storage::settings_repository::get_raw(&self.store, key)?)
    }

    fn set(&self, key: &str, value: &Value) -> AppResult<i64> {
        Ok(storage::settings_repository::set(&self.store, key, value)?)
    }

    fn set_if_version(&self, key: &str, expected: i64, value: &Value) -> AppResult<i64> {
        Ok(storage::settings_repository::set_if_version(
            &self.store, key, expected, value,
        )?)
    }
}
