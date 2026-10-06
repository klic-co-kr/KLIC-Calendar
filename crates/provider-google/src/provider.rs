//! Google Calendar provider — [`EventReader`]·[`EventWriter`] 구현
//! (계약 문서 §1.2/§1.3, PRD §9).
//!
//! ## 동기화 행동 (§1.3 관측 + [PRD 요구 갭] 해소)
//!
//! - **페이지네이션**: `nextPageToken`을 끝까지 따라간다. 가드 5000페이지는
//!   레거시의 무한루프 방지 관측값을 유지한다(google-calendar.js:324).
//! - **증분 [PRD 요구]**: cursor(syncToken)가 있으면 `syncToken` 질의로
//!   증분 동기화한다. Google 규격상 증분 요청은 timeMin/timeMax/singleEvents/
//!   orderBy를 보낼 수 없으므로 창 파라미터를 생략한다.
//! - **410 → 전체 재동기화 폴백 [PRD 요구]**: syncToken 만료(410 Gone)면
//!   요청의 창 파라미터로 즉시 전체 재동기화를 수행하고
//!   [`GoogleSyncOutcome::resync_required`]로 보고한다. 이 crate 안에서
//!   폴백을 완결하는 이유는 §0.1/§0.2 때문이다 — 410을 오류로만 올리면
//!   application이 "실패"와 "커서 만료"를 구분해야 하고, 빈 페이지로
//!   표현하면 "빈 목록 = 성공" 오판이 재현된다. 판정 기록: `SyncPage`는
//!   provider-api 소유라 리포트 필드를 넣을 수 없으므로(provider-ics 판단 3
//!   선례) 확장 결과 [`GoogleSyncOutcome`]으로 돌려주고 trait [`sync`]는
//!   그 page를 반환한다.
//! - **orderBy 생략 판정**: Google API는 `orderBy=startTime`에
//!   `singleEvents=true`를 강제한다. 원본 규칙이 정본이라(§8.3,
//!   singleEvents=false 마스터 수신 — normalize 모듈 판정표) orderBy는
//!   쓸 수 없고 정렬은 canonical Event의 `sort_key`로 클라이언트가 한다.
//! - **창 필터 판정**: 증분 응답은 창 밖 변경도 포함하지만, port 계약
//!   ("time_min/time_max 창으로 반환")에 맞춰 **발행 이벤트에는 창 필터를
//!   적용**한다. 반면 **tombstone 후보는 창 필터 없이 보고**한다 — 삭제는
//!   창과 무관한 사실이고 §10.3 tombstone이 그 사실을 필요로 하기 때문이다.
//!
//! ## 오류 승격 (§0.1/§0.3 + §1.5 [PRD 요구])
//!
//! | 원본 | 정규화 |
//! |---|---|
//! | transport 오류 | 그대로 전파(네트워크 단절 — transport가 정규화) |
//! | 401 | [`ProviderError::AuthenticationRequired`] |
//! | 403 + insufficient scope 본문 | [`ProviderError::ReconsentRequired`] (§2.5 규약 일반화) |
//! | 403 그 외 | [`ProviderError::PermissionDenied`] |
//! | 429 | [`ProviderError::RateLimited`] (Retry-After 파싱) |
//! | 410 + syncToken 요청 | 증분 만료 → 전체 재동기화 폴백 |
//! | 마지막 페이지에 nextSyncToken 없음 | [`ProviderError::InvalidRemoteData`] (§0.1/§0.2 — "빈 목록 = 성공" 금지) |
//! | items 키 누락 | [`ProviderError::InvalidRemoteData`] (envelope 잘림) |
//!
//! ## 구성 판정
//!
//! 한 provider 인스턴스는 **계정 1개 × 캘린더 1개에 바인딩**된다(ICS의
//! 구독 단위 provider와 동일 형태). SyncRequest에는 캘린더 지정이 없으므로
//! application이 캘린더별로 인스턴스를 만들어 주입한다. 캘린더 발견
//! (calendarList.list)은 바인딩 이전 작업이므로 확장 메서드
//! [`GoogleCalendarProvider::list_remote_calendars`]로 제공한다.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use domain::calendar::{DEFAULT_CALENDAR_BACKGROUND, DEFAULT_CALENDAR_FOREGROUND};
use domain::{AccountId, Calendar, CalendarColor, CalendarId, Event, ProviderKind, ResponseStatus, SourceRef, TimeRange, TzName};
use provider_api::{
    Account, CreateEvent, DeleteEvent, EventReader, EventWriter, HttpTransport,
    HttpRequest, HttpMethod, HttpResponse, ProviderCapabilities, ProviderDescriptor,
    ProviderError, ProviderResult, SyncCursor, SyncPage, SyncRequest, UpdateEvent,
};
use url::Url;

use crate::normalize::{
    build_event_body, build_rsvp_body, normalize_batch, send_updates_for, Batch,
    GoogleCalendarListEntry, GoogleCalendarListPage, GoogleEvent, GoogleEventPage, SyncStats,
    WriteMode,
};
use crate::oauth::{
    ensure_scopes, refresh_token, OAuthConfig, TokenStore, SCOPE_CALENDAR_EVENTS,
};

/// Calendar API v3 base (§1.2 — calendar v3).
const API_BASE: &str = "https://www.googleapis.com/calendar/v3";
/// events.list maxResults — 레거시 2500 관측값(계약 문서 §1.2).
pub const MAX_RESULTS: u32 = 2500;
/// calendarList.list maxResults — 레거시 250 관측값(계약 문서 §1.2).
pub const CALENDAR_LIST_MAX_RESULTS: u32 = 250;
/// 페이지네이션 가드 — 레거시 5000페이지(무한루프 방지 전용) 유지(§1.3).
pub const MAX_PAGES: usize = 5000;

/// provider 인스턴스가 바인딩되는 (계정, 캘린더) 쌍. `calendar_id`는
/// application이 연결 시점에 발급한 로컬 ULID고, `remote_calendar_id`는
/// Google calendarList의 id("primary" 또는 캘린더 이메일)다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleCalendarBinding {
    pub account_id: AccountId,
    /// §1.1 — 계정 식별(email). RSVP self 매칭 폴백에도 쓴다.
    pub account_email: String,
    /// 사람이 읽는 계정 표시명.
    pub display_name: String,
    pub calendar_id: CalendarId,
    pub remote_calendar_id: String,
    pub calendar_title: String,
    /// calendarList backgroundColor 정본 — 없으면 application이 기본 팔레트를
    /// 적용한다(§1.8-7).
    pub calendar_color: Option<CalendarColor>,
}

/// [`GoogleCalendarProvider::sync_with_report`]의 확장 결과 — trait 계약
/// ([`SyncPage`])은 유지하고 재동기화 신호·tombstone 후보·통계를 덧붙인다
/// (provider-ics 판단 3 선례 준용).
#[derive(Debug, Clone, PartialEq)]
pub struct GoogleSyncOutcome {
    pub page: SyncPage,
    /// 증분 cursor 만료(410)로 이번 응답이 창 전체 재동기화였음을 보고한다.
    /// application은 캐시 전량 재구축과 커서 교체를 이 신호로 인지한다.
    pub resync_required: bool,
    /// status=cancelled 항목의 remote_id — tombstone 후보(창 필터 미적용).
    /// 반복 회차의 취소는 tombstone이 아니라 override로 흡수된다(§10.3).
    pub tombstone_candidates: Vec<String>,
    pub stats: SyncStats,
}

/// calendarList.list의 발견 결과 — 바인딩 전 application이 이 목록에서
/// 캘린더를 골라 [`GoogleCalendarBinding`]을 만든다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteCalendarInfo {
    pub id: String,
    /// `summaryOverride || summary || id` (§1.8-6).
    pub title: String,
    /// §1.8-7 기본색까지 적용한 유효 색 — 검증 실패는 `None`(팔레트 폴백).
    pub color: Option<CalendarColor>,
    /// 쓰기 가능 판단 재료 (§1.8-8).
    pub access_role: Option<String>,
    pub primary: bool,
}

/// (계정 1 × 캘린더 1) 바인딩 Google Calendar provider.
pub struct GoogleCalendarProvider {
    binding: GoogleCalendarBinding,
    display_tz: TzName,
    config: OAuthConfig,
    transport: Arc<dyn HttpTransport>,
    tokens: Arc<dyn TokenStore>,
}

/// HTTP 상태 → [`ProviderError`] 승격 (§0.3 총괄표 + §1.5 [PRD 요구]).
/// 410은 호출부가 syncToken 만료 흐름을 먼저 판정하므로 여기서는 일반
/// 부정합([`ProviderError::InvalidRemoteData`])으로 떨어뜨린다.
fn status_error(status: u16, body: &str, retry_after: Option<std::time::Duration>, account_id: &AccountId) -> ProviderError {
    match status {
        401 => ProviderError::AuthenticationRequired,
        403 => {
            if crate::oauth::scope_error_text_matches(body) {
                // §2.5 isScopeErr — 스코프 부족은 재동의(계정 다시 연결).
                ProviderError::ReconsentRequired { account_id: *account_id }
            } else {
                ProviderError::PermissionDenied
            }
        }
        429 => ProviderError::RateLimited { retry_after },
        _ => ProviderError::InvalidRemoteData,
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// events.list 페이지 결과.
enum ListOutcome {
    /// 정상 종료 — 수집 이벤트·마지막 페이지의 nextSyncToken·페이지 수.
    Items(Vec<GoogleEvent>, String, u32),
    /// 410 Gone — 증분 토큰 만료(§1.3 [PRD 요구]: 전체 재동기화 폴백).
    SyncTokenExpired,
}

impl GoogleCalendarProvider {
    pub fn new(
        binding: GoogleCalendarBinding,
        display_tz: TzName,
        config: OAuthConfig,
        transport: Arc<dyn HttpTransport>,
        tokens: Arc<dyn TokenStore>,
    ) -> Self {
        Self { binding, display_tz, config, transport, tokens }
    }

    /// 유효 access token — 만료 60초 전이면 갱신하고 저장한다(§1.1 토큰
    /// 갱신; 갱신 실패 invalid_grant는 ReconsentRequired로 정규화).
    /// 저장된 토큰이 없는 미연결 상태는 [`ProviderError::ProviderUnavailable`]
    /// 로 정규화한다(§1.5 NOT_CONNECTED/NO_CREDENTIALS 통합형).
    async fn valid_access_token(&self) -> ProviderResult<String> {
        let account = &self.binding.account_id;
        let stored = self
            .tokens
            .load(account)
            .await?
            .ok_or(ProviderError::ProviderUnavailable)?;
        let current = if stored.needs_refresh(unix_now()) {
            let refreshed = refresh_token(&*self.transport, &self.config, account, &stored).await?;
            self.tokens.save(account, &refreshed).await?;
            refreshed
        } else {
            stored
        };
        ensure_scopes(&current, &[SCOPE_CALENDAR_EVENTS], account)?;
        Ok(current.access_token)
    }

    fn events_url(&self, pairs: &[(String, String)], item: Option<&str>) -> ProviderResult<String> {
        // 캘린더 id·이벤트 id를 path segment로 push하면 자동 percent-encoding된다.
        // 공휴일 캘린더 id(`ko.south_korea#holiday@group.v.calendar.google.com`)의
        // `#`·`@`를 문자열 삽입하면 URL fragment로 잘려 404가 난다(실측) — 반드시
        // 세그먼트 인코딩해야 한다.
        let mut url = Url::parse(API_BASE).map_err(|_| ProviderError::ProviderUnavailable)?;
        {
            let mut segs = url.path_segments_mut().map_err(|_| ProviderError::ProviderUnavailable)?;
            segs.push("calendars");
            segs.push(&self.binding.remote_calendar_id);
            segs.push("events");
            if let Some(id) = item {
                segs.push(id);
            }
        }
        url.query_pairs_mut()
            .extend_pairs(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        Ok(url.into())
    }

    async fn call_api(
        &self,
        method: HttpMethod,
        url: String,
        access_token: &str,
        body: Option<Vec<u8>>,
    ) -> ProviderResult<HttpResponse> {
        let mut headers = vec![
            (String::from("Authorization"), format!("Bearer {access_token}")),
            (String::from("Accept"), String::from("application/json")),
        ];
        if body.is_some() {
            headers.push((
                String::from("Content-Type"),
                String::from("application/json"),
            ));
        }
        let request = HttpRequest { method, url, headers, body, timeout: None };
        self.transport.execute(request).await
    }

    /// events.list 페이지네이션 순회(§1.3). 마지막 페이지에 nextSyncToken이
    /// 없으면 [`ProviderError::InvalidRemoteData`]로 승격한다 — "빈 목록 =
    /// 성공" 방지(§0.1/§0.2).
    async fn list_events(&self, base_pairs: Vec<(String, String)>, had_sync_token: bool) -> ProviderResult<ListOutcome> {
        let access = self.valid_access_token().await?;
        let mut collected: Vec<GoogleEvent> = Vec::new();
        let mut pairs = base_pairs;
        let mut pages_fetched: u32 = 0;
        for page in 0..=MAX_PAGES {
            let url = self.events_url(&pairs, None)?;
            let response = self.call_api(HttpMethod::Get, url, &access, None).await?;
            if response.status == 410 && had_sync_token {
                return Ok(ListOutcome::SyncTokenExpired);
            }
            let body = String::from_utf8_lossy(&response.body).to_string();
            if !(200..300).contains(&response.status) {
                return Err(status_error(
                    response.status,
                    &body,
                    response.retry_after(),
                    &self.binding.account_id,
                ));
            }
            let parsed: GoogleEventPage = serde_json::from_str(&body)
                .map_err(|_| ProviderError::InvalidRemoteData)?;
            // items 키 누락은 envelope 잘림 — 승격(§0.2 방어). `[]`는 정상.
            let items = parsed.items.ok_or(ProviderError::InvalidRemoteData)?;
            collected.extend(items);
            pages_fetched += 1;
            if let Some(next) = parsed.next_page_token {
                if page == MAX_PAGES {
                    return Err(ProviderError::InvalidRemoteData);
                }
                pairs.push((String::from("pageToken"), next));
                continue;
            }
            let next_sync = parsed
                .next_sync_token
                .ok_or(ProviderError::InvalidRemoteData)?;
            return Ok(ListOutcome::Items(collected, next_sync, pages_fetched));
        }
        Err(ProviderError::InvalidRemoteData)
    }

    /// 창 전체 동기화 질의 파라미터 (§1.2 관측 — timeMin/timeMax/maxResults
    /// 2500; singleEvents/orderBy는 마스터 수신을 위해 생략, 모듈 doc 판정).
    fn full_window_pairs(&self, request: &SyncRequest) -> Vec<(String, String)> {
        vec![
            (String::from("timeMin"), request.time_min.to_rfc3339()),
            (String::from("timeMax"), request.time_max.to_rfc3339()),
            (String::from("maxResults"), MAX_RESULTS.to_string()),
        ]
    }

    fn empty_outcome() -> GoogleSyncOutcome {
        GoogleSyncOutcome {
            page: SyncPage { events: Vec::new(), next_cursor: None },
            resync_required: false,
            tombstone_candidates: Vec::new(),
            stats: SyncStats::default(),
        }
    }

    /// 동기화 본체 — 증분/전체 분기, 410 폴백, 정규화, 창 필터, tombstone
    /// 후보 리포트.
    pub async fn sync_with_report(&self, request: SyncRequest) -> ProviderResult<GoogleSyncOutcome> {
        if request.account_id != self.binding.account_id {
            // 요청 계정 불일치 — 빈 결과로 응답하면 §0.2 오판이 되므로 오류다
            // (ICS 판정 선례 준용).
            return Err(ProviderError::ProviderUnavailable);
        }
        // 역전 창 — 로컬 입력 오류, fetch 없이 빈 페이지(ICS 선례 준용).
        let Ok(window) = TimeRange::new(request.time_min, request.time_max) else {
            return Ok(Self::empty_outcome());
        };

        let cursor = request.cursor.as_ref().map(|c| c.0.clone());
        let mut stats = SyncStats::default();
        let mut resync_required = false;

        let (items, next_sync) = match cursor.clone() {
            Some(token) => {
                // 증분 — syncToken만 전송(Google 규격상 창 파라미터 금지).
                let pairs = vec![
                    (String::from("syncToken"), token),
                    (String::from("maxResults"), MAX_RESULTS.to_string()),
                ];
                match self.list_events(pairs, true).await? {
                    ListOutcome::Items(items, next, pages) => {
                        stats.pages_fetched = pages;
                        (items, next)
                    }
                    ListOutcome::SyncTokenExpired => {
                        // §1.3 [PRD 요구] — 전체 재동기화 폴백 + 보고.
                        resync_required = true;
                        match self.list_events(self.full_window_pairs(&request), false).await? {
                            ListOutcome::Items(items, next, pages) => {
                                stats.pages_fetched = pages;
                                (items, next)
                            }
                            ListOutcome::SyncTokenExpired => (Vec::new(), String::new()),
                        }
                    }
                }
            }
            None => {
                match self.list_events(self.full_window_pairs(&request), false).await? {
                    ListOutcome::Items(items, next, pages) => {
                        stats.pages_fetched = pages;
                        (items, next)
                    }
                    ListOutcome::SyncTokenExpired => (Vec::new(), String::new()),
                }
            }
        };

        let Batch { events: mut normalized, tombstones } =
            normalize_batch(&items, self.binding.account_id, self.binding.calendar_id, &mut stats.normalize);

        // 발행 이벤트에는 창 필터(반복은 규칙 전개 판정 — §10.4). tombstone은
        // 창과 무관하게 보고한다(모듈 doc 판정).
        normalized.retain(|e| e.overlaps_range(&window, &self.display_tz));
        normalized.sort_by_key(|e| e.sort_key(&self.display_tz));

        let page = SyncPage {
            events: normalized,
            next_cursor: SyncCursor::new(next_sync),
        };
        Ok(GoogleSyncOutcome { page, resync_required, tombstone_candidates: tombstones, stats })
    }

    /// calendarList.list 발견 (§1.2) — 바인딩 전 application의 캘린더 선택
    /// 재료. 목록이 비거나 서버 장애(5xx·파싱 실패)면 primary 단일 폴백을
    /// 반환한다(§1.8-1/§1.2 관측 유지). 인증·스코프·한도 오류는 승격 계약이
    /// 우선이다(§0.3 — 레거시의 조용한 폴백을 인증 오류에까지 적용하면
    /// "빈 목록 = 성공" 사고가 재현된다).
    pub async fn list_remote_calendars(&self) -> ProviderResult<Vec<RemoteCalendarInfo>> {
        let access = self.valid_access_token().await?;
        let mut collected: Vec<GoogleCalendarListEntry> = Vec::new();
        let mut pairs = vec![(
            String::from("maxResults"),
            CALENDAR_LIST_MAX_RESULTS.to_string(),
        )];
        loop {
            let mut url = Url::parse(&format!("{API_BASE}/users/me/calendarList"))
                .map_err(|_| ProviderError::ProviderUnavailable)?;
            url.query_pairs_mut()
                .extend_pairs(pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())));
            let response = self.call_api(HttpMethod::Get, url.into(), &access, None).await?;
            let body = String::from_utf8_lossy(&response.body).to_string();
            if !(200..300).contains(&response.status) {
                let err = status_error(
                    response.status,
                    &body,
                    response.retry_after(),
                    &self.binding.account_id,
                );
                // 서버 장애만 primary 폴백 — 인증·스코프·한도는 승격.
                if matches!(err, ProviderError::InvalidRemoteData) {
                    return Ok(Self::primary_fallback());
                }
                return Err(err);
            }
            let Ok(parsed) = serde_json::from_str::<GoogleCalendarListPage>(&body) else {
                return Ok(Self::primary_fallback());
            };
            let Some(items) = parsed.items else {
                return Ok(Self::primary_fallback());
            };
            collected.extend(items);
            match parsed.next_page_token {
                Some(next) => pairs.push((String::from("pageToken"), next)),
                None => break,
            }
        }
        if collected.is_empty() {
            return Ok(Self::primary_fallback());
        }
        Ok(collected
            .into_iter()
            .map(|entry| {
                let id = entry.id.clone().unwrap_or_default();
                let title = entry
                    .summary_override
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| entry.summary.clone().filter(|s| !s.trim().is_empty()))
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| id.clone());
                let color = CalendarColor::new(
                    entry.background_color.as_deref().unwrap_or(DEFAULT_CALENDAR_BACKGROUND),
                    Some(entry.foreground_color.as_deref().unwrap_or(DEFAULT_CALENDAR_FOREGROUND)),
                )
                .or(None);
                RemoteCalendarInfo {
                    id,
                    title,
                    color,
                    access_role: entry.access_role,
                    primary: entry.primary.unwrap_or(false),
                }
            })
            .collect())
    }

    fn primary_fallback() -> Vec<RemoteCalendarInfo> {
        vec![RemoteCalendarInfo {
            id: String::from("primary"),
            title: String::from("primary"),
            color: None,
            access_role: None,
            primary: true,
        }]
    }

    /// RSVP 응답 (§1.4 respondEvent 관측 — events.get 후 attendees의 self
    /// 응답 상태만 교체해 `sendUpdates:'none'`으로 patch).
    pub async fn respond_invite(
        &self,
        remote_event_id: &str,
        status: ResponseStatus,
    ) -> ProviderResult<Event> {
        let access = self.valid_access_token().await?;
        let get_url = self.events_url(&[], Some(remote_event_id))?;
        let response = self.call_api(HttpMethod::Get, get_url, &access, None).await?;
        let body = String::from_utf8_lossy(&response.body).to_string();
        if !(200..300).contains(&response.status) {
            return Err(status_error(
                response.status,
                &body,
                response.retry_after(),
                &self.binding.account_id,
            ));
        }
        let raw: GoogleEvent =
            serde_json::from_str(&body).map_err(|_| ProviderError::InvalidRemoteData)?;
        let attendees = raw.attendees.clone().unwrap_or_default();
        let rsvp_body = build_rsvp_body(&attendees, &self.binding.account_email, status)
            .ok_or(ProviderError::InvalidRemoteData)?;
        let patch_url =
            self.events_url(&[(String::from("sendUpdates"), String::from("none"))], Some(remote_event_id))?;
        let patch_response = self
            .call_api(
                HttpMethod::Patch,
                patch_url,
                &access,
                Some(serde_json::to_vec(&rsvp_body).map_err(|_| ProviderError::InvalidRemoteData)?),
            )
            .await?;
        let patch_body = String::from_utf8_lossy(&patch_response.body).to_string();
        if !(200..300).contains(&patch_response.status) {
            return Err(status_error(
                patch_response.status,
                &patch_body,
                patch_response.retry_after(),
                &self.binding.account_id,
            ));
        }
        let updated: GoogleEvent = serde_json::from_str(&patch_body)
            .map_err(|_| ProviderError::InvalidRemoteData)?;
        let mut stats = crate::normalize::NormalizeStats::default();
        normalize_event_from_response(updated, &self.binding, &mut stats)
    }
}

/// 응답 DTO → canonical Event(로컬 id 보존). 원격 식별·정규화 실패는
/// [`ProviderError::InvalidRemoteData`].
fn normalize_event_from_response(
    raw: GoogleEvent,
    binding: &GoogleCalendarBinding,
    stats: &mut crate::normalize::NormalizeStats,
) -> ProviderResult<Event> {
    crate::normalize::normalize_event(&raw, binding.account_id, binding.calendar_id, stats)
        .filter(|e| e.source.remote_id.is_some())
        .ok_or(ProviderError::InvalidRemoteData)
}

impl EventReader for GoogleCalendarProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor {
            provider: ProviderKind::GoogleCalendar,
            display_name: self.binding.calendar_title.clone(),
        }
    }

    fn capabilities(&self) -> ProviderCapabilities {
        // 계약 문서 §1.7 + PRD §9.2 — Google Calendar는 full(delta_sync 포함,
        // syncToken 신규 구현으로 해소).
        ProviderCapabilities::read_write_full()
    }

    fn accounts<'life0, 'async_trait>(
        &'life0 self,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<Vec<Account>>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            Ok(vec![Account {
                account_id: self.binding.account_id,
                provider: ProviderKind::GoogleCalendar,
                title: self.binding.display_name.clone(),
            }])
        })
    }

    fn calendars<'life0, 'async_trait>(
        &'life0 self,
        account: AccountId,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<Vec<Calendar>>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            if account != self.binding.account_id {
                // 미연결 계정 조회 — "그런 계정 없음"의 빈 목록(ICS 선례).
                return Ok(Vec::new());
            }
            Ok(vec![Calendar {
                id: self.binding.calendar_id,
                source: SourceRef::new(
                    ProviderKind::GoogleCalendar,
                    self.binding.account_id,
                    Some(self.binding.remote_calendar_id.clone()),
                ),
                title: self.binding.calendar_title.clone(),
                color: self.binding.calendar_color.clone().unwrap_or_else(CalendarColor::default_palette),
                visible: true,
            }])
        })
    }

    fn sync<'life0, 'async_trait>(
        &'life0 self,
        request: SyncRequest,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<SyncPage>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { self.sync_with_report(request).await.map(|o| o.page) })
    }
}

impl EventWriter for GoogleCalendarProvider {
    fn create_event<'life0, 'async_trait>(
        &'life0 self,
        request: CreateEvent,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<Event>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            if request.event.source.account_id != self.binding.account_id {
                return Err(ProviderError::ProviderUnavailable);
            }
            let access = self.valid_access_token().await?;
            let send_updates = send_updates_for(&request.event);
            let url = self.events_url(
                &[(String::from("sendUpdates"), send_updates.to_string())],
                None,
            )?;
            let body = serde_json::to_vec(&build_event_body(&request.event, WriteMode::Create))
                .map_err(|_| ProviderError::InvalidRemoteData)?;
            let response = self.call_api(HttpMethod::Post, url, &access, Some(body)).await?;
            let text = String::from_utf8_lossy(&response.body).to_string();
            if !(200..300).contains(&response.status) {
                return Err(status_error(
                    response.status,
                    &text,
                    response.retry_after(),
                    &self.binding.account_id,
                ));
            }
            let raw: GoogleEvent =
                serde_json::from_str(&text).map_err(|_| ProviderError::InvalidRemoteData)?;
            let mut stats = crate::normalize::NormalizeStats::default();
            let mut event = normalize_event_from_response(raw, &self.binding, &mut stats)?;
            event.id = request.event.id; // 로컬 정본 id 보존(PRD §8.1).
            Ok(event)
        })
    }

    fn update_event<'life0, 'async_trait>(
        &'life0 self,
        request: UpdateEvent,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<Event>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            if request.event.source.account_id != self.binding.account_id {
                return Err(ProviderError::ProviderUnavailable);
            }
            let remote_id = request
                .event
                .source
                .remote_id
                .clone()
                .ok_or(ProviderError::InvalidRemoteData)?;
            let access = self.valid_access_token().await?;
            let send_updates = send_updates_for(&request.event);
            let url = self.events_url(
                &[(String::from("sendUpdates"), send_updates.to_string())],
                Some(&remote_id),
            )?;
            let body = serde_json::to_vec(&build_event_body(&request.event, WriteMode::Patch))
                .map_err(|_| ProviderError::InvalidRemoteData)?;
            let response = self.call_api(HttpMethod::Patch, url, &access, Some(body)).await?;
            let text = String::from_utf8_lossy(&response.body).to_string();
            if !(200..300).contains(&response.status) {
                return Err(status_error(
                    response.status,
                    &text,
                    response.retry_after(),
                    &self.binding.account_id,
                ));
            }
            let raw: GoogleEvent =
                serde_json::from_str(&text).map_err(|_| ProviderError::InvalidRemoteData)?;
            let mut stats = crate::normalize::NormalizeStats::default();
            let mut event = normalize_event_from_response(raw, &self.binding, &mut stats)?;
            event.id = request.event.id;
            Ok(event)
        })
    }

    fn delete_event<'life0, 'async_trait>(
        &'life0 self,
        request: DeleteEvent,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<()>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            if request.source.provider != ProviderKind::GoogleCalendar
                || request.source.account_id != self.binding.account_id
            {
                return Err(ProviderError::ProviderUnavailable);
            }
            let remote_id = request
                .source
                .remote_id
                .clone()
                .ok_or(ProviderError::InvalidRemoteData)?;
            let access = self.valid_access_token().await?;
            let url = self.events_url(&[], Some(&remote_id))?;
            let response = self.call_api(HttpMethod::Delete, url, &access, None).await?;
            match response.status {
                // 404·410 — 이미 삭제됨, 멱등 성공(CalDAV §4.5 관측의 동일
                // 정규화를 Google에 적용 — 판정 기록).
                200..=299 | 404 | 410 => Ok(()),
                _ => {
                    let text = String::from_utf8_lossy(&response.body).to_string();
                    Err(status_error(
                        response.status,
                        &text,
                        response.retry_after(),
                        &self.binding.account_id,
                    ))
                }
            }
        })
    }
}

// ---------------------------------------------------------------------------
// 테스트 — mock transport로 sync 계약 전수 (네트워크 금지, PRD §19.2/§19.3)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oauth::TokenSet;
    use domain::Revision;
    use provider_api::ProviderError as PE;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    const KST: &str = "Asia/Seoul";

    struct MockTransport {
        queue: Mutex<VecDeque<std::result::Result<HttpResponse, PE>>>,
        seen: Mutex<Vec<HttpRequest>>,
    }

    impl MockTransport {
        fn with(responses: Vec<std::result::Result<HttpResponse, PE>>) -> Arc<Self> {
            Arc::new(Self {
                queue: Mutex::new(responses.into()),
                seen: Mutex::new(Vec::new()),
            })
        }
        fn requests(&self) -> Vec<HttpRequest> {
            self.seen.lock().unwrap().clone()
        }
        fn last_body(&self) -> String {
            self.requests()
                .last()
                .and_then(|r| r.body.clone())
                .map(|b| String::from_utf8_lossy(&b).to_string())
                .unwrap_or_default()
        }
    }

    impl HttpTransport for MockTransport {
        fn execute<'life0, 'async_trait>(
            &'life0 self,
            request: HttpRequest,
        ) -> Pin<Box<dyn Future<Output = ProviderResult<HttpResponse>> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                self.seen.lock().unwrap().push(request);
                self.queue
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or(Err(PE::NetworkUnavailable))
            })
        }
    }

    /// 저장을 기록하는 메모리 TokenStore — 갱신 경로 검증용.
    struct MemStore {
        tokens: Mutex<Option<TokenSet>>,
        saves: Mutex<u32>,
    }

    impl MemStore {
        fn with(tokens: TokenSet) -> Arc<Self> {
            Arc::new(Self { tokens: Mutex::new(Some(tokens)), saves: Mutex::new(0) })
        }
        /// 토큰이 저장되지 않은 미연결 상태(§1.5 NOT_CONNECTED 통합형 검증용).
        fn empty() -> Arc<Self> {
            Arc::new(Self { tokens: Mutex::new(None), saves: Mutex::new(0) })
        }
        fn save_count(&self) -> u32 {
            *self.saves.lock().unwrap()
        }
    }

    impl TokenStore for MemStore {
        fn load<'life0, 'life1, 'async_trait>(
            &'life0 self,
            _account_id: &'life1 AccountId,
        ) -> Pin<Box<dyn Future<Output = ProviderResult<Option<TokenSet>>> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move { Ok(self.tokens.lock().unwrap().clone()) })
        }
        fn save<'life0, 'life1, 'life2, 'async_trait>(
            &'life0 self,
            _account_id: &'life1 AccountId,
            tokens: &'life2 TokenSet,
        ) -> Pin<Box<dyn Future<Output = ProviderResult<()>> + Send + 'async_trait>>
        where
            'life0: 'async_trait,
            'life1: 'async_trait,
            'life2: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                *self.saves.lock().unwrap() += 1;
                *self.tokens.lock().unwrap() = Some(tokens.clone());
                Ok(())
            })
        }
    }

    fn block_on<F: Future>(fut: F) -> F::Output {
        let mut fut = Box::pin(fut);
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        loop {
            match fut.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(v) => return v,
                std::task::Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn fresh_tokens() -> TokenSet {
        TokenSet {
            access_token: "at-1".into(),
            refresh_token: Some("rt-1".into()),
            scope: format!("{SCOPE_CALENDAR_EVENTS} https://www.googleapis.com/auth/calendar.readonly"),
            expires_at: unix_now() + 3600,
        }
    }

    fn binding() -> GoogleCalendarBinding {
        GoogleCalendarBinding {
            account_id: AccountId::generate(),
            account_email: "me@example.com".into(),
            display_name: "me@example.com".into(),
            calendar_id: CalendarId::generate(),
            remote_calendar_id: "primary".into(),
            calendar_title: "기본 캘린더".into(),
            calendar_color: None,
        }
    }

    fn provider_with(
        responses: Vec<std::result::Result<HttpResponse, PE>>,
    ) -> (GoogleCalendarProvider, Arc<MockTransport>, Arc<MemStore>, GoogleCalendarBinding) {
        let mock = MockTransport::with(responses);
        let store = MemStore::with(fresh_tokens());
        let b = binding();
        let provider = GoogleCalendarProvider::new(
            b.clone(),
            TzName::new(KST).unwrap(),
            OAuthConfig { client_id: "client-123".into(), client_secret: None },
            mock.clone(),
            store.clone(),
        );
        (provider, mock, store, b)
    }

    fn ok_json(status: u16, value: serde_json::Value) -> std::result::Result<HttpResponse, PE> {
        Ok(HttpResponse {
            status,
            headers: Vec::new(),
            body: value.to_string().into_bytes(),
        })
    }

    fn page(items: serde_json::Value, next_page: Option<&str>, next_sync: Option<&str>) -> serde_json::Value {
        let mut page = serde_json::json!({ "items": items });
        if let Some(p) = next_page {
            page["nextPageToken"] = serde_json::Value::String(p.to_string());
        }
        if let Some(s) = next_sync {
            page["nextSyncToken"] = serde_json::Value::String(s.to_string());
        }
        page
    }

    fn event_json(id: &str, kind: &str) -> serde_json::Value {
        match kind {
            "allday" => serde_json::json!({
                "id": id,
                "etag": format!("ETAG-{id}"),
                "status": "confirmed",
                "summary": format!("종일 {id}"),
                "start": { "date": "2026-10-20" },
                "end": { "date": "2026-10-21" }
            }),
            _ => serde_json::json!({
                "id": id,
                "etag": format!("ETAG-{id}"),
                "status": "confirmed",
                "summary": format!("시간형 {id}"),
                "start": { "dateTime": "2026-11-01T09:00:00+09:00", "timeZone": KST },
                "end": { "dateTime": "2026-11-01T10:00:00+09:00", "timeZone": KST }
            }),
        }
    }

    fn window_request(account: AccountId) -> SyncRequest {
        let tz = TzName::new(KST).unwrap();
        let time_min = tz.resolve_wall_clock(
            domain::chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap(),
        );
        let time_max = tz.resolve_wall_clock(
            domain::chrono::NaiveDate::from_ymd_opt(2028, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap(),
        );
        SyncRequest { account_id: account, time_min, time_max, cursor: None, trim_window: false }
    }

    // ---------------- sync — 전체·페이지네이션 ----------------

    #[test]
    fn full_sync_follows_pages_and_returns_cursor() {
        block_on(async {
            // e-out을 창 밖(2030년)으로 밀어 창 필터를 검증한다.
            let mut out = event_json("e-out", "timed");
            out["start"]["dateTime"] = "2030-01-02T09:00:00+09:00".into();
            out["end"]["dateTime"] = "2030-01-02T10:00:00+09:00".into();
            let (provider, mock, _store, b) = provider_with(vec![
                ok_json(200, page(
                    serde_json::json!([event_json("e-in-1", "allday"), out]),
                    Some("p2"), None,
                )),
                ok_json(200, page(
                    serde_json::json!([event_json("e-in-2", "timed")]),
                    None, Some("sync-1"),
                )),
            ]);

            let outcome = provider.sync_with_report(window_request(b.account_id)).await.expect("동기화");
            assert_eq!(outcome.page.events.len(), 2, "창 안 2건만 발행(창 밖 1건 제외)");
            assert_eq!(outcome.page.next_cursor.as_ref().map(|c| c.0.as_str()), Some("sync-1"));
            assert!(!outcome.resync_required);
            assert!(outcome.tombstone_candidates.is_empty());
            assert_eq!(outcome.stats.pages_fetched, 2, "페이지 2회 순회");
            assert_eq!(outcome.stats.normalize.events_seen, 3);

            let reqs = mock.requests();
            assert_eq!(reqs.len(), 2);
            assert!(reqs[0].url.contains("timeMin="), "전체 동기화는 창 파라미터를 보낸다");
            assert!(reqs[0].url.contains("maxResults=2500"));
            assert!(reqs[1].url.contains("pageToken=p2"), "nextPageToken 추적(§1.3 결함 수정 이력)");
            assert!(!reqs[0].url.contains("singleEvents=true"), "마스터 수신 — singleEvents 생략");
        })
    }

    #[test]
    fn incremental_sync_sends_only_synctoken_without_window() {
        block_on(async {
            let (provider, mock, _store, b) = provider_with(vec![
                ok_json(200, page(
                    serde_json::json!([event_json("chg-1", "timed")]),
                    None, Some("sync-2"),
                )),
            ]);
            let mut request = window_request(b.account_id);
            request.cursor = Some(SyncCursor::new("tok-1").unwrap());
            let outcome = provider.sync_with_report(request).await.expect("증분");
            assert_eq!(outcome.page.events.len(), 1);
            assert_eq!(outcome.page.next_cursor.as_ref().map(|c| c.0.as_str()), Some("sync-2"));
            let url = &mock.requests()[0].url;
            assert!(url.contains("syncToken=tok-1"));
            assert!(!url.contains("timeMin="), "증분 요청은 창 파라미터를 보내지 않는다(Google 규격)");
            assert!(!url.contains("timeMax="));
        })
    }

    // ---------------- sync — 410 폴백 (§1.3 [PRD 요구]) ----------------

    #[test]
    fn sync_token_expiration_410_falls_back_to_full_resync_with_report() {
        block_on(async {
            let (provider, mock, _store, b) = provider_with(vec![
                ok_json(410, serde_json::json!({"error": {"code": 410, "message": "Sync token is expired."}})),
                ok_json(200, page(
                    serde_json::json!([event_json("fresh-1", "timed")]),
                    None, Some("sync-new"),
                )),
                // trait sync() 재검증용 — 같은 폴백을 두 번 통과한다.
                ok_json(410, serde_json::json!({"error": {"code": 410, "message": "Sync token is expired."}})),
                ok_json(200, page(
                    serde_json::json!([event_json("fresh-1", "timed")]),
                    None, Some("sync-new"),
                )),
            ]);
            let mut request = window_request(b.account_id);
            request.cursor = Some(SyncCursor::new("expired").unwrap());
            let outcome = provider.sync_with_report(request).await.expect("폴백 동기화");
            assert!(outcome.resync_required, "410 → 전체 재동기화 보고(빈 페이지 위장 아님)");
            assert_eq!(outcome.page.events.len(), 1);
            assert_eq!(outcome.page.next_cursor.as_ref().map(|c| c.0.as_str()), Some("sync-new"));

            let reqs = mock.requests();
            assert_eq!(reqs.len(), 2);
            assert!(reqs[0].url.contains("syncToken=expired"));
            assert!(!reqs[1].url.contains("syncToken="), "폴백 요청은 토큰 없이 창 전체");
            assert!(reqs[1].url.contains("timeMin="));

            // trait 경로도 같은 폴백을 통과한다(410이 오류로 새지 않는다).
            let mut request2 = window_request(b.account_id);
            request2.cursor = Some(SyncCursor::new("expired").unwrap());
            let page = provider.sync(request2).await.expect("trait sync");
            assert_eq!(page.events.len(), 1);
        })
    }

    // ---------------- sync — 오류 승격 (§0.1/§0.3/§1.5) ----------------

    #[test]
    fn error_statuses_are_promoted_per_contract() {
        block_on(async {
            // 401 → AuthenticationRequired.
            let (p, _m, _s, b) = provider_with(vec![ok_json(401, serde_json::json!({"error": {}}))]);
            let e = p.sync_with_report(window_request(b.account_id)).await.unwrap_err();
            assert!(matches!(e, PE::AuthenticationRequired));

            // 403 insufficient scope → ReconsentRequired (§1.5 [PRD 요구]).
            let (p, _m, _s, b) = provider_with(vec![ok_json(403,
                serde_json::json!({"error": {"code": 403, "message": "Request had insufficient authentication scopes."}}))]);
            let e = p.sync_with_report(window_request(b.account_id)).await.unwrap_err();
            match e {
                PE::ReconsentRequired { account_id } => assert_eq!(account_id, b.account_id),
                other => panic!("ReconsentRequired여야 한다: {other:?}"),
            }

            // 403 일반(공유 캘린더 권한 상실 등) → PermissionDenied.
            let (p, _m, _s, b) = provider_with(vec![ok_json(403,
                serde_json::json!({"error": {"code": 403, "message": "The calendar is not shared with you."}}))]);
            let e = p.sync_with_report(window_request(b.account_id)).await.unwrap_err();
            assert!(matches!(e, PE::PermissionDenied));

            // 429 + Retry-After → RateLimited.
            let (p, _m, _s, b) = provider_with(vec![Ok(HttpResponse {
                status: 429,
                headers: vec![("Retry-After".to_string(), "30".to_string())],
                body: serde_json::json!({"error": {"code": 429}}).to_string().into_bytes(),
            })]);
            let e = p.sync_with_report(window_request(b.account_id)).await.unwrap_err();
            assert!(matches!(e, PE::RateLimited { retry_after: Some(d) } if d.as_secs() == 30));

            // 네트워크 단절 — 승격 전파 (§0.1: 빈 목록으로 삼키지 않는다).
            let (p, _m, _s, b) = provider_with(vec![Err(PE::NetworkUnavailable)]);
            let e = p.sync_with_report(window_request(b.account_id)).await.unwrap_err();
            assert!(matches!(e, PE::NetworkUnavailable));
        })
    }

    #[test]
    fn missing_next_sync_token_and_missing_items_are_invalid_remote_data() {
        block_on(async {
            // 마지막 페이지에 nextSyncToken 없음 — "빈 목록 = 성공" 방지 승격.
            let (p, _m, _s, b) = provider_with(vec![ok_json(200, page(
                serde_json::json!([event_json("e1", "timed")]), None, None,
            ))]);
            let e = p.sync_with_report(window_request(b.account_id)).await.unwrap_err();
            assert!(matches!(e, PE::InvalidRemoteData));

            // items 키 누락 — envelope 잘림 승격(§0.2).
            let (p, _m, _s, b) = provider_with(vec![ok_json(200, serde_json::json!({"nextSyncToken": "t"}))]);
            let e = p.sync_with_report(window_request(b.account_id)).await.unwrap_err();
            assert!(matches!(e, PE::InvalidRemoteData));

            // items: [] + nextSyncToken — 정상 빈 창.
            let (p, _m, _s, b) = provider_with(vec![ok_json(200, page(
                serde_json::json!([]), None, Some("sync-empty"),
            ))]);
            let outcome = p.sync_with_report(window_request(b.account_id)).await.expect("빈 창");
            assert!(outcome.page.events.is_empty());
            assert!(outcome.page.next_cursor.is_some());
        })
    }

    // ---------------- sync — tombstone 후보 ----------------

    #[test]
    fn cancelled_events_are_reported_as_tombstone_candidates() {
        block_on(async {
            let cancelled = {
                let mut e = event_json("gone-1", "timed");
                e["status"] = "cancelled".into();
                e
            };
            let (provider, _mock, _store, b) = provider_with(vec![ok_json(200, page(
                serde_json::json!([event_json("alive-1", "timed"), cancelled]),
                None, Some("sync-t"),
            ))]);
            let outcome = provider.sync_with_report(window_request(b.account_id)).await.expect("동기화");
            assert_eq!(outcome.page.events.len(), 1);
            assert_eq!(outcome.page.events[0].source.remote_id.as_deref(), Some("alive-1"));
            assert_eq!(outcome.tombstone_candidates, vec!["gone-1".to_string()],
                "§10.3 방향 — 취소는 tombstone 후보로 리포트");
        })
    }

    // ---------------- guard · 입력 방어 ----------------

    #[test]
    fn foreign_account_and_bad_window_are_rejected_without_fetch() {
        block_on(async {
            // 미연결 계정 — 오류(빈 목록 = 성공 방지, §0.2).
            let (p, mock, _s, _b) = provider_with(vec![]);
            let e = p.sync_with_report(window_request(AccountId::generate())).await.unwrap_err();
            assert!(matches!(e, PE::ProviderUnavailable));
            assert!(mock.requests().is_empty());

            // 저장된 토큰 없음 — NOT_CONNECTED 통합형(§1.5).
            let mock = MockTransport::with(vec![]);
            let b = binding();
            let provider = GoogleCalendarProvider::new(
                b.clone(),
                TzName::new(KST).unwrap(),
                OAuthConfig { client_id: "client-123".into(), client_secret: None },
                mock.clone(),
                MemStore::empty(),
            );
            let e = provider.sync_with_report(window_request(b.account_id)).await.unwrap_err();
            assert!(matches!(e, PE::ProviderUnavailable), "토큰 없음 → ProviderUnavailable");
            assert!(mock.requests().is_empty(), "fetch 전에 거부");

            // 역전 창 — 로컬 입력 오류, fetch 없이 빈 페이지.
            let (p, mock, _s, b) = provider_with(vec![]);
            let tz = TzName::new(KST).unwrap();
            let now = tz.resolve_wall_clock(
                domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 8).unwrap().and_hms_opt(0, 0, 0).unwrap(),
            );
            let req = SyncRequest {
                account_id: b.account_id,
                time_min: now,
                time_max: now,
                cursor: None,
                trim_window: false,
            };
            let outcome = p.sync_with_report(req).await.expect("빈 페이지");
            assert!(outcome.page.events.is_empty());
            assert!(mock.requests().is_empty());
        })
    }

    #[test]
    fn max_pages_guard_is_enforced() {
        block_on(async {
            // nextPageToken이 가드를 초과해 이어지면 승격한다(§1.3 가드 유지).
            let responses: Vec<_> = (0..=MAX_PAGES + 1)
                .map(|i| ok_json(200, page(
                    serde_json::json!([]),
                    Some(&format!("p{i}")),
                    None,
                )))
                .collect();
            let (p, _m, _s, b) = provider_with(responses);
            let e = p.sync_with_report(window_request(b.account_id)).await.unwrap_err();
            assert!(matches!(e, PE::InvalidRemoteData));
        })
    }

    // ---------------- Writer ----------------

    #[test]
    fn create_posts_body_with_send_updates_and_returns_normalized_event() {
        block_on(async {
            let (provider, mock, _store, b) = provider_with(vec![
                ok_json(200, event_json("remote-9", "timed")),
            ]);
            let tz = TzName::new(KST).unwrap();
            let when = domain::EventTime::from_wall_clock(
                domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 16).unwrap().and_hms_opt(14, 0, 0).unwrap(),
                domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 16).unwrap().and_hms_opt(15, 0, 0).unwrap(),
                tz,
            )
            .unwrap();
            let mut event = Event::new(
                domain::EventId::generate(),
                SourceRef::new(ProviderKind::GoogleCalendar, b.account_id, None),
                b.calendar_id,
                "새 회의",
                when,
            );
            event.attendees.push(domain::Attendee::new("peer@example.com", ResponseStatus::NeedsAction));
            let local_id = event.id;

            let created = provider
                .create_event(CreateEvent { event })
                .await
                .expect("생성");
            assert_eq!(created.id, local_id, "로컬 정본 id 보존");
            assert_eq!(created.source.remote_id.as_deref(), Some("remote-9"));
            assert_eq!(created.revision, Revision::ETag("ETAG-remote-9".into()));

            let req = &mock.requests()[0];
            assert_eq!(req.method, HttpMethod::Post);
            assert!(req.url.contains("sendUpdates=all"), "참석자 있으면 all(§1.4)");
            let body = mock.last_body();
            assert!(body.contains("\"summary\":\"새 회의\""));
            assert!(body.contains("\"dateTime\":\"2026-10-16T14:00:00\""));
            assert!(body.contains("\"timeZone\":\"Asia/Seoul\""));
        })
    }

    #[test]
    fn update_patches_with_null_clearing_and_preserves_local_id() {
        block_on(async {
            let (provider, mock, _store, b) = provider_with(vec![
                ok_json(200, event_json("remote-9", "allday")),
            ]);
            let when = domain::EventTime::all_day(
                domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
                domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 22).unwrap(),
            )
            .unwrap();
            let event = Event::new(
                domain::EventId::generate(),
                SourceRef::new(ProviderKind::GoogleCalendar, b.account_id, Some("remote-9".into())),
                b.calendar_id,
                "이동된 종일",
                when,
            );
            let updated = provider
                .update_event(UpdateEvent { event })
                .await
                .expect("수정");
            assert_eq!(updated.source.remote_id.as_deref(), Some("remote-9"));

            let req = &mock.requests()[0];
            assert_eq!(req.method, HttpMethod::Patch);
            assert!(req.url.contains("events/remote-9"));
            assert!(req.url.contains("sendUpdates=none"), "참석자 없으면 none(§1.4)");
            let body = mock.last_body();
            assert!(body.contains("\"date\":\"2026-10-20\""));
            assert!(
                body.contains("\"dateTime\":null"),
                "§1.4 patch null-clearing — date·dateTime 공존 방지: {body}"
            );
            assert!(body.contains("\"colorId\":null"), "도메인 색 없음 → null 전송(기본색 복귀)");
        })
    }

    #[test]
    fn delete_is_idempotent_on_404_and_410() {
        block_on(async {
            let (provider, _mock, _store, b) = provider_with(vec![
                ok_json(204, serde_json::json!(null)),
                ok_json(404, serde_json::json!({"error": {"code": 404}})),
                ok_json(410, serde_json::json!({"error": {"code": 410}})),
            ]);
            let source = SourceRef::new(
                ProviderKind::GoogleCalendar,
                b.account_id,
                Some("gone-1".into()),
            );
            for _ in 0..3 {
                provider
                    .delete_event(DeleteEvent { source: source.clone(), revision: None })
                    .await
                    .expect("멱등 삭제");
            }

            // 권한 오류는 승격된다 — 바인딩 계정이 일치하는 provider로.
            let (p2, _m2, _s2, b2) = provider_with(vec![ok_json(403,
                serde_json::json!({"error": {"code": 403, "message": "forbidden"}}))]);
            let own_source = SourceRef::new(
                ProviderKind::GoogleCalendar,
                b2.account_id,
                Some("gone-1".into()),
            );
            let e = p2
                .delete_event(DeleteEvent { source: own_source, revision: None })
                .await
                .unwrap_err();
            assert!(matches!(e, PE::PermissionDenied), "실제 오류: {e:?}");

            // 다른 provider 출처 — 거부.
            let (p3, mock3, _s3, b3) = provider_with(vec![]);
            let e = p3
                .delete_event(DeleteEvent {
                    source: SourceRef::new(ProviderKind::Ics, b3.account_id, Some("x".into())),
                    revision: None,
                })
                .await
                .unwrap_err();
            assert!(matches!(e, PE::ProviderUnavailable));
            assert!(mock3.requests().is_empty());
        })
    }

    #[test]
    fn update_without_remote_id_is_invalid_input() {
        block_on(async {
            let (provider, mock, _store, b) = provider_with(vec![]);
            let event = Event::new(
                domain::EventId::generate(),
                SourceRef::new(ProviderKind::GoogleCalendar, b.account_id, None),
                b.calendar_id,
                "로컬 전용",
                domain::EventTime::all_day(
                    domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
                    domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 21).unwrap(),
                )
                .unwrap(),
            );
            let e = provider.update_event(UpdateEvent { event }).await.unwrap_err();
            assert!(matches!(e, PE::InvalidRemoteData), "원격 식별 부재 — create 경로 안내");
            assert!(mock.requests().is_empty());
        })
    }

    // ---------------- RSVP ----------------

    #[test]
    fn respond_invite_swaps_only_self_status_with_send_updates_none() {
        block_on(async {
            let event_body = {
                let mut e = event_json("invite-1", "timed");
                e["attendees"] = serde_json::json!([
                    { "email": "organizer@example.com", "responseStatus": "accepted", "organizer": true },
                    { "email": "me@example.com", "self": true, "responseStatus": "needsAction" }
                ]);
                e
            };
            let (provider, mock, _store, _b) = provider_with(vec![
                ok_json(200, event_body.clone()),
                ok_json(200, event_body),
            ]);
            let updated = provider
                .respond_invite("invite-1", ResponseStatus::Declined)
                .await
                .expect("RSVP");

            let reqs = mock.requests();
            assert_eq!(reqs.len(), 2, "get 후 patch(§1.4 respondEvent)");
            assert_eq!(reqs[0].method, HttpMethod::Get);
            assert_eq!(reqs[1].method, HttpMethod::Patch);
            assert!(reqs[1].url.contains("sendUpdates=none"), "RSVP는 none 고정(§1.4)");
            let body = mock.last_body();
            assert!(body.contains("\"responseStatus\":\"declined\""));
            assert!(body.contains("\"responseStatus\":\"accepted\""), "타인 상태 보존");
            assert_eq!(updated.source.remote_id.as_deref(), Some("invite-1"));
        })
    }

    // ---------------- 발견 · 서명 ----------------

    #[test]
    fn list_remote_calendars_maps_and_falls_back_to_primary() {
        block_on(async {
            let (provider, mock, _store, _b) = provider_with(vec![ok_json(200, serde_json::json!({
                "items": [
                    {
                        "id": "work@example.com",
                        "summary": "업무 캘린더",
                        "summaryOverride": "회사",
                        "backgroundColor": "#3F51B5",
                        "foregroundColor": "#ffffff",
                        "accessRole": "owner",
                        "primary": false
                    },
                    {
                        "id": "primary",
                        "summary": "내 캘린더",
                        "backgroundColor": "깨진색",
                        "accessRole": "owner",
                        "primary": true
                    }
                ]
            }))]);
            let remote = provider.list_remote_calendars().await.expect("발견");
            assert_eq!(remote.len(), 2);
            assert_eq!(remote[0].title, "회사", "§1.8-6 — summaryOverride 우선");
            assert_eq!(remote[0].color.as_ref().map(|c| c.background.as_str()), Some("#3F51B5"));
            assert_eq!(remote[0].access_role.as_deref(), Some("owner"), "§1.8-8");
            assert!(remote[1].color.is_none(), "§1.8-7 검증 실패 → 팔레트 폴백 신호");
            assert!(remote[1].primary);
            assert!(mock.requests()[0].url.contains("calendarList"));
            assert!(mock.requests()[0].url.contains("maxResults=250"));

            // 빈 목록 → primary 단일 폴백(§1.8-1).
            let (provider, _mock, _store, _b) =
                provider_with(vec![ok_json(200, serde_json::json!({ "items": [] }))]);
            let remote = provider.list_remote_calendars().await.expect("폴백");
            assert_eq!(remote.len(), 1);
            assert_eq!(remote[0].id, "primary");
            assert!(remote[0].primary);
        })
    }

    #[test]
    fn descriptor_accounts_and_calendars_describe_binding() {
        block_on(async {
            let (p, _mock, _store, b) = provider_with(vec![]);
            let d = p.descriptor();
            assert_eq!(d.provider, ProviderKind::GoogleCalendar);
            assert_eq!(d.display_name, "기본 캘린더");

            let caps = p.capabilities();
            assert!(caps.read && caps.create && caps.update && caps.delete);
            assert!(caps.respond_invite && caps.event_color && caps.delta_sync,
                "§1.7 + PRD §9.2 — delta는 syncToken 신규 구현");

            let accounts = p.accounts().await.expect("계정");
            assert_eq!(accounts.len(), 1);
            assert_eq!(accounts[0].provider, ProviderKind::GoogleCalendar);
            assert_eq!(accounts[0].title, "me@example.com");

            let calendars = p.calendars(b.account_id).await.expect("캘린더");
            assert_eq!(calendars.len(), 1);
            assert_eq!(calendars[0].id, b.calendar_id);
            assert_eq!(calendars[0].title, "기본 캘린더");
            assert_eq!(calendars[0].color, CalendarColor::default_palette(), "§1.8-7 기본색");

            let others = p.calendars(AccountId::generate()).await.expect("빈 목록");
            assert!(others.is_empty());
        })
    }

    #[test]
    fn events_url_percent_encodes_calendar_and_event_ids() {
        // 공휴일 캘린더 id의 `#`·`@`가 문자열 삽입 시 URL fragment로 잘려 404가
        // 나던 회귀 방지 — path segment 인코딩으로 %23·%40이 되어야 한다.
        let b = GoogleCalendarBinding {
            remote_calendar_id: "ko.south_korea#holiday@group.v.calendar.google.com".into(),
            ..binding()
        };
        let provider = GoogleCalendarProvider::new(
            b,
            TzName::new(KST).unwrap(),
            OAuthConfig { client_id: "c".into(), client_secret: None },
            MockTransport::with(vec![]),
            MemStore::with(fresh_tokens()),
        );
        let url = provider.events_url(&[], None).expect("url");
        // 핵심: `#`는 반드시 %23으로 인코딩되어야 잘리지 않는다(fragment 방지).
        // `@`는 path segment에서 유효 문자라 그대로 두어도 Google이 받아들인다
        // (ykkim@klic.co.kr/events가 200으로 실증됨).
        assert!(
            url.contains("ko.south_korea%23holiday"),
            "캘린더 id의 #가 %23으로 인코딩되어야 한다: {url}"
        );
        assert!(!url.contains("ko.south_korea/events"), "잘리면 안 됨: {url}");
        assert!(!url.contains('#'), "URL에 raw # 가 남으면 안 됨: {url}");
        assert!(url.contains("/events"), "events 경로 포함: {url}");

        // 이벤트 id도 세그먼트 인코딩(특수문자 방어).
        let url2 = provider.events_url(&[], Some("evt id#1")).expect("url2");
        assert!(url2.contains("evt%20id%231"), "이벤트 id 인코딩: {url2}");
    }

    // ---------------- 토큰 갱신 경로 ----------------

    #[test]
    fn expired_token_refreshes_before_sync_and_persists() {
        block_on(async {
            let expired = TokenSet {
                access_token: "stale".into(),
                refresh_token: Some("rt-old".into()),
                scope: SCOPE_CALENDAR_EVENTS.to_string(),
                expires_at: unix_now() - 10,
            };
            let mock = MockTransport::with(vec![
                ok_json(200, serde_json::json!({
                    "access_token": "fresh",
                    "expires_in": 3600,
                    "scope": SCOPE_CALENDAR_EVENTS
                })),
                ok_json(200, page(serde_json::json!([]), None, Some("sync-after"))),
            ]);
            let store = MemStore::with(expired);
            let b = binding();
            let provider = GoogleCalendarProvider::new(
                b.clone(),
                TzName::new(KST).unwrap(),
                OAuthConfig { client_id: "client-123".into(), client_secret: None },
                mock.clone(),
                store.clone(),
            );
            let outcome = provider.sync_with_report(window_request(b.account_id)).await.expect("동기화");
            assert!(outcome.page.events.is_empty());
            assert_eq!(mock.requests().len(), 2, "토큰 endpoint 후 events");
            let token_url = mock.requests()[0].url.clone();
            assert!(token_url.contains("oauth2.googleapis.com/token"), "갱신이 먼저다: {token_url}");
            assert_eq!(store.save_count(), 1, "갱신 토큰 저장(secure-store 경유 port)");
            let saved = store.tokens.lock().unwrap().clone().unwrap();
            assert_eq!(saved.access_token, "fresh");
            assert_eq!(saved.refresh_token.as_deref(), Some("rt-old"), "로테이션 미제공 시 기존 유지");
        })
    }
}
