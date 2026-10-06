//! 캘린더 이벤트 provider port (PRD §9 — Phase 1).
//!
//! 읽기와 쓰기를 한 trait에 두면 읽기 전용 provider(ICS)가 쓰기 메서드
//! 스텁 3개를 억지로 구현해야 하므로 [`EventReader`]와 [`EventWriter`]로
//! 나눈다 (PRD §9 개정). 지원 여부는 [`crate::capability::ProviderCapabilities`]
//! 로 선언하고 UI가 이를 보여준다 (ADR-008).
//!
//! 정규화 위치 계약 (PRD §9.3): adapter는 Remote DTO parsing, timezone
//! 변환, recurrence parsing, color mapping, attendee/reminder
//! normalization, revision 추출, canonical Event 생성을 모두 내부에서
//! 해결한다 — 이 trait의 경계를 넘는 것은 canonical 타입뿐이다.

use crate::capability::ProviderCapabilities;
use crate::error::ProviderResult;
use crate::request::{CreateEvent, DeleteEvent, SyncPage, SyncRequest, UpdateEvent};
use domain::{AccountId, Calendar, Event, ProviderKind};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

/// provider 자기 서명 (PRD §9 `EventReader::descriptor`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderDescriptor {
    /// provider 종류 — v1 컷오프: Local + ICS + Google Calendar + Google
    /// Tasks + Microsoft Graph, CalDAV는 v1.x, Notion은 v2+ (PRD §9.2).
    pub provider: ProviderKind,
    /// 사람이 읽는 표시명 (설정 화면·계정 목록용).
    pub display_name: String,
}

/// provider에 연결된 계약 메타데이터 (PRD §9 `EventReader::accounts`).
///
/// canonical `Account` 타입은 domain이 아직 소유하지 않아 port 쪽에
/// 둔다 — 식별은 domain [`AccountId`](domain::id::AccountId) newtype으로
/// 하고 원격 계정 표현이 필요해지면 domain으로 승격시킨다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub account_id: AccountId,
    /// 어떤 provider의 계정인지 (§8.1 — 로컬 계정은 `ProviderKind::Local`).
    pub provider: ProviderKind,
    /// 표시명 (예: 이메일 주소).
    pub title: String,
}

/// 모든 provider가 구현하는 읽기 계약. ICS 같은 읽기 전용 provider는
/// 이것만 구현한다 (PRD §9).
#[async_trait]
pub trait EventReader: Send + Sync {
    fn descriptor(&self) -> ProviderDescriptor;

    fn capabilities(&self) -> ProviderCapabilities;

    /// 연결된 계정 목록.
    async fn accounts(&self) -> ProviderResult<Vec<Account>>;

    /// 계정이 노출하는 캘린더(컬렉션) 목록.
    async fn calendars(&self, account: AccountId) -> ProviderResult<Vec<Calendar>>;

    /// 동기화 — request.time_min/time_max 창으로 canonical 이벤트를
    /// 페이지 단위로 반환한다 (PRD §9, §10.4).
    async fn sync(&self, request: SyncRequest) -> ProviderResult<SyncPage>;
}

/// 쓰기 가능 provider만 구현하는 계약. 지원 여부는
/// [`ProviderCapabilities::create`]·[`ProviderCapabilities::update`]·
/// [`ProviderCapabilities::delete`]로 선언한다 (PRD §9).
#[async_trait]
pub trait EventWriter: Send + Sync {
    async fn create_event(&self, request: CreateEvent) -> ProviderResult<Event>;

    async fn update_event(&self, request: UpdateEvent) -> ProviderResult<Event>;

    async fn delete_event(&self, request: DeleteEvent) -> ProviderResult<()>;
}
