//! Tag repository — 노트 태그(v7 `tags`·`note_tags`). 이름 비교는 ASCII 대소문자 무시
//! (컬럼 COLLATE NOCASE). 태그 이름은 호출자가 `domain::normalize_tags`로 정규화해 넘긴다.

use std::collections::HashMap;

use domain::{NoteId, TagCount};
use rusqlite::params;

use crate::db::Store;
use crate::encoding::{id_from_string, id_to_string};
use crate::error::{StorageError, StorageResult};

/// 노트 태그 전량 교체(차등 INSERT/DELETE) + 미사용 태그 GC(R10). 노트가 없으면 `Ok(false)`.
pub fn set_note_tags(store: &Store, note: NoteId, tags: &[String]) -> StorageResult<bool> {
    store.write_tx(|tx| {
        let nid = id_to_string(&note)?;
        let exists: i64 = tx.query_row("SELECT EXISTS(SELECT 1 FROM notes WHERE id = ?1)", [&nid], |r| r.get(0))?;
        if exists == 0 {
            return Ok(false);
        }
        let current: Vec<String> = {
            let mut st = tx.prepare("SELECT tag_name FROM note_tags WHERE note_id = ?1")?;
            let rows = st.query_map([&nid], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<_, _>>()?
        };
        for c in &current {
            if !tags.iter().any(|t| t.eq_ignore_ascii_case(c)) {
                tx.execute("DELETE FROM note_tags WHERE note_id = ?1 AND tag_name = ?2", params![nid, c])?;
            }
        }
        for t in tags {
            tx.execute("INSERT OR IGNORE INTO tags (name) VALUES (?1)", [t])?;
            // 정본 표기(먼저 생긴 표기)로 연결.
            tx.execute(
                "INSERT OR IGNORE INTO note_tags (note_id, tag_name) SELECT ?1, name FROM tags WHERE name = ?2",
                params![nid, t],
            )?;
        }
        tx.execute("DELETE FROM tags WHERE name NOT IN (SELECT tag_name FROM note_tags)", [])?;
        Ok(true)
    })
}

/// 노트별 태그(이름순). 태그 없는 노트는 결과에 키가 없다.
pub fn tags_for(store: &Store, notes: &[NoteId]) -> StorageResult<HashMap<NoteId, Vec<String>>> {
    let mut out: HashMap<NoteId, Vec<String>> = HashMap::new();
    if notes.is_empty() {
        return Ok(out);
    }
    let conn = store.reader()?;
    for chunk in notes.chunks(500) {
        let ph = (1..=chunk.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(",");
        let mut st = conn.prepare(&format!(
            "SELECT note_id, tag_name FROM note_tags WHERE note_id IN ({ph}) ORDER BY tag_name COLLATE NOCASE"
        ))?;
        let ids = chunk.iter().map(id_to_string).collect::<StorageResult<Vec<String>>>()?;
        let mut rows = st.query(rusqlite::params_from_iter(ids))?;
        while let Some(r) = rows.next()? {
            let id: NoteId = id_from_string(&r.get::<_, String>(0)?)?;
            out.entry(id).or_default().push(r.get(1)?);
        }
    }
    Ok(out)
}

/// 사용 중인 태그와 노트 수 — 이름순, count 0 제외(R9).
pub fn list_counts(store: &Store) -> StorageResult<Vec<TagCount>> {
    let conn = store.reader()?;
    let mut st = conn.prepare(
        "SELECT t.name, count(nt.note_id) FROM tags t JOIN note_tags nt ON nt.tag_name = t.name \
         JOIN notes n ON n.id = nt.note_id AND n.deleted_at IS NULL \
         GROUP BY t.name ORDER BY t.name COLLATE NOCASE",
    )?;
    let rows = st.query_map([], |r| Ok(TagCount { name: r.get(0)?, count: r.get::<_, i64>(1)? as u32 }))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// 태그 이름 바꾸기(배치 5 §3) — 전 노트에서 old→new. new를 이미 단 노트는 건너뛴다
/// (중복 방지). 바꾼 연결 수. 미사용 태그 행도 정리한다.
pub fn rename(store: &Store, old: &str, new: &str) -> StorageResult<usize> {
    store.write(|conn| {
        // FK(note_tags→tags) — 새 이름 행을 먼저 만들어야 UPDATE가 통과한다.
        conn.execute("INSERT OR IGNORE INTO tags (name) VALUES (?1)", [new])?;
        let changed = conn.execute(
            "UPDATE note_tags SET tag_name = ?2 WHERE tag_name = ?1 \
             AND note_id NOT IN (SELECT note_id FROM note_tags WHERE tag_name = ?2)",
            params![old, new],
        )?;
        conn.execute("DELETE FROM tags WHERE name NOT IN (SELECT tag_name FROM note_tags)", [])?;
        Ok(changed)
    })
}

/// 태그 삭제(배치 5 §3) — 전 노트에서 떼고 tags 행도 거둔다. 뗀 연결 수.
pub fn delete(store: &Store, tag: &str) -> StorageResult<usize> {
    store.write(|conn| {
        let n = conn.execute("DELETE FROM note_tags WHERE tag_name = ?1", [tag])?;
        conn.execute("DELETE FROM tags WHERE name = ?1", [tag])?;
        Ok(n)
    })
}
