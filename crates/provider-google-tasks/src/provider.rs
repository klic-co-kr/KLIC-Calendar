//! Google Tasks provider — [`TaskProvider`] 구현 (계약 문서 §2, PRD §9.0.2).
//!
//! ## 재사용 자산 (provider-google)
//!
//! OAuth 자산은 provider-google의 것을 그대로 주입받는다 — 레거시
//! google-tasks.js가 google-calendar.js의 OAuth 클라이언트를 재사용한
//! 관측(§2.1 — 별도 인증 없음)의 port 분리판이다.
//!
//! - [`TokenStore`](provider_google::TokenStore) — 토큰 저장 port(secure-store
//!   는 application 너머).
//! - [`refresh_token`](provider_google::refresh_token) — 갱신 + invalid_grant
//!   를 [`ProviderError::ReconsentRequired`]로 정규화(§2.5).
//! - [`ensure_scopes`](provider_google::ensure_scopes) — 보유 scope에 tasks가
//!   없으면 즉시 재동의 승격(§1.1 옵트인 + §2.5 isScopeErr).
//! - [`scope_error_text_matches`]·[`auth_error_text_matches`] — §2.5 정규식의
//!   하위문자열 판정표(403/401 본문 판정에 재사용).
//!
//! 스코프는 **tasks만** 요구한다 — tasks는 sensitive 범위라 기본 연결에 넣지
//! 않는 옵트인(§1.1)이고, 이 provider는 그 옵트인 계층이다.
//!
//! ## NEED_RECONSENT 정규화 경로 (이 provider의 핵심 — §2.5, PRD §9.0.2)
//!
//! 1. **동의 전 차단**: 저장 토큰의 scope 문자열에 tasks가 없으면 fetch 없이
//!    [`ProviderError::ReconsentRequired`] — 증분 동의 재연결로만 해소된다.
//!    재동의 흐름은 OAuth client의 `include_granted_scopes=true`(§1.1 —
//!    빠뜨리면 tasks만 추가 요구한 새 토큰이 tasks 스코프만 가져 캘린더가
//!    통째로 끊긴다)를 전제로 하며, authorize URL 조립은
//!    [`provider_google::authorize_url`]이 이미 계약대로 수행한다.
//! 2. **서버 정본 차단**: scope 문자열은 발급 시점것이라 사용자가 나중에
//!    권한을 빼도 남는다(§1.8-4) — 응답 403 insufficient 본문이 서버
//!    정본이며 [`status_error`]가 이를 재동의로 승격한다.
//! 3. **토큰 사망**: refresh 시 invalid_grant·401 invalid_token 본문도 같은
//!    배너로 정규화한다(§2.5 — "스코프 오류와 구분하되 사용자가 할 일은
//!    같다").
//!
//! 일반 오류로 흘려보내면 계정별 실패가 조용히 스킵되어 "빈 목록 = 성공"
//! 사고가 재현된다(§0.2 — 레거시 invalid_grant 실측 사고).
//!
//! ## "빈 목록 = 성공" 방지 (§0.1/§0.2/§2.5)
//!
//! | 원본 | 해석 |
//! |---|---|
//! | `items` 키 누락 | envelope 잘림 → [`ProviderError::InvalidRemoteData`] |
//! | `items: []` | 정상 빈 목록 |
//! | fan-out에서 tasklist별 실패 | 스킵(성공 목록 유지, §2.5 규칙 2) |
//! | 수집 0건 + 재동의 오류 | 재동의 승격(§2.5 규칙 3) |
//! | 수집 0건 + 기타 오류 | 기타 오류 승격(§0.2) |
//! | 네트워크 단절·시간 초과 | 즉시 승격(§0.1 — 레거시 정규식이 ETIMEDOUT을 |
//! | | 네트워크 단절로 분류하는 것 준용) |
//!
//! ## 지정 계정 없음 = 빈 결과 (§2.1)
//!
//! 이 provider는 **계정 1개에 바인딩**된다. 바인딩 외 계정으로 tasklists/
//! list를 호출하면 에러가 아니라 **빈 결과**를 반환한다(레거시
//! google-tasks.js:51-57 — 첫 계정으로 흘리면 사용자가 지정하지 않은
//! 계정을 조회하고, 옵트인 스코프 시대에는 권한도 없어 재동의 배너만
//! 뜬다). 쓰기 경로는 계정 불일치를 오류로 거부한다(쓰기는 빈 결과로
//! 위장할 수 없어 §0.2 오판 소지가 없다 — GoogleCalendarProvider 선례).
//!
//! ## 구성 판정
//!
//! - `list(None)`은 레거시처럼 **전체 tasklist → 전체 task** fan-out이다
//!   (§2.3 — 매 조회마다 전체 내려받기, 창 필터 없음). `Some(id)`는 단일
//!   목록 조회다.
//! - 증분 커서는 항상 `None` — Google Tasks는 sync token이 없고 레거시는
//!   `updated`를 저장만 했다(§2.6 delta X). 다음 동기화는 전체 재조회로
//!   폴백한다(port 계약상 `next_cursor: None`의 의미).
//! - `showDeleted`는 보내지 않는다(레거시 미관측) — 응답에 남는
//!   `deleted: true` 항목은 발행에서 제외하고 삭제 리포트로 보고한다
//!   (§2.3/§2.7-2 — [`TasksOutcome`]).

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use domain::AccountId;
use provider_api::{
    CreateTask, HttpTransport, HttpRequest, HttpMethod, HttpResponse, ProviderError,
    ProviderResult, TaskListId, TaskPage, TaskProvider, TaskRef, UpdateTask,
};

use crate::normalize::{
    build_task_body, normalize_batch, normalize_task, normalize_tasklist, GoogleTask,
    GoogleTaskPage, GoogleTasklist, GoogleTasklistPage, TaskStats, WriteMode,
};

/// Tasks API v1 base (§2.2 — tasks v1).
const API_BASE: &str = "https://tasks.googleapis.com/tasks/v1";

/// tasks 옵트인 스코프 (§1.1/§2.1 — sensitive 범위, 기본 연결에 넣지 않는다).
pub const SCOPE_TASKS: &str = "https://www.googleapis.com/auth/tasks";

/// tasklist 미지정 시 기본 목록 (§2.2 — tasks.insert 기본 '@default').
pub const DEFAULT_TASKLIST: &str = "@default";

/// tasklists.list maxResults — 레거시 100 관측값(§2.2).
pub const TASKLISTS_MAX_RESULTS: u32 = 100;
/// tasklists.list 페이지 가드 — 레거시 100(§2.2, 무한루프 방지 전용).
pub const TASKLISTS_MAX_PAGES: usize = 100;
/// tasks.list maxResults — 레거시 100 관측값(§2.2).
pub const TASKS_MAX_RESULTS: u32 = 100;
/// tasks.list 페이지 가드 — 레거시 200(§2.2).
pub const TASKS_MAX_PAGES: usize = 200;

/// 이 provider가 바인딩되는 계정 (§2.1 — 할 일은 지정한 한 계정에서만).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleTasksAccount {
    pub account_id: AccountId,
    /// 사람이 읽는 계정 표시명(email 등 — 연결 시 application이 채운다).
    pub display_name: String,
}

/// [`TasksProvider::list_with_report`]의 확장 결과 — trait 계약
/// ([`TaskPage`])은 유지하고 삭제 리포트·통계를 덧붙인다(provider-ics
/// 판단 3·provider-google `GoogleSyncOutcome` 선례 준용).
#[derive(Debug, Clone, PartialEq)]
pub struct TasksOutcome {
    pub page: TaskPage,
    /// 응답에 남은 `deleted: true` 항목의 remote_id — application이 로컬
    /// 정본(SQLite `tasks`)의 원격 항목 정리에 쓴다(§2.3/§2.7-2).
    pub deleted_remote_ids: Vec<String>,
    pub stats: TaskStats,
}

impl TasksOutcome {
    fn empty() -> Self {
        Self {
            page: TaskPage { tasks: Vec::new(), next_cursor: None },
            deleted_remote_ids: Vec::new(),
            stats: TaskStats::default(),
        }
    }
}

/// query 값·path segment 인코딩 — RFC 3986 unreserved만 통과시킨다.
///
/// pageToken·tasklist id·task id는 모두 불투명 문자열이라 예약 문자가 올 수
/// 있다. `url` crate를 이 crate 의존에 넣지 않기(뼈대 Cargo.toml 고정) 위해
/// 자체 구현한다 — unreserved만 통과시키는 인코딩은 path/query 양쪽에서
/// 안전하다.
pub fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for &byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// HTTP 상태 → [`ProviderError`] 승격 (§0.3 총괄표 + §2.5 NEED_RECONSENT
/// 규약).
///
/// 캘린더 계열(§1.5)과의 차이: tasks 계약은 isAuthErr(토큰 사망)도
/// 재동의로 정규화한다 — "스코프 오류와 구분하되 사용자가 할 일은 같다 —
/// 같은 배너로 안내한다"(§2.5). 본문 판정표는 provider-google oauth의
/// 것을 재사용한다(§2.5 정규식의 하위문자열 판정).
fn status_error(
    status: u16,
    body: &str,
    retry_after: Option<std::time::Duration>,
    account_id: &AccountId,
) -> ProviderError {
    let scope_err = provider_google::oauth::scope_error_text_matches(body);
    let auth_err = provider_google::oauth::auth_error_text_matches(body);
    match status {
        401 => {
            if auth_err {
                // invalid_token 본문의 401 — 토큰 사망(§2.5 isAuthErr).
                ProviderError::ReconsentRequired { account_id: *account_id }
            } else {
                ProviderError::AuthenticationRequired
            }
        }
        403 => {
            if scope_err || auth_err {
                // §2.5 — isScopeErr·isAuthErr 모두 NEED_RECONSENT로 정규화.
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

/// (계정 1개) 바인딩 Google Tasks provider.
///
/// tasklist는 바인딩하지 않는다 — [`TaskProvider::tasklists`]가 목록을
/// 발견하고 [`TaskProvider::list`]가 전체/단일 목록을 조회한다(§2.3 전체
/// 조회 모델).
pub struct TasksProvider {
    account: GoogleTasksAccount,
    config: provider_google::OAuthConfig,
    transport: Arc<dyn HttpTransport>,
    tokens: Arc<dyn provider_google::TokenStore>,
}

impl TasksProvider {
    pub fn new(
        account: GoogleTasksAccount,
        config: provider_google::OAuthConfig,
        transport: Arc<dyn HttpTransport>,
        tokens: Arc<dyn provider_google::TokenStore>,
    ) -> Self {
        Self { account, config, transport, tokens }
    }

    /// 바인딩 계정.
    pub fn account(&self) -> &GoogleTasksAccount {
        &self.account
    }

    /// 유효 access token — 만료 60초 전이면 갱신·저장하고, 보유 scope에
    /// tasks가 없으면 fetch 전에 재동의로 승격한다(NEED_RECONSENT 경로 1 —
    /// provider-google `valid_access_token` 선례 준용). 저장된 토큰이 없는
    /// 미연결 상태는 [`ProviderError::ProviderUnavailable`](§1.5
    /// NOT_CONNECTED 통합형).
    async fn valid_access_token(&self) -> ProviderResult<String> {
        let account = &self.account.account_id;
        let stored = self
            .tokens
            .load(account)
            .await?
            .ok_or(ProviderError::ProviderUnavailable)?;
        let current = if stored.needs_refresh(unix_now()) {
            let refreshed =
                provider_google::refresh_token(&*self.transport, &self.config, account, &stored)
                    .await?;
            self.tokens.save(account, &refreshed).await?;
            refreshed
        } else {
            stored
        };
        provider_google::ensure_scopes(&current, &[SCOPE_TASKS], account)?;
        Ok(current.access_token)
    }

    fn api_url(&self, path: &str, pairs: &[(&str, String)]) -> ProviderResult<String> {
        let mut url = format!("{API_BASE}{path}");
        if !pairs.is_empty() {
            url.push('?');
            let query = pairs
                .iter()
                .map(|(k, v)| format!("{k}={}", percent_encode(v)))
                .collect::<Vec<_>>()
                .join("&");
            url.push_str(&query);
        }
        Ok(url)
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
            headers.push((String::from("Content-Type"), String::from("application/json")));
        }
        let request = HttpRequest { method, url, headers, body, timeout: None };
        self.transport.execute(request).await
    }

    /// tasklists.list 페이지네이션 순회 (§2.2 — maxResults 100, 가드 100).
    ///
    /// items 키 누락은 envelope 잘림으로 승격한다(§0.2 방어). `[]`는 정상
    /// 빈 목록이다. fan-out의 키가 되는 목록이므로 페이지네이션 가드 초과도
    /// 승격한다 — 조용히 잘린 목록은 "일부 할 일만 보이는" 결함이 된다.
    async fn fetch_tasklists(&self, stats: &mut TaskStats) -> ProviderResult<Vec<GoogleTasklist>> {
        let access = self.valid_access_token().await?;
        let mut collected: Vec<GoogleTasklist> = Vec::new();
        let mut pairs = vec![
            ("maxResults", TASKLISTS_MAX_RESULTS.to_string()),
        ];
        for page in 0..=TASKLISTS_MAX_PAGES {
            let url = self.api_url("/users/@me/lists", &pairs)?;
            let response = self.call_api(HttpMethod::Get, url, &access, None).await?;
            let body = String::from_utf8_lossy(&response.body).to_string();
            if !(200..300).contains(&response.status) {
                return Err(status_error(
                    response.status,
                    &body,
                    response.retry_after(),
                    &self.account.account_id,
                ));
            }
            let parsed: GoogleTasklistPage = serde_json::from_str(&body)
                .map_err(|_| ProviderError::InvalidRemoteData)?;
            // items 키 누락 — envelope 잘림 승격. `[]`는 정상 빈 목록.
            let items = parsed.items.ok_or(ProviderError::InvalidRemoteData)?;
            stats.pages_fetched += 1;
            collected.extend(items);
            match parsed.next_page_token {
                Some(next) => {
                    if page == TASKLISTS_MAX_PAGES {
                        return Err(ProviderError::InvalidRemoteData);
                    }
                    pairs.push(("pageToken", next));
                }
                None => return Ok(collected),
            }
        }
        Err(ProviderError::InvalidRemoteData)
    }

    /// tasks.list 페이지네이션 순회 (§2.2 — maxResults 100, 가드 200).
    ///
    /// `showCompleted=true`·`showHidden=true` 고정(§2.3 — 완료·숨김 전부
    /// 조회, 클라이언트가 완료 상태를 관리한다). `showDeleted`는 보내지
    /// 않는다(레거시 미관측 — 응답에 남는 삭제 마킹은
    /// [`crate::normalize::normalize_batch`]가 리포트로 분리한다).
    async fn fetch_tasks(
        &self,
        tasklist_id: &str,
        stats: &mut TaskStats,
    ) -> ProviderResult<Vec<GoogleTask>> {
        let access = self.valid_access_token().await?;
        let mut collected: Vec<GoogleTask> = Vec::new();
        let mut pairs = vec![
            ("maxResults", TASKS_MAX_RESULTS.to_string()),
            ("showCompleted", String::from("true")),
            ("showHidden", String::from("true")),
        ];
        let path = format!("/lists/{}/tasks", percent_encode(tasklist_id));
        for page in 0..=TASKS_MAX_PAGES {
            let url = self.api_url(&path, &pairs)?;
            let response = self.call_api(HttpMethod::Get, url, &access, None).await?;
            let body = String::from_utf8_lossy(&response.body).to_string();
            if !(200..300).contains(&response.status) {
                return Err(status_error(
                    response.status,
                    &body,
                    response.retry_after(),
                    &self.account.account_id,
                ));
            }
            let parsed: GoogleTaskPage =
                serde_json::from_str(&body).map_err(|_| ProviderError::InvalidRemoteData)?;
            let items = parsed.items.ok_or(ProviderError::InvalidRemoteData)?;
            stats.pages_fetched += 1;
            collected.extend(items);
            match parsed.next_page_token {
                Some(next) => {
                    if page == TASKS_MAX_PAGES {
                        return Err(ProviderError::InvalidRemoteData);
                    }
                    pairs.push(("pageToken", next));
                }
                None => return Ok(collected),
            }
        }
        Err(ProviderError::InvalidRemoteData)
    }

    /// 동기화 본체 — 단일/전체 목록 분기, fan-out 집계, §2.5 규칙 3·§0.2
    /// 승격, 삭제 리포트.
    ///
    /// port 계약상 `None`은 "provider의 전체 목록"이므로 레거시 전체 조회
    /// 모델(§2.3 — 전체 tasklist → 전체 task)로 해석한다. 특정 목록 하나만
    /// 조회하려면 `Some(TaskListId)`로 지정한다.
    pub async fn list_with_report(
        &self,
        account: AccountId,
        list: Option<TaskListId>,
    ) -> ProviderResult<TasksOutcome> {
        if account != self.account.account_id {
            // §2.1 — 지정 계정 없음 = 빈 결과(에러 아님, fetch 없이).
            return Ok(TasksOutcome::empty());
        }
        let mut stats = TaskStats::default();

        match list {
            Some(TaskListId(list_id)) => {
                // 단일 목록 — 부분 성공으로 보호할 나머지가 없어 오류를 직접
                // 승격한다(집계 규칙은 fan-out 경로의 것이다).
                let items = self.fetch_tasks(&list_id, &mut stats).await?;
                let (tasks, deleted) = normalize_batch(items, account, &list_id, &mut stats);
                Ok(TasksOutcome {
                    page: TaskPage { tasks, next_cursor: None },
                    deleted_remote_ids: deleted,
                    stats,
                })
            }
            None => self.list_all_lists(account, &mut stats).await,
        }
    }

    /// 전체 tasklist fan-out (§2.3 — 매 조회마다 전체 내려받기).
    ///
    /// 집계 규칙(§2.5 규칙 1-3 + §0.2):
    /// 1. 네트워크 단절·시간 초과 → 즉시 승격(§0.1).
    /// 2. 재동의 필요(isScopeErr·isAuthErr 정규화 결과)·기타 오류는 적립 후
    ///    해당 tasklist만 스킵 — 성공한 목록은 유지한다.
    /// 3. 종료 시 수집 0건 + 재동의 적립 → 재동의 승격, 수집 0건 + 기타
    ///    적립 → 기타 승격("빈 목록 = 성공" 금지).
    async fn list_all_lists(
        &self,
        account: AccountId,
        stats: &mut TaskStats,
    ) -> ProviderResult<TasksOutcome> {
        let lists = self.fetch_tasklists(stats).await?;
        // fan-out의 키이므로 id 누락 항목은 스킵하지 않고 승격한다
        // (normalize_tasklist 계약 — §0.2의 항목판).
        let mut normalized = Vec::with_capacity(lists.len());
        for entry in lists {
            normalized.push(normalize_tasklist(entry, account)?);
        }
        stats.lists_seen = normalized.len() as u32;

        let mut all_tasks = Vec::new();
        let mut all_deleted = Vec::new();
        let mut reconsent: Option<ProviderError> = None;
        let mut other: Option<ProviderError> = None;

        for list in normalized {
            let list_id = list.id.0;
            match self.fetch_tasks(&list_id, stats).await {
                Ok(items) => {
                    let (tasks, deleted) =
                        normalize_batch(items, account, &list_id, stats);
                    all_tasks.extend(tasks);
                    all_deleted.extend(deleted);
                }
                // §0.1 — transport 계층 실패는 스킵하지 않고 즉시 승격한다.
                // (레거시 net-error 정규식이 ETIMEDOUT을 네트워크 단절로
                // 분류 — Timeout이 빈 목록으로 삼켜지면 같은 사고다.)
                Err(e @ (ProviderError::NetworkUnavailable | ProviderError::Timeout)) => {
                    return Err(e);
                }
                Err(e @ ProviderError::ReconsentRequired { .. }) => {
                    reconsent.get_or_insert(e);
                }
                Err(e) => {
                    other.get_or_insert(e);
                }
            }
        }

        if all_tasks.is_empty() {
            // §2.5 규칙 3 — 0건 + 재동의 필요 → 재동의 승격.
            if let Some(e) = reconsent {
                return Err(e);
            }
            // §0.2 — 0건 + 기타 오류 → 기타 오류 승격.
            if let Some(e) = other {
                return Err(e);
            }
        }

        Ok(TasksOutcome {
            page: TaskPage { tasks: all_tasks, next_cursor: None },
            deleted_remote_ids: all_deleted,
            stats: *stats,
        })
    }

    /// tasklist 경로 조립용 — 요청의 목록 참조가 없으면 기본 목록(§2.2).
    fn tasklist_for_write(explicit: Option<&TaskListId>) -> String {
        explicit
            .map(|TaskListId(id)| id.clone())
            .unwrap_or_else(|| String::from(DEFAULT_TASKLIST))
    }
}

impl TaskProvider for TasksProvider {
    fn tasklists<'life0, 'async_trait>(
        &'life0 self,
        account: AccountId,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<Vec<provider_api::TaskList>>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            if account != self.account.account_id {
                // §2.1 — 지정 계정 없음 = 빈 결과(에러 아님).
                return Ok(Vec::new());
            }
            let mut stats = TaskStats::default();
            let lists = self.fetch_tasklists(&mut stats).await?;
            lists
                .into_iter()
                .map(|entry| normalize_tasklist(entry, account))
                .collect()
        })
    }

    fn list<'life0, 'async_trait>(
        &'life0 self,
        account: AccountId,
        list: Option<TaskListId>,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<TaskPage>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { self.list_with_report(account, list).await.map(|o| o.page) })
    }

    fn create_task<'life0, 'async_trait>(
        &'life0 self,
        request: CreateTask,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<domain::Task>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            // 쓰기는 빈 결과로 위장할 수 없어 계정 불일치를 오류로 거부한다
            // (§2.1 빈 결과 규칙은 조회 계약 — 모듈 doc 판정).
            if request.task.origin.as_source_ref().account_id != self.account.account_id {
                return Err(ProviderError::ProviderUnavailable);
            }
            // body 조립을 fetch 전에 — §2.7-6 빈 제목은 네트워크 없이 거부.
            let body = build_task_body(&request.task, WriteMode::Create)?;
            let tasklist = Self::tasklist_for_write(request.tasklist.as_ref());
            let access = self.valid_access_token().await?;
            let url = self.api_url(&format!("/lists/{}/tasks", percent_encode(&tasklist)), &[])?;
            let response = self
                .call_api(
                    HttpMethod::Post,
                    url,
                    &access,
                    Some(serde_json::to_vec(&body).map_err(|_| ProviderError::InvalidRemoteData)?),
                )
                .await?;
            let text = String::from_utf8_lossy(&response.body).to_string();
            if !(200..300).contains(&response.status) {
                return Err(status_error(
                    response.status,
                    &text,
                    response.retry_after(),
                    &self.account.account_id,
                ));
            }
            let raw: GoogleTask =
                serde_json::from_str(&text).map_err(|_| ProviderError::InvalidRemoteData)?;
            let mut stats = TaskStats::default();
            let mut task = normalize_task(raw, self.account.account_id, &tasklist, &mut stats)?;
            task.id = request.task.id; // 로컬 정본 id 보존(PRD §8.1).
            Ok(task)
        })
    }

    fn update_task<'life0, 'async_trait>(
        &'life0 self,
        request: UpdateTask,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<domain::Task>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            let source = request.task.origin.as_source_ref();
            if source.provider != domain::ProviderKind::GoogleTasks
                || source.account_id != self.account.account_id
            {
                return Err(ProviderError::ProviderUnavailable);
            }
            let remote_id = source.remote_id.clone().ok_or(ProviderError::InvalidRemoteData)?;
            // tasklist id는 정규화 시 task.tasklist에 심겨 있다(모듈 doc
            // 판정 1). 로컬 조작으로 없어진 경우 기본 목록으로 폴백한다 —
            // 레거시가 항상 자기 tasklist로 patch한 것(§2.2)과 동일한
            // 기본 경로다.
            let tasklist = request
                .task
                .tasklist
                .clone()
                .unwrap_or_else(|| String::from(DEFAULT_TASKLIST));
            let body = build_task_body(&request.task, WriteMode::Patch)?;
            let access = self.valid_access_token().await?;
            let url = self.api_url(
                &format!(
                    "/lists/{}/tasks/{}",
                    percent_encode(&tasklist),
                    percent_encode(&remote_id)
                ),
                &[],
            )?;
            let response = self
                .call_api(
                    HttpMethod::Patch,
                    url,
                    &access,
                    Some(serde_json::to_vec(&body).map_err(|_| ProviderError::InvalidRemoteData)?),
                )
                .await?;
            let text = String::from_utf8_lossy(&response.body).to_string();
            if !(200..300).contains(&response.status) {
                return Err(status_error(
                    response.status,
                    &text,
                    response.retry_after(),
                    &self.account.account_id,
                ));
            }
            let raw: GoogleTask =
                serde_json::from_str(&text).map_err(|_| ProviderError::InvalidRemoteData)?;
            let mut stats = TaskStats::default();
            let mut task = normalize_task(raw, self.account.account_id, &tasklist, &mut stats)?;
            task.id = request.task.id; // 로컬 정본 id 보존.
            Ok(task)
        })
    }

    fn delete_task<'life0, 'async_trait>(
        &'life0 self,
        request: TaskRef,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<()>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            if request.source.provider != domain::ProviderKind::GoogleTasks
                || request.source.account_id != self.account.account_id
            {
                return Err(ProviderError::ProviderUnavailable);
            }
            let remote_id =
                request.source.remote_id.clone().ok_or(ProviderError::InvalidRemoteData)?;
            let tasklist = Self::tasklist_for_write(request.tasklist.as_ref());
            let access = self.valid_access_token().await?;
            let url = self.api_url(
                &format!(
                    "/lists/{}/tasks/{}",
                    percent_encode(&tasklist),
                    percent_encode(&remote_id)
                ),
                &[],
            )?;
            let response = self.call_api(HttpMethod::Delete, url, &access, None).await?;
            match response.status {
                // 404·410 — 이미 삭제됨, 멱등 성공(GoogleCalendarProvider가
                // CalDAV §4.5 관측에 적용한 동일 정규화의 tasks 적용).
                200..=299 | 404 | 410 => Ok(()),
                _ => {
                    let text = String::from_utf8_lossy(&response.body).to_string();
                    Err(status_error(
                        response.status,
                        &text,
                        response.retry_after(),
                        &self.account.account_id,
                    ))
                }
            }
        })
    }
}

// ---------------------------------------------------------------------------
// 테스트 — mock transport로 §2 전수 계약 (네트워크 금지, PRD §19.2/§19.3)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::normalize::{normalize_due, build_due_value};
    use domain::ProviderKind;
    use provider_api::ProviderError as PE;
    use provider_google::{TokenSet, TokenStore};
    use std::collections::VecDeque;
    use std::sync::Mutex;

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
        fn request_count(&self) -> usize {
            self.seen.lock().unwrap().len()
        }
        fn last_url(&self) -> String {
            self.seen
                .lock()
                .unwrap()
                .last()
                .map(|r| r.url.clone())
                .unwrap_or_default()
        }
        fn last_body(&self) -> String {
            self.seen
                .lock()
                .unwrap()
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

    fn fresh_tokens(scope: &str) -> TokenSet {
        TokenSet {
            access_token: "at-1".into(),
            refresh_token: Some("rt-1".into()),
            scope: scope.to_string(),
            expires_at: unix_now() + 3600,
        }
    }

    fn account() -> GoogleTasksAccount {
        GoogleTasksAccount {
            account_id: AccountId::generate(),
            display_name: "me@example.com".into(),
        }
    }

    fn provider_with(
        responses: Vec<std::result::Result<HttpResponse, PE>>,
    ) -> (TasksProvider, Arc<MockTransport>, Arc<MemStore>, GoogleTasksAccount) {
        provider_with_scope(SCOPE_TASKS, responses)
    }

    fn provider_with_scope(
        scope: &str,
        responses: Vec<std::result::Result<HttpResponse, PE>>,
    ) -> (TasksProvider, Arc<MockTransport>, Arc<MemStore>, GoogleTasksAccount) {
        let mock = MockTransport::with(responses);
        let store = MemStore::with(fresh_tokens(scope));
        let a = account();
        let provider = TasksProvider::new(
            a.clone(),
            provider_google::OAuthConfig { client_id: "client-123".into(), client_secret: None },
            mock.clone(),
            store.clone(),
        );
        (provider, mock, store, a)
    }

    fn ok_json(status: u16, value: serde_json::Value) -> std::result::Result<HttpResponse, PE> {
        Ok(HttpResponse {
            status,
            headers: Vec::new(),
            body: value.to_string().into_bytes(),
        })
    }

    fn task_json(id: &str, title: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id,
            "title": title,
            "status": "needsAction",
            "updated": "2026-09-08T00:00:00.000Z",
            "position": "00000000000000000001"
        })
    }

    // ---------------- tasklists — 발견 ----------------

    #[test]
    fn tasklists_follow_pages_map_titles_and_foreign_account_is_empty() {
        block_on(async {
            let (provider, mock, _store, a) = provider_with(vec![
                ok_json(200, serde_json::json!({
                    "items": [
                        { "id": "list-1", "title": "업무", "updated": "2026-09-01T00:00:00.000Z" },
                        { "id": "list-2" }
                    ],
                    "nextPageToken": "p2"
                })),
                ok_json(200, serde_json::json!({
                    "items": [ { "id": "list-3", "title": "  " } ]
                })),
            ]);
            let lists = provider.tasklists(a.account_id).await.expect("발견");
            assert_eq!(lists.len(), 3);
            assert_eq!(lists[0].id.0, "list-1");
            assert_eq!(lists[0].title, "업무");
            assert_eq!(
                lists[0].revision,
                domain::Revision::Opaque("2026-09-01T00:00:00.000Z".into()),
                "§0.5 — updated는 Revision::Opaque"
            );
            // 제목 없음·빈 값 — 기본명 폴백(§2.4, 판정 1).
            assert_eq!(lists[1].title, "할 일");
            assert_eq!(lists[2].title, "할 일");
            assert_eq!(lists[2].revision, domain::Revision::Unversioned);

            let reqs = mock.requests();
            assert_eq!(reqs.len(), 2);
            assert!(reqs[0].url.contains("/users/@me/lists"));
            assert!(reqs[0].url.contains("maxResults=100"));
            assert!(reqs[1].url.contains("pageToken=p2"));

            // §2.1 — 바인딩 외 계정은 빈 결과(에러 아님, fetch 없이).
            let (p2, mock2, _s2, _a2) = provider_with(vec![]);
            let foreign = p2.tasklists(AccountId::generate()).await.expect("빈 결과");
            assert!(foreign.is_empty());
            assert_eq!(mock2.request_count(), 0, "fetch 없이 거절");
        })
    }

    // ---------------- 단일 목록 조회 — §2.4 매핑 ----------------

    #[test]
    fn single_list_normalizes_due_status_and_fallbacks() {
        block_on(async {
            let (provider, mock, _store, a) = provider_with(vec![ok_json(200, serde_json::json!({
                "items": [
                    {
                        "id": "t-1",
                        "title": "보고서",
                        "notes": "  ",
                        "status": "completed",
                        "due": "2026-10-15T00:00:00.000Z",
                        "completed": "2026-10-14T09:30:00.000Z",
                        "position": "00000000000000000001",
                        "updated": "2026-10-14T09:30:00.000Z",
                        "webViewLink": "https://tasks.google.com/task/t-1"
                    },
                    {
                        "id": "t-2",
                        "status": "needsAction"
                    }
                ]
            }))]);
            let page = provider
                .list(a.account_id, Some(TaskListId("list-1".into())))
                .await
                .expect("조회");
            assert_eq!(page.tasks.len(), 2);
            assert!(page.next_cursor.is_none(), "§2.6 — 증분 커서 없음");

            let done = &page.tasks[0];
            assert_eq!(done.due, domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 15),
                "§2.4 — due는 slice(0,10), 시각 절삭");
            assert_eq!(done.status, domain::TaskStatus::Completed);
            assert_eq!(
                done.completed_at.map(|t| t.to_rfc3339()),
                Some("2026-10-14T09:30:00+00:00".to_string()),
                "§2.4 — completed는 completed_at으로"
            );
            assert_eq!(done.notes, None, "빈 notes는 canonical None으로 흡수");
            assert_eq!(done.tasklist.as_deref(), Some("list-1"), "판정 1 — tasklist id");
            assert_eq!(done.position.as_deref(), Some("00000000000000000001"), "§2.4 정렬 키 통과");
            assert!(matches!(done.revision, domain::Revision::Opaque(_)), "§0.5");
            match &done.origin {
                domain::TaskOrigin::Remote(source) => {
                    assert_eq!(source.provider, ProviderKind::GoogleTasks);
                    assert_eq!(source.remote_id.as_deref(), Some("t-1"));
                }
                other => panic!("Remote origin이어야 한다: {other:?}"),
            }

            let untitled = &page.tasks[1];
            assert_eq!(untitled.title, "(제목 없음)", "§2.4 폴백");
            assert_eq!(untitled.status, domain::TaskStatus::NeedsAction);
            assert_eq!(untitled.due, None);

            let url = &mock.requests()[0].url;
            assert!(url.contains("/lists/list-1/tasks"));
            assert!(url.contains("maxResults=100"));
            assert!(url.contains("showCompleted=true"), "§2.3 — 완료 포함 전체 조회");
            assert!(url.contains("showHidden=true"), "§2.3 — 숨김 포함");
            assert!(!url.contains("showDeleted"), "§2.2 — showDeleted 미관측, 미전송");
        })
    }

    #[test]
    fn single_list_follows_page_tokens() {
        block_on(async {
            let (provider, mock, _store, a) = provider_with(vec![
                ok_json(200, serde_json::json!({
                    "items": [task_json("t-1", "첫")],
                    "nextPageToken": "next-1"
                })),
                ok_json(200, serde_json::json!({
                    "items": [task_json("t-2", "둘")],
                    "nextPageToken": "a=b c+d/e" // 예약 문자 토큰 — 인코딩 검증
                })),
                ok_json(200, serde_json::json!({
                    "items": [task_json("t-3", "셋")]
                })),
            ]);
            let page = provider
                .list(a.account_id, Some(TaskListId("list-9".into())))
                .await
                .expect("조회");
            assert_eq!(page.tasks.len(), 3);

            let reqs = mock.requests();
            assert_eq!(reqs.len(), 3);
            assert!(reqs[1].url.contains("pageToken=next-1"));
            assert!(
                reqs[2].url.contains("pageToken=a%3Db%20c%2Bd%2Fe"),
                "예약 문자 pageToken 인코딩: {}",
                reqs[2].url
            );
        })
    }

    // ---------------- envelope 구분 — "빈 목록=성공" 방지 ----------------

    #[test]
    fn missing_items_key_is_invalid_but_empty_array_is_success() {
        block_on(async {
            // tasks envelope 잘림.
            let (p, _m, _s, a) =
                provider_with(vec![ok_json(200, serde_json::json!({ "nextPageToken": "x" }))]);
            let e = p
                .list(a.account_id, Some(TaskListId("l".into())))
                .await
                .unwrap_err();
            assert!(matches!(e, PE::InvalidRemoteData));

            // tasklists envelope 잘림.
            let (p, _m, _s, a) = provider_with(vec![ok_json(200, serde_json::json!({}))]);
            let e = p.list(a.account_id, None).await.unwrap_err();
            assert!(matches!(e, PE::InvalidRemoteData));

            // items: [] — 정상 빈 목록(§0.2 구분).
            let (p, _m, _s, a) =
                provider_with(vec![ok_json(200, serde_json::json!({ "items": [] }))]);
            let page = p
                .list(a.account_id, Some(TaskListId("l".into())))
                .await
                .expect("빈 목록");
            assert!(page.tasks.is_empty());

            // tasklist 0개 — 정상 빈 결과(오류 없음).
            let (p, _m, _s, a) =
                provider_with(vec![ok_json(200, serde_json::json!({ "items": [] }))]);
            let page = p.list(a.account_id, None).await.expect("빈 fan-out");
            assert!(page.tasks.is_empty());
        })
    }

    // ---------------- NEED_RECONSENT — 이 provider의 핵심 경로 ----------------

    #[test]
    fn token_without_tasks_scope_is_reconsent_before_any_fetch() {
        block_on(async {
            // §1.1 옵트인 — 캘린더 스코프만 있는 토큰으로 tasks 조회.
            let (provider, mock, _store, a) =
                provider_with_scope("https://www.googleapis.com/auth/calendar.events", vec![]);
            let e = provider
                .list(a.account_id, Some(TaskListId("l".into())))
                .await
                .unwrap_err();
            match e {
                PE::ReconsentRequired { account_id } => {
                    assert_eq!(account_id, a.account_id, "재동의에는 계정이 실린다")
                }
                other => panic!("ReconsentRequired여야 한다: {other:?}"),
            }
            assert_eq!(mock.request_count(), 0, "fetch 전에 차단한다");
        })
    }

    #[test]
    fn error_statuses_promote_per_contract_2_5() {
        block_on(async {
            // 403 insufficient scope — 서버 정본(§1.8-4) → 재동의.
            let (p, _m, _s, a) = provider_with(vec![ok_json(403, serde_json::json!({
                "error": { "code": 403,
                    "message": "Request had insufficient authentication scopes.",
                    "errors": [{ "reason": "accessNotConfigured" }] }
            }))]);
            let e = p.tasklists(a.account_id).await.unwrap_err();
            assert!(matches!(e, PE::ReconsentRequired { .. }), "실제: {e:?}");

            // 403 insufficientPermissions(레거시 정규식 변형) → 재동의.
            let (p, _m, _s, a) = provider_with(vec![ok_json(403, serde_json::json!({
                "error": { "message": "Insufficient Permission" }
            }))]);
            let e = p.tasklists(a.account_id).await.unwrap_err();
            assert!(matches!(e, PE::ReconsentRequired { .. }));

            // 403 invalid_token 본문 — 토큰 사망도 같은 배너(§2.5).
            let (p, _m, _s, a) = provider_with(vec![ok_json(403,
                serde_json::json!({ "error": { "message": "invalid_token: Token used too late" } }))]);
            let e = p.tasklists(a.account_id).await.unwrap_err();
            assert!(matches!(e, PE::ReconsentRequired { .. }));

            // 403 일반(목록 권한 상실 등) → PermissionDenied(스킵 대상).
            let (p, _m, _s, a) = provider_with(vec![ok_json(403,
                serde_json::json!({ "error": { "message": "The tasklist is not shared with you." } }))]);
            let e = p.tasklists(a.account_id).await.unwrap_err();
            assert!(matches!(e, PE::PermissionDenied));

            // 401 invalid_token 본문 → 재동의.
            let (p, _m, _s, a) = provider_with(vec![ok_json(401,
                serde_json::json!({"error": "invalid_token"}))]);
            let e = p.tasklists(a.account_id).await.unwrap_err();
            assert!(matches!(e, PE::ReconsentRequired { .. }));

            // 401 일반 → AuthenticationRequired(배너 공유, 오류 관측 구분).
            let (p, _m, _s, a) = provider_with(vec![ok_json(401,
                serde_json::json!({"error": "Unauthorized"}))]);
            let e = p.tasklists(a.account_id).await.unwrap_err();
            assert!(matches!(e, PE::AuthenticationRequired));

            // 429 → RateLimited(Retry-After).
            let (p, _m, _s, a) = provider_with(vec![Ok(HttpResponse {
                status: 429,
                headers: vec![("Retry-After".to_string(), "7".to_string())],
                body: serde_json::json!({"error": {"code": 429}}).to_string().into_bytes(),
            })]);
            let e = p.tasklists(a.account_id).await.unwrap_err();
            assert!(matches!(e, PE::RateLimited { retry_after: Some(d) } if d.as_secs() == 7));

            // 네트워크 단절 — 승격 전파(§0.1: 빈 목록으로 삼키지 않는다).
            let (p, _m, _s, a) = provider_with(vec![Err(PE::NetworkUnavailable)]);
            let e = p.tasklists(a.account_id).await.unwrap_err();
            assert!(matches!(e, PE::NetworkUnavailable));
        })
    }

    #[test]
    fn fanout_all_lists_reconsent_promotes_instead_of_empty_success() {
        block_on(async {
            // §2.5 규칙 3 + §0.2 — 전 목록 403 insufficient + 수집 0건.
            // "할 일이 없습니다"로 위장하면 안 된다(레거시 실측 사고).
            let (provider, _mock, _store, a) = provider_with(vec![
                ok_json(200, serde_json::json!({
                    "items": [{ "id": "list-1", "title": "업무" }]
                })),
                ok_json(403, serde_json::json!({
                    "error": { "message": "Request had insufficient authentication scopes." }
                })),
            ]);
            let e = provider.list(a.account_id, None).await.unwrap_err();
            match e {
                PE::ReconsentRequired { account_id } => assert_eq!(account_id, a.account_id),
                other => panic!("재동의 승격이어야 한다: {other:?}"),
            }
        })
    }

    #[test]
    fn fanout_partial_failure_keeps_successful_lists() {
        block_on(async {
            // §2.5 규칙 2 — tasklist별 실패는 스킵, 성공 목록 유지.
            let (provider, mock, _store, a) = provider_with(vec![
                ok_json(200, serde_json::json!({
                    "items": [
                        { "id": "list-1", "title": "고장" },
                        { "id": "list-2", "title": "정상" }
                    ]
                })),
                ok_json(500, serde_json::json!({"error": {"code": 500}})), // list-1 실패
                ok_json(200, serde_json::json!({
                    "items": [task_json("t-2", "살아있는 할 일")]
                })), // list-2 성공
            ]);
            let outcome = provider.list_with_report(a.account_id, None).await.expect("부분 성공");
            assert_eq!(outcome.page.tasks.len(), 1, "성공 목록의 할 일은 유지된다");
            assert_eq!(outcome.page.tasks[0].tasklist.as_deref(), Some("list-2"));
            assert_eq!(outcome.stats.lists_seen, 2);
            assert_eq!(
                outcome.stats.pages_fetched, 2,
                "성공 페이지만 계수(tasklists 1 + list-2 1) — 실패 목록 페이지는 \
                 미계수다(provider-google SyncStats 선례 준용)"
            );

            // fetch 순서 검증 — tasklists 후 각 목록의 tasks.
            let reqs = mock.requests();
            assert!(reqs[0].url.contains("/users/@me/lists"));
            assert!(reqs[1].url.contains("/lists/list-1/tasks"));
            assert!(reqs[2].url.contains("/lists/list-2/tasks"));
        })
    }

    #[test]
    fn fanout_all_lists_other_error_promotes_at_empty_result() {
        block_on(async {
            // §0.2 — 0건 + 기타 오류 → 기타 오류 승격.
            let (provider, _mock, _store, a) = provider_with(vec![
                ok_json(200, serde_json::json!({
                    "items": [
                        { "id": "list-1", "title": "고장" },
                        { "id": "list-2", "title": "고장2" }
                    ]
                })),
                ok_json(500, serde_json::json!({"error": {"code": 500}})),
                ok_json(500, serde_json::json!({"error": {"code": 500}})),
            ]);
            let e = provider.list(a.account_id, None).await.unwrap_err();
            assert!(matches!(e, PE::InvalidRemoteData), "실제: {e:?}");
        })
    }

    #[test]
    fn fanout_network_error_promotes_immediately() {
        block_on(async {
            // §0.1 — 첫 목록에서 네트워크 단절 → 나머지와 무관하게 즉시 승격.
            let (provider, _mock, _store, a) = provider_with(vec![
                ok_json(200, serde_json::json!({
                    "items": [{ "id": "list-1", "title": "업무" }]
                })),
                Err(PE::NetworkUnavailable),
            ]);
            let e = provider.list(a.account_id, None).await.unwrap_err();
            assert!(matches!(e, PE::NetworkUnavailable));
        })
    }

    // ---------------- 삭제 리포트·항목 스킵 ----------------

    #[test]
    fn deleted_tasks_are_reported_not_published() {
        block_on(async {
            let mut deleted = task_json("gone-1", "삭제됨");
            deleted["deleted"] = serde_json::json!(true);
            let (provider, _mock, _store, a) = provider_with(vec![
                ok_json(200, serde_json::json!({
                    "items": [task_json("alive-1", "살아있음"), deleted]
                })),
            ]);
            let outcome = provider
                .list_with_report(a.account_id, Some(TaskListId("l".into())))
                .await
                .expect("조회");
            assert_eq!(outcome.page.tasks.len(), 1, "§2.7-2 — deleted 항목 미발행");
            assert_eq!(outcome.page.tasks[0].origin.as_source_ref().remote_id.as_deref(), Some("alive-1"));
            assert_eq!(outcome.deleted_remote_ids, vec!["gone-1".to_string()],
                "삭제는 리포트로 application에 전달된다");
            assert_eq!(outcome.stats.deleted_seen, 1);
            assert_eq!(outcome.stats.tasks_seen, 2);
        })
    }

    #[test]
    fn malformed_items_are_skipped_with_stats_not_fatal() {
        block_on(async {
            // 판정 2 — due가 날짜로 파싱되지 않는 항목만 건너뛴다.
            let mut broken = task_json("t-bad", "깨진 due");
            broken["due"] = serde_json::json!("not-a-date");
            let (provider, _mock, _store, a) = provider_with(vec![
                ok_json(200, serde_json::json!({
                    "items": [task_json("t-good", "정상"), broken]
                })),
            ]);
            let outcome = provider
                .list_with_report(a.account_id, Some(TaskListId("l".into())))
                .await
                .expect("나머지는 정상 발행");
            assert_eq!(outcome.page.tasks.len(), 1);
            assert_eq!(outcome.page.tasks[0].origin.as_source_ref().remote_id.as_deref(), Some("t-good"));
            assert_eq!(outcome.stats.invalid_skipped, 1, "스킵은 통계로 관측된다");
        })
    }

    // ---------------- create ----------------

    fn local_task(account_id: AccountId, title: &str, due: Option<domain::chrono::NaiveDate>) -> domain::Task {
        domain::Task {
            id: domain::TaskId::generate(),
            title: title.to_string(),
            notes: Some("메모".to_string()),
            status: domain::TaskStatus::NeedsAction,
            due,
            completed_at: None,
            origin: domain::TaskOrigin::Local(account_id),
            tasklist: None,
            position: None,
            revision: domain::Revision::Unversioned,
            in_progress: false,
            parent: None,
        }
    }

    #[test]
    fn create_posts_due_midnight_utc_with_local_id_preserved() {
        block_on(async {
            let (provider, mock, _store, a) = provider_with(vec![
                ok_json(200, {
                    let mut raw = task_json("remote-9", "보고서");
                    raw["due"] = serde_json::json!("2026-10-15T00:00:00.000Z");
                    raw
                }),
            ]);
            let task = local_task(
                a.account_id,
                "  보고서  ",
                Some(domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 15).unwrap()),
            );
            let local_id = task.id;

            let created = provider
                .create_task(CreateTask { tasklist: None, task })
                .await
                .expect("생성");
            assert_eq!(created.id, local_id, "로컬 정본 id 보존");
            assert_eq!(created.origin.as_source_ref().remote_id.as_deref(), Some("remote-9"));
            assert_eq!(created.tasklist.as_deref(), Some("@default"), "§2.2 — 기본 목록");

            let req = &mock.requests()[0];
            assert_eq!(req.method, HttpMethod::Post);
            assert!(
                req.url.contains("/lists/%40default/tasks"),
                "'@default'는 unreserved가 아니라 인코딩된다: {}",
                req.url
            );
            let body = mock.last_body();
            assert!(body.contains("\"title\":\"보고서\""), "제목 trim: {body}");
            assert!(
                body.contains("\"due\":\"2026-10-15T00:00:00.000Z\""),
                "§2.4 — due는 자정 UTC로 조립: {body}"
            );
            assert!(body.contains("\"status\":\"needsAction\""));
            assert!(body.contains("\"completed\":null"));
        })
    }

    #[test]
    fn create_uses_explicit_tasklist_and_rejects_empty_title_without_fetch() {
        block_on(async {
            let (provider, mock, _store, a) = provider_with(vec![
                ok_json(200, task_json("remote-10", "메모")),
            ]);
            let task = local_task(a.account_id, "메모", None);
            let created = provider
                .create_task(CreateTask {
                    tasklist: Some(TaskListId("list-7".into())),
                    task,
                })
                .await
                .expect("생성");
            assert_eq!(created.tasklist.as_deref(), Some("list-7"));
            assert!(mock.last_url().contains("/lists/list-7/tasks"));

            // §2.7-6 — trim 후 빈 제목은 에러, fetch 없이.
            let (p2, mock2, _s2, a2) = provider_with(vec![]);
            let e = p2
                .create_task(CreateTask { tasklist: None, task: local_task(a2.account_id, "   ", None) })
                .await
                .unwrap_err();
            assert!(matches!(e, PE::InvalidRemoteData));
            assert_eq!(mock2.request_count(), 0);

            // 타 계정 드래프트 — 거부.
            let (p3, mock3, _s3, _a3) = provider_with(vec![]);
            let e = p3
                .create_task(CreateTask { tasklist: None, task: local_task(AccountId::generate(), "x", None) })
                .await
                .unwrap_err();
            assert!(matches!(e, PE::ProviderUnavailable));
            assert_eq!(mock3.request_count(), 0);
        })
    }

    // ---------------- update — §2.7-5 completed:null ----------------

    fn remote_task(account_id: AccountId, remote_id: &str, tasklist: &str) -> domain::Task {
        domain::Task {
            id: domain::TaskId::generate(),
            title: "완료할 일".to_string(),
            notes: None,
            status: domain::TaskStatus::Completed,
            due: None,
            completed_at: Some(
                domain::chrono::DateTime::parse_from_rfc3339("2026-09-08T01:00:00Z").unwrap(),
            ),
            origin: domain::TaskOrigin::Remote(domain::SourceRef::new(
                ProviderKind::GoogleTasks,
                account_id,
                Some(remote_id.to_string()),
            )),
            tasklist: Some(tasklist.to_string()),
            position: None,
            revision: domain::Revision::Opaque("2026-09-08T01:00:00.000Z".into()),
            in_progress: false,
            parent: None,
        }
    }

    #[test]
    fn update_reopen_sends_explicit_completed_null() {
        block_on(async {
            let (provider, mock, _store, a) = provider_with(vec![
                ok_json(200, {
                    let mut raw = task_json("t-1", "완료할 일");
                    raw["status"] = serde_json::json!("needsAction");
                    raw
                }),
            ]);
            let mut task = remote_task(a.account_id, "t-1", "list-3");
            task.status = domain::TaskStatus::NeedsAction;
            task.completed_at = None; // Task::reopen 계약 — 명시적 청소(§2.7-5)
            task.notes = None;

            let updated = provider.update_task(UpdateTask { task }).await.expect("수정");
            assert_eq!(updated.status, domain::TaskStatus::NeedsAction);
            assert_eq!(updated.completed_at, None, "재동의 없이 완료시각 잔류 금지");

            let req = &mock.requests()[0];
            assert_eq!(req.method, HttpMethod::Patch);
            assert!(req.url.contains("/lists/list-3/tasks/t-1"), "정규화가 심은 tasklist id 사용");
            let body = mock.last_body();
            assert!(
                body.contains("\"completed\":null"),
                "§2.7-5 — completed:null 명시(안 하면 완료시각 잔류): {body}"
            );
            assert!(body.contains("\"status\":\"needsAction\""));
            assert!(body.contains("\"notes\":\"\""), "notes 해제는 빈 문자열(레거시 '' 폴백 왕복)");
        })
    }

    #[test]
    fn update_completion_sends_rfc3339_completed() {
        block_on(async {
            let (provider, mock, _store, a) = provider_with(vec![
                ok_json(200, {
                    let mut raw = task_json("t-1", "완료할 일");
                    raw["status"] = serde_json::json!("completed");
                    raw["completed"] = serde_json::json!("2026-09-08T01:00:00.000Z");
                    raw
                }),
            ]);
            provider.update_task(UpdateTask { task: remote_task(a.account_id, "t-1", "list-3") })
                .await
                .expect("수정");
            let body = mock.last_body();
            assert!(body.contains("\"status\":\"completed\""));
            assert!(
                body.contains("\"completed\":\"2026-09-08T01:00:00+00:00\""),
                "완료 시각은 rfc3339로 전송: {body}"
            );
        })
    }

    // ---------------- update/delete — 입력 방어·멱등 ----------------

    #[test]
    fn update_delete_guard_against_missing_remote_and_foreign_source() {
        block_on(async {
            // remote_id 없는 수정 — create 경로 안내 오류.
            let (p, mock, _s, a) = provider_with(vec![]);
            let mut task = remote_task(a.account_id, "t-1", "list-3");
            task.origin = domain::TaskOrigin::Remote(domain::SourceRef::new(
                ProviderKind::GoogleTasks,
                a.account_id,
                None,
            ));
            let e = p.update_task(UpdateTask { task }).await.unwrap_err();
            assert!(matches!(e, PE::InvalidRemoteData));
            assert_eq!(mock.request_count(), 0);

            // 다른 provider 출처 삭제 — 거부.
            let (p2, mock2, _s2, a2) = provider_with(vec![]);
            let e = p2
                .delete_task(TaskRef {
                    source: domain::SourceRef::new(ProviderKind::Local, a2.account_id, Some("x".into())),
                    tasklist: None,
                })
                .await
                .unwrap_err();
            assert!(matches!(e, PE::ProviderUnavailable));
            assert_eq!(mock2.request_count(), 0);

            // 삭제 멱등 — 200·404·410 모두 성공.
            let (p3, _m3, _s3, a3) = provider_with(vec![
                ok_json(204, serde_json::json!(null)),
                ok_json(404, serde_json::json!({"error": {"code": 404}})),
                ok_json(410, serde_json::json!({"error": {"code": 410}})),
            ]);
            for _ in 0..3 {
                p3.delete_task(TaskRef {
                    source: domain::SourceRef::new(
                        ProviderKind::GoogleTasks,
                        a3.account_id,
                        Some("gone".into()),
                    ),
                    tasklist: Some(TaskListId("list-3".into())),
                })
                .await
                .expect("멱등 삭제");
            }

            // 실제 오류(403 일반)는 승격된다.
            let (p4, _m4, _s4, a4) = provider_with(vec![ok_json(403,
                serde_json::json!({"error": {"message": "forbidden"}}))]);
            let e = p4
                .delete_task(TaskRef {
                    source: domain::SourceRef::new(
                        ProviderKind::GoogleTasks,
                        a4.account_id,
                        Some("gone".into()),
                    ),
                    tasklist: None,
                })
                .await
                .unwrap_err();
            assert!(matches!(e, PE::PermissionDenied), "실제: {e:?}");
        })
    }

    // ---------------- 토큰 갱신·미연결 ----------------

    #[test]
    fn expired_token_refreshes_before_tasks_call_and_persists() {
        block_on(async {
            let expired = TokenSet {
                access_token: "stale".into(),
                refresh_token: Some("rt-old".into()),
                scope: SCOPE_TASKS.to_string(),
                expires_at: unix_now() - 10,
            };
            let mock = MockTransport::with(vec![
                ok_json(200, serde_json::json!({
                    "access_token": "fresh",
                    "expires_in": 3600,
                    "scope": SCOPE_TASKS
                })),
                ok_json(200, serde_json::json!({ "items": [] })),
            ]);
            let store = MemStore::with(expired);
            let a = account();
            let provider = TasksProvider::new(
                a.clone(),
                provider_google::OAuthConfig { client_id: "client-123".into(), client_secret: None },
                mock.clone(),
                store.clone(),
            );
            let page = provider
                .list(a.account_id, Some(TaskListId("l".into())))
                .await
                .expect("동기화");
            assert!(page.tasks.is_empty());
            assert_eq!(mock.request_count(), 2, "토큰 endpoint 후 tasks");
            assert!(
                mock.requests()[0].url.contains("oauth2.googleapis.com/token"),
                "갱신이 먼저다: {}",
                mock.requests()[0].url
            );
            assert_eq!(store.save_count(), 1, "갱신 토큰 저장(port 경유)");
        })
    }

    #[test]
    fn missing_token_is_provider_unavailable_without_fetch() {
        block_on(async {
            let mock = MockTransport::with(vec![]);
            let a = account();
            let provider = TasksProvider::new(
                a.clone(),
                provider_google::OAuthConfig { client_id: "client-123".into(), client_secret: None },
                mock.clone(),
                MemStore::empty(),
            );
            let e = provider
                .list(a.account_id, Some(TaskListId("l".into())))
                .await
                .unwrap_err();
            assert!(matches!(e, PE::ProviderUnavailable), "§1.5 NOT_CONNECTED 통합형");
            assert_eq!(mock.request_count(), 0, "fetch 전에 거부");
        })
    }

    // ---------------- 페이지 가드 ----------------

    #[test]
    fn task_page_guard_is_enforced() {
        block_on(async {
            // §2.2 — nextPageToken 가드(200) 초과는 승격한다.
            let responses: Vec<_> = (0..=TASKS_MAX_PAGES + 1)
                .map(|i| {
                    ok_json(
                        200,
                        serde_json::json!({ "items": [], "nextPageToken": format!("p{i}") }),
                    )
                })
                .collect();
            let (p, _m, _s, a) = provider_with(responses);
            let e = p
                .list(a.account_id, Some(TaskListId("l".into())))
                .await
                .unwrap_err();
            assert!(matches!(e, PE::InvalidRemoteData));
        })
    }

    #[test]
    fn tasklists_page_guard_is_enforced() {
        block_on(async {
            // §2.2 — tasklists 가드(100) 초과도 승격한다.
            let responses: Vec<_> = (0..=TASKLISTS_MAX_PAGES + 1)
                .map(|i| {
                    ok_json(
                        200,
                        serde_json::json!({ "items": [], "nextPageToken": format!("p{i}") }),
                    )
                })
                .collect();
            let (p, _m, _s, a) = provider_with(responses);
            let e = p.tasklists(a.account_id).await.unwrap_err();
            assert!(matches!(e, PE::InvalidRemoteData));
        })
    }

    // ---------------- 헬퍼 ----------------

    #[test]
    fn percent_encode_passes_only_unreserved() {
        assert_eq!(percent_encode("abc-1_2.3~"), "abc-1_2.3~");
        assert_eq!(percent_encode("a b"), "a%20b");
        assert_eq!(percent_encode("a=b&c+d/e?f"), "a%3Db%26c%2Bd%2Fe%3Ff");
        assert_eq!(percent_encode("@default"), "%40default");
        assert_eq!(percent_encode("한글"), "%ED%95%9C%EA%B8%80");
    }

    #[test]
    fn due_normalization_slices_date_part_only() {
        // §2.4 — String(due).slice(0,10) 재현.
        assert_eq!(
            normalize_due("2026-10-15T00:00:00.000Z"),
            domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 15)
        );
        assert_eq!(
            normalize_due("2026-10-15T23:59:59+09:00"),
            domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 15),
            "오프셋 시각도 날짜 부분만 유효"
        );
        assert_eq!(normalize_due("2026-10-15"), domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 15));
        assert_eq!(normalize_due("garbage"), None);
        assert_eq!(normalize_due("2026/10/15"), None);
        assert_eq!(build_due_value(domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 15).unwrap()),
            "2026-10-15T00:00:00.000Z", "§2.4 쓰기 조립 형식");
    }
}
