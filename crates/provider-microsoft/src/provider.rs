//! MS Graph 캘린더 provider — [`EventReader`]·[`EventWriter`] 구현 (계약
//! 문서 §3, PRD §9).
//!
//! ## 동기화 행동 (§3.3 + [갭] delta 신규)
//!
//! - 캘린더 목록(§3.2 `/me/calendars`)을 매 동기화마다 읽고, 캘린더별로
//!   창 delta(`calendarView/delta`, §3.3 [갭])를 순회한다. 레거시의
//!   calendarView 전체 창 조회와 창 의미를 공유하면서 증분 cursor를 얻는
//!   구성이다 — PRD §9.2 "Microsoft Graph delta O" 이행.
//! - cursor는 캘린더별 deltaLink의 JSON 맵을 [`SyncCursor`] 불투명 문자열로
//!   실어 나른다. 발행 주체가 이 provider이므로 손상 커서는 폐기(full
//!   sync)가 안전한 기본이다(판정 기록).
//! - **deltaLink 만료(410)·부재 → full sync 폴백**: 410이면 같은 호출 안에
//!   창 delta로 재시작해 자가 치유하고, 만료 캘린더를
//!   [`MsSyncOutcome::full_resync_calendars`]로 리포트한다(deltaLink 부재도
//!   동일 — 잘린 페이지네이션이 cursor로 굳는 것을 방지한다).
//! - 캘린더 목록 실패 시 승격·폴백 구분(§0.1 vs §3.3-5): 네트워크·429·401·
//!   재동의·타임아웃은 승격, 그 외(403·5xx·스키마)·빈 목록은 기본 캘린더
//!   폴백(/me/calendar)이다.
//! - 전 캘린더 403 스킵으로 "이벤트 0건"이 되면 그 오류를 승격한다(§0.2 —
//!   scope 계열 403은 [`ProviderError::ReconsentRequired`], 그 외는
//!   [`ProviderError::PermissionDenied`]). "빈 목록 = 성공" 금지.
//! - 시리즈 마스터는 스킵하고 회차(instance)만 정규화한다 — calendarView
//!   계열 응답은 회차가 이미 전개되어 온다(§3.2 관측). 스킵 수는 통계로
//!   노출해 조용한 손실을 막는다.
//! - tombstone 후보: `@removed` 아이템의 remote_id를
//!   [`MsSyncOutcome::removed_remote_ids`]로 리포트한다 — 확정은
//!   application의 몫이다(ICS 선례와 동일 경계).
//!
//! ## 쓰기 라우팅 (§3.4 msWriteBase)
//!
//! 생성은 하위 캘린더 지정 시 `/me/calendars/{calId}/events`, 미지정은
//! `/me/events`. 수정·삭제는 이벤트 id가 메일함 전역 유일하므로
//! `/me/events/{id}`다. 조건부 쓰기(If-Match changeKey)는 보류했다 —
//! `ProviderError`에 Conflict variant가 없어 412를 정직하게 표현할 수
//! 없다(판정 기록: provider-api 오류 계약 확장 과제, 레거시도 changeKey
//! 미사용이므로 v1은 패리티 유지).
//!
//! ## port 밖 확장
//!
//! RSVP(accept/decline/tentativelyAccept, §3.2)와 delta 폴백 신호는
//! provider-api port에 슬롯이 없어 구체 타입 메서드로 제공한다(ICS의
//! [`crate::provider`] `sync_with_report`와 같은 과도 패턴 — port 승격은
//! 상위 조정 과제다). capability는 §3.7 전항목 true([`ProviderCapabilities::
//! read_write_full`])을 유지한다.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use domain::{
    AccountId, Calendar, CalendarColor, CalendarId, Event, ProviderKind, SourceRef, TimeRange,
    TzName,
};
use domain::chrono::SecondsFormat;
use provider_api::{
    Account, CreateEvent, DeleteEvent, EventReader, EventWriter, HttpTransport,
    ProviderCapabilities, ProviderDescriptor, ProviderError, ProviderResult, SyncCursor, SyncPage,
    SyncRequest, UpdateEvent,
};

use crate::graph::{
    is_scope_denial, GraphClient, PageOutcome, RejectedResponse, WriteOutcome,
    FALLBACK_CALENDAR_COLOR,
};
use crate::mapping::{self, GraphCalendarDto, GraphCategory, GraphCategoryDto, ParsedGraphItem};
use crate::oauth::{self, LoopbackCode, LoopbackListener, MsAuthConfig, Pkce, TokenSet, TokenStore};

/// 캘린더 목록 조회 실패 시 승격하지 않고 기본 캘린더 폴백하는 오류 집합
/// 판정 — 네트워크·스로틀·인증·재동의·타임아웃은 승격 대상이다(§0.1,
/// §0.3, §3.3-5 대비).
fn is_list_failure_promotable(error: &ProviderError) -> bool {
    matches!(
        error,
        ProviderError::NetworkUnavailable
            | ProviderError::RateLimited { .. }
            | ProviderError::AuthenticationRequired
            | ProviderError::ReconsentRequired { .. }
            | ProviderError::Timeout
    )
}

/// [`MsGraphProvider::sync_with_report`]의 확장 결과 — trait 계약
/// ([`SyncPage`])은 유지하고 delta 폴백 신호·tombstone 후보·통계를
/// 덧붙인다(ICS 선례 패턴 — 확정·대응은 application 몫).
#[derive(Debug, Clone, PartialEq)]
pub struct MsSyncOutcome {
    pub page: SyncPage,
    /// `@removed` 항목의 remote_id — tombstone 후보 (§3.3 [갭], §19.3).
    pub removed_remote_ids: Vec<String>,
    /// deltaLink 만료(410) 또는 부재로 이번 호출에 full sync를 수행한
    /// 캘린더의 graph id (§3.3 폴백 시그널).
    pub full_resync_calendars: Vec<String>,
    /// 403/404로 스킵한 캘린더 (§0.3 — 캘린더별 degrade).
    pub skipped_calendars: Vec<SkippedCalendar>,
    /// 스킵된 시리즈 마스터 수(회차는 별개 아이템으로 정규화된다).
    pub series_masters_skipped: usize,
    /// 스키마 오염으로 스킵한 이벤트 수(§0.2 통계 장치).
    pub unmappable_events: usize,
    /// 이번 실행에 새 발급한 graph id → local CalendarId — application이
    /// 저장해 [`MsGraphProvider::from_connected`]에 재주입하면 재시작
    /// 간에도 이벤트 조인이 유지된다.
    pub calendar_id_assignments: Vec<(String, CalendarId)>,
}

impl Default for MsSyncOutcome {
    /// SyncPage가 Default가 없어 수동 구현한다 — 빈 페이지 + 빈 리포트.
    fn default() -> Self {
        Self {
            page: SyncPage { events: Vec::new(), next_cursor: None },
            removed_remote_ids: Vec::new(),
            full_resync_calendars: Vec::new(),
            skipped_calendars: Vec::new(),
            series_masters_skipped: 0,
            unmappable_events: 0,
            calendar_id_assignments: Vec::new(),
        }
    }
}

/// 스킵된 캘린더 기록.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedCalendar {
    pub graph_id: String,
    pub error_code: Option<String>,
}

/// OAuth 인가 세션 — [`begin_connect`]와 [`complete_connect`] 사이의
/// PKCE·state 보관함. `authorize_url`로 브라우저를 연 뒤
/// [`LoopbackListener`]에서 코드를 받아 완성 호출로 넘긴다.
#[derive(Debug, Clone)]
pub struct ConnectSession {
    /// 동의 화면 URL — application이 브라우저로 연다(§3.1).
    pub authorize_url: String,
    pub(crate) pkce: Pkce,
    pub(crate) state: String,
}

/// RSVP 선택 — MS는 accept/decline/tentativelyAccept 3종 (§3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RsvpResponse {
    Accept,
    Decline,
    Tentative,
}

impl RsvpResponse {
    fn action(&self) -> &'static str {
        match self {
            RsvpResponse::Accept => "accept",
            RsvpResponse::Decline => "decline",
            RsvpResponse::Tentative => "tentativelyAccept",
        }
    }
}

/// MS Graph 캘린더 provider — 계정 1건당 1 인스턴스.
pub struct MsGraphProvider {
    config: MsAuthConfig,
    transport: Arc<dyn HttpTransport>,
    graph: GraphClient,
    store: Arc<dyn TokenStore>,
    store_key: String,
    account_id: AccountId,
    email: String,
    /// `Prefer: outlook.timezone` 값 (§3.2 — 서버가 오프셋 없는 로컬
    /// 문자열을 줄 때의 해석 존).
    display_tz: TzName,
    tokens: Mutex<Option<TokenSet>>,
    /// graph id → local CalendarId. 재시작 간 안정성은 application이
    /// assignments를 저장·재주입하는 것으로 유지한다(ICS 선례 — provider가
    /// 매번 새 ID를 내면 저장 이벤트와의 조인이 깨진다).
    calendar_ids: Mutex<HashMap<String, CalendarId>>,
    palette: Mutex<Vec<GraphCategory>>,
}

impl MsGraphProvider {
    // -- 연결 ----------------------------------------------------------------

    /// 인가 시작 — PKCE 발급·동의 URL 작성(§3.1). application이 세션의
    /// `authorize_url`로 브라우저를 열고 [`LoopbackListener`]로 코드를
    /// 받아 [`complete_connect`]로 넘긴다.
    pub fn begin_connect(
        config: &MsAuthConfig,
        listener: &dyn LoopbackListener,
    ) -> ProviderResult<ConnectSession> {
        let pkce = Pkce::generate();
        let state = oauth::random_state();
        let authorize_url =
            oauth::build_authorize_url(config, &listener.redirect_uri(), &pkce, &state);
        Ok(ConnectSession { authorize_url, pkce, state })
    }

    /// 인가 코드 → 토큰 교환 → `/me` 계정 확인으로 provider를 완성한다
    /// (§3.1 — `mail || userPrincipalName`).
    ///
    /// state 불일치는 CSRF 시도로 본다 — [`ProviderError::InvalidRemoteData`]
    /// 로 거부한다.
    /// 인자 8개는 연결 흐름의 주입 목록이다 — 설정 묶음으로 감싸면
    /// application이 부품을 풀어 다시 넣는 불일치만 생긴다(allow 근거).
    #[allow(clippy::too_many_arguments)]
    pub async fn complete_connect(
        config: MsAuthConfig,
        display_tz: TzName,
        transport: Arc<dyn HttpTransport>,
        store: Arc<dyn TokenStore>,
        store_key: impl Into<String>,
        redirect_uri: &str,
        session: &ConnectSession,
        received: LoopbackCode,
    ) -> ProviderResult<MsGraphProvider> {
        if received.state.as_deref() != Some(session.state.as_str()) {
            return Err(ProviderError::InvalidRemoteData);
        }
        let tokens = oauth::exchange_code(
            &*transport,
            &config,
            &received.code,
            redirect_uri,
            &session.pkce,
        )
        .await?;
        let store_key = store_key.into();
        store.save(&store_key, &tokens);

        let mut provider = Self::build(
            config,
            display_tz,
            transport,
            store,
            store_key,
            AccountId::generate(),
            String::new(),
            Vec::new(),
        );
        provider.store_tokens(tokens);

        let token = provider.access_token().await?;
        let me = provider
            .graph
            .fetch_object(&provider.graph.me_url(), &token, None)
            .await?
            .map_err(|rej| provider.translate_rejected(rej))?;
        let email = me
            .get("mail")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                me.get("userPrincipalName")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
            })
            .ok_or(ProviderError::InvalidRemoteData)?
            .to_string();
        provider.email = email;
        Ok(provider)
    }

    /// 저장된 토큰으로 재구성 — application이 assignments를 재주입해
    /// 캘린더 ID 안정성을 유지한다.
    #[allow(clippy::too_many_arguments)]
    pub fn from_connected(
        config: MsAuthConfig,
        display_tz: TzName,
        transport: Arc<dyn HttpTransport>,
        store: Arc<dyn TokenStore>,
        store_key: impl Into<String>,
        account_id: AccountId,
        email: impl Into<String>,
        calendar_id_assignments: Vec<(String, CalendarId)>,
    ) -> ProviderResult<MsGraphProvider> {
        let store_key = store_key.into();
        let tokens =
            store.load(&store_key).ok_or(ProviderError::ProviderUnavailable)?;
        let provider = Self::build(
            config,
            display_tz,
            transport,
            store,
            store_key,
            account_id,
            email.into(),
            calendar_id_assignments,
        );
        provider.store_tokens(tokens);
        Ok(provider)
    }

    #[allow(clippy::too_many_arguments)]
    fn build(
        config: MsAuthConfig,
        display_tz: TzName,
        transport: Arc<dyn HttpTransport>,
        store: Arc<dyn TokenStore>,
        store_key: String,
        account_id: AccountId,
        email: String,
        calendar_id_assignments: Vec<(String, CalendarId)>,
    ) -> MsGraphProvider {
        let graph = GraphClient::new(transport.clone());
        let calendar_ids =
            calendar_id_assignments.into_iter().collect::<HashMap<_, _>>();
        MsGraphProvider {
            config,
            transport,
            graph,
            store,
            store_key,
            account_id,
            email,
            display_tz,
            tokens: Mutex::new(None),
            calendar_ids: Mutex::new(calendar_ids),
            palette: Mutex::new(Vec::new()),
        }
    }

    /// 연결 계정의 표시 이메일.
    pub fn email(&self) -> &str {
        &self.email
    }

    /// 그룹 스코프 관리자 동의 안내 (§3.1) — 403 스킵 리포트와 함께 UI가
    /// 노출한다.
    pub fn group_scope_notice(&self) -> &'static str {
        crate::oauth::GROUP_SCOPE_ADMIN_NOTICE
    }

    /// 현재 캘린더 ID 배정 스냅샷 — application 영속용.
    pub fn calendar_id_assignments(&self) -> Vec<(String, CalendarId)> {
        self.calendar_ids
            .lock()
            .expect("calendar_ids 락")
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect()
    }

    fn store_tokens(&self, tokens: TokenSet) {
        *self.tokens.lock().expect("tokens 락") = Some(tokens);
    }

    // -- 토큰 ----------------------------------------------------------------

    /// 유효 access_token — 만료 60초 전부터 갱신한다(§3.1).
    async fn access_token(&self) -> ProviderResult<String> {
        let now = oauth::now_epoch();
        {
            let tokens = self.tokens.lock().expect("tokens 락");
            if let Some(t) = tokens.as_ref() {
                if !t.is_stale(now, oauth::TOKEN_REFRESH_MARGIN_SECS) {
                    return Ok(t.access_token.clone());
                }
            }
        }
        self.refresh_tokens().await?;
        self.tokens
            .lock()
            .expect("tokens 락")
            .as_ref()
            .map(|t| t.access_token.clone())
            .ok_or(ProviderError::ProviderUnavailable)
    }

    async fn refresh_tokens(&self) -> ProviderResult<()> {
        let current = self
            .tokens
            .lock()
            .expect("tokens 락")
            .clone()
            .ok_or(ProviderError::AuthenticationRequired)?;
        match oauth::refresh_tokens(&*self.transport, &self.config, &current).await {
            Ok(next) => {
                self.store.save(&self.store_key, &next);
                *self.tokens.lock().expect("tokens 락") = Some(next);
                Ok(())
            }
            // 계정이 확정된 뒤의 갱신 실패(invalid_grant 계열)는 재연결
            // 배너 대상이다 — AuthenticationRequired로 흘리면 계정별
            // 실패가 "빈 목록"으로 위장될 수 있다(§0.2 사고 방지).
            Err(ProviderError::AuthenticationRequired) => Err(
                ProviderError::ReconsentRequired { account_id: self.account_id },
            ),
            Err(other) => Err(other),
        }
    }

    // -- 오류 정책 -----------------------------------------------------------

    /// 거절 응답의 port 정규형 — 403이라도 scope/동의 계열 코드면
    /// [`ProviderError::ReconsentRequired`]로 재분류한다(§3.1 관리자
    /// 미승인, §9.0.2 규약 일반화).
    fn translate_rejected(&self, rej: RejectedResponse) -> ProviderError {
        let scope_flavored = rej
            .error_code
            .as_deref()
            .map(is_scope_denial)
            .unwrap_or(false);
        match (rej.error, scope_flavored) {
            (ProviderError::PermissionDenied, true) => {
                ProviderError::ReconsentRequired { account_id: self.account_id }
            }
            (other, _) => other,
        }
    }

    /// 캘린더 단위로 스킵해도 되는 실패인가 — 403(권한)·404(사라진 캘린더)
    /// 만이다(§0.3; 그 외는 승격이 원칙이다).
    fn is_degradable(rej: &RejectedResponse) -> bool {
        rej.status == 403 || rej.status == 404
    }

    // -- 읽기 ----------------------------------------------------------------

    async fn fetch_calendars(&self, token: &str) -> ProviderResult<Vec<GraphCalendarDto>> {
        match self
            .graph
            .fetch_page(&self.graph.calendars_url(), token, Some(&self.display_tz))
            .await?
        {
            PageOutcome::Page(page) => Ok(page
                .items
                .iter()
                .filter_map(|v| serde_json::from_value::<GraphCalendarDto>(v.clone()).ok())
                .collect()),
            // 파싱 못한 항목은 스킵(degrade) — 목록 전체 오염이 아니라 개별
            // 항목 오염이므로 §0.2 승격 대상이 아니다. 전 항목 오염이면
            // 빈 목록 폴백 경로에서 기본 캘린더가 대신한다.
            PageOutcome::Rejected(rej) => Err(self.translate_rejected(rej)),
            PageOutcome::DeltaExpired(_) => Err(ProviderError::InvalidRemoteData),
        }
    }

    /// 기본 캘린더 폴백 (§3.3-5) — `/me/calendar` 단일 객체.
    async fn fetch_default_calendar(&self, token: &str) -> ProviderResult<GraphCalendarDto> {
        let value = self
            .graph
            .fetch_object(&self.graph.default_calendar_url(), token, Some(&self.display_tz))
            .await?
            .map_err(|rej| self.translate_rejected(rej))?;
        serde_json::from_value::<GraphCalendarDto>(value)
            .map_err(|_| ProviderError::InvalidRemoteData)
    }

    /// 카테고리 팔레트 (§3.2 masterCategories) — 실패는 degrade한다(색
    /// 없음). 카테고리 생성 409 무시 관측(§3.5)과 같은 방향의 판정이다.
    async fn fetch_palette(&self, token: &str) -> Vec<GraphCategory> {
        let page = match self
            .graph
            .fetch_page(&self.graph.master_categories_url(), token, None)
            .await
        {
            Ok(PageOutcome::Page(page)) => page,
            _ => return Vec::new(),
        };
        page.items
            .iter()
            .filter_map(|v| serde_json::from_value::<GraphCategoryDto>(v.clone()).ok())
            .filter_map(|dto| {
                let name = dto
                    .display_name
                    .filter(|s| !s.trim().is_empty())?;
                Some(GraphCategory { name, preset: dto.color.as_deref().and_then(mapping::parse_preset) })
            })
            .collect()
    }

    fn local_calendar_id(
        &self,
        graph_id: &str,
        assignments: &mut Vec<(String, CalendarId)>,
    ) -> CalendarId {
        let mut map = self.calendar_ids.lock().expect("calendar_ids 락");
        if let Some(id) = map.get(graph_id) {
            return *id;
        }
        let id = CalendarId::generate();
        map.insert(graph_id.to_string(), id);
        assignments.push((graph_id.to_string(), id));
        id
    }

    fn graph_id_for_local(&self, local: CalendarId) -> Option<String> {
        self.calendar_ids
            .lock()
            .expect("calendar_ids 락")
            .iter()
            .find(|(_, id)| **id == local)
            .map(|(k, _)| k.clone())
    }

    fn parse_cursor(&self, cursor: Option<&SyncCursor>) -> HashMap<String, String> {
        let Some(raw) = cursor else { return HashMap::new() };
        // 발행 주체가 이 provider다 — 손상 커서는 폐기가 안전한다.
        serde_json::from_str(&raw.0).unwrap_or_default()
    }

    /// 캘린더 1건의 delta 스트림 수집. 스킵 판정 시 `Ok(None)`.
    ///
    /// deltaLink 만료(410)는 같은 호출 안에서 창 delta로 재시작해 자가
    /// 치유하고 만료를 리포트한다(§3.3 폴백 시그널).
    #[allow(clippy::too_many_arguments)]
    async fn collect_calendar(
        &self,
        dto: &GraphCalendarDto,
        stored_link: Option<String>,
        window: (&str, &str),
        token: &str,
        outcome: &mut MsSyncOutcome,
    ) -> ProviderResult<Option<crate::graph::DeltaStream>> {
        let graph_id = dto.id.as_str();
        let full_url = self.graph.calendar_delta_url(graph_id, window.0, window.1);
        let first_url = stored_link.clone().unwrap_or_else(|| full_url.clone());
        let page = match self
            .graph
            .fetch_page(&first_url, token, Some(&self.display_tz))
            .await?
        {
            PageOutcome::Page(page) => page,
            PageOutcome::DeltaExpired(_) => {
                if stored_link.is_some() {
                    // deltaLink 만료(410) — full sync 폴백 (§3.3 [갭]).
                    outcome.full_resync_calendars.push(graph_id.to_string());
                    match self
                        .graph
                        .fetch_page(&full_url, token, Some(&self.display_tz))
                        .await?
                    {
                        PageOutcome::Page(page) => page,
                        // 새 창 요청이 곧바로 410/거절이면 스키마 이상이다.
                        _ => return Err(ProviderError::InvalidRemoteData),
                    }
                } else {
                    return Err(ProviderError::InvalidRemoteData);
                }
            }
            PageOutcome::Rejected(rej) => {
                if Self::is_degradable(&rej) {
                    outcome.skipped_calendars.push(SkippedCalendar {
                        graph_id: graph_id.to_string(),
                        error_code: rej.error_code.clone(),
                    });
                    return Ok(None);
                }
                return Err(self.translate_rejected(rej));
            }
        };
        self.graph
            .walk_pages(page, token, &self.display_tz)
            .await
            .map(Some)
    }

    /// 동기화 본체 — trait [`SyncPage`]에 폴백 신호·tombstone 후보를
    /// 덧붙인 확장 결과를 돌려준다.
    ///
    /// 판정 기록 2건(ICS 선례 준용):
    /// - **요청 계정 불일치는 오류다** — 빈 결과로 답하면 §0.2 사고의
    ///   재현이다.
    /// - **빈/역전 창은 fetch 없이 빈 페이지다** — 창은 로컬 입력이므로
    ///   승격 대상이 아니다.
    pub async fn sync_with_report(&self, request: SyncRequest) -> ProviderResult<MsSyncOutcome> {
        if request.account_id != self.account_id {
            return Err(ProviderError::ProviderUnavailable);
        }
        let mut outcome = MsSyncOutcome::default();
        let window = match TimeRange::new(request.time_min, request.time_max) {
            Ok(w) => w,
            Err(_) => return Ok(outcome),
        };

        let token = self.access_token().await?;
        let links = self.parse_cursor(request.cursor.as_ref());

        // 캘린더 목록 (§3.2) — 승격형 실패는 그대로 승격, 나머지·빈 목록은
        // 기본 캘린더 폴백(§3.3-5).
        let list = match self.fetch_calendars(&token).await {
            Ok(list) => Some(list),
            Err(e) if is_list_failure_promotable(&e) => return Err(e),
            Err(_) => None,
        };
        let targets = match list {
            Some(list) if !list.is_empty() => list,
            _ => vec![self.fetch_default_calendar(&token).await?],
        };

        // 캘린더별 delta 수집 (§3.3).
        let start = request.time_min.to_rfc3339_opts(SecondsFormat::Secs, false);
        let end = request.time_max.to_rfc3339_opts(SecondsFormat::Secs, false);
        let mut tagged: Vec<(String, serde_json::Value)> = Vec::new();
        let mut new_links: HashMap<String, String> = HashMap::new();
        let mut linkless: Vec<String> = Vec::new();

        for dto in &targets {
            // local id 발급(신규면 assignments 기록) — 매핑 단계에서
            // id_map으로 재조회한다.
            let _ = self.local_calendar_id(&dto.id, &mut outcome.calendar_id_assignments);
            let stream = self
                .collect_calendar(dto, links.get(&dto.id).cloned(), (&start, &end), &token, &mut outcome)
                .await?;
            if let Some(stream) = stream {
                tagged.extend(stream.items.into_iter().map(|v| (dto.id.clone(), v)));
                match stream.delta_link {
                    Some(link) => {
                        new_links.insert(dto.id.clone(), link);
                    }
                    None => {
                        // deltaLink 부재 — 다음 동기화는 full sync다
                        // (§3.3 폴백 시그널; 잘림 포함).
                        outcome.full_resync_calendars.push(dto.id.clone());
                        linkless.push(dto.id.clone());
                    }
                }
            } // None = 스킵 — outcome.skipped_calendars에 기록됐다.
        }

        // §0.2 — 전 캘린더 스킵으로 0건이 되면 그 오류를 승격한다.
        if outcome.skipped_calendars.len() == targets.len() {
            let scope_related = outcome
                .skipped_calendars
                .iter()
                .any(|s| s.error_code.as_deref().map(is_scope_denial).unwrap_or(false));
            return Err(if scope_related {
                ProviderError::ReconsentRequired { account_id: self.account_id }
            } else {
                ProviderError::PermissionDenied
            });
        }

        // 카테고리 팔레트 — 필요할 때만 1회. 실패는 degrade(색 없음).
        let needs_palette = tagged.iter().any(|(_, v)| {
            v.get("categories")
                .and_then(|c| c.as_array())
                .map(|a| !a.is_empty())
                .unwrap_or(false)
        });
        if needs_palette && self.palette.lock().expect("palette 락").is_empty() {
            let fetched = self.fetch_palette(&token).await;
            *self.palette.lock().expect("palette 락") = fetched;
        }
        let palette = self.palette.lock().expect("palette 락").clone();
        let id_map = self.calendar_ids.lock().expect("calendar_ids 락").clone();

        // 정규화 (§3.4) — 개별 오염은 스킵+통계, 마스터는 카운트,
        // @removed는 tombstone 후보.
        let mut events = Vec::new();
        for (graph_id, value) in &tagged {
            let local = id_map.get(graph_id).copied().unwrap_or_else(CalendarId::generate);
            match mapping::parse_event_value(value, request.account_id, local, &palette) {
                Ok(ParsedGraphItem::Event(event)) => events.push(event),
                Ok(ParsedGraphItem::Removed { remote_id }) => {
                    outcome.removed_remote_ids.push(remote_id);
                }
                Ok(ParsedGraphItem::SeriesMaster { .. }) => outcome.series_masters_skipped += 1,
                Err(_) => outcome.unmappable_events += 1,
            }
        }

        // 창 필터 — deltaLink 재사용 회차는 창 밖 변경도 올 수 있으므로
        // 로컬 창으로 재판정한다(§10.4 창 정책은 application과 일관).
        events.retain(|e| e.overlaps_range(&window, &self.display_tz));
        events.sort_by_key(|e| e.sort_key(&self.display_tz));

        // cursor 갱신 — 만료·부재 캘린더의 기존 link는 폐기한다(다음
        // 동기화가 full sync로 회복되게).
        let mut final_links = links;
        for (id, link) in new_links {
            final_links.insert(id, link);
        }
        for id in &linkless {
            final_links.remove(id);
        }
        let cursor = SyncCursor::new(serde_json::to_string(&final_links).unwrap_or_default());
        outcome.page = SyncPage { events, next_cursor: cursor };
        Ok(outcome)
    }

    // -- 쓰기 ----------------------------------------------------------------

    async fn create(&self, request: CreateEvent) -> ProviderResult<Event> {
        // CreateEvent 계약 — 원격 id 없는 로컬 드래프트만 받는다
        // (provider-api request.rs 문서).
        if request.event.source.remote_id.is_some() {
            return Err(ProviderError::ProviderUnavailable);
        }
        let token = self.access_token().await?;
        let event = request.event;
        // 라우팅(§3.4) — 로컬 캘린더 매핑이 있으면 하위 캘린더 생성,
        // 없으면 기본 /me/events.
        let graph_cal = self.graph_id_for_local(event.calendar_id);
        let url = self.graph.create_event_url(graph_cal.as_deref());
        let body = {
            let palette = self.palette.lock().expect("palette 락").clone();
            mapping::build_event_body(&event, &self.display_tz, &palette)
        };
        match self.graph.write(provider_api::HttpMethod::Post, &url, &token, Some(body)).await? {
            WriteOutcome::Json(created) => {
                let palette = self.palette.lock().expect("palette 락").clone();
                match mapping::parse_event_value(&created, self.account_id, event.calendar_id, &palette) {
                    Ok(ParsedGraphItem::Event(e)) => Ok(e),
                    _ => Err(ProviderError::InvalidRemoteData),
                }
            }
            // 생성에 본문 없는 204는 스키마 위반이다.
            WriteOutcome::NoContent => Err(ProviderError::InvalidRemoteData),
            WriteOutcome::Rejected(rej) => Err(self.translate_rejected(rej)),
        }
    }

    async fn update(&self, request: UpdateEvent) -> ProviderResult<Event> {
        let token = self.access_token().await?;
        let event = request.event;
        // 수정·삭제는 메일함 전역 유일 id로 라우팅한다(§3.4).
        let remote_id = event
            .source
            .remote_id
            .clone()
            .filter(|s| !s.is_empty())
            .ok_or(ProviderError::ProviderUnavailable)?;
        let url = self.graph.event_url(&remote_id);
        let body = {
            let palette = self.palette.lock().expect("palette 락").clone();
            mapping::build_event_body(&event, &self.display_tz, &palette)
        };
        match self
            .graph
            .write(provider_api::HttpMethod::Patch, &url, &token, Some(body))
            .await?
        {
            WriteOutcome::Json(updated) => {
                let palette = self.palette.lock().expect("palette 락").clone();
                match mapping::parse_event_value(&updated, self.account_id, event.calendar_id, &palette) {
                    Ok(ParsedGraphItem::Event(e)) => Ok(e),
                    _ => Err(ProviderError::InvalidRemoteData),
                }
            }
            WriteOutcome::NoContent => Err(ProviderError::InvalidRemoteData),
            WriteOutcome::Rejected(rej) => Err(self.translate_rejected(rej)),
        }
    }

    async fn remove(&self, request: DeleteEvent) -> ProviderResult<()> {
        let token = self.access_token().await?;
        let remote_id = request
            .source
            .remote_id
            .filter(|s| !s.is_empty())
            .ok_or(ProviderError::ProviderUnavailable)?;
        let url = self.graph.event_url(&remote_id);
        match self
            .graph
            .write(provider_api::HttpMethod::Delete, &url, &token, None)
            .await?
        {
            WriteOutcome::NoContent | WriteOutcome::Json(_) => Ok(()),
            // 404는 멱등 성공 — 이미 없는 대상의 삭제는 목표 달성이다
            // (CalDAV §4.5 관측의 일반화, 판정 기록).
            WriteOutcome::Rejected(rej) if rej.status == 404 => Ok(()),
            WriteOutcome::Rejected(rej) => Err(self.translate_rejected(rej)),
        }
    }

    /// RSVP — accept/decline/tentativelyAccept + `{sendResponse:true}`
    /// (§3.2). port 슬롯이 없어 구체 메서드로 제공한다(모듈 doc).
    pub async fn respond_invite(
        &self,
        remote_event_id: &str,
        response: RsvpResponse,
    ) -> ProviderResult<()> {
        let token = self.access_token().await?;
        let url = self.graph.respond_url(remote_event_id, response.action());
        let body = serde_json::json!({ "sendResponse": true });
        match self
            .graph
            .write(provider_api::HttpMethod::Post, &url, &token, Some(body))
            .await?
        {
            WriteOutcome::NoContent | WriteOutcome::Json(_) => Ok(()),
            WriteOutcome::Rejected(rej) => Err(self.translate_rejected(rej)),
        }
    }
}

// ---------------------------------------------------------------------------
// port 구현 — async-trait 미채용 crate이므로 ICS 선례의 수동 desugar를
// 따른다(provider-api가 async-trait으로 선언한 트레이트의 구현 쪽은
// desugar가 가능하다).
// ---------------------------------------------------------------------------

impl EventReader for MsGraphProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor {
            provider: ProviderKind::MicrosoftGraph,
            display_name: self.email.clone(),
        }
    }

    fn capabilities(&self) -> ProviderCapabilities {
        // §3.7 — read·CRUD·respond·event_color·delta 전부 O. delta는 [갭]
        // 신규 구현(본 crate)으로 PRD §9.2 행을 충족한다.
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
                account_id: self.account_id,
                provider: ProviderKind::MicrosoftGraph,
                title: self.email.clone(),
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
            if account != self.account_id {
                // 미연결 계정 조회 — 자기 계정의 실패가 아니므로 §0.2 승격
                // 대상이 아니다(ICS 선례).
                return Ok(Vec::new());
            }
            let token = self.access_token().await?;
            let dtos = self.fetch_calendars(&token).await?;
            let mut assignments = Vec::new();
            Ok(dtos
                .iter()
                .map(|dto| {
                    let local = self.local_calendar_id(&dto.id, &mut assignments);
                    let color = dto
                        .hex_color
                        .as_deref()
                        .and_then(|hex| CalendarColor::new(hex, None))
                        .unwrap_or_else(|| {
                            // §3.4 — hexColor 검증 실패 시 #5B9BE5.
                            CalendarColor::new(FALLBACK_CALENDAR_COLOR, None)
                                .expect("폴백 상수는 유효 hex")
                        });
                    Calendar {
                        id: local,
                        source: SourceRef::new(
                            ProviderKind::MicrosoftGraph,
                            self.account_id,
                            Some(dto.id.clone()),
                        ),
                        title: dto.title(),
                        color,
                        visible: true,
                    }
                })
                .collect())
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

impl EventWriter for MsGraphProvider {
    fn create_event<'life0, 'async_trait>(
        &'life0 self,
        request: CreateEvent,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<Event>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { self.create(request).await })
    }

    fn update_event<'life0, 'async_trait>(
        &'life0 self,
        request: UpdateEvent,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<Event>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { self.update(request).await })
    }

    fn delete_event<'life0, 'async_trait>(
        &'life0 self,
        request: DeleteEvent,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<()>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { self.remove(request).await })
    }
}

// ---------------------------------------------------------------------------
// 테스트 — mock transport로 계약 전수 (네트워크·실호출 금지, PRD §19.2/§19.3)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{EventId, EventTime, Location, Reminder};
    use provider_api::{HttpMethod, HttpRequest, HttpResponse, ProviderError as PE};

    /// 네트워크 없는 transport 이중 — 응답 큐를 소진하고 요청을 기록한다.
    struct MockTransport {
        queue: Mutex<std::collections::VecDeque<std::result::Result<HttpResponse, PE>>>,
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

    fn ok_json(body: &str) -> std::result::Result<HttpResponse, PE> {
        Ok(HttpResponse { status: 200, headers: Vec::new(), body: body.as_bytes().to_vec() })
    }

    /// 토큰 없는 최소 블로커 — 실 IO 없는 퓨처 전용(ICS 선례).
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

    const TZ: &str = "Asia/Seoul";

    fn display_tz() -> TzName {
        TzName::new(TZ).unwrap()
    }

    fn fresh_provider(responses: Vec<std::result::Result<HttpResponse, PE>>) -> (MsGraphProvider, Arc<MockTransport>) {
        struct MemoryStore(Mutex<std::collections::HashMap<String, TokenSet>>);
        impl TokenStore for MemoryStore {
            fn load(&self, key: &str) -> Option<TokenSet> {
                self.0.lock().unwrap().get(key).cloned()
            }
            fn save(&self, key: &str, tokens: &TokenSet) {
                self.0.lock().unwrap().insert(key.to_string(), tokens.clone());
            }
            fn clear(&self, key: &str) {
                self.0.lock().unwrap().remove(key);
            }
        }
        let store = Arc::new(MemoryStore(Mutex::new(Default::default())));
        store.save(
            "store-key",
            &TokenSet {
                access_token: "at-1".into(),
                refresh_token: Some("rt-1".into()),
                expires_at_epoch: oauth::now_epoch() + 3600,
            },
        );
        let mock = MockTransport::with(responses);
        let provider = MsGraphProvider::from_connected(
            MsAuthConfig::new("client-1"),
            display_tz(),
            mock.clone(),
            store,
            "store-key",
            AccountId::generate(),
            "me@example.com",
            Vec::new(),
        )
        .expect("토큰 있음");
        (provider, mock)
    }

    fn window_request(account: AccountId) -> SyncRequest {
        let tz = display_tz();
        let start = tz.resolve_wall_clock(
            domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 1)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        );
        let end = tz.resolve_wall_clock(
            domain::chrono::NaiveDate::from_ymd_opt(2027, 3, 1)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        );
        SyncRequest {
            account_id: account,
            time_min: start,
            time_max: end,
            cursor: None,
            trim_window: false,
        }
    }

    const CALENDAR_LIST: &str = r##"{"value":[{"id":"cal-1","name":"업무","hexColor":"#FF8800","canEdit":true,"isDefaultCalendar":true}]}"##;

    fn delta_page(events_json: &str, tail: &str) -> String {
        format!(r#"{{"value":[{events_json}]{tail}}}"#)
    }

    fn timed_event_json(id: &str, subject: &str, day: u32) -> String {
        format!(
            r#"{{"id":"{id}","changeKey":"ck-{id}","subject":"{subject}","start":{{"dateTime":"2026-10-{day:02}T10:00:00","timeZone":"{TZ}"}},"end":{{"dateTime":"2026-10-{day:02}T11:00:00","timeZone":"{TZ}"}},"isAllDay":false,"categories":[],"attendees":[],"isReminderOn":false}}"#
        )
    }

    #[test]
    fn descriptor_capabilities_accounts_follow_contract() {
        block_on(async {
            let (provider, _mock) = fresh_provider(vec![]);
            let d = provider.descriptor();
            assert_eq!(d.provider, ProviderKind::MicrosoftGraph);
            assert_eq!(d.display_name, "me@example.com");
            let caps = provider.capabilities();
            // §3.7 — 전 항목 O(delta는 [갭] 신규 구현).
            assert!(caps.read && caps.create && caps.update && caps.delete);
            assert!(caps.respond_invite && caps.event_color && caps.delta_sync);
            let accounts = provider.accounts().await.expect("계정");
            assert_eq!(accounts.len(), 1);
            assert_eq!(accounts[0].provider, ProviderKind::MicrosoftGraph);
        })
    }

    #[test]
    fn sync_normalizes_fixture_style_events_and_issues_cursor() {
        block_on(async {
            let (provider, mock) = fresh_provider(vec![
                ok_json(CALENDAR_LIST),
                ok_json(&delta_page(
                    &[
                        timed_event_json("e-1", "첫 회의", 15),
                        timed_event_json("e-2", "둘째 회의", 16),
                    ]
                    .join(","),
                    r#","@odata.deltaLink":"https://graph.microsoft.com/v1.0/me/calendars/cal-1/calendarView/delta?$deltatoken=lk1""#,
                )),
            ]);
            let account = provider.account_id;
            let outcome = provider.sync_with_report(window_request(account)).await.expect("동기화");

            assert_eq!(outcome.page.events.len(), 2);
            assert!(outcome.page.next_cursor.is_some(), "deltaLink → cursor 발행");
            assert!(outcome.removed_remote_ids.is_empty());
            assert!(outcome.full_resync_calendars.is_empty());
            assert_eq!(
                outcome.calendar_id_assignments,
                vec![("cal-1".to_string(), outcome.page.events[0].calendar_id)]
            );
            // §3.2 — Prefer 헤더 첨부 확인.
            let reqs = mock.requests();
            assert!(reqs.iter().all(|r| r
                .headers
                .iter()
                .any(|(k, v)| k == "Prefer" && v == "outlook.timezone=\"Asia/Seoul\"")));
            // 첫 요청은 캘린더 목록, 둘째는 창 delta다.
            assert!(reqs[0].url.contains("/me/calendars?"));
            assert!(reqs[1].url.contains("/me/calendars/cal-1/calendarView/delta?"));
            assert!(reqs[1].url.contains("startDateTime="), "창 파라미터");
            // 이벤트 정규화 확인(§3.4).
            let first = &outcome.page.events[0];
            assert_eq!(first.title, "첫 회의");
            assert!(matches!(&first.when, EventTime::Timed { .. }));
            assert!(first.revision.is_versioned(), "changeKey → Revision");
        })
    }

    #[test]
    fn second_sync_reuses_delta_link_and_reports_tombstones() {
        block_on(async {
            let removed = r#"{"id":"e-1","@removed":{"reason":"deleted"}}"#;
            let (provider, mock) = fresh_provider(vec![
                ok_json(CALENDAR_LIST),
                ok_json(&delta_page(&timed_event_json("e-1", "첫 회의", 15), r#","@odata.deltaLink":"https://graph.test/link1""#)),
                ok_json(CALENDAR_LIST),
                ok_json(&delta_page(removed, r#","@odata.deltaLink":"https://graph.test/link2""#)),
            ]);
            let account = provider.account_id;
            let first = provider.sync_with_report(window_request(account)).await.expect("첫 동기화");
            let cursor = first.page.next_cursor.clone().expect("cursor");
            assert!(cursor.0.contains("link1"), "발행 커서에 deltaLink");
            assert!(cursor.0.contains("cal-1"));

            let second = provider
                .sync_with_report(SyncRequest { cursor: Some(cursor), ..window_request(account) })
                .await
                .expect("증분 동기화");

            // tombstone 후보 — @removed (§3.3 [갭], §19.3).
            assert_eq!(second.removed_remote_ids, vec!["e-1".to_string()]);
            // 요청 URL — 목록 1회 + 저장된 deltaLink 재사용.
            let urls: Vec<String> = mock.requests().iter().map(|r| r.url.clone()).collect();
            assert_eq!(urls[3], "https://graph.test/link1", "증분은 저장된 deltaLink URL");
            assert_eq!(second.page.events.len(), 0, "삭제된 이벤트는 목록에 없다");
        })
    }

    #[test]
    fn delta_link_expiry_410_falls_back_to_full_resync() {
        block_on(async {
            let (provider, _mock) = fresh_provider(vec![
                ok_json(CALENDAR_LIST),
                ok_json(&delta_page(
                    &timed_event_json("e-1", "첫", 15),
                    r#","@odata.deltaLink":"https://graph.test/link1""#,
                )),
                ok_json(CALENDAR_LIST),
                // 저장된 deltaLink 요청 → 410 Gone — 만료 (§3.3 폴백).
                Ok(HttpResponse { status: 410, headers: Vec::new(), body: Vec::new() }),
                // 창 delta 재시작(full sync) — 2건 재수집 + 새 link.
                ok_json(&delta_page(
                    &[
                        timed_event_json("e-1", "첫", 15),
                        timed_event_json("e-2", "둘", 16),
                    ]
                    .join(","),
                    r#","@odata.deltaLink":"https://graph.test/link2""#,
                )),
            ]);
            let account = provider.account_id;
            let first = provider.sync_with_report(window_request(account)).await.expect("첫 동기화");
            assert_eq!(first.page.events.len(), 1);
            let cursor = first.page.next_cursor.clone().expect("cursor");

            let second = provider
                .sync_with_report(SyncRequest { cursor: Some(cursor), ..window_request(account) })
                .await
                .expect("만료 후 동기화");

            // full sync 폴백 시그널 — application이 전량 재반영을 인지한다.
            assert_eq!(second.full_resync_calendars, vec!["cal-1".to_string()]);
            assert_eq!(second.page.events.len(), 2, "창 delta 재수집");
            let cursor2 = second.page.next_cursor.expect("새 cursor");
            assert!(cursor2.0.contains("link2"), "새 deltaLink로 교체");
            assert!(!cursor2.0.contains("link1"), "만료 link는 폐기");
        })
    }

    #[test]
    fn missing_delta_link_in_final_page_signals_full_resync_next_time() {
        block_on(async {
            let (provider, mock) = fresh_provider(vec![
                ok_json(CALENDAR_LIST),
                ok_json(CALENDAR_LIST),
                // 최종 페이지에 deltaLink 부재 — 가드 잘림·서버 변형 (§3.3).
                ok_json(&delta_page(&timed_event_json("e-1", "회의", 15), "")),
            ]);
            let account = provider.account_id;
            let outcome = provider.sync_with_report(window_request(account)).await.expect("동기화");
            assert_eq!(outcome.full_resync_calendars, vec!["cal-1".to_string()]);
            // cursor에 cal-1 link가 없다 — 다음 동기화는 full sync.
            let cursor = outcome.page.next_cursor.expect("cursor");
            assert!(!cursor.0.contains("cal-1"), "link 부재 캘린더는 cursor에서 폐기");
            let _ = mock;
        })
    }

    #[test]
    fn foreign_account_is_rejected_without_fetch() {
        block_on(async {
            let (provider, mock) = fresh_provider(vec![]);
            let err = provider
                .sync_with_report(window_request(AccountId::generate()))
                .await
                .unwrap_err();
            assert!(matches!(err, PE::ProviderUnavailable), "빈 목록 = 성공 금지 (§0.2)");
            assert!(mock.requests().is_empty(), "fetch 없이 거부");
        })
    }

    #[test]
    fn error_promotions_follow_contract() {
        block_on(async {
            // 401 → AuthenticationRequired (§0.3).
            let (provider, _) = fresh_provider(vec![
                ok_json(CALENDAR_LIST),
                Ok(HttpResponse { status: 401, headers: Vec::new(), body: br#"{"error":{"code":"InvalidAuthenticationToken"}}"#.to_vec() }),
            ]);
            let err = provider.sync_with_report(window_request(provider.account_id)).await.unwrap_err();
            assert!(matches!(err, PE::AuthenticationRequired));

            // 429 + Retry-After → RateLimited (§0.3 [PRD 요구]).
            let (provider, _) = fresh_provider(vec![
                ok_json(CALENDAR_LIST),
                Ok(HttpResponse {
                    status: 429,
                    headers: vec![("Retry-After".to_string(), "30".to_string())],
                    body: Vec::new(),
                }),
            ]);
            let err = provider.sync_with_report(window_request(provider.account_id)).await.unwrap_err();
            assert!(matches!(err, PE::RateLimited { retry_after: Some(d) } if d.as_secs() == 30));

            // 네트워크 단절 → 승격(빈 목록으로 삼키지 않는다, §0.1).
            let (provider, _) = fresh_provider(vec![Err(PE::NetworkUnavailable)]);
            let err = provider.sync_with_report(window_request(provider.account_id)).await.unwrap_err();
            assert!(matches!(err, PE::NetworkUnavailable));

            // 빈 JSON(스키마 위반)은 폴백 대상 → 기본 캘린더로 이어져 정상
            // 경로가 된다(§3.3-5). 진짜 InvalidRemoteData 승격은 페이지
            // 레벨 테스트(graph.rs)가 담당한다.
            let (provider, _) = fresh_provider(vec![
                ok_json("{}"),
                ok_json(r#"{"id":"default-cal","name":"기본"}"#),
                ok_json(&delta_page(&timed_event_json("e-1", "회의", 15), "")),
            ]);
            let ok = provider.sync_with_report(window_request(provider.account_id)).await;
            assert!(ok.is_ok(), "목록 스키마 오류는 기본 캘린더 폴백(§3.3-5) 후 정상 경로");
        })
    }

    #[test]
    fn all_calendars_403_skipped_promotes_not_empty_success() {
        block_on(async {
            // scope 계열 403 → ReconsentRequired (§0.2 + §3.1 관리자 미승인).
            let (provider, _) = fresh_provider(vec![
                ok_json(CALENDAR_LIST),
                Ok(HttpResponse {
                    status: 403,
                    headers: Vec::new(),
                    body: br#"{"error":{"code":"Authorization_RequestDenied"}}"#.to_vec(),
                }),
            ]);
            let err = provider.sync_with_report(window_request(provider.account_id)).await.unwrap_err();
            assert!(
                matches!(err, PE::ReconsentRequired { .. }),
                "전 캘린더 403 스킵 → 빈 목록 위장 금지, 실제: {err:?}"
            );

            // 비 scope 403 → PermissionDenied.
            let (provider, _) = fresh_provider(vec![
                ok_json(CALENDAR_LIST),
                Ok(HttpResponse {
                    status: 403,
                    headers: Vec::new(),
                    body: br#"{"error":{"code":"ErrorItemNotFound"}}"#.to_vec(),
                }),
            ]);
            let err = provider.sync_with_report(window_request(provider.account_id)).await.unwrap_err();
            assert!(matches!(err, PE::PermissionDenied));
        })
    }

    #[test]
    fn calendars_port_maps_hexcolor_with_fallback() {
        block_on(async {
            let (provider, _mock) = fresh_provider(vec![ok_json(
                r##"{"value":[{"id":"cal-1","name":"업무","hexColor":"#FF8800"},{"id":"cal-2","name":"잘못","hexColor":"노란색"}]}"##,
            )]);
            let calendars = provider.calendars(provider.account_id).await.expect("캘린더");
            assert_eq!(calendars.len(), 2);
            assert_eq!(calendars[0].color.background, "#FF8800");
            assert_eq!(
                calendars[1].color.background, FALLBACK_CALENDAR_COLOR,
                "hexColor 검증 실패 → #5B9BE5 (§3.4)"
            );
            assert_eq!(calendars[0].source.remote_id.as_deref(), Some("cal-1"));
            // 미연결 계정 — 빈 목록(§0.2 승격 대상 아님).
            assert!(provider.calendars(AccountId::generate()).await.unwrap().is_empty());
        })
    }

    #[test]
    fn create_routes_to_subcalendar_and_fills_remote_identity() {
        block_on(async {
            let (provider, mock) = fresh_provider(vec![
                ok_json(CALENDAR_LIST),
                ok_json(r#"{"id":"new-remote-1","changeKey":"ck-new","subject":"신규","start":{"dateTime":"2026-10-15T10:00:00","timeZone":"Asia/Seoul"},"end":{"dateTime":"2026-10-15T11:00:00","timeZone":"Asia/Seoul"},"isAllDay":false,"categories":[],"attendees":[],"isReminderOn":false}"#),
            ]);
            let calendars = provider.calendars(provider.account_id).await.expect("캘린더");
            let local = calendars[0].id;

            let mut draft = Event::new(
                EventId::generate(),
                SourceRef::new(ProviderKind::MicrosoftGraph, provider.account_id, None),
                local,
                "신규",
                EventTime::all_day(
                    domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
                    domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 21).unwrap(),
                )
                .unwrap(),
            );
            draft.location = Some(Location::new("회의실 B"));
            draft.reminders = vec![Reminder::BeforeStart { minutes: 15 }];

            let created = provider
                .create_event(CreateEvent { event: draft })
                .await
                .expect("생성");
            assert_eq!(created.source.remote_id.as_deref(), Some("new-remote-1"));
            assert_eq!(created.revision, domain::Revision::ChangeKey("ck-new".into()));

            // 라우팅 확인 — 로컬 캘린더 매핑 → /me/calendars/{id}/events.
            let reqs = mock.requests();
            let post = reqs.iter().find(|r| r.method == HttpMethod::Post).expect("POST");
            assert!(post.url.contains("/me/calendars/cal-1/events"), "하위 캘린더 라우팅 (§3.4)");
            let body: serde_json::Value = serde_json::from_slice(post.body.as_deref().unwrap()).unwrap();
            assert_eq!(body["isAllDay"], true);
            assert_eq!(body["start"]["dateTime"], "2026-10-20T00:00:00");
            assert_eq!(body["end"]["dateTime"], "2026-10-21T00:00:00", "배타적 end 와이어");
            assert_eq!(body["isReminderOn"], true);
            assert_eq!(body["reminderMinutesBeforeStart"], 15);
        })
    }

    #[test]
    fn update_and_delete_route_through_global_event_id() {
        block_on(async {
            let (provider, mock) = fresh_provider(vec![
                // PATCH — /me/events/{id}.
                ok_json(r#"{"id":"remote-1","changeKey":"ck-2","subject":"수정됨","start":{"dateTime":"2026-10-15T10:00:00","timeZone":"Asia/Seoul"},"end":{"dateTime":"2026-10-15T11:00:00","timeZone":"Asia/Seoul"},"isAllDay":false,"categories":[],"attendees":[],"isReminderOn":false}"#),
                // DELETE — 204.
                Ok(HttpResponse { status: 204, headers: Vec::new(), body: Vec::new() }),
                // DELETE — 404 → 멱등 성공.
                Ok(HttpResponse { status: 404, headers: Vec::new(), body: br#"{"error":{"code":"ErrorItemNotFound"}}"#.to_vec() }),
            ]);
            let mut event = Event::new(
                EventId::generate(),
                SourceRef::new(ProviderKind::MicrosoftGraph, provider.account_id, Some("remote-1".into())),
                CalendarId::generate(),
                "원본",
                EventTime::all_day(
                    domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
                    domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 21).unwrap(),
                )
                .unwrap(),
            );
            event.revision = domain::Revision::ChangeKey("ck-1".into());

            let updated = provider
                .update_event(UpdateEvent { event: event.clone() })
                .await
                .expect("수정");
            assert_eq!(updated.title, "수정됨");
            assert_eq!(updated.revision, domain::Revision::ChangeKey("ck-2".into()), "응답 changeKey로 갱신");

            provider
                .delete_event(DeleteEvent { source: event.source.clone(), revision: Some(event.revision.clone()) })
                .await
                .expect("삭제");
            provider
                .delete_event(DeleteEvent { source: event.source.clone(), revision: None })
                .await
                .expect("404 멱등");

            let urls: Vec<String> = mock.requests().iter().map(|r| r.url.clone()).collect();
            assert!(
                urls.iter().all(|u: &String| u.ends_with("/me/events/remote-1")),
                "수정·삭제는 id만 (§3.4): {urls:?}"
            );
        })
    }

    #[test]
    fn local_only_event_update_is_rejected() {
        block_on(async {
            let (provider, mock) = fresh_provider(vec![]);
            let event = Event::new(
                EventId::generate(),
                SourceRef::new(ProviderKind::MicrosoftGraph, provider.account_id, None),
                CalendarId::generate(),
                "로컬 전용",
                EventTime::all_day(
                    domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
                    domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 21).unwrap(),
                )
                .unwrap(),
            );
            let err = provider.update_event(UpdateEvent { event }).await.unwrap_err();
            assert!(matches!(err, PE::ProviderUnavailable), "원격 id 없는 수정은 계약 위반");
            assert!(mock.requests().is_empty());
        })
    }

    #[test]
    fn token_refresh_flow_keeps_working_and_promotes_reconsent() {
        block_on(async {
            // 정상 갱신 — access_token 재획득 후 동기화 지속.
            let (provider, _mock) = fresh_provider(vec![
                ok_json(r#"{"access_token":"at-2","expires_in":3600}"#), // refresh
                ok_json(CALENDAR_LIST),
                ok_json(&delta_page(&timed_event_json("e-1", "회의", 15), "")),
            ]);
            // 토큰을 만료 상태로 만든다(테스트용 치환).
            *provider.tokens.lock().unwrap() = Some(TokenSet {
                access_token: "at-expired".into(),
                refresh_token: Some("rt-1".into()),
                expires_at_epoch: 0,
            });
            let outcome = provider.sync_with_report(window_request(provider.account_id)).await.expect("갱신 후 동기화");
            assert_eq!(outcome.page.events.len(), 1);
            let saved = provider.tokens.lock().unwrap().clone().unwrap();
            assert_eq!(saved.access_token, "at-2");
            assert_eq!(saved.refresh_token.as_deref(), Some("rt-1"), "응답에 없으면 기존값 유지 (§3.1)");

            // invalid_grant 갱신 실패 → ReconsentRequired (§0.2 사고 방지).
            let (provider, _mock2) = fresh_provider(vec![Ok(HttpResponse {
                status: 400,
                headers: Vec::new(),
                body: br#"{"error":"invalid_grant","error_description":"token expired"}"#.to_vec(),
            })]);
            *provider.tokens.lock().unwrap() = Some(TokenSet {
                access_token: "at-expired".into(),
                refresh_token: Some("rt-dead".into()),
                expires_at_epoch: 0,
            });
            let err = provider.sync_with_report(window_request(provider.account_id)).await.unwrap_err();
            assert!(matches!(err, PE::ReconsentRequired { .. }), "갱신 실패 승격: {err:?}");
        })
    }
}
