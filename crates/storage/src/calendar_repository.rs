//! Calendar repository + 계정 보조 API (PRD §10.3 `calendars`, `accounts`).
//!
//! §24 디렉터리 예시에는 account_repository가 없다 — 계정은 calendars·tasks의
//! FK 원본이고 비민감 metadata만 저장하므로(§16.1 secret 원문 금지) 이 모듈에
//! 최소 API로 둔다. 판단 기록: 계정 정본 관리(토큰 등)는 secure-store +
//! application 몫이고 storage는 식별자와 표시 metadata만 안다.

use domain::{Calendar, CalendarColor, ProviderKind, SourceRef};
use rusqlite::{params, Connection, OptionalExtension};

use crate::db::Store;
use crate::encoding::{id_from_string, id_to_string, provider_from_str, utc_key};
use crate::error::{StorageError, StorageResult};

// ---------------------------------------------------------------------------
// accounts (보조 API)
// ---------------------------------------------------------------------------

/// 계정을 없으면 만들고 있으면 표시명을 갱신한다(멱등). `provider='local'` 행이
/// 로컬 계정의 표현이다(§10.3). 이벤트·캘린더·할 일 upsert 전에 호출된다.
pub fn upsert_account(
    store: &Store,
    account_id: domain::AccountId,
    provider: ProviderKind,
    display_name: Option<&str>,
) -> StorageResult<()> {
    store.write(|conn| upsert_account_in(conn, account_id, provider, display_name))
}

pub fn upsert_account_in(
    conn: &Connection,
    account_id: domain::AccountId,
    provider: ProviderKind,
    display_name: Option<&str>,
) -> StorageResult<()> {
    let id = id_to_string(&account_id)?;
    let now = now_iso();
    conn.execute(
        "INSERT INTO accounts (id, provider, display_name, created_at, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?4) \
         ON CONFLICT(id) DO UPDATE SET provider=excluded.provider, \
            display_name=excluded.display_name, updated_at=excluded.updated_at",
        params![id, provider.as_str(), display_name, now],
    )?;
    Ok(())
}

pub fn account_exists(conn: &Connection, account_id: domain::AccountId) -> StorageResult<bool> {
    let id = id_to_string(&account_id)?;
    let found: bool = conn
        .query_row("SELECT 1 FROM accounts WHERE id = ?1", params![id], |_| Ok(true))
        .optional()?
        .unwrap_or(false);
    Ok(found)
}

// ---------------------------------------------------------------------------
// calendars
// ---------------------------------------------------------------------------

pub fn upsert(store: &Store, calendar: &Calendar) -> StorageResult<()> {
    store.write_tx(|tx| upsert_in(tx, calendar))
}

pub fn upsert_in(conn: &Connection, calendar: &Calendar) -> StorageResult<()> {
    if !account_exists(conn, calendar.source.account_id)? {
        return Err(StorageError::NotFound {
            table: "accounts",
            id: calendar.source.account_id.to_string(),
        });
    }
    // CalendarColor는 도메인 생성자가 #RRGGBB를 검증하지만, 역직렬화 경유
    // 데이터도 있을 수 있어 저장 경계에서 다시 확인한다(§29 — 무효값 차단).
    if !is_hex6(&calendar.color.background)
        || calendar.color.foreground.as_deref().is_some_and(|f| !is_hex6(f))
    {
        return Err(StorageError::Domain(format!(
            "캘린더색이 #RRGGBB가 아니다: {:?}",
            calendar.color
        )));
    }
    let now = now_iso();
    conn.execute(
        "INSERT INTO calendars (id, account_id, provider, remote_id, title, color_background, \
            color_foreground, visible, created_at, updated_at) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?9) \
         ON CONFLICT(id) DO UPDATE SET account_id=excluded.account_id, \
            provider=excluded.provider, remote_id=excluded.remote_id, title=excluded.title, \
            color_background=excluded.color_background, \
            color_foreground=excluded.color_foreground, visible=excluded.visible, \
            updated_at=excluded.updated_at",
        params![
            id_to_string(&calendar.id)?,
            id_to_string(&calendar.source.account_id)?,
            calendar.source.provider.as_str(),
            calendar.source.remote_id,
            calendar.title,
            calendar.color.background,
            calendar.color.foreground,
            calendar.visible as i64,
            now
        ],
    )?;
    Ok(())
}

/// 캘린더 전체 — 읽기 연결로 조회(기본 표시 목록).
pub fn list(store: &Store) -> StorageResult<Vec<Calendar>> {
    let conn = store.reader()?;
    list_in(&conn)
}

pub fn list_in(conn: &Connection) -> StorageResult<Vec<Calendar>> {
    let mut stmt = conn.prepare(
        "SELECT id, account_id, provider, remote_id, title, color_background, color_foreground, \
         visible FROM calendars ORDER BY title, id",
    )?;
    let rows = stmt.query_map([], row_to_calendar)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn get(store: &Store, id: domain::CalendarId) -> StorageResult<Option<Calendar>> {
    let conn = store.reader()?;
    get_in(&conn, id)
}

pub fn get_in(conn: &Connection, id: domain::CalendarId) -> StorageResult<Option<Calendar>> {
    let mut stmt = conn.prepare(
        "SELECT id, account_id, provider, remote_id, title, color_background, color_foreground, \
         visible FROM calendars WHERE id = ?1",
    )?;
    stmt.query_row(params![id_to_string(&id)?], row_to_calendar)
        .optional()
        .map_err(StorageError::from)
}

pub fn delete(store: &Store, id: domain::CalendarId) -> StorageResult<bool> {
    store.write(|conn| {
        let n = conn.execute(
            "DELETE FROM calendars WHERE id = ?1",
            params![id_to_string(&id)?],
        )?;
        Ok(n > 0)
    })
}

/// 계정 연결 해제 — 그 계정의 일정·예외·원격 참조·tombstone·커서·할 일·
/// 캘린더·계정 행을 한 트랜잭션으로 지운다(원격 데이터는 건드리지 않는다).
/// 대기 중 알림은 취소한다. 반환: 지운 일정 수.
pub fn purge_account(store: &Store, account_id: domain::AccountId) -> StorageResult<usize> {
    let id = id_to_string(&account_id)?;
    store.write(|conn| {
        conn.execute(
            "UPDATE notifications SET status = 'cancelled' WHERE status IN ('scheduled','snoozed') \
             AND event_id IN (SELECT id FROM events WHERE account_id = ?1)",
            params![id],
        )?;
        let n = conn.execute("DELETE FROM events WHERE account_id = ?1", params![id])?;
        conn.execute("DELETE FROM event_remote_refs WHERE account_id = ?1", params![id])?;
        conn.execute("DELETE FROM event_tombstones WHERE account_id = ?1", params![id])?;
        conn.execute("DELETE FROM sync_cursors WHERE account_id = ?1", params![id])?;
        conn.execute("DELETE FROM tasks WHERE account_id = ?1", params![id])?;
        conn.execute("DELETE FROM calendars WHERE account_id = ?1", params![id])?;
        conn.execute("DELETE FROM accounts WHERE id = ?1", params![id])?;
        Ok(n)
    })
}

/// 캘린더 1개 제거 — 그 캘린더의 일정(예외·원격 참조는 FK cascade)·tombstone·커서·
/// 캘린더 행을 한 트랜잭션으로 지운다. 대기 알림은 취소한다(원격은 건드리지 않는다).
/// 반환: 지운 일정 수.
pub fn purge_calendar(store: &Store, calendar_id: domain::CalendarId) -> StorageResult<usize> {
    let id = id_to_string(&calendar_id)?;
    store.write(|conn| {
        conn.execute(
            "UPDATE notifications SET status = 'cancelled' WHERE status IN ('scheduled','snoozed') \
             AND event_id IN (SELECT id FROM events WHERE calendar_id = ?1)",
            params![id],
        )?;
        let n = conn.execute("DELETE FROM events WHERE calendar_id = ?1", params![id])?;
        conn.execute("DELETE FROM event_tombstones WHERE calendar_id = ?1", params![id])?;
        conn.execute("DELETE FROM sync_cursors WHERE calendar_id = ?1", params![id])?;
        conn.execute("DELETE FROM calendars WHERE id = ?1", params![id])?;
        Ok(n)
    })
}

fn row_to_calendar(row: &rusqlite::Row<'_>) -> rusqlite::Result<Calendar> {
    use crate::encoding::row_err;
    let color = CalendarColor {
        background: row.get(5)?,
        foreground: row.get(6)?,
    };
    Ok(Calendar {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        source: SourceRef {
            provider: provider_from_str(&row.get::<_, String>(2)?).map_err(row_err)?,
            account_id: id_from_string(&row.get::<_, String>(1)?).map_err(row_err)?,
            remote_id: row.get(3)?,
        },
        title: row.get(4)?,
        color,
        visible: row.get::<_, i64>(7)? != 0,
    })
}

fn is_hex6(s: &str) -> bool {
    let h = s.strip_prefix('#').unwrap_or(s);
    h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

/// 이 모듈(계정·캘린더)의 타임스탬프 표기 — UTC 고정 포맷 키와 동일 표기.
pub(crate) fn now_iso() -> String {
    utc_key(&domain::chrono::Utc::now().fixed_offset())
}
