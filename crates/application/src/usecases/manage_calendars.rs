//! 로컬 캘린더 생성·수정 유스케이스 — 사이드바 "캘린더 추가"·표시 토글·
//! 색 변경(§9.2 로컬 캘린더, §10.3 `calendars`).
//!
//! 계약:
//! - 생성은 **로컬 provider** 캘린더만 — 원격(provider) 캘린더는 동기화가
//!   소유한다. 로컬 계정은 기존 로컬 캘린더의 계정을 재사용하고, 없으면
//!   새로 보장한다(ensure_local_calendar와 같은 구성).
//! - 수정은 표시 여부(`visible`)는 모든 캘린더, 제목·색은 로컬만 허용한다
//!   (원격 캘린더의 제목·색은 다음 동기화가 덮어쓰므로 거부 — 사용자 오해 방지).
//! - 제목은 trim 후 1~60자, 색은 `#RRGGBB`.

use domain::{AccountId, Calendar, CalendarColor, CalendarId, ProviderKind, SourceRef};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::usecases::Usecases;

/// 로컬 캘린더 생성 입력.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateCalendarInput {
    pub title: String,
    /// `#RRGGBB`.
    pub color: String,
}

/// 캘린더 수정 입력 — `None` 필드는 유지.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateCalendarInput {
    pub id: CalendarId,
    pub title: Option<String>,
    pub color: Option<String>,
    pub visible: Option<bool>,
}

fn valid_title(raw: &str) -> AppResult<String> {
    let t = raw.trim();
    if t.is_empty() || t.chars().count() > 60 {
        return Err(AppError::InvalidInput("캘린더 이름은 1~60자여야 한다".into()));
    }
    Ok(t.to_string())
}

fn valid_color(raw: &str) -> AppResult<CalendarColor> {
    CalendarColor::new(raw.trim(), None)
        .ok_or_else(|| AppError::InvalidInput(format!("캘린더 색은 #RRGGBB여야 한다: {raw}")))
}

/// 로컬 캘린더를 만든다. 반환은 생성된 캘린더.
pub fn create_calendar(uc: &Usecases<'_>, input: CreateCalendarInput) -> AppResult<Calendar> {
    let title = valid_title(&input.title)?;
    let color = valid_color(&input.color)?;
    let existing = uc.events.list_calendars()?;
    let account: AccountId = match existing
        .iter()
        .find(|c| c.source.provider == ProviderKind::Local)
        .map(|c| c.source.account_id)
    {
        Some(a) => a,
        None => {
            let a = AccountId::generate();
            uc.events.ensure_account(a, ProviderKind::Local, Some("로컬"))?;
            a
        }
    };
    let calendar = Calendar {
        id: CalendarId::generate(),
        source: SourceRef::local(account),
        title,
        color,
        visible: true,
    };
    uc.events.upsert_calendars(std::slice::from_ref(&calendar))?;
    Ok(calendar)
}

/// 캘린더를 수정한다. 반환은 수정된 캘린더.
pub fn update_calendar(uc: &Usecases<'_>, input: UpdateCalendarInput) -> AppResult<Calendar> {
    let mut cal = uc
        .events
        .get_calendar(input.id)?
        .ok_or_else(|| AppError::NotFound(format!("calendars:{}", input.id)))?;
    let local = cal.source.provider == ProviderKind::Local;
    if (input.title.is_some() || input.color.is_some()) && !local {
        return Err(AppError::UnsupportedOperation);
    }
    if let Some(t) = &input.title {
        cal.title = valid_title(t)?;
    }
    if let Some(c) = &input.color {
        cal.color = valid_color(c)?;
    }
    if let Some(v) = input.visible {
        cal.visible = v;
    }
    uc.events.upsert_calendars(std::slice::from_ref(&cal))?;
    Ok(cal)
}
