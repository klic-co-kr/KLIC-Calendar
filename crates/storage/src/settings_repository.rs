//! Settings repository — versioned application settings (PRD §10.3).
//!
//! versioned의 의미: 쓰기마다 version이 1씩 증가하고, [`set_if_version`]이
//! 기대 버전과 다르면 [`StorageError::VersionConflict`]로 거부한다 —
//! application 계층의 다중 writer(UI 설정 vs sync)가 서로를 조용히 덮어쓰지
//! 않게 하는 낙관적 동시성 제어다. 값은 JSON이지만 이 테이블의 정본은
//! "key → 값"의 인덱싱 가능한 행이라는 점에서 blob 저장이 아니다(§29 —
//! 값 하나가 앱 전체 상태를 대표하는 blob과 다르다).

use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use rusqlite::{params, OptionalExtension};

use crate::calendar_repository::now_iso;
use crate::db::Store;
use crate::error::{StorageError, StorageResult};

/// 설정 값 행.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingEntry<T> {
    pub key: String,
    pub value: T,
    pub version: i64,
}

/// 설정을 읽는다. 없으면 `None`. (serde 변환은 rusqlite 클로저 밖에서 —
/// rusqlite 오류로의 From 변환이 없어 클로저 안 `?`가 불가능하다.)
pub fn get<T: DeserializeOwned>(store: &Store, key: &str) -> StorageResult<Option<SettingEntry<T>>> {
    let conn = store.reader()?;
    let row: Option<(String, i64)> = conn
        .query_row(
            "SELECT value_json, version FROM settings WHERE key = ?1",
            params![key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(raw, version)| {
        Ok(SettingEntry {
            key: key.to_string(),
            value: serde_json::from_str(&raw)?,
            version,
        })
    })
    .transpose()
}

/// 값을 쓴다(있으면 version + 1). 새 키의 version은 1에서 시작한다.
pub fn set<T: Serialize>(store: &Store, key: &str, value: &T) -> StorageResult<i64> {
    store.write(|conn| {
        let json = serde_json::to_string(value)?;
        let n = conn.execute(
            "UPDATE settings SET value_json = ?2, version = version + 1, updated_at = ?3 \
             WHERE key = ?1",
            params![key, json, now_iso()],
        )?;
        if n == 0 {
            conn.execute(
                "INSERT INTO settings (key, value_json, version, updated_at) VALUES (?1, ?2, 1, ?3)",
                params![key, json, now_iso()],
            )?;
        }
        let version: i64 =
            conn.query_row("SELECT version FROM settings WHERE key = ?1", params![key], |r| {
                r.get(0)
            })?;
        Ok(version)
    })
}

/// CAS 쓰기 — 현재 version이 `expected`일 때만 쓴다. 불일치면
/// [`StorageError::VersionConflict`]에 실제 버전을 담아 반환한다.
pub fn set_if_version<T: Serialize>(
    store: &Store,
    key: &str,
    expected: i64,
    value: &T,
) -> StorageResult<i64> {
    store.write(|conn| {
        let json = serde_json::to_string(value)?;
        let n = conn.execute(
            "UPDATE settings SET value_json = ?2, version = version + 1, updated_at = ?3 \
             WHERE key = ?1 AND version = ?4",
            params![key, json, now_iso(), expected],
        )?;
        if n == 0 {
            let actual: Option<i64> = conn
                .query_row(
                    "SELECT version FROM settings WHERE key = ?1",
                    params![key],
                    |r| r.get(0),
                )
                .optional()?;
            return Err(match actual {
                None => StorageError::NotFound { table: "settings", id: key.to_string() },
                Some(actual) => StorageError::VersionConflict {
                    key: key.to_string(),
                    expected,
                    actual,
                },
            });
        }
        let version: i64 =
            conn.query_row("SELECT version FROM settings WHERE key = ?1", params![key], |r| {
                r.get(0)
            })?;
        Ok(version)
    })
}

/// 원시 JSON 값 접근 — application이 스키마 없는 설정을 읽을 때.
pub fn get_raw(store: &Store, key: &str) -> StorageResult<Option<Value>> {
    get::<Value>(store, key).map(|o| o.map(|e| e.value))
}
