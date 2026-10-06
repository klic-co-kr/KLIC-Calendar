//! Task repository port — 할 일 정본(`tasks` 테이블, PRD §9.0.2·§10.3)의
//! 영속화 경계. 로컬 할 일과 원격(Google Tasks) 할 일이 같은 정본을
//! 공유하며, 이 경계는 origin을 해석하지 않고 canonical [`Task`]만
//! 저장한다.

use std::sync::Arc;

use domain::TaskId;
use domain::Task;
use storage::Store;

use crate::error::AppResult;

/// 할 일 정본 영속화 경계.
pub trait TaskRepository: Send + Sync {
    /// 기본 목록(미완료 → 완료 순, due 오름차순).
    fn list(&self) -> AppResult<Vec<Task>>;

    /// 단일 조회. 없으면 `None`.
    fn get(&self, id: TaskId) -> AppResult<Option<Task>>;

    /// 스냅샷 upsert(멱등).
    fn upsert(&self, task: &Task) -> AppResult<()>;

    /// hard delete — tombstone 테이블은 이벤트 전용이다(§10.3). 근거는
    /// storage task_repository 모듈 문서. 행이 없으면 `Ok(false)`.
    fn delete(&self, id: TaskId) -> AppResult<bool>;
}

/// storage `Store` 기반 기본 구현.
pub struct StoreTaskRepository {
    store: Arc<Store>,
}

impl StoreTaskRepository {
    /// `Store`를 주입받아 만든다.
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl TaskRepository for StoreTaskRepository {
    fn list(&self) -> AppResult<Vec<Task>> {
        Ok(storage::task_repository::list(&self.store)?)
    }

    fn get(&self, id: TaskId) -> AppResult<Option<Task>> {
        Ok(storage::task_repository::get(&self.store, id)?)
    }

    fn upsert(&self, task: &Task) -> AppResult<()> {
        Ok(storage::task_repository::upsert(&self.store, task)?)
    }

    fn delete(&self, id: TaskId) -> AppResult<bool> {
        Ok(storage::task_repository::delete(&self.store, id)?)
    }
}
