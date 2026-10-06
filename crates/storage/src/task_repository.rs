//! Task repository — 할 일 정본 영속화 (PRD §9.0.2, §10.3 `tasks`).
//!
//! due는 날짜 전용 컬럼이다(EC-LG-03 — 서버가 시각을 버리므로 canonical 타입이
//! 애초에 `NaiveDate`만 담는다). 삭제는 hard delete다 — tombstone 테이블은
//! §10.3이 event 전용으로 규정했고 할 일 재동기화 부활 방지는 provider 계층의
//! deleted 목록 판정 몫이라는 판단. 근거: `event_tombstones`의 목적(§10.3)은
//! "삭제 확인 경로를 명시"인데 tasks는 v1 provider 범위(Google Tasks)에서
//! deleted 목록을 cursor와 함께 제공하므로 이중 표식이 불필요하다.

use domain::{Task, TaskOrigin, TaskStatus};
use rusqlite::{params, Connection, OptionalExtension};

use crate::calendar_repository::now_iso;
use crate::db::Store;
use crate::encoding::{
    date_key, id_from_string, id_to_string, parse_date, parse_rfc3339, provider_from_str,
    revision_from_columns, revision_to_columns, utc_key,
};
use crate::error::{StorageError, StorageResult};

const TASK_COLUMNS: &str = "id, account_id, provider, remote_id, title, notes, status, due, \
    completed_at, tasklist, position, revision_kind, revision_value, in_progress, parent_id";

pub fn upsert(store: &Store, task: &Task) -> StorageResult<()> {
    store.write_tx(|tx| upsert_in(tx, task))
}

pub fn upsert_in(conn: &Connection, task: &Task) -> StorageResult<()> {
    let (account_id, provider, remote_id) = match &task.origin {
        TaskOrigin::Local(account) => (*account, domain::ProviderKind::Local, None),
        TaskOrigin::Remote(source) => (source.account_id, source.provider, source.remote_id.clone()),
    };
    let (rev_kind, rev_value) = revision_to_columns(&task.revision);
    conn.execute(
        "INSERT INTO tasks (id, account_id, provider, remote_id, title, notes, status, due, \
            completed_at, tasklist, position, revision_kind, revision_value, created_at, \
            updated_at, in_progress, parent_id) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?14,?15,?16) \
         ON CONFLICT(id) DO UPDATE SET account_id=excluded.account_id, \
            provider=excluded.provider, remote_id=excluded.remote_id, title=excluded.title, \
            notes=excluded.notes, status=excluded.status, due=excluded.due, \
            completed_at=excluded.completed_at, tasklist=excluded.tasklist, \
            position=excluded.position, revision_kind=excluded.revision_kind, \
            revision_value=excluded.revision_value, updated_at=excluded.updated_at, \
            in_progress=excluded.in_progress, parent_id=excluded.parent_id",
        params![
            id_to_string(&task.id)?,
            id_to_string(&account_id)?,
            provider.as_str(),
            remote_id,
            task.title,
            task.notes,
            task_status_str(task.status),
            task.due.map(date_key),
            task.completed_at.map(|t| utc_key(&t)),
            task.tasklist,
            task.position,
            rev_kind,
            rev_value,
            now_iso(),
            task.in_progress as i64,
            task.parent.map(|p| id_to_string(&p)).transpose()?
        ],
    )?;
    Ok(())
}

/// 미완료 → 완료 순, due 오름차순의 기본 목록.
pub fn list(store: &Store) -> StorageResult<Vec<Task>> {
    let conn = store.reader()?;
    list_in(&conn)
}

pub fn list_in(conn: &Connection) -> StorageResult<Vec<Task>> {
    let sql = format!(
        "SELECT {TASK_COLUMNS} FROM tasks \
         ORDER BY (status = 'completed'), due IS NULL, due, position, id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], row_to_task)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn get(store: &Store, id: domain::TaskId) -> StorageResult<Option<Task>> {
    let conn = store.reader()?;
    get_in(&conn, id)
}

pub fn get_in(conn: &Connection, id: domain::TaskId) -> StorageResult<Option<Task>> {
    let sql = format!("SELECT {TASK_COLUMNS} FROM tasks WHERE id = ?1");
    let mut stmt = conn.prepare(&sql)?;
    stmt.query_row(params![id_to_string(&id)?], row_to_task)
        .optional()
        .map_err(StorageError::from)
}

/// hard delete — 근거는 모듈 doc. 행이 없으면 `Ok(false)`.
pub fn delete(store: &Store, id: domain::TaskId) -> StorageResult<bool> {
    store.write(|conn| {
        let n = conn.execute(
            "DELETE FROM tasks WHERE id = ?1",
            params![id_to_string(&id)?],
        )?;
        Ok(n > 0)
    })
}

fn row_to_task(row: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    use crate::encoding::row_err;
    let provider = provider_from_str(&row.get::<_, String>(2)?).map_err(row_err)?;
    let account_id = id_from_string(&row.get::<_, String>(1)?).map_err(row_err)?;
    let remote_id: Option<String> = row.get(3)?;
    let origin = if provider == domain::ProviderKind::Local && remote_id.is_none() {
        TaskOrigin::Local(account_id)
    } else {
        TaskOrigin::Remote(domain::SourceRef { provider, account_id, remote_id })
    };
    let status = match row.get::<_, String>(6)?.as_str() {
        "needs-action" => TaskStatus::NeedsAction,
        "completed" => TaskStatus::Completed,
        other => return Err(row_err(format!("알 수 없는 task status: {other}"))),
    };
    let revision =
        revision_from_columns(&row.get::<_, String>(11)?, row.get(12)?).map_err(row_err)?;
    Ok(Task {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        title: row.get(4)?,
        notes: row.get(5)?,
        status,
        due: row
            .get::<_, Option<String>>(7)?
            .map(|d| parse_date(&d))
            .transpose()
            .map_err(row_err)?,
        completed_at: row
            .get::<_, Option<String>>(8)?
            .map(|s| parse_rfc3339(&s))
            .transpose()
            .map_err(row_err)?,
        origin,
        tasklist: row.get(9)?,
        position: row.get(10)?,
        revision,
        in_progress: row.get::<_, i64>(13)? != 0,
        parent: row
            .get::<_, Option<String>>(14)?
            .map(|p| id_from_string(&p))
            .transpose()
            .map_err(row_err)?,
    })
}

fn task_status_str(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::NeedsAction => "needs-action",
        TaskStatus::Completed => "completed",
    }
}
