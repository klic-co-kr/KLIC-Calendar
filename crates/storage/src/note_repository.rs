//! Note repository — 로컬 구조화 노트 영속화(v6 `notes` → v7 폴더·태그·FTS5 검색 색인).
//!
//! 저장 규칙: 업무일지는 날짜당 1개, 회의 노트는 (일정, 회차 날짜)당 1개
//! (부분 unique 인덱스). upsert는 id 기준이며, 같은 슬롯에 다른 id로 넣으면
//! unique 위반으로 실패한다 — 호출자는 find_* 로 기존 노트를 먼저 찾는다.
//! 삭제는 hard delete(동기화 대상이 아니라 tombstone 불필요).

use domain::chrono::{DateTime, FixedOffset, NaiveDate};
use domain::{EventId, FolderId, Note, NoteFilter, NoteId, NoteKind, TrashEntry};
use rusqlite::{params, Connection, OptionalExtension};

use crate::db::Store;
use crate::encoding::{date_key, id_from_string, id_to_string, parse_date, parse_rfc3339, rfc3339, row_err};
use crate::error::{StorageError, StorageResult};

const COLS: &str = "id, kind, date, event_id, title, body, created_at, updated_at, pinned, folder_id";

/// 이 글자 수(chars) 이상이면 FTS5 trigram, 미만은 LIKE(한·중·일 2글자 — trigram 불가).
pub const FTS_MIN_CHARS: usize = 3;
/// FTS 트리거 포함 50KB 본문 upsert 평균 예산(ms, 릴리스 기준) — 초과 시 스펙 §1 예비안.
pub const FTS_UPSERT_BUDGET_MS: u64 = 30;

/// FTS5 구문 인용 — 원문을 그대로 MATCH에 넣으면 `*`·`"`·`NEAR(`·`OR`가 구문으로 해석돼
/// 오류가 나거나 뜻이 바뀐다(F1). 항상 하나의 phrase로 감싼다.
pub fn fts_phrase(q: &str) -> String {
    format!("\"{}\"", q.replace('"', "\"\""))
}

/// 필터 조건 SQL(앞에 " AND ") — 값은 `values` 뒤에 붙고 번호 매개변수로 참조한다.
fn filter_sql(f: &NoteFilter, values: &mut Vec<rusqlite::types::Value>) -> StorageResult<String> {
    // 휴지통(deleted_at) 행은 어떤 목록·검색에도 나오지 않는다 — 전용 조회(list_trash)만.
    let mut s = String::from(" AND deleted_at IS NULL");
    match f.folder {
        domain::FolderFilter::All => {}
        domain::FolderFilter::Unfiled => s.push_str(" AND folder_id IS NULL"),
        domain::FolderFilter::Folder(id) => {
            values.push(id_to_string(&id)?.into());
            let n = values.len();
            s.push_str(&format!(
                " AND folder_id IN (WITH RECURSIVE sub(id) AS (SELECT ?{n} \
                  UNION SELECT f.id FROM folders f JOIN sub ON f.parent_id = sub.id) SELECT id FROM sub)"
            ));
        }
    }
    if let Some(t) = &f.tag {
        values.push(t.clone().into());
        let n = values.len();
        s.push_str(&format!(" AND id IN (SELECT note_id FROM note_tags WHERE tag_name = ?{n})"));
    }
    Ok(s)
}

pub fn upsert(store: &Store, note: &Note) -> StorageResult<()> {
    store.write(|conn| upsert_in(conn, note))
}

/// folder_id는 INSERT 때만 쓴다(없는 폴더면 NULL — 탭을 연 사이 폴더가 지워진 경우, R5·R13). 갱신 경로는 pinned처럼 덮지 않는다.
pub fn upsert_in(conn: &Connection, n: &Note) -> StorageResult<()> {
    conn.execute(
        "INSERT INTO notes (id, kind, date, event_id, title, body, created_at, updated_at, pinned, folder_id) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,(SELECT id FROM folders WHERE id = ?10)) \
         ON CONFLICT(id) DO UPDATE SET kind=excluded.kind, date=excluded.date, \
            event_id=excluded.event_id, title=excluded.title, body=excluded.body, \
            updated_at=excluded.updated_at",
        params![
            id_to_string(&n.id)?,
            n.kind.as_str(),
            date_key(n.date),
            n.event_id.map(|e| id_to_string(&e)).transpose()?,
            n.title,
            n.body,
            rfc3339(&n.created_at),
            rfc3339(&n.updated_at),
            n.pinned as i64,
            n.folder_id.map(|f| id_to_string(&f)).transpose()?,
        ],
    )?;
    Ok(())
}

pub fn get(store: &Store, id: NoteId) -> StorageResult<Option<Note>> {
    let conn = store.reader()?;
    query_one(&conn, &format!("SELECT {COLS} FROM notes WHERE id = ?1"), params![id_to_string(&id)?])
}

/// 그 날짜의 업무일지.
pub fn find_daily(store: &Store, date: NaiveDate) -> StorageResult<Option<Note>> {
    find_dated(store, NoteKind::Daily, date)
}

/// 날짜 슬롯 노트(업무일지·주간보고) — 종류·날짜당 1개.
pub fn find_dated(store: &Store, kind: NoteKind, date: NaiveDate) -> StorageResult<Option<Note>> {
    let conn = store.reader()?;
    query_one(&conn, &format!("SELECT {COLS} FROM notes WHERE kind = ?1 AND date = ?2 AND deleted_at IS NULL"), params![kind.as_str(), date_key(date)])
}

/// (일정, 회차 날짜)의 회의 노트.
pub fn find_meeting(store: &Store, event_id: EventId, date: NaiveDate) -> StorageResult<Option<Note>> {
    let conn = store.reader()?;
    query_one(
        &conn,
        &format!("SELECT {COLS} FROM notes WHERE kind = 'meeting' AND event_id = ?1 AND date = ?2 AND deleted_at IS NULL"),
        params![id_to_string(&event_id)?, date_key(date)],
    )
}

/// 날짜 범위 [start, end) 안의 노트 — 표시 마커(점·📝)용. 날짜·종류 순.
pub fn list_range(store: &Store, start: NaiveDate, end: NaiveDate) -> StorageResult<Vec<Note>> {
    let conn = store.reader()?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLS} FROM notes WHERE date >= ?1 AND date < ?2 AND deleted_at IS NULL ORDER BY date, kind, id"
    ))?;
    let rows = stmt.query_map(params![date_key(start), date_key(end)], row_to_note)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// 제목·본문 부분 일치(ASCII 대소문자 무시) — 3글자 이상 FTS5 trigram, 미만 LIKE.
/// 정렬은 양쪽 모두 현행 `date DESC, updated_at DESC`(N3). 필터는 목록과 같은 조건(R2).
pub fn search(store: &Store, query: &str, limit: u32, filter: &NoteFilter) -> StorageResult<Vec<Note>> {
    // FTS5 스캐너는 NUL을 문자열 끝으로 봐 `unterminated string`이 난다 — 공백으로 치환 후 정리(F1).
    let sanitized = query.replace('\0', " ");
    let q = sanitized.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let mut values: Vec<rusqlite::types::Value> = vec![(limit as i64).into()];
    let cond = if q.chars().count() >= FTS_MIN_CHARS {
        values.push(fts_phrase(q).into());
        "rowid IN (SELECT rowid FROM notes_fts WHERE notes_fts MATCH ?2)"
    } else {
        let escaped = q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
        values.push(format!("%{escaped}%").into());
        "(title LIKE ?2 ESCAPE '\\' OR body LIKE ?2 ESCAPE '\\')"
    };
    let extra = filter_sql(filter, &mut values)?;
    let sql = format!("SELECT {COLS} FROM notes WHERE {cond}{extra} ORDER BY date DESC, updated_at DESC LIMIT ?1");
    let conn = store.reader()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(values), row_to_note)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// hard delete. 행이 없으면 `Ok(false)`.
pub fn delete(store: &Store, id: NoteId) -> StorageResult<bool> {
    store.write(|conn| Ok(conn.execute("DELETE FROM notes WHERE id = ?1", params![id_to_string(&id)?])? > 0))
}

/// 최근 수정순(고정 우선) — `kinds`가 비면 빈 결과. `filter`는 폴더(하위 포함)∧태그.
pub fn list_recent(store: &Store, kinds: &[NoteKind], limit: u32, offset: u32, filter: &NoteFilter) -> StorageResult<Vec<Note>> {
    if kinds.is_empty() {
        return Ok(Vec::new());
    }
    let mut values: Vec<rusqlite::types::Value> = vec![(limit as i64).into(), (offset as i64).into()];
    let placeholders = kinds
        .iter()
        .map(|k| {
            values.push(k.as_str().to_string().into());
            format!("?{}", values.len())
        })
        .collect::<Vec<_>>()
        .join(",");
    let extra = filter_sql(filter, &mut values)?;
    let sql = format!(
        "SELECT {COLS} FROM notes WHERE kind IN ({placeholders}){extra} \
         ORDER BY pinned DESC, julianday(updated_at) DESC, id DESC LIMIT ?1 OFFSET ?2"
    );
    let conn = store.reader()?;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(values), row_to_note)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// 고정 토글 — `updated_at`은 그대로. 행이 없으면 `Ok(false)`.
pub fn set_pinned(store: &Store, id: NoteId, pinned: bool) -> StorageResult<bool> {
    store.write(|conn| {
        Ok(conn.execute("UPDATE notes SET pinned = ?2 WHERE id = ?1", params![id_to_string(&id)?, pinned as i64])? > 0)
    })
}

// ---------------------------------------------------------------------------
// 휴지통(v8)
// ---------------------------------------------------------------------------

/// 휴지통 목록 — 최근 삭제순.
pub fn list_trash(store: &Store, limit: u32, offset: u32) -> StorageResult<Vec<TrashEntry>> {
    let conn = store.reader()?;
    let mut stmt = conn.prepare(
        "SELECT id, kind, date, event_id, title, body, created_at, updated_at, pinned, folder_id, deleted_at \
         FROM notes WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC, id LIMIT ?1 OFFSET ?2",
    )?;
    let rows = stmt.query_map(params![limit, offset], |row| {
        Ok(TrashEntry {
            deleted_at: parse_rfc3339(&row.get::<_, String>(10)?).map_err(row_err)?,
            note: row_to_note(row)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// 휴지통으로(soft delete) — `updated_at`은 그대로. 행이 없거나 이미 휴지통이면 `Ok(false)`.
pub fn trash(store: &Store, id: NoteId, now: DateTime<FixedOffset>) -> StorageResult<bool> {
    store.write(|conn| {
        Ok(conn.execute(
            "UPDATE notes SET deleted_at = ?2 WHERE id = ?1 AND deleted_at IS NULL",
            params![id_to_string(&id)?, rfc3339(&now)],
        )? > 0)
    })
}

/// 휴지통에서 복원 — 살아 있는 같은 슬롯 노트(업무일지·주간보고·회의)가 있으면
/// unique 제약으로 실패하므로 호출자가 먼저 본다. 행이 없거나 휴지통 밖이면 `Ok(false)`.
pub fn restore(store: &Store, id: NoteId) -> StorageResult<bool> {
    store.write(|conn| {
        Ok(conn.execute(
            "UPDATE notes SET deleted_at = NULL WHERE id = ?1 AND deleted_at IS NOT NULL",
            params![id_to_string(&id)?],
        )? > 0)
    })
}

/// 휴지통 비우기 — 완전 삭제한 행 수.
pub fn empty_trash(store: &Store) -> StorageResult<usize> {
    store.write(|conn| Ok(conn.execute("DELETE FROM notes WHERE deleted_at IS NOT NULL", [])?))
}

/// 보존기간 지난 휴지통 행 완전 삭제(배치 4 §7) — `deleted_at`이 cutoff보다 이른 행만.
/// 완전 삭제한 행 수.
pub fn purge_before(store: &Store, cutoff: DateTime<FixedOffset>) -> StorageResult<usize> {
    store.write(|conn| {
        Ok(conn.execute(
            "DELETE FROM notes WHERE deleted_at IS NOT NULL AND deleted_at < ?1",
            params![rfc3339(&cutoff)],
        )?)
    })
}

fn query_one(conn: &Connection, sql: &str, p: impl rusqlite::Params) -> StorageResult<Option<Note>> {
    conn.prepare(sql)?.query_row(p, row_to_note).optional().map_err(StorageError::from)
}

fn row_to_note(row: &rusqlite::Row<'_>) -> rusqlite::Result<Note> {
    let kind_s: String = row.get(1)?;
    Ok(Note {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        kind: NoteKind::parse(&kind_s).ok_or_else(|| row_err(format!("알 수 없는 note kind: {kind_s}")))?,
        date: parse_date(&row.get::<_, String>(2)?).map_err(row_err)?,
        event_id: row.get::<_, Option<String>>(3)?.map(|s| id_from_string(&s)).transpose().map_err(row_err)?,
        title: row.get(4)?,
        body: row.get(5)?,
        created_at: parse_rfc3339(&row.get::<_, String>(6)?).map_err(row_err)?,
        updated_at: parse_rfc3339(&row.get::<_, String>(7)?).map_err(row_err)?,
        pinned: row.get::<_, i64>(8)? != 0,
        folder_id: row.get::<_, Option<String>>(9)?.map(|s| id_from_string::<FolderId>(&s)).transpose().map_err(row_err)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().expect("tempdir");
        let s = Store::open(&dir.path().join("n.db")).expect("open");
        (dir, s)
    }

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 10, day).unwrap()
    }

    fn now() -> domain::chrono::DateTime<domain::chrono::FixedOffset> {
        domain::chrono::Utc::now().fixed_offset()
    }

    #[test]
    fn daily_roundtrip_update_and_delete() {
        let (_t, s) = store();
        let mut n = Note::new(NoteKind::Daily, d(1), None, "업무일지", "- 점검", now());
        upsert(&s, &n).unwrap();
        assert_eq!(find_daily(&s, d(1)).unwrap().as_ref(), Some(&n));
        assert!(find_daily(&s, d(2)).unwrap().is_none());
        n.body = "- 점검 완료".into();
        upsert(&s, &n).unwrap();
        assert_eq!(get(&s, n.id).unwrap().unwrap().body, "- 점검 완료", "같은 id는 갱신");
        assert!(delete(&s, n.id).unwrap());
        assert!(!delete(&s, n.id).unwrap());
        assert!(find_daily(&s, d(1)).unwrap().is_none());
    }

    #[test]
    fn meeting_keyed_by_event_and_occurrence_date() {
        let (_t, s) = store();
        let ev = EventId::generate();
        let a = Note::new(NoteKind::Meeting, d(1), Some(ev), "주간회의", "결정: A", now());
        let b = Note::new(NoteKind::Meeting, d(8), Some(ev), "주간회의", "결정: B", now());
        upsert(&s, &a).unwrap();
        upsert(&s, &b).unwrap();
        assert_eq!(find_meeting(&s, ev, d(1)).unwrap().unwrap().body, "결정: A", "회차별 분리");
        assert_eq!(find_meeting(&s, ev, d(8)).unwrap().unwrap().body, "결정: B");
        assert!(find_meeting(&s, EventId::generate(), d(1)).unwrap().is_none());
    }

    #[test]
    fn weekly_slot_coexists_with_daily_same_date() {
        let (_t, s) = store();
        upsert(&s, &Note::new(NoteKind::Daily, d(5), None, "", "일지", now())).unwrap();
        upsert(&s, &Note::new(NoteKind::Weekly, d(5), None, "주간보고", "보고", now())).unwrap();
        assert_eq!(find_dated(&s, NoteKind::Weekly, d(5)).unwrap().unwrap().body, "보고");
        assert_eq!(find_daily(&s, d(5)).unwrap().unwrap().body, "일지");
        assert!(upsert(&s, &Note::new(NoteKind::Weekly, d(5), None, "", "x", now())).is_err(), "주당 1개");
    }

    #[test]
    fn one_daily_per_date_is_enforced() {
        let (_t, s) = store();
        upsert(&s, &Note::new(NoteKind::Daily, d(1), None, "", "a", now())).unwrap();
        assert!(upsert(&s, &Note::new(NoteKind::Daily, d(1), None, "", "b", now())).is_err(), "같은 날 두 번째 업무일지 거부");
    }

    #[test]
    fn search_matches_title_or_body_newest_first() {
        let (_t, s) = store();
        upsert(&s, &Note::new(NoteKind::Daily, d(1), None, "업무일지", "#1002 SSL 갱신", now())).unwrap();
        upsert(&s, &Note::new(NoteKind::Daily, d(2), None, "업무일지", "점검", now())).unwrap();
        upsert(&s, &Note::new(NoteKind::Meeting, d(3), Some(EventId::generate()), "ssl 회의", "결정", now())).unwrap();
        let got: Vec<u32> = search(&s, "SSL", 10, &NoteFilter::default()).unwrap().iter().map(|n| domain::chrono::Datelike::day(&n.date)).collect();
        assert_eq!(got, vec![3, 1], "제목·본문, 대소문자 무시(ASCII), 최신순");
        assert!(search(&s, "  ", 10, &NoteFilter::default()).unwrap().is_empty());
        assert!(search(&s, "100%", 10, &NoteFilter::default()).unwrap().is_empty(), "% 이스케이프");
    }

    #[test]
    fn list_range_is_half_open_and_sorted() {
        let (_t, s) = store();
        for day in [3, 1, 5] {
            upsert(&s, &Note::new(NoteKind::Daily, d(day), None, "", "x", now())).unwrap();
        }
        upsert(&s, &Note::new(NoteKind::Meeting, d(3), Some(EventId::generate()), "", "m", now())).unwrap();
        let got: Vec<(u32, NoteKind)> = list_range(&s, d(1), d(5))
            .unwrap()
            .iter()
            .map(|n| (domain::chrono::Datelike::day(&n.date), n.kind))
            .collect();
        assert_eq!(got, vec![(1, NoteKind::Daily), (3, NoteKind::Daily), (3, NoteKind::Meeting)], "end 배타");
    }

    fn at(day: u32, h: u32, m: u32, s: u32, nanos: u32) -> domain::chrono::DateTime<domain::chrono::FixedOffset> {
        use domain::chrono::TimeZone;
        domain::chrono::Utc.with_ymd_and_hms(2026, 10, day, h, m, s).unwrap().fixed_offset()
            + domain::chrono::Duration::nanoseconds(nanos as i64)
    }

    #[test]
    fn list_recent는_고정_우선_후_수정시각_역순() {
        let (_d, s) = store();
        let mut a = Note::new(NoteKind::Memo, d(1), None, "a", "a", now());
        a.updated_at = at(1, 10, 0, 0, 500_000_000); // AutoSi → "…T10:00:00.500Z"
        let mut b = Note::new(NoteKind::Memo, d(1), None, "b", "b", now());
        b.updated_at = at(1, 10, 0, 0, 0); // AutoSi → "…T10:00:00Z" — '.' < 'Z'라 문자열 DESC면 b가 a보다 앞(Q5)
        let mut c = Note::new(NoteKind::Memo, d(1), None, "c", "c", now());
        c.updated_at = at(1, 9, 0, 0, 0);
        for n in [&a, &b, &c] {
            upsert(&s, n).unwrap();
        }
        let got: Vec<String> = list_recent(&s, &[NoteKind::Memo], 10, 0, &NoteFilter::default()).unwrap().into_iter().map(|n| n.title).collect();
        assert_eq!(got, ["a", "b", "c"], "julianday 기준 시간 역순(문자열 정렬이면 b, a, c)");
        // 전제 확인 — 저장 문자열 자체는 문자열 정렬이 틀리는 형태여야 이 테스트가 의미 있다.
        assert!(rfc3339(&a.updated_at) < rfc3339(&b.updated_at), "AutoSi 형식 전제: {} vs {}", rfc3339(&a.updated_at), rfc3339(&b.updated_at));
        assert!(set_pinned(&s, c.id, true).unwrap());
        let got: Vec<String> = list_recent(&s, &[NoteKind::Memo], 10, 0, &NoteFilter::default()).unwrap().into_iter().map(|n| n.title).collect();
        assert_eq!(got, ["c", "a", "b"], "고정 우선");
        let page: Vec<String> = list_recent(&s, &[NoteKind::Memo], 1, 1, &NoteFilter::default()).unwrap().into_iter().map(|n| n.title).collect();
        assert_eq!(page, ["a"], "offset");
    }

    #[test]
    fn list_recent는_종류로_거른다() {
        let (_d, s) = store();
        upsert(&s, &Note::new(NoteKind::Memo, d(1), None, "m", "m", now())).unwrap();
        upsert(&s, &Note::new(NoteKind::Daily, d(1), None, "d", "d", now())).unwrap();
        let got = list_recent(&s, &[NoteKind::Daily], 10, 0, &NoteFilter::default()).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].kind, NoteKind::Daily);
        assert!(list_recent(&s, &[], 10, 0, &NoteFilter::default()).unwrap().is_empty(), "빈 종류 = 빈 결과");
    }

    #[test]
    fn set_pinned는_수정시각을_바꾸지_않고_upsert는_고정을_덮지_않는다() {
        let (_d, s) = store();
        let n = Note::new(NoteKind::Memo, d(1), None, "m", "m", now());
        upsert(&s, &n).unwrap();
        assert!(set_pinned(&s, n.id, true).unwrap());
        let got = get(&s, n.id).unwrap().unwrap();
        assert!(got.pinned);
        assert_eq!(got.updated_at, n.updated_at);
        let mut stale = n.clone(); // pinned=false인 오래된 사본
        stale.body = "수정".into();
        upsert(&s, &stale).unwrap();
        assert!(get(&s, n.id).unwrap().unwrap().pinned, "upsert가 고정을 풀지 않음");
        assert!(!set_pinned(&s, NoteId::generate(), true).unwrap(), "없는 id");
    }

    #[test]
    fn 큰_본문도_왕복한다() {
        let (_d, s) = store();
        let body = "가나다라마바사 ".repeat(300_000); // ≈ 2MB+
        let n = Note::new(NoteKind::Memo, d(1), None, "big", body.clone(), now());
        upsert(&s, &n).unwrap();
        assert_eq!(get(&s, n.id).unwrap().unwrap().body, body);
    }
}
