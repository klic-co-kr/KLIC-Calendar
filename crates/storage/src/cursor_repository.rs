//! Sync cursor repository (PRD §10.3 `sync_cursors`, §10.4).
//!
//! cursor는 계정(+캘린더) 스코프별 토큰이다. §10.4 "cursor invalidation 시
//! full resync fallback" — [`clear`]이 그 fallback의 storage 단이다.

use domain::AccountId;
use rusqlite::{params, Connection, OptionalExtension};

use crate::calendar_repository::now_iso;
use crate::db::Store;
use crate::encoding::{id_from_string, id_to_string};
use crate::error::{StorageError, StorageResult};

/// cursor 스코프 — 계정 전체는 `calendar_id: None`(DB에는 '' 센티넬로 저장,
/// 복합 PK의 NULL 불가 제약 해소용이며 데이터 값이 아니다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorScope {
    pub account_id: AccountId,
    pub calendar_id: Option<domain::CalendarId>,
}

impl CursorScope {
    fn calendar_key(calendar_id: &Option<domain::CalendarId>) -> StorageResult<String> {
        match calendar_id {
            None => Ok(String::new()),
            Some(id) => id_to_string(id),
        }
    }
}

pub fn get(store: &Store, scope: &CursorScope, kind: &str) -> StorageResult<Option<String>> {
    let conn = store.reader()?;
    let mut stmt = conn.prepare(
        "SELECT value FROM sync_cursors WHERE account_id = ?1 AND calendar_id = ?2 \
         AND cursor_kind = ?3",
    )?;
    stmt.query_row(
        params![id_to_string(&scope.account_id)?, CursorScope::calendar_key(&scope.calendar_id)?, kind],
        |r| r.get(0),
    )
    .optional()
    .map_err(StorageError::from)
}

/// cursor 기록(upsert, 멱등).
pub fn set(store: &Store, scope: &CursorScope, kind: &str, value: &str) -> StorageResult<()> {
    store.write(|conn| {
        conn.execute(
            "INSERT INTO sync_cursors (account_id, calendar_id, cursor_kind, value, updated_at) \
             VALUES (?1,?2,?3,?4,?5) \
             ON CONFLICT(account_id, calendar_id, cursor_kind) DO UPDATE SET \
                value=excluded.value, updated_at=excluded.updated_at",
            params![
                id_to_string(&scope.account_id)?,
                CursorScope::calendar_key(&scope.calendar_id)?,
                kind,
                value,
                now_iso()
            ],
        )?;
        Ok(())
    })
}

/// cursor 무효화 — §10.4 full resync fallback의 전제. 스코프의 cursor를 지운다
/// (kind 미지정 시 전부).
pub fn clear(store: &Store, scope: &CursorScope, kind: Option<&str>) -> StorageResult<usize> {
    store.write(|conn| {
        match kind {
            Some(kind) => conn.execute(
                "DELETE FROM sync_cursors WHERE account_id = ?1 AND calendar_id = ?2 \
                 AND cursor_kind = ?3",
                params![
                    id_to_string(&scope.account_id)?,
                    CursorScope::calendar_key(&scope.calendar_id)?,
                    kind
                ],
            ),
            None => conn.execute(
                "DELETE FROM sync_cursors WHERE account_id = ?1 AND calendar_id = ?2",
                params![id_to_string(&scope.account_id)?, CursorScope::calendar_key(&scope.calendar_id)?],
            ),
        }
        .map_err(crate::error::StorageError::from)
    })
}

/// 계정 소속 cursor 전체 스코프 조회(§28 데이터 인벤토리 검증용).
#[allow(dead_code)]
pub fn scopes_of(conn: &Connection, account_id: AccountId) -> StorageResult<Vec<(Option<domain::CalendarId>, String)>> {
    let mut stmt = conn
        .prepare("SELECT calendar_id, cursor_kind FROM sync_cursors WHERE account_id = ?1")?;
    let rows = stmt.query_map(params![id_to_string(&account_id)?], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (cal, kind) = row?;
        out.push((
            if cal.is_empty() { None } else { Some(id_from_string::<domain::CalendarId>(&cal)?) },
            kind,
        ));
    }
    Ok(out)
}
