//! 카테고리 저장소 (v9 `categories` — 계획 2026-10-04).
//!
//! **배정 전용 경로 계약**: `events.category_id`는 이벤트 upsert의
//! DO UPDATE SET에 없다(동기화 보존). 따라서 배정·해제는 이 모듈의
//! [`assign`]이 유일한 쓰기 경로다. 카테고리는 로컬 전용 주석 — 원격
//! 전파가 없으므로 삭제 시 배정(events.category_id)을 같은 트랜잭션에서
//! 해제해 매달린 참조를 남기지 않는다.

use domain::{Category, CategoryId, EventId};
use rusqlite::{params, Connection, OptionalExtension};

use crate::calendar_repository::now_iso;
use crate::db::Store;
use crate::encoding::{id_from_string, id_to_string, row_err};
use crate::error::StorageResult;

/// SELECT 열 순서(id, name, icon, color)에 따라 행을 Category로 매핑한다.
/// ID 왕복은 이벤트와 같은 serde 계약(`id_from_string`)을 쓴다 — 컬럼에는
/// JSON 문자열로 저장된다.
fn row_to_category(row: &rusqlite::Row<'_>) -> rusqlite::Result<Category> {
    Ok(Category {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        name: row.get(1)?,
        icon: row.get(2)?,
        color: row.get(3)?,
    })
}

pub fn list(store: &Store) -> StorageResult<Vec<Category>> {
    let conn = store.reader()?;
    list_in(&conn)
}

pub fn list_in(conn: &Connection) -> StorageResult<Vec<Category>> {
    let mut stmt =
        conn.prepare("SELECT id, name, icon, color FROM categories ORDER BY created_at, id")?;
    let rows = stmt.query_map([], row_to_category)?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn get(store: &Store, id: CategoryId) -> StorageResult<Option<Category>> {
    let conn = store.reader()?;
    let id_s = id_to_string(&id)?;
    let mut stmt = conn.prepare("SELECT id, name, icon, color FROM categories WHERE id = ?1")?;
    stmt.query_row(params![id_s], row_to_category)
        .optional()
        .map_err(crate::error::StorageError::from)
}

pub fn insert(store: &Store, c: &Category) -> StorageResult<()> {
    let now = now_iso();
    store.write(|conn| {
        conn.execute(
            "INSERT INTO categories (id, name, icon, color, created_at, updated_at) \
             VALUES (?1,?2,?3,?4,?5,?5)",
            params![id_to_string(&c.id)?, c.name, c.icon, c.color, now],
        )?;
        Ok(())
    })
}

pub fn update(store: &Store, c: &Category) -> StorageResult<bool> {
    let now = now_iso();
    store.write(|conn| {
        let n = conn.execute(
            "UPDATE categories SET name=?2, icon=?3, color=?4, updated_at=?5 WHERE id=?1",
            params![id_to_string(&c.id)?, c.name, c.icon, c.color, now],
        )?;
        Ok(n == 1)
    })
}

/// 카테고리 삭제 — 그 카테고리의 배정(events.category_id)을 먼저 해제하고
/// 행을 지운다(하나의 트랜잭션). 반환: 지운 카테고리 행 수.
pub fn delete(store: &Store, id: CategoryId) -> StorageResult<usize> {
    let id_s = id_to_string(&id)?;
    store.write_tx(|tx| {
        tx.execute(
            "UPDATE events SET category_id=NULL WHERE category_id=?1",
            params![id_s],
        )?;
        let n = tx.execute("DELETE FROM categories WHERE id=?1", params![id_s])?;
        Ok(n)
    })
}

/// 배정·해제 **전용 경로** — upsert 우회(모듈 doc 계약). false=대상 이벤트 없음.
pub fn assign(
    store: &Store,
    event_id: EventId,
    category_id: Option<CategoryId>,
) -> StorageResult<bool> {
    let cid = category_id.map(|c| id_to_string(&c)).transpose()?;
    let eid = id_to_string(&event_id)?;
    store.write(|conn| {
        let n = conn.execute(
            "UPDATE events SET category_id=?2 WHERE id=?1",
            params![eid, cid],
        )?;
        Ok(n == 1)
    })
}

/// 이 카테고리가 배정된 (tombstone 없는) 이벤트 수. events에는 deleted_at이
/// 없다 — 삭제는 행 제거 + event_tombstones 표기라 살아있는 행만 센다.
pub fn count_events(store: &Store, id: CategoryId) -> StorageResult<usize> {
    let conn = store.reader()?;
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM events WHERE category_id=?1",
        params![id_to_string(&id)?],
        |r| r.get(0),
    )?;
    Ok(n as usize)
}
