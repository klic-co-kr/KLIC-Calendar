//! Folder repository — 노트 폴더(v7 `folders`) 영속화.
//!
//! 검사(이름 충돌·순환·대상 없음)는 쓰기와 **같은 트랜잭션**에서 판정해 [`FolderWrite`]로
//! 돌려준다 — `StorageError`는 application에서 `StorageFailure`로 뭉개지므로 사용자 메시지가
//! 필요한 결과는 오류가 아니라 값이다(스펙 R11). 이름은 호출자가 정규화해 넘긴다.

use std::collections::HashMap;

use domain::{Folder, FolderId, NoteId};
use rusqlite::{params, Connection, OptionalExtension};

use crate::db::Store;
use crate::encoding::{id_from_string, id_to_string, rfc3339, row_err};
use crate::error::{StorageError, StorageResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderWrite {
    Done,
    NameTaken,
    Cycle,
    NotFound,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FolderCounts {
    pub direct: HashMap<FolderId, u32>,
    pub unfiled: u32,
}

/// 폴더의 부모 — 폴더가 없으면 `None`, 루트면 `Some(None)`.
fn parent_of(conn: &Connection, id: &str) -> StorageResult<Option<Option<String>>> {
    conn.query_row("SELECT parent_id FROM folders WHERE id = ?1", [id], |r| r.get::<_, Option<String>>(0))
        .optional()
        .map_err(StorageError::from)
}

fn exists(conn: &Connection, id: &str) -> StorageResult<bool> {
    Ok(parent_of(conn, id)?.is_some())
}

/// 같은 부모 밑 이름 충돌(ASCII 대소문자 무시). `except`는 자기 자신.
fn name_taken(conn: &Connection, parent: Option<&str>, name: &str, except: Option<&str>) -> StorageResult<bool> {
    let n: i64 = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM folders WHERE parent_id IS ?1 AND name = ?2 COLLATE NOCASE AND id IS NOT ?3)",
        params![parent, name, except],
        |r| r.get(0),
    )?;
    Ok(n != 0)
}

fn now() -> String {
    rfc3339(&domain::chrono::Utc::now().fixed_offset())
}

pub fn create(store: &Store, f: &Folder) -> StorageResult<FolderWrite> {
    store.write_tx(|tx| {
        let parent = f.parent_id.map(|p| id_to_string(&p)).transpose()?;
        if let Some(p) = parent.as_deref() {
            if !exists(tx, p)? {
                return Ok(FolderWrite::NotFound);
            }
        }
        if name_taken(tx, parent.as_deref(), &f.name, None)? {
            return Ok(FolderWrite::NameTaken);
        }
        tx.execute(
            "INSERT INTO folders (id, name, parent_id, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id_to_string(&f.id)?, f.name, parent, now()],
        )?;
        Ok(FolderWrite::Done)
    })
}

pub fn rename(store: &Store, id: FolderId, name: &str) -> StorageResult<FolderWrite> {
    store.write_tx(|tx| {
        let sid = id_to_string(&id)?;
        let Some(parent) = parent_of(tx, &sid)? else { return Ok(FolderWrite::NotFound) };
        if name_taken(tx, parent.as_deref(), name, Some(&sid))? {
            return Ok(FolderWrite::NameTaken);
        }
        tx.execute("UPDATE folders SET name = ?2 WHERE id = ?1", params![sid, name])?;
        Ok(FolderWrite::Done)
    })
}

pub fn move_to(store: &Store, id: FolderId, new_parent: Option<FolderId>) -> StorageResult<FolderWrite> {
    store.write_tx(|tx| {
        let sid = id_to_string(&id)?;
        if parent_of(tx, &sid)?.is_none() {
            return Ok(FolderWrite::NotFound);
        }
        let np = new_parent.map(|p| id_to_string(&p)).transpose()?;
        if let Some(p) = np.as_deref() {
            if p == sid {
                return Ok(FolderWrite::Cycle);
            }
            if !exists(tx, p)? {
                return Ok(FolderWrite::NotFound);
            }
            // new_parent의 조상 체인(자기 포함)에 id가 있으면 순환.
            let cyc: i64 = tx.query_row(
                "WITH RECURSIVE anc(id) AS ( \
                    SELECT ?1 \
                    UNION SELECT f.parent_id FROM folders f JOIN anc ON f.id = anc.id WHERE f.parent_id IS NOT NULL) \
                 SELECT EXISTS(SELECT 1 FROM anc WHERE id = ?2)",
                params![p, sid],
                |r| r.get(0),
            )?;
            if cyc != 0 {
                return Ok(FolderWrite::Cycle);
            }
        }
        let name: String = tx.query_row("SELECT name FROM folders WHERE id = ?1", [&sid], |r| r.get(0))?;
        if name_taken(tx, np.as_deref(), &name, Some(&sid))? {
            return Ok(FolderWrite::NameTaken);
        }
        tx.execute("UPDATE folders SET parent_id = ?2 WHERE id = ?1", params![sid, np])?;
        Ok(FolderWrite::Done)
    })
}

/// `unique_name` 결과가 64자(문자 기준)를 넘지 않도록 base를 잘라 재시도한다.
/// 반환 이름은 항상 64자 이하(debug_assert로 확인).
fn fit_unique(base: &str, taken: &[String]) -> String {
    let mut base = base.to_string();
    loop {
        let n = domain::unique_name(&base, taken);
        let len = n.chars().count();
        let blen = base.chars().count();
        if len <= 64 || blen <= len - 64 {
            debug_assert!(n.chars().count() <= 64, "fit_unique 64자 초과: {n}");
            return n;
        }
        base = base.chars().take(blen - (len - 64)).collect::<String>().trim_end().to_string();
    }
}

/// 삭제 — 자식 폴더·소속 노트를 삭제 폴더의 부모로 승격(루트면 NULL). 승격 자식의 이름이
/// 새 형제와 겹치면 `unique_name`으로 ` (n)` 접미(R6). 노트 updated_at 불변.
pub fn delete(store: &Store, id: FolderId) -> StorageResult<bool> {
    store.write_tx(|tx| {
        let sid = id_to_string(&id)?;
        let Some(parent) = parent_of(tx, &sid)? else { return Ok(false) };
        let mut taken: Vec<String> = {
            let mut st = tx.prepare("SELECT name FROM folders WHERE parent_id IS ?1 AND id <> ?2")?;
            let rows = st.query_map(params![parent, sid], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<_, _>>()?
        };
        let children: Vec<(String, String)> = {
            let mut st = tx.prepare("SELECT id, name FROM folders WHERE parent_id = ?1 ORDER BY name COLLATE NOCASE, id")?;
            let rows = st.query_map([&sid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        for (cid, cname) in children {
            let newname = fit_unique(&cname, &taken);
            tx.execute("UPDATE folders SET parent_id = ?2, name = ?3 WHERE id = ?1", params![cid, parent, newname])?;
            taken.push(newname);
        }
        tx.execute("UPDATE notes SET folder_id = ?2 WHERE folder_id = ?1", params![sid, parent])?;
        tx.execute("DELETE FROM folders WHERE id = ?1", [&sid])?;
        Ok(true)
    })
}

pub fn list(store: &Store) -> StorageResult<Vec<Folder>> {
    let conn = store.reader()?;
    let mut st = conn.prepare("SELECT id, name, parent_id FROM folders")?;
    let rows = st.query_map([], |r| {
        Ok(Folder {
            id: id_from_string(&r.get::<_, String>(0)?).map_err(row_err)?,
            name: r.get(1)?,
            parent_id: r.get::<_, Option<String>>(2)?.map(|s| id_from_string(&s)).transpose().map_err(row_err)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

pub fn note_counts(store: &Store) -> StorageResult<FolderCounts> {
    let conn = store.reader()?;
    let mut st = conn.prepare("SELECT folder_id, count(*) FROM notes WHERE deleted_at IS NULL GROUP BY folder_id")?;
    let mut out = FolderCounts::default();
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let n: i64 = r.get(1)?;
        match r.get::<_, Option<String>>(0)? {
            None => out.unfiled = n as u32,
            Some(s) => {
                out.direct.insert(id_from_string(&s)?, n as u32);
            }
        }
    }
    Ok(out)
}

/// 노트 소속 변경 — `updated_at` 불변. 노트나 대상 폴더가 없으면 `Ok(false)`.
pub fn set_note_folder(store: &Store, note: NoteId, folder: Option<FolderId>) -> StorageResult<bool> {
    store.write_tx(|tx| {
        let fid = folder.map(|f| id_to_string(&f)).transpose()?;
        if let Some(f) = fid.as_deref() {
            if !exists(tx, f)? {
                return Ok(false);
            }
        }
        Ok(tx.execute("UPDATE notes SET folder_id = ?2 WHERE id = ?1", params![id_to_string(&note)?, fid])? > 0)
    })
}
