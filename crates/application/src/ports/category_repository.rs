//! 카테고리 저장 port (v9 — 계획 2026-10-04).
//!
//! 카테고리는 로컬 전용 표시 주석이므로 이 경계에 원격 전파·outbox
//! 경로가 없다. `assign`은 storage의 배정 전용 경로(upsert 우회,
//! `storage::category_repository` 모듈 계약)를 그대로 좁혀 노출한다 —
//! 이벤트 upsert는 `events.category_id`를 건드리지 않는다(동기화 보존).
//!
//! 구현체는 [`StoreCategoryRepository`](storage Store 래핑) 하나며,
//! [`EventRepository`](crate::ports::EventRepository)와 같은 오류 번역
//! 규약(storage 오류 → [`AppError`](crate::error::AppError))을 따른다.

use domain::{Category, CategoryId, EventId};

use crate::error::AppResult;

/// 카테고리 영속화 경계.
pub trait CategoryRepository: Send + Sync {
    /// 전체 목록 — 생성순(created_at, id).
    fn list(&self) -> AppResult<Vec<Category>>;
    /// 단일 조회. 없으면 `None`.
    fn get(&self, id: CategoryId) -> AppResult<Option<Category>>;
    fn insert(&self, c: &Category) -> AppResult<()>;
    /// 행이 없으면 `false`.
    fn update(&self, c: &Category) -> AppResult<bool>;
    /// 배정 해제 + 삭제, 트랜잭션. 반환 = 삭제 행 수.
    fn delete(&self, id: CategoryId) -> AppResult<usize>;
    /// 배정 전용 경로(upsert 우회). false = 대상 이벤트 없음.
    fn assign(&self, event_id: EventId, category_id: Option<CategoryId>) -> AppResult<bool>;
    /// 이 카테고리가 배정된 이벤트 수.
    fn count_events(&self, id: CategoryId) -> AppResult<usize>;
}

/// storage `Store` 기반 기본 구현.
pub struct StoreCategoryRepository {
    store: std::sync::Arc<storage::Store>,
}

impl StoreCategoryRepository {
    /// `Store`를 주입받아 만든다.
    pub fn new(store: std::sync::Arc<storage::Store>) -> Self {
        Self { store }
    }
}

impl CategoryRepository for StoreCategoryRepository {
    fn list(&self) -> AppResult<Vec<Category>> {
        Ok(storage::category_repository::list(&self.store)?)
    }
    fn get(&self, id: CategoryId) -> AppResult<Option<Category>> {
        Ok(storage::category_repository::get(&self.store, id)?)
    }
    fn insert(&self, c: &Category) -> AppResult<()> {
        Ok(storage::category_repository::insert(&self.store, c)?)
    }
    fn update(&self, c: &Category) -> AppResult<bool> {
        Ok(storage::category_repository::update(&self.store, c)?)
    }
    fn delete(&self, id: CategoryId) -> AppResult<usize> {
        Ok(storage::category_repository::delete(&self.store, id)?)
    }
    fn assign(&self, event_id: EventId, category_id: Option<CategoryId>) -> AppResult<bool> {
        Ok(storage::category_repository::assign(&self.store, event_id, category_id)?)
    }
    fn count_events(&self, id: CategoryId) -> AppResult<usize> {
        Ok(storage::category_repository::count_events(&self.store, id)?)
    }
}
