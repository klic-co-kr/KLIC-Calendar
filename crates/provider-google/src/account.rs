//! 계정 단위 Google provider — 한 계정의 여러 캘린더를 인스턴스 하나로.
//!
//! [`GoogleCalendarProvider`]는 (계정 1 × 캘린더 1) 바인딩이다. registry는
//! 계정당 인스턴스 하나를 기대하므로(application `DynamicProviderRegistry`),
//! 선택한 캘린더들을 이 합성 인스턴스가 묶는다.
//!
//! - `calendars()` — 캘린더별 결과를 이어 붙인다.
//! - `sync()` — 캘린더별로 돌리고, 커서는 캘린더별 syncToken을 JSON 맵으로
//!   합쳐 하나의 [`SyncCursor`]로 돌려준다. 한 캘린더의 실패는 전체 실패다
//!   (§0.2 — 부분 성공을 "빈 결과 = 성공"으로 위장하지 않는다).
//! - 쓰기 — 생성·수정은 `event.calendar_id`로, 삭제는 동기화 중 모은
//!   remote_id → 캘린더 맵으로 라우팅한다. 맵에 없으면 캘린더를 순서대로
//!   시도한다(404는 멱등 성공이므로 첫 성공이 정답이 아닐 수 있어 primary 우선).

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use domain::{AccountId, Calendar, CalendarId, Event, ProviderKind};
use provider_api::{
    Account, CreateEvent, DeleteEvent, EventReader, EventWriter, ProviderCapabilities,
    ProviderDescriptor, ProviderError, ProviderResult, SyncCursor, SyncPage, SyncRequest,
    UpdateEvent,
};

use crate::provider::GoogleCalendarProvider;

type BoxFut<'a, T> = Pin<Box<dyn Future<Output = ProviderResult<T>> + Send + 'a>>;

/// 한 계정의 선택 캘린더 묶음.
pub struct GoogleAccountProvider {
    account_id: AccountId,
    title: String,
    /// (로컬 캘린더 id, 원격 캘린더 id, 단일 provider) — 첫 항목이 primary.
    calendars: Vec<(CalendarId, String, GoogleCalendarProvider)>,
    /// remote event id → 로컬 캘린더 id (삭제 라우팅).
    owner: Mutex<HashMap<String, CalendarId>>,
}

impl GoogleAccountProvider {
    pub fn new(
        account_id: AccountId,
        title: impl Into<String>,
        calendars: Vec<(CalendarId, String, GoogleCalendarProvider)>,
    ) -> Self {
        Self { account_id, title: title.into(), calendars, owner: Mutex::new(HashMap::new()) }
    }

    fn by_calendar(&self, id: CalendarId) -> Option<&GoogleCalendarProvider> {
        self.calendars.iter().find(|(c, _, _)| *c == id).map(|(_, _, p)| p)
    }
}

/// 합성 커서 인코딩 — `{"<remote cal id>": "<syncToken>", ...}`.
pub fn encode_cursor(map: &HashMap<String, String>) -> Option<SyncCursor> {
    if map.is_empty() {
        return None;
    }
    let mut sorted: Vec<(&String, &String)> = map.iter().collect();
    sorted.sort();
    let obj: serde_json::Map<String, serde_json::Value> =
        sorted.into_iter().map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone()))).collect();
    SyncCursor::new(serde_json::Value::Object(obj).to_string())
}

/// 합성 커서 해석 — 형식이 아니면 빈 맵(= 전체 동기화).
pub fn decode_cursor(c: Option<&SyncCursor>) -> HashMap<String, String> {
    c.and_then(|c| serde_json::from_str::<HashMap<String, String>>(&c.0).ok()).unwrap_or_default()
}

impl EventReader for GoogleAccountProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor { provider: ProviderKind::GoogleCalendar, display_name: self.title.clone() }
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities::read_write_full()
    }

    fn accounts<'life0, 'async_trait>(&'life0 self) -> BoxFut<'async_trait, Vec<Account>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Ok(vec![Account {
                account_id: self.account_id,
                provider: ProviderKind::GoogleCalendar,
                title: self.title.clone(),
            }])
        })
    }

    fn calendars<'life0, 'async_trait>(&'life0 self, account: AccountId) -> BoxFut<'async_trait, Vec<Calendar>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            let mut out = Vec::new();
            for (_, _, p) in &self.calendars {
                out.extend(p.calendars(account).await?);
            }
            Ok(out)
        })
    }

    fn sync<'life0, 'async_trait>(&'life0 self, request: SyncRequest) -> BoxFut<'async_trait, SyncPage>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            if request.account_id != self.account_id {
                return Err(ProviderError::ProviderUnavailable);
            }
            let prev = decode_cursor(request.cursor.as_ref());
            let mut next: HashMap<String, String> = HashMap::new();
            let mut events = Vec::new();
            let mut owner = HashMap::new();
            for (cal_id, remote, p) in &self.calendars {
                let sub = SyncRequest {
                    cursor: prev.get(remote).and_then(|t| SyncCursor::new(t.clone())),
                    ..request.clone()
                };
                let page = p.sync(sub).await?;
                if let Some(c) = page.next_cursor {
                    next.insert(remote.clone(), c.0);
                }
                for e in &page.events {
                    if let Some(r) = &e.source.remote_id {
                        owner.insert(r.clone(), *cal_id);
                    }
                }
                events.extend(page.events);
            }
            if let Ok(mut g) = self.owner.lock() {
                g.extend(owner);
            }
            Ok(SyncPage { events, next_cursor: encode_cursor(&next) })
        })
    }
}

impl EventWriter for GoogleAccountProvider {
    fn create_event<'life0, 'async_trait>(&'life0 self, request: CreateEvent) -> BoxFut<'async_trait, Event>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            let p = self.by_calendar(request.event.calendar_id).ok_or(ProviderError::ProviderUnavailable)?;
            let cal = request.event.calendar_id;
            let created = p.create_event(request).await?;
            if let (Some(r), Ok(mut g)) = (&created.source.remote_id, self.owner.lock()) {
                g.insert(r.clone(), cal);
            }
            Ok(created)
        })
    }

    fn update_event<'life0, 'async_trait>(&'life0 self, request: UpdateEvent) -> BoxFut<'async_trait, Event>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            let p = self.by_calendar(request.event.calendar_id).ok_or(ProviderError::ProviderUnavailable)?;
            p.update_event(request).await
        })
    }

    fn delete_event<'life0, 'async_trait>(&'life0 self, request: DeleteEvent) -> BoxFut<'async_trait, ()>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            let known = request
                .source
                .remote_id
                .as_ref()
                .and_then(|r| self.owner.lock().ok().and_then(|g| g.get(r).copied()));
            if let Some(p) = known.and_then(|c| self.by_calendar(c)) {
                return p.delete_event(request).await;
            }
            // 맵에 없음(재시작 직후 등) — primary(첫 캘린더)로.
            let (_, _, p) = self.calendars.first().ok_or(ProviderError::ProviderUnavailable)?;
            p.delete_event(request).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_roundtrip_and_garbage() {
        let mut m = HashMap::new();
        m.insert("primary".to_string(), "tok-a".to_string());
        m.insert("team@group.calendar.google.com".to_string(), "tok-b".to_string());
        let c = encode_cursor(&m).unwrap();
        assert_eq!(decode_cursor(Some(&c)), m);
        assert!(encode_cursor(&HashMap::new()).is_none());
        // 단일 provider 시절의 raw syncToken → 빈 맵(전체 동기화로 안전 폴백).
        assert!(decode_cursor(SyncCursor::new("CPDAlvWDx70CEPDAlvWDx70CGAU").as_ref()).is_empty());
    }
}
