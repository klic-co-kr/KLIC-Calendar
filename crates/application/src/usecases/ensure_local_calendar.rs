//! EnsureLocalCalendar 유스케이스 — 기본 캘린더 시딩 (PRD §9.2:691).
//!
//! v1은 기본 캘린더를 필수로 요구한다. 시딩이 없는 신규 DB에서는
//! 이벤트 쓰기의 calendar FK 게이트가 전면 실패한다 — 그래서 빈
//! `calendars` 저장소에 로컬 정본("기본") 캘린더 1행을 보장한다.
//! 부팅 1회 호출 전제라 이미 캘린더가 있으면 아무것도 하지 않는다(멱등).

use domain::{AccountId, Calendar, CalendarColor, CalendarId, ProviderKind, SourceRef};

use crate::error::AppResult;
use crate::usecases::Usecases;

/// 저장소에 캘린더가 하나도 없으면 기본 캘린더를 시딩한다.
///
/// 구성은 domain `calendar.rs` 테스트의 선례를 따른다 — 로컬 계정 1행을
/// 함께 보장하고(events.calendar_id FK·계정 FK), `CalendarColor::
/// default_palette()`를 쓴다. 이미 캘린더가 있으면 저장소를 쓰지 않는다.
pub fn ensure_local_calendar(uc: &Usecases<'_>) -> AppResult<()> {
    if !uc.events.list_calendars()?.is_empty() {
        return Ok(());
    }
    let account = AccountId::generate();
    uc.events
        .ensure_account(account, ProviderKind::Local, Some("로컬"))?;
    let calendar = Calendar {
        id: CalendarId::generate(),
        source: SourceRef::local(account),
        title: "기본".to_string(),
        color: CalendarColor::default_palette(),
        visible: true,
    };
    uc.events.upsert_calendars(std::slice::from_ref(&calendar))?;
    Ok(())
}
