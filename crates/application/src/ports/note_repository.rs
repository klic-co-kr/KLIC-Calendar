//! Note repository port — 로컬 구조화 노트(v4 `notes`) 영속화 경계.

use std::sync::Arc;

use domain::chrono::{DateTime, FixedOffset, NaiveDate};
use domain::{EventId, Note, NoteFilter, NoteId, NoteKind, TrashEntry};
use storage::Store;

use crate::error::AppResult;

pub trait NoteRepository: Send + Sync {
    fn get(&self, id: NoteId) -> AppResult<Option<Note>>;
    fn find_daily(&self, date: NaiveDate) -> AppResult<Option<Note>>;
    /// 날짜 슬롯(업무일지·주간보고).
    fn find_dated(&self, kind: NoteKind, date: NaiveDate) -> AppResult<Option<Note>>;
    fn find_meeting(&self, event_id: EventId, date: NaiveDate) -> AppResult<Option<Note>>;
    /// [start, end) 날짜 범위.
    fn list_range(&self, start: NaiveDate, end: NaiveDate) -> AppResult<Vec<Note>>;
    fn upsert(&self, note: &Note) -> AppResult<()>;
    /// 제목·본문 검색(최신 날짜순) — 3글자 이상 FTS. `filter`는 폴더(하위 포함)∧태그.
    fn search(&self, query: &str, limit: u32, filter: &NoteFilter) -> AppResult<Vec<Note>>;
    fn delete(&self, id: NoteId) -> AppResult<bool>;
    /// 최근 수정순(고정 우선), [offset, offset+limit), 필터 적용.
    fn list_recent(&self, kinds: &[NoteKind], limit: u32, offset: u32, filter: &NoteFilter) -> AppResult<Vec<Note>>;
    /// 고정 토글 — 행이 없으면 false.
    fn set_pinned(&self, id: NoteId, pinned: bool) -> AppResult<bool>;
    /// 휴지통 목록(최근 삭제순).
    fn list_trash(&self, limit: u32, offset: u32) -> AppResult<Vec<TrashEntry>>;
    /// 휴지통으로(soft delete) — 행이 없거나 이미 휴지통이면 false.
    fn trash_note(&self, id: NoteId, now: DateTime<FixedOffset>) -> AppResult<bool>;
    /// 휴지통에서 복원 — 살아 있는 같은 슬롯 노트가 있으면 저장소 제약 오류.
    fn restore_note(&self, id: NoteId) -> AppResult<bool>;
    /// 휴지통 비우기 — 완전 삭제한 노트 수.
    fn empty_trash(&self) -> AppResult<usize>;
}

/// storage `Store` 기반 기본 구현.
pub struct StoreNoteRepository {
    store: Arc<Store>,
}

impl StoreNoteRepository {
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl NoteRepository for StoreNoteRepository {
    fn get(&self, id: NoteId) -> AppResult<Option<Note>> {
        Ok(storage::note_repository::get(&self.store, id)?)
    }
    fn find_daily(&self, date: NaiveDate) -> AppResult<Option<Note>> {
        Ok(storage::note_repository::find_daily(&self.store, date)?)
    }
    fn find_dated(&self, kind: NoteKind, date: NaiveDate) -> AppResult<Option<Note>> {
        Ok(storage::note_repository::find_dated(&self.store, kind, date)?)
    }
    fn find_meeting(&self, event_id: EventId, date: NaiveDate) -> AppResult<Option<Note>> {
        Ok(storage::note_repository::find_meeting(&self.store, event_id, date)?)
    }
    fn list_range(&self, start: NaiveDate, end: NaiveDate) -> AppResult<Vec<Note>> {
        Ok(storage::note_repository::list_range(&self.store, start, end)?)
    }
    fn upsert(&self, note: &Note) -> AppResult<()> {
        Ok(storage::note_repository::upsert(&self.store, note)?)
    }
    fn search(&self, query: &str, limit: u32, filter: &NoteFilter) -> AppResult<Vec<Note>> {
        Ok(storage::note_repository::search(&self.store, query, limit, filter)?)
    }
    fn delete(&self, id: NoteId) -> AppResult<bool> {
        Ok(storage::note_repository::delete(&self.store, id)?)
    }
    fn list_recent(&self, kinds: &[NoteKind], limit: u32, offset: u32, filter: &NoteFilter) -> AppResult<Vec<Note>> {
        Ok(storage::note_repository::list_recent(&self.store, kinds, limit, offset, filter)?)
    }
    fn set_pinned(&self, id: NoteId, pinned: bool) -> AppResult<bool> {
        Ok(storage::note_repository::set_pinned(&self.store, id, pinned)?)
    }
    fn list_trash(&self, limit: u32, offset: u32) -> AppResult<Vec<TrashEntry>> {
        Ok(storage::note_repository::list_trash(&self.store, limit, offset)?)
    }
    fn trash_note(&self, id: NoteId, now: DateTime<FixedOffset>) -> AppResult<bool> {
        Ok(storage::note_repository::trash(&self.store, id, now)?)
    }
    fn restore_note(&self, id: NoteId) -> AppResult<bool> {
        Ok(storage::note_repository::restore(&self.store, id)?)
    }
    fn empty_trash(&self) -> AppResult<usize> {
        Ok(storage::note_repository::empty_trash(&self.store)?)
    }
}
