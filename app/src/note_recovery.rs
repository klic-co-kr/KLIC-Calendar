//! 종료 시 확정 실패 노트의 복구 파일(`data_dir/note-drafts/<id>.json`)·부팅 복원·빈 memo 정리.

use std::path::{Path, PathBuf};

use application::{NaiveDate, NoteId, NoteKind};
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

pub const DIR: &str = "note-drafts";

/// 복구 파일 1개의 직렬화 형식 — 문서의 최신 본문과 원래 대상.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recovery {
    pub target_kind: String,
    pub date: NaiveDate,
    pub event_id: Option<String>,
    pub title: String,
    pub id: String,
    pub body: String,
}

impl Recovery {
    pub fn from_doc(d: &crate::note_tabs::TabDoc) -> Self {
        Recovery {
            target_kind: d.target.kind.as_str().into(),
            date: d.target.date,
            event_id: d.target.event_id.map(|e| e.to_string()),
            title: d.target.title.clone(),
            id: d.draft_id.to_string(),
            body: d.latest.clone(),
        }
    }
    /// 원래 대상으로 되돌린다 — id·event_id가 파싱 불가면 None(깨진 파일 취급).
    pub fn target(&self) -> Option<crate::notes::NoteTarget> {
        let kind = NoteKind::parse(&self.target_kind)?;
        let id = NoteId(ulid::Ulid::from_string(&self.id).ok()?);
        let event_id = match &self.event_id {
            Some(s) => Some(application::EventId(ulid::Ulid::from_string(s).ok()?)),
            None => None,
        };
        Some(crate::notes::NoteTarget { kind, date: self.date, event_id, title: self.title.clone(), when: String::new(), id: Some(id), folder: None })
    }
}

/// 임시 파일 경유 원자적 쓰기 — kill -9 중간에도 반쪽 JSON이 남지 않게.
pub fn write_in(root: &Path, d: &crate::note_tabs::TabDoc) -> Result<PathBuf, String> {
    let dir = root.join(DIR);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.json", d.draft_id));
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(&Recovery::from_doc(d)).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// 복구 파일 목록 — 읽기·파싱에 실패한 파일(깨진 파일)은 건너뛴다.
pub fn list_in(root: &Path) -> Vec<(PathBuf, Recovery)> {
    let Ok(rd) = std::fs::read_dir(root.join(DIR)) else { return Vec::new() };
    rd.filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| {
            let r = serde_json::from_slice::<Recovery>(&std::fs::read(&p).ok()?).ok()?;
            Some((p, r))
        })
        .collect()
}

/// 성공·실패를 가리지 않고 조용히 지운다(복구 완료의 마무리).
pub fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// 부팅 — 복구 파일을 원래 대상으로 초안 저장하고 탭으로 연다. 성공한 파일만 지운다.
pub fn restore_on_boot(ui: &mut crate::state::UiState) {
    let root = crate::context::data_dir_current();
    let mut n = 0;
    for (path, r) in list_in(&root) {
        let Some(t) = r.target() else { continue };
        let existing = crate::notes::load(&t);
        let id = t.id.expect("복구 대상은 id 보유");
        if crate::notes::save_draft(&t, existing.as_ref(), id, &r.body).is_ok() {
            remove(&path);
            n += 1;
            let loaded = crate::notes::load(&t);
            crate::notes::open_in_workspace(ui, t, loaded);
        }
    }
    if n > 0 {
        ui.notice.set(Some(format!("지난 종료 때 저장하지 못한 메모 {n}개를 복구해 메모 화면에 열었습니다")));
    }
}

/// 부팅 — 초안 저장 후 확정 전에 종료돼 남은 빈 memo(탭에 없는 것) 정리(스펙 4장 7번).
pub fn cleanup_empty_memos(ui: &crate::state::UiState) {
    use application::{AppCommand, CommandEffect};
    let tabs = ui.note_tabs.peek().clone();
    let Ok(CommandEffect::Notes(list)) = crate::context::ctx().service.dispatch(AppCommand::ListRecentNotes { kinds: vec![NoteKind::Memo], limit: 1000, offset: 0, folder: application::FolderFilter::All, tag: None }) else { return };
    // 스크래치패드(하나뿐인 임시 메모)는 비어 있어도 지우지 않는다 — KV id가 스테일이 되어 연속성이 깨진다.
    let scratch = crate::notes::read_scratchpad_id_pub();
    for n in list.into_iter().filter(|n| n.is_empty() && !tabs.contains(n.id) && Some(n.id) != scratch) {
        let _ = crate::context::ctx().service.dispatch(AppCommand::DeleteNote(n.id));
        crate::note_render::remove_all(&n.id.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(body: &str) -> crate::note_tabs::TabDoc {
        let d = application::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let mut x = crate::note_tabs::TabDoc::fresh(crate::notes::NoteTarget::new_memo(application::NoteId::generate(), d, None), None, String::new());
        x.latest = body.into();
        x
    }

    #[test]
    fn 쓰고_읽고_지운다() {
        let dir = tempfile::tempdir().unwrap();
        let d = doc("한글 本文 中文");
        let p = write_in(dir.path(), &d).unwrap();
        let got = list_in(dir.path());
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].1.body, "한글 本文 中文");
        assert_eq!(got[0].1.id, d.draft_id.to_string());
        remove(&p);
        assert!(list_in(dir.path()).is_empty());
    }

    #[test]
    fn 깨진_파일은_건너뛴다() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(DIR)).unwrap();
        std::fs::write(dir.path().join(DIR).join("x.json"), "{not json").unwrap();
        assert!(list_in(dir.path()).is_empty());
    }

    #[test]
    fn 대상_복원() {
        let d = doc("x");
        let r = Recovery::from_doc(&d);
        let t = r.target().unwrap();
        assert_eq!(t.kind, application::NoteKind::Memo);
        assert_eq!(t.id, Some(d.draft_id));
    }
}
