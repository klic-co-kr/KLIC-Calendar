//! Folder store port — 노트 폴더(v7 `folders`) 경계(스펙 N4). 검사 결과는 [`FolderWrite`] 값.

use std::sync::Arc;

use domain::{Folder, FolderId, NoteId};
use storage::Store;

use crate::error::AppResult;

pub use storage::folder_repository::{FolderCounts, FolderWrite};

pub trait FolderStore: Send + Sync {
    fn create(&self, folder: &Folder) -> AppResult<FolderWrite>;
    fn rename(&self, id: FolderId, name: &str) -> AppResult<FolderWrite>;
    fn move_to(&self, id: FolderId, new_parent: Option<FolderId>) -> AppResult<FolderWrite>;
    /// 자식·노트 승격 후 삭제. 없으면 false.
    fn delete(&self, id: FolderId) -> AppResult<bool>;
    fn list(&self) -> AppResult<Vec<Folder>>;
    fn note_counts(&self) -> AppResult<FolderCounts>;
    /// 노트 소속 변경(updated_at 불변). 노트·폴더 없으면 false.
    fn set_note_folder(&self, note: NoteId, folder: Option<FolderId>) -> AppResult<bool>;
}

pub struct StoreFolderStore {
    store: Arc<Store>,
}

impl StoreFolderStore {
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl FolderStore for StoreFolderStore {
    fn create(&self, folder: &Folder) -> AppResult<FolderWrite> {
        Ok(storage::folder_repository::create(&self.store, folder)?)
    }
    fn rename(&self, id: FolderId, name: &str) -> AppResult<FolderWrite> {
        Ok(storage::folder_repository::rename(&self.store, id, name)?)
    }
    fn move_to(&self, id: FolderId, new_parent: Option<FolderId>) -> AppResult<FolderWrite> {
        Ok(storage::folder_repository::move_to(&self.store, id, new_parent)?)
    }
    fn delete(&self, id: FolderId) -> AppResult<bool> {
        Ok(storage::folder_repository::delete(&self.store, id)?)
    }
    fn list(&self) -> AppResult<Vec<Folder>> {
        Ok(storage::folder_repository::list(&self.store)?)
    }
    fn note_counts(&self) -> AppResult<FolderCounts> {
        Ok(storage::folder_repository::note_counts(&self.store)?)
    }
    fn set_note_folder(&self, note: NoteId, folder: Option<FolderId>) -> AppResult<bool> {
        Ok(storage::folder_repository::set_note_folder(&self.store, note, folder)?)
    }
}
