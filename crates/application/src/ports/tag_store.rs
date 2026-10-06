//! Tag store port — 노트 태그(v7 `tags`·`note_tags`) 경계(스펙 N4).

use std::collections::HashMap;
use std::sync::Arc;

use domain::{NoteId, TagCount};
use storage::Store;

use crate::error::AppResult;

pub trait TagStore: Send + Sync {
    /// 정규화된 태그로 전량 교체. 노트 없으면 false.
    fn set_note_tags(&self, note: NoteId, tags: &[String]) -> AppResult<bool>;
    fn tags_for(&self, notes: &[NoteId]) -> AppResult<HashMap<NoteId, Vec<String>>>;
    fn list_counts(&self) -> AppResult<Vec<TagCount>>;
    /// 태그 이름 바꾸기(배치 5 §3) — 전 노트. 바꾼 연결 수.
    fn rename_tag(&self, old: &str, new: &str) -> AppResult<usize>;
    /// 태그 삭제(배치 5 §3) — 전 노트에서 뗀다. 떼낸 연결 수.
    fn delete_tag(&self, tag: &str) -> AppResult<usize>;
}

pub struct StoreTagStore {
    store: Arc<Store>,
}

impl StoreTagStore {
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl TagStore for StoreTagStore {
    fn set_note_tags(&self, note: NoteId, tags: &[String]) -> AppResult<bool> {
        Ok(storage::tag_repository::set_note_tags(&self.store, note, tags)?)
    }
    fn tags_for(&self, notes: &[NoteId]) -> AppResult<HashMap<NoteId, Vec<String>>> {
        Ok(storage::tag_repository::tags_for(&self.store, notes)?)
    }
    fn list_counts(&self) -> AppResult<Vec<TagCount>> {
        Ok(storage::tag_repository::list_counts(&self.store)?)
    }
    fn rename_tag(&self, old: &str, new: &str) -> AppResult<usize> {
        Ok(storage::tag_repository::rename(&self.store, old, new)?)
    }
    fn delete_tag(&self, tag: &str) -> AppResult<usize> {
        Ok(storage::tag_repository::delete(&self.store, tag)?)
    }
}
