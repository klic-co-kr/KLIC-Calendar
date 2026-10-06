//! # provider-caldav — CalDAV(RFC 4791) 읽기 provider (네이버·iCloud)
//!
//! 계약: `docs/phase0/provider-api-contracts.md` §4 (레거시 caldav.js 관측).
//!
//! - **인증**: Basic(사용자명 + 비밀번호/앱 비밀번호). 네이버는 2단계 인증
//!   계정이면 애플리케이션 비밀번호가 필요하다(고객센터 "CalDAV 설정 방법").
//! - **탐색**: PROPFIND `current-user-principal` → `calendar-home-set` →
//!   Depth 1 캘린더 목록(`resourcetype`에 `calendar`, VEVENT 지원).
//! - **조회**: REPORT `calendar-query`(VEVENT, time-range 없음 — iCloud 빈
//!   결과 관측). 본문 없이 href+etag만 주는 서버(**네이버**)는
//!   `calendar-multiget` 배치 80으로 본문을 다시 받는다.
//! - **빈 응답 가드**: 이전에 일정이 있던 캘린더가 0건이면 서버 일시 오류로
//!   보고 실패시킨다(응답에 없는 항목 = 삭제 해석이 캘린더를 통째로 지우는
//!   사고 방지 — caldav.js:275-277).
//! - iCalendar 파싱·반복·예외 정규화는 provider-ics 재사용.
//!
//! v1 범위: 읽기(동기화). 쓰기(PUT/DELETE)는 네이버가 Mac 클라이언트 쓰기를
//! 지원하지 않는다고 안내해(docs/plans/2026-09-30-google-naver-integration.md)
//! 실측 전까지 capability에서 끈다.

pub mod xml;

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use domain::{AccountId, Calendar, CalendarColor, CalendarId, ProviderKind, Revision, SourceRef, TzName};
use provider_api::{
    Account, EventReader, HttpMethod, HttpRequest, HttpResponse, HttpTransport,
    ProviderCapabilities, ProviderDescriptor, ProviderError, ProviderResult, SyncPage, SyncRequest,
};
use provider_ics::normalize::{collect_vevents, group_events, normalize_group, parse_vevent};
use provider_ics::parser::{parse_components, ParseStats};

/// 네이버 캘린더 CalDAV 서버(고객센터 안내값).
pub const NAVER_SERVER: &str = "https://caldav.calendar.naver.com/";
/// multiget 배치 크기(caldav.js:206 관측).
pub const MULTIGET_BATCH: usize = 80;

/// 발견된 원격 캘린더.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteCalendar {
    /// 절대 URL.
    pub url: String,
    pub title: String,
    pub color: Option<String>,
}

/// 연결 자격(비밀번호는 호출자가 보안 저장소에서 꺼내 준다).
#[derive(Clone)]
pub struct CaldavCredentials {
    pub username: String,
    pub password: String,
}

impl std::fmt::Debug for CaldavCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaldavCredentials").field("username", &self.username).field("password", &"***").finish()
    }
}

fn basic(c: &CaldavCredentials) -> String {
    // 앱 비밀번호 공백 제거(caldav.js:156 — XXXX XXXX 형식 붙여넣기).
    let pw: String = c.password.chars().filter(|ch| !ch.is_whitespace()).collect();
    let raw = format!("{}:{}", c.username.trim(), pw);
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(raw))
}

/// 저수준 DAV 클라이언트.
pub struct DavClient {
    transport: Arc<dyn HttpTransport>,
    creds: CaldavCredentials,
}

impl DavClient {
    pub fn new(transport: Arc<dyn HttpTransport>, creds: CaldavCredentials) -> Self {
        Self { transport, creds }
    }

    async fn call(&self, method: HttpMethod, url: &str, depth: &str, body: &str) -> ProviderResult<HttpResponse> {
        let req = HttpRequest {
            method,
            url: url.to_string(),
            headers: vec![
                ("Authorization".into(), basic(&self.creds)),
                ("Depth".into(), depth.into()),
                ("Content-Type".into(), "application/xml; charset=utf-8".into()),
                ("User-Agent".into(), "Calendar-RS/1.0".into()),
            ],
            body: Some(body.as_bytes().to_vec()),
            timeout: None,
        };
        let resp = self.transport.execute(req).await?;
        match resp.status {
            207 | 200 => Ok(resp),
            401 => Err(ProviderError::AuthenticationRequired),
            403 => Err(ProviderError::PermissionDenied),
            404 => Err(ProviderError::ProviderUnavailable),
            429 => Err(ProviderError::RateLimited { retry_after: resp.retry_after() }),
            _ => Err(ProviderError::InvalidRemoteData),
        }
    }

    async fn propfind(&self, url: &str, depth: &str, props: &str) -> ProviderResult<Vec<xml::DavResponse>> {
        let body = format!(
            r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/" xmlns:ic="http://apple.com/ns/ical/"><d:prop>{props}</d:prop></d:propfind>"#
        );
        let resp = self.call(HttpMethod::Propfind, url, depth, &body).await?;
        xml::parse_multistatus(&String::from_utf8_lossy(&resp.body)).ok_or(ProviderError::InvalidRemoteData)
    }

    /// 서버 루트 → 캘린더 목록(탐색 3단계).
    pub async fn discover(&self, server: &str) -> ProviderResult<Vec<RemoteCalendar>> {
        let root = url::Url::parse(server).map_err(|_| ProviderError::ProviderUnavailable)?;
        let r = self.propfind(root.as_str(), "0", "<d:current-user-principal/>").await?;
        let principal = r
            .iter()
            .find_map(|x| x.props.get("current-user-principal").cloned())
            .map(|h| join(&root, &h))
            .unwrap_or_else(|| root.to_string());
        let r = self.propfind(&principal, "0", "<c:calendar-home-set/>").await?;
        let home = r
            .iter()
            .find_map(|x| x.props.get("calendar-home-set").cloned())
            .map(|h| join(&root, &h))
            .unwrap_or_else(|| principal.clone());
        let r = self
            .propfind(
                &home,
                "1",
                "<d:displayname/><d:resourcetype/><cs:getctag/><c:supported-calendar-component-set/><ic:calendar-color/>",
            )
            .await?;
        let mut out = Vec::new();
        for x in r {
            if !x.is_calendar {
                continue;
            }
            // VEVENT를 지원하지 않는 컬렉션(VTODO 전용 등) 제외. 컴포넌트 목록이
            // 없으면 VEVENT 지원으로 본다(RFC 4791 §5.2.3 기본값).
            if !x.components.is_empty() && !x.components.iter().any(|c| c == "VEVENT") {
                continue;
            }
            let url = join(&root, &x.href);
            let title = x
                .props
                .get("displayname")
                .filter(|s| !s.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| x.href.trim_end_matches('/').rsplit('/').next().unwrap_or("캘린더").to_string());
            let color = x.props.get("calendar-color").map(|c| c.trim().chars().take(7).collect::<String>());
            out.push(RemoteCalendar { url, title, color });
        }
        Ok(out)
    }

    /// 캘린더의 전체 VEVENT (href, etag, iCalendar 본문).
    pub async fn fetch_all(&self, cal_url: &str) -> ProviderResult<Vec<(String, String, String)>> {
        let body = r#"<?xml version="1.0" encoding="utf-8"?><c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop><c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"/></c:comp-filter></c:filter></c:calendar-query>"#;
        let resp = self.call(HttpMethod::Report, cal_url, "1", body).await?;
        let items = xml::parse_multistatus(&String::from_utf8_lossy(&resp.body)).ok_or(ProviderError::InvalidRemoteData)?;
        let base = url::Url::parse(cal_url).map_err(|_| ProviderError::ProviderUnavailable)?;
        let mut out = Vec::new();
        let mut missing = Vec::new();
        for it in items {
            if it.href.trim_end_matches('/') == base.path().trim_end_matches('/') {
                continue; // 컬렉션 자신
            }
            let etag = it.props.get("getetag").cloned().unwrap_or_default().trim_matches('"').to_string();
            match it.props.get("calendar-data").filter(|d| d.contains("BEGIN:")) {
                Some(data) => out.push((it.href, etag, data.clone())),
                None => missing.push((it.href, etag)),
            }
        }
        // 네이버 — 본문 없는 href는 multiget으로.
        for chunk in missing.chunks(MULTIGET_BATCH) {
            let hrefs: String = chunk.iter().map(|(h, _)| format!("<d:href>{}</d:href>", xml::escape(h))).collect();
            let body = format!(
                r#"<?xml version="1.0" encoding="utf-8"?><c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop>{hrefs}</c:calendar-multiget>"#
            );
            let resp = self.call(HttpMethod::Report, cal_url, "1", &body).await?;
            let got = xml::parse_multistatus(&String::from_utf8_lossy(&resp.body)).ok_or(ProviderError::InvalidRemoteData)?;
            let mut by_href: HashMap<String, (String, String)> = HashMap::new();
            for g in got {
                if let Some(d) = g.props.get("calendar-data").filter(|d| d.contains("BEGIN:")) {
                    let et = g.props.get("getetag").cloned().unwrap_or_default().trim_matches('"').to_string();
                    by_href.insert(g.href.clone(), (et, d.clone()));
                }
            }
            for (h, et) in chunk {
                match by_href.remove(h) {
                    Some((et2, d)) => out.push((h.clone(), if et2.is_empty() { et.clone() } else { et2 }, d)),
                    // 본문 누락 — 이번 동기화를 실패로(부분 결과로 삭제 오판 방지).
                    None => return Err(ProviderError::InvalidRemoteData),
                }
            }
        }
        Ok(out)
    }
}

fn join(base: &url::Url, href: &str) -> String {
    base.join(href.trim()).map(|u| u.to_string()).unwrap_or_else(|_| href.to_string())
}

/// 캘린더 바인딩(로컬 id ↔ 원격 URL).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaldavCalendarBinding {
    pub calendar_id: CalendarId,
    pub url: String,
    pub title: String,
    pub color: Option<CalendarColor>,
}

/// 계정 1 × 캘린더 N CalDAV provider(읽기).
pub struct CaldavProvider {
    account_id: AccountId,
    title: String,
    kind: ProviderKind,
    client: DavClient,
    calendars: Vec<CaldavCalendarBinding>,
    display_tz: TzName,
    /// 캘린더 URL → 직전 이벤트 수(빈 응답 가드).
    last_counts: Mutex<HashMap<String, usize>>,
}

impl CaldavProvider {
    pub fn new(
        account_id: AccountId,
        title: impl Into<String>,
        client: DavClient,
        calendars: Vec<CaldavCalendarBinding>,
        display_tz: TzName,
    ) -> Self {
        Self {
            account_id,
            title: title.into(),
            kind: ProviderKind::CalDav,
            client,
            calendars,
            display_tz,
            last_counts: Mutex::new(HashMap::new()),
        }
    }

    /// 직전 건수 주입(재시작 후에도 빈 응답 가드가 동작하게 — 로컬 캐시 수).
    pub fn seed_counts(&self, counts: HashMap<String, usize>) {
        if let Ok(mut g) = self.last_counts.lock() {
            g.extend(counts);
        }
    }

    fn parse_calendar(&self, cal: &CaldavCalendarBinding, items: Vec<(String, String, String)>) -> Vec<domain::Event> {
        let mut stats = ParseStats::default();
        let mut out = Vec::new();
        for (_href, etag, data) in items {
            let roots = parse_components(&data, &mut stats);
            let mut comps = Vec::new();
            collect_vevents(&roots, &mut comps);
            let parsed: Vec<_> = comps.iter().filter_map(|c| parse_vevent(c, &self.display_tz, &mut stats)).collect();
            for g in group_events(parsed, &mut stats) {
                if let Some(mut e) = normalize_group(&g, self.account_id, cal.calendar_id, &self.display_tz, &mut stats) {
                    e.source = SourceRef::new(self.kind, self.account_id, Some(g.master.uid.clone()));
                    if !etag.is_empty() {
                        e.revision = Revision::ETag(etag.clone());
                    }
                    out.push(e);
                }
            }
        }
        out
    }
}

type BoxFut<'a, T> = Pin<Box<dyn Future<Output = ProviderResult<T>> + Send + 'a>>;

impl EventReader for CaldavProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor { provider: self.kind, display_name: self.title.clone() }
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities::read_only()
    }

    fn accounts<'life0, 'async_trait>(&'life0 self) -> BoxFut<'async_trait, Vec<Account>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Ok(vec![Account { account_id: self.account_id, provider: self.kind, title: self.title.clone() }])
        })
    }

    fn calendars<'life0, 'async_trait>(&'life0 self, account: AccountId) -> BoxFut<'async_trait, Vec<Calendar>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            if account != self.account_id {
                return Ok(Vec::new());
            }
            Ok(self
                .calendars
                .iter()
                .map(|c| Calendar {
                    id: c.calendar_id,
                    source: SourceRef::new(self.kind, self.account_id, Some(c.url.clone())),
                    title: c.title.clone(),
                    color: c.color.clone().unwrap_or_else(CalendarColor::default_palette),
                    visible: true,
                })
                .collect())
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
            let window = domain::TimeRange::new(request.time_min, request.time_max)
                .map_err(|_| ProviderError::InvalidRemoteData)?;
            let mut events = Vec::new();
            for cal in &self.calendars {
                let items = self.client.fetch_all(&cal.url).await?;
                let prev = self.last_counts.lock().ok().and_then(|g| g.get(&cal.url).copied()).unwrap_or(0);
                if items.is_empty() && prev > 0 {
                    // 빈 응답 가드(caldav.js:275-277).
                    return Err(ProviderError::InvalidRemoteData);
                }
                if let Ok(mut g) = self.last_counts.lock() {
                    g.insert(cal.url.clone(), items.len());
                }
                events.extend(
                    self.parse_calendar(cal, items)
                        .into_iter()
                        .filter(|e| e.overlaps_range(&window, &self.display_tz)),
                );
            }
            // CalDAV는 sync-token 미사용(v1) — 매번 창 전체.
            Ok(SyncPage { events, next_cursor: None })
        })
    }
}

#[cfg(test)]
mod tests;
