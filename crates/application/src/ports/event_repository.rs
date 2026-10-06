//! Event repository port — storage `Store`를 감싸는 경계 (PRD §24
//! ports/event_repository.rs).
//!
//! 이 port는 provider-api의 port가 아니다(PRD §9의 `EventReader`와 무관).
//! application 유스케이스가 필요로 하는 이벤트·캘린더·계정·cursor 영속화를
//! 한 경계로 좁혀, 유스케이스가 storage 함수를 직접 알지 못하게 한다.
//! 구현체는 두 종류다:
//!
//! - [`StoreEventRepository`] — storage crate의 repository 함수를 감싸는
//!   기본 구현(application이 storage에 직접 의존하므로 이 crate 안에 둔다).
//! - 테스트·향후 교체 구현 — 같은 trait을 구현해 주입한다.
//!
//! 오류는 이 경계에서 [`AppError`](crate::error::AppError)로 번역된다
//! (PRD §27 변환 계층).

use std::sync::Arc;

use domain::{AccountId, Calendar, CalendarId, Event, EventId, ProviderKind, TimeRange};
use storage::event_repository::{TombstoneKey, TombstoneRecord};
use storage::Store;

use crate::error::AppResult;

/// 계정 스코프 sync cursor의 종류 식별자 — provider별 토큰은 불투명
/// 문자열이므로 종류만 이 계층이 안다 (PRD §9.0.1).
pub const CURSOR_KIND: &str = "sync";

/// 이벤트·캘린더·계정·cursor 영속화 경계.
pub trait EventRepository: Send + Sync {
    // ── events ──

    /// 조회창 후보 질의 (§10.4). storage의 후보 스크리닝 결과이며 정밀
    /// 판정(회차 전개)은 유스케이스가 domain으로 수행한다.
    fn query_range(&self, window: &TimeRange) -> AppResult<Vec<Event>>;

    /// 전수 제목 검색(계획 2026-09-10-search-events) — 창 밖 과거·미래
    /// 포함. 반복 일정은 원본 1회(회차 미전개 — 인사이트와 동일 판정).
    fn search(&self, query: &str, limit: u32) -> AppResult<Vec<Event>>;

    /// 단일 이벤트 조회. 없으면 `None`.
    fn get(&self, id: EventId) -> AppResult<Option<Event>>;

    /// 스냅샷 upsert. 삭제 확정(tombstone) 대상 쓰기는 저장소가 거부한다.
    fn upsert(&self, event: &Event) -> AppResult<()>;

    /// 로컬 삭제 + tombstone 표식 (§10.3). 행이 없으면 `Ok(false)`.
    fn delete(&self, id: EventId) -> AppResult<bool>;

    /// 명시적 부활 경로 — tombstone 제거 후 upsert (§10.3).
    fn restore(&self, event: &Event) -> AppResult<()>;

    /// tombstone 전체 조회(GC 스캔·부활 방지 판정 원본).
    fn tombstones(&self) -> AppResult<Vec<TombstoneRecord>>;

    /// provider 영구삭제가 확인된 tombstone만 제거한다 (§10.3 GC —
    /// 확인은 application·provider 몫).
    fn purge_tombstones(&self, keys: &[TombstoneKey]) -> AppResult<usize>;

    // ── calendars · accounts ──

    /// 계정을 없으면 만들고 있으면 표시명을 갱신한다(멱등, §10.3).
    fn ensure_account(
        &self,
        account: AccountId,
        provider: ProviderKind,
        display_name: Option<&str>,
    ) -> AppResult<()>;

    /// 캘린더 메타데이터 upsert — sync 경로가 이벤트 upsert 전에 호출한다
    /// (events.calendar_id FK 요구).
    fn upsert_calendars(&self, calendars: &[Calendar]) -> AppResult<()>;

    /// 캘린더 조회 — capability 게이트가 소유 계정을 판정할 때 쓴다.
    fn get_calendar(&self, id: CalendarId) -> AppResult<Option<Calendar>>;

    /// 캘린더 전체 목록 — 설정 체크리스트·EventDetail 표시명·생성 폼
    /// 셀렉트가 쓴다(`AppCommand::ListCalendars`, Phase 5 확장).
    fn list_calendars(&self) -> AppResult<Vec<Calendar>>;

    /// 계정 연결 해제 — 로컬 사본 전체 삭제(원격 무접촉). 기본 구현은
    /// 미지원(테스트 더블 호환).
    fn purge_account(&self, _account: AccountId) -> AppResult<usize> {
        Err(crate::error::AppError::UnsupportedOperation)
    }

    /// 캘린더 1개 제거 — 그 캘린더의 로컬 사본(일정·커서)과 캘린더 행. 원격 무접촉.
    fn purge_calendar(&self, _calendar: CalendarId) -> AppResult<usize> {
        Err(crate::error::AppError::UnsupportedOperation)
    }

    // ── sync cursor (계정 스코프, §10.4) ──

    /// 계정의 증분 cursor. 없으면 `None`(창 전체 동기화).
    fn get_cursor(&self, account: AccountId) -> AppResult<Option<String>>;

    /// cursor 기록(멱등 upsert).
    fn set_cursor(&self, account: AccountId, value: &str) -> AppResult<()>;

    /// cursor 무효화 — full resync fallback의 전제 (§10.4).
    fn clear_cursor(&self, account: AccountId) -> AppResult<()>;
}

/// storage `Store` 기반 기본 구현. 저장소 오류는 이 경계에서
/// [`AppError`](crate::error::AppError)로 번역된다(PRD §27).
pub struct StoreEventRepository {
    store: Arc<Store>,
}

impl StoreEventRepository {
    /// `Store`를 주입받아 만든다.
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl EventRepository for StoreEventRepository {
    fn query_range(&self, window: &TimeRange) -> AppResult<Vec<Event>> {
        Ok(storage::event_repository::query_range(&self.store, window)?)
    }

    fn search(&self, query: &str, limit: u32) -> AppResult<Vec<Event>> {
        Ok(storage::event_repository::search_events(&self.store, query, limit as usize)?)
    }

    fn get(&self, id: EventId) -> AppResult<Option<Event>> {
        Ok(storage::event_repository::get(&self.store, id)?)
    }

    fn upsert(&self, event: &Event) -> AppResult<()> {
        Ok(storage::event_repository::upsert(&self.store, event)?)
    }

    fn delete(&self, id: EventId) -> AppResult<bool> {
        Ok(storage::event_repository::delete(&self.store, id)?)
    }

    fn restore(&self, event: &Event) -> AppResult<()> {
        Ok(storage::event_repository::restore(&self.store, event)?)
    }

    fn tombstones(&self) -> AppResult<Vec<TombstoneRecord>> {
        Ok(storage::event_repository::tombstones(&self.store)?)
    }

    fn purge_tombstones(&self, keys: &[TombstoneKey]) -> AppResult<usize> {
        Ok(storage::event_repository::purge_tombstones_confirmed(
            &self.store, keys,
        )?)
    }

    fn ensure_account(
        &self,
        account: AccountId,
        provider: ProviderKind,
        display_name: Option<&str>,
    ) -> AppResult<()> {
        Ok(storage::calendar_repository::upsert_account(
            &self.store,
            account,
            provider,
            display_name,
        )?)
    }

    fn upsert_calendars(&self, calendars: &[Calendar]) -> AppResult<()> {
        for calendar in calendars {
            storage::calendar_repository::upsert(&self.store, calendar)?;
        }
        Ok(())
    }

    fn get_calendar(&self, id: CalendarId) -> AppResult<Option<Calendar>> {
        Ok(storage::calendar_repository::get(&self.store, id)?)
    }

    fn list_calendars(&self) -> AppResult<Vec<Calendar>> {
        Ok(storage::calendar_repository::list(&self.store)?)
    }

    fn purge_account(&self, account: AccountId) -> AppResult<usize> {
        Ok(storage::calendar_repository::purge_account(&self.store, account)?)
    }

    fn purge_calendar(&self, calendar: CalendarId) -> AppResult<usize> {
        Ok(storage::calendar_repository::purge_calendar(&self.store, calendar)?)
    }

    fn get_cursor(&self, account: AccountId) -> AppResult<Option<String>> {
        let scope = storage::cursor_repository::CursorScope { account_id: account, calendar_id: None };
        Ok(storage::cursor_repository::get(&self.store, &scope, CURSOR_KIND)?)
    }

    fn set_cursor(&self, account: AccountId, value: &str) -> AppResult<()> {
        let scope = storage::cursor_repository::CursorScope { account_id: account, calendar_id: None };
        Ok(storage::cursor_repository::set(&self.store, &scope, CURSOR_KIND, value)?)
    }

    fn clear_cursor(&self, account: AccountId) -> AppResult<()> {
        let scope = storage::cursor_repository::CursorScope { account_id: account, calendar_id: None };
        storage::cursor_repository::clear(&self.store, &scope, Some(CURSOR_KIND))?;
        Ok(())
    }
}
