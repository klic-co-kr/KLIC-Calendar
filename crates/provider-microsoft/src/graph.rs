//! Graph REST 계층 — endpoint 작성·페이지네이션·상태 정규화 (계약 문서 §3.2,
//! §3.3, §3.5).
//!
//! 계약 원재료:
//! - endpoint·쿼리(§3.2): `/me/calendars?$top=100`, calendarView 계열 조회는
//!   `$top=250`·`$select` 고정 필드. delta는 레거시에 없던 [갭] 신규 경로로
//!   calendarView/delta(startDateTime/endDateTime 창)를 쓴다 — 창 의미를
//!   유지한 채 증분을 얻기 위해서다(§3.3 [갭], PRD §9.2 delta O).
//! - `Prefer: outlook.timezone="{tz}"` — 항상 첨부(§3.2 핵심 계약).
//! - 페이지네이션: `@odata.nextLink` 순회, 가드 20000(§3.3-3). 가드 도달은
//!   오류가 아니라 **deltaLink 미발급**으로 마친다 — 잘린 데이터로 증분
//!   커서를 발행하면 다음 동기화가 영구 누락되기 때문이다(판정 기록).
//! - 오류(§3.5): `!ok → error.message/상태코드`, 204 → null. 신구조는
//!   §0.2/§0.3에 따라 승격한다 — 특히 JSON 파싱 실패를 빈 객체로 간주해
//!   계속 갔던 레거시 동작(ms-graph.js:236 관측)을 **InvalidRemoteData
//!   승격으로 갈아엎었다**(§0.3 표 [PRD 요구]).
//! - 410 Gone은 deltaLink 만료 시그널이라 ProviderError로 뭉개지 않는다 —
//!   [`PageOutcome::DeltaExpired`]로 구분해 full sync 폴백을 가능케 한다.
//!   410이 deltaLink 만료 이외 용도로 Graph에서 쓰일 수 있으나 본 crate의
//!   요청은 delta 획득뿐이므로 단일 의미가 안전하다(판정 기록).
//!
//! HTTP client는 생성하지 않는다 — 주입된 [`HttpTransport`]만 쓴다(§9.4).

use std::sync::Arc;
use std::time::Duration;

use domain::TzName;
use provider_api::{
    HttpTransport, HttpRequest, HttpMethod, HttpResponse, ProviderError, ProviderResult,
};

/// Graph v1.0 REST 기원 (§3.2).
pub const GRAPH_BASE: &str = "https://graph.microsoft.com/v1.0";

/// 이벤트 조회 `$select` — §3.2 관측 필드 + `changeKey`([PRD 요구] §3.6
/// Revision 추출용, 레거시 select에 없던 추가).
pub const EVENT_SELECT: &str = "id,subject,location,start,end,isAllDay,webLink,\
responseStatus,type,isReminderOn,reminderMinutesBeforeStart,attendees,bodyPreview,\
organizer,onlineMeeting,onlineMeetingUrl,isOnlineMeeting,categories,showAs,changeKey";

/// 이벤트 페이지 크기 (§3.2 — 기본 250).
pub const EVENT_PAGE_TOP: u32 = 250;
/// 캘린더 목록 `$top` (§3.2 — 100).
pub const CALENDAR_TOP: u32 = 100;
/// nextLink 순회 가드 (§3.3-3 — calendarView 20000).
pub const MAX_PAGES: usize = 20_000;

/// 캘린더 hexColor 검증 실패 시 폴백색 (§3.4 — ms-graph.js:278 관측값).
pub const FALLBACK_CALENDAR_COLOR: &str = "#5B9BE5";

/// deltaLink 만료(410 Gone) — full sync 폴백 시그널 (§3.3 [갭]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeltaExpired;

/// 한 페이지 획득 결과.
///
/// 비정상 상태는 Err로 올리지 않고 [`PageOutcome::Rejected`]로 돌려준다 —
/// 호출부(캘린더 단위 degrade·전체 승격)가 정책을 결정해야 하기 때문이다
/// (§0.1 승격형 vs §0.3 캘린더별 스킵형의 구분은 adapter 정책이다).
#[derive(Debug, Clone, PartialEq)]
pub enum PageOutcome {
    Page(ParsedPage),
    /// 410 — deltaLink 만료.
    DeltaExpired(DeltaExpired),
    Rejected(RejectedResponse),
}

/// 정규화를 호출부에 맡기는 비정상 응답.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedResponse {
    pub status: u16,
    /// Graph 오류 코드 — `error.code`(예: `Authorization_RequestDenied`).
    pub error_code: Option<String>,
    /// 즉시 쓸 수 있는 정규형. 호출부가 상황별로 재해석하기 전 기본값.
    pub error: ProviderError,
}

/// 쓰기(POST/PATCH/DELETE) 결과.
#[derive(Debug, Clone, PartialEq)]
pub enum WriteOutcome {
    /// 2xx — 본문 있음(생성·수정의 되돌아온 이벤트 등).
    Json(serde_json::Value),
    /// 2xx — 본문 없음(204 삭제 등, §3.5).
    NoContent,
    Rejected(RejectedResponse),
}

/// `@odata.nextLink`/`@odata.deltaLink`가 붙은 페이지.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedPage {
    pub items: Vec<serde_json::Value>,
    pub next_link: Option<String>,
    pub delta_link: Option<String>,
}

/// delta 스트림 순회 완료물.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DeltaStream {
    pub items: Vec<serde_json::Value>,
    /// 최종 페이지의 deltaLink. `None` = 부재(§3.3 폴백 시그널) 또는 가드
    /// 도달로 잘림 — 두 경우 모두 다음 동기화는 full sync여야 한다.
    pub delta_link: Option<String>,
}

/// Graph REST client — transport 주입형.
pub struct GraphClient {
    transport: Arc<dyn HttpTransport>,
    base: String,
}

impl GraphClient {
    pub fn new(transport: Arc<dyn HttpTransport>) -> Self {
        Self { transport, base: GRAPH_BASE.to_string() }
    }

    /// 테스트용 기원 교체(운영 값은 [`GRAPH_BASE`] 고정).
    #[cfg(test)]
    fn with_base(transport: Arc<dyn HttpTransport>, base: &str) -> Self {
        Self { transport, base: base.to_string() }
    }

    /// `Prefer: outlook.timezone` 헤더 — 항상 첨부 (§3.2 핵심 계약).
    pub fn prefer_timezone(tz: &TzName) -> (String, String) {
        (
            "Prefer".to_string(),
            format!("outlook.timezone=\"{}\"", tz.as_str()),
        )
    }

    async fn execute(&self, request: HttpRequest) -> ProviderResult<HttpResponse> {
        // transport 오류(네트워크 단절)는 여기서 삼키지 않는다 — §0.1 승격.
        self.transport.execute(request).await
    }

    /// GET 1회 → 상태별 분류. JSON 파싱 실패·value 배열 부재는
    /// [`ProviderError::InvalidRemoteData`] 승격 (§0.2/§0.3 — 레거시 빈
    /// 객체 관측의 반전).
    pub async fn fetch_page(
        &self,
        url: &str,
        token: &str,
        prefer_tz: Option<&TzName>,
    ) -> ProviderResult<PageOutcome> {
        let response = self.get_raw(url, token, prefer_tz).await?;
        if response.status == 410 {
            return Ok(PageOutcome::DeltaExpired(DeltaExpired));
        }
        if (200..300).contains(&response.status) {
            return parse_page(&response.body).map(PageOutcome::Page);
        }
        Ok(PageOutcome::Rejected(rejected(&response)))
    }

    /// 단일 객체 GET(`/me`, `/me/calendar` 등 value 래퍼 없는 응답).
    pub async fn fetch_object(
        &self,
        url: &str,
        token: &str,
        prefer_tz: Option<&TzName>,
    ) -> ProviderResult<Result<serde_json::Value, RejectedResponse>> {
        let response = self.get_raw(url, token, prefer_tz).await?;
        if !(200..300).contains(&response.status) {
            return Ok(Err(rejected(&response)));
        }
        let json: serde_json::Value = serde_json::from_slice(&response.body)
            .map_err(|_| ProviderError::InvalidRemoteData)?;
        Ok(Ok(json))
    }

    /// delta 스트림 순회 — 첫 페이지 획득 후 [`Self::walk_pages`].
    pub async fn walk_delta(
        &self,
        first_url: &str,
        token: &str,
        prefer_tz: &TzName,
    ) -> ProviderResult<DeltaStream> {
        let page = match self.fetch_page(first_url, token, Some(prefer_tz)).await? {
            PageOutcome::Page(page) => page,
            PageOutcome::DeltaExpired(e) => return Err(delta_expired_error(e)),
            PageOutcome::Rejected(rej) => return Err(rej.error),
        };
        self.walk_pages(page, token, prefer_tz).await
    }

    /// 이미 받은 첫 페이지부터 nextLink 순회 (§3.3-2).
    ///
    /// 가드([`MAX_PAGES`]) 도달 시 잘림 — deltaLink 없이 반환해 다음
    /// 동기화가 full sync가 되게 한다(모듈 doc 판정 기록).
    pub async fn walk_pages(
        &self,
        first: ParsedPage,
        token: &str,
        prefer_tz: &TzName,
    ) -> ProviderResult<DeltaStream> {
        let mut stream = DeltaStream {
            items: first.items,
            delta_link: first.delta_link,
        };
        let mut next = first.next_link;
        let mut pages = 1usize;
        while let Some(url) = next {
            if pages >= MAX_PAGES {
                stream.delta_link = None; // 잘림 — deltaLink 미발급.
                break;
            }
            pages += 1;
            match self.fetch_page(&url, token, Some(prefer_tz)).await? {
                PageOutcome::Page(page) => {
                    stream.items.extend(page.items);
                    next = page.next_link.clone();
                    if page.next_link.is_some() {
                        stream.delta_link = None; // 계속 이어지는 동안은 미확정.
                    } else {
                        stream.delta_link = page.delta_link;
                        break;
                    }
                }
                // 순회 도중 410은 증분 유효기간 만료 — 호출부 폴백 대상.
                PageOutcome::DeltaExpired(e) => return Err(delta_expired_error(e)),
                PageOutcome::Rejected(rej) => return Err(rej.error),
            }
        }
        Ok(stream)
    }

    /// 쓰기 1회 → 본문/204/거절 분류 (§3.4, §3.5).
    pub async fn write(
        &self,
        method: HttpMethod,
        url: &str,
        token: &str,
        body: Option<serde_json::Value>,
    ) -> ProviderResult<WriteOutcome> {
        let request = HttpRequest {
            method,
            url: url.to_string(),
            headers: vec![
                ("Authorization".to_string(), format!("Bearer {token}")),
                ("Content-Type".to_string(), "application/json".to_string()),
            ],
            body: body.map(|v| v.to_string().into_bytes()),
            timeout: None,
        };
        let response = self.execute(request).await?;
        if !(200..300).contains(&response.status) {
            return Ok(WriteOutcome::Rejected(rejected(&response)));
        }
        if response.body.is_empty() {
            // 204 No Content → null (§3.5 — 삭제 등).
            return Ok(WriteOutcome::NoContent);
        }
        let json: serde_json::Value = serde_json::from_slice(&response.body)
            .map_err(|_| ProviderError::InvalidRemoteData)?;
        Ok(WriteOutcome::Json(json))
    }

    async fn get_raw(
        &self,
        url: &str,
        token: &str,
        prefer_tz: Option<&TzName>,
    ) -> ProviderResult<HttpResponse> {
        let mut headers = vec![(
            String::from("Authorization"),
            format!("Bearer {token}"),
        )];
        if let Some(tz) = prefer_tz {
            headers.push(Self::prefer_timezone(tz));
        }
        let request = HttpRequest {
            method: HttpMethod::Get,
            url: url.to_string(),
            headers,
            body: None,
            timeout: None,
        };
        self.execute(request).await
    }

    // -- endpoint 작성 (§3.2, §3.4 라우팅) --------------------------------

    /// `/me` — 계정 email 확인 (§3.1).
    pub fn me_url(&self) -> String {
        format!("{}/me", self.base)
    }

    /// `/me/calendars?$select=…&$top=100` (§3.2).
    pub fn calendars_url(&self) -> String {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair(
                "$select",
                "id,name,color,hexColor,canEdit,isDefaultCalendar",
            )
            .append_pair("$top", &CALENDAR_TOP.to_string())
            .finish();
        format!("{}/me/calendars?{query}", self.base)
    }

    /// `/me/calendar` — 기본 캘린더 (§3.3-5 폴백용 단일 객체).
    pub fn default_calendar_url(&self) -> String {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair(
                "$select",
                "id,name,color,hexColor,canEdit,isDefaultCalendar",
            )
            .finish();
        format!("{}/me/calendar?{query}", self.base)
    }

    /// 특정 캘린더의 창 delta — `/me/calendars/{id}/calendarView/delta`
    /// (§3.3 [갭] delta 신규, 창 파라미터는 calendarView 규격(§3.2) 준용).
    pub fn calendar_delta_url(
        &self,
        calendar_id: &str,
        start: &str,
        end: &str,
    ) -> String {
        self.delta_query(format!("{}/me/calendars/{calendar_id}/calendarView/delta", self.base), start, end)
    }

    /// 기본 캘린더 폴백 delta (§3.3-5 — 목록 실패 시 `/me/calendarView`
    /// 폴백 관측의 delta 대응물).
    pub fn default_delta_url(&self, start: &str, end: &str) -> String {
        self.delta_query(format!("{}/me/calendar/calendarView/delta", self.base), start, end)
    }

    fn delta_query(&self, path: String, start: &str, end: &str) -> String {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("startDateTime", start)
            .append_pair("endDateTime", end)
            .append_pair("$top", &EVENT_PAGE_TOP.to_string())
            .append_pair("$select", EVENT_SELECT)
            .finish();
        format!("{path}?{query}")
    }

    /// 생성 라우팅 (§3.4 msWriteBase) — 하위 캘린더 지정 생성만
    /// `/me/calendars/{calId}/events`, 지정 없으면 `/me/events`.
    pub fn create_event_url(&self, calendar_id: Option<&str>) -> String {
        match calendar_id {
            Some(id) => format!("{}/me/calendars/{id}/events", self.base),
            None => format!("{}/me/events", self.base),
        }
    }

    /// 수정·삭제 — 이벤트 id는 메일함 전역 유일 → `/me/events/{id}`
    /// (§3.4 라우팅 관측, calId 불필요).
    pub fn event_url(&self, event_id: &str) -> String {
        format!("{}/me/events/{event_id}", self.base)
    }

    /// RSVP — `/me/events/{id}/accept|decline|tentativelyAccept` (§3.2).
    pub fn respond_url(&self, event_id: &str, action: &str) -> String {
        format!("{}/me/events/{event_id}/{action}", self.base)
    }

    /// 카테고리 팔레트 (§3.2 — `/me/outlook/masterCategories`).
    pub fn master_categories_url(&self) -> String {
        format!("{}/me/outlook/masterCategories", self.base)
    }
}

/// 응답 상태 → [`ProviderError`] 정규화 (§3.5, §0.3).
///
/// - 401 → `AuthenticationRequired`
/// - 403 → `PermissionDenied` (scope flavor 판별은 [`is_scope_denial`] —
///   호출부가 `ReconsentRequired`로 재분류한다)
/// - 429 → `RateLimited{retry_after}` ([PRD 요구] — 레거시엔 명시 429
///   처리가 없었다, §0.3)
/// - 5xx → `ProviderUnavailable` (서버 측 장애 — 판정 기록: 원격 데이터
///   오염(InvalidRemoteData)과 서버 장애는 다르다)
/// - 그 외 → `InvalidRemoteData`
pub fn normalize_status(status: u16, retry_after: Option<Duration>) -> ProviderError {
    match status {
        401 => ProviderError::AuthenticationRequired,
        403 => ProviderError::PermissionDenied,
        429 => ProviderError::RateLimited { retry_after },
        500..=599 => ProviderError::ProviderUnavailable,
        _ => ProviderError::InvalidRemoteData,
    }
}

/// Graph 오류 코드가 scope/동의 부족 계열인가 — 403을
/// [`ProviderError::PermissionDenied`] 대신 `ReconsentRequired`로
/// 재분류하는 근거 (계약 §3.1 관리자 미승인·§9.0.2 규약 일반화).
pub fn is_scope_denial(error_code: &str) -> bool {
    let code = error_code.to_ascii_lowercase();
    code.contains("accessdenied")
        || code.contains("authorization_requestdenied")
        || code.contains("invalidscope")
        || code.contains("consent")
        || code.contains("aadsts65001")
        || code.contains("aadsts50105")
}

fn rejected(response: &HttpResponse) -> RejectedResponse {
    let error_code = serde_json::from_slice::<serde_json::Value>(&response.body)
        .ok()
        .and_then(|v| v.get("error")?.get("code")?.as_str().map(str::to_string));
    RejectedResponse {
        status: response.status,
        error: normalize_status(response.status, response.retry_after()),
        error_code,
    }
}

/// 페이지 파싱 — JSON 실패·`value` 배열 부재는 승격이다 (§0.2/§0.3).
///
/// "빈 목록 = 성공" 금지의 페이지 버전: `{"value":[]}`은 정상 빈
/// 페이지지만, `value` 자체가 없는 응답은 스키마 위반이다.
pub fn parse_page(body: &[u8]) -> ProviderResult<ParsedPage> {
    let json: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| ProviderError::InvalidRemoteData)?;
    let items = json
        .get("value")
        .and_then(|v| v.as_array())
        .ok_or(ProviderError::InvalidRemoteData)?
        .clone();
    let annotation = |key: &str| {
        json.get(key)
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    Ok(ParsedPage {
        items,
        next_link: annotation("@odata.nextLink"),
        delta_link: annotation("@odata.deltaLink"),
    })
}

/// 410을 오류 흐름으로 전달하기 위한 내부 캐리어 — walk_delta 전용.
fn delta_expired_error(_: DeltaExpired) -> ProviderError {
    // walk_delta는 순회 도중 410을 상위로 전달할 수단이 필요하다.
    // ProviderError에는 410 전용 variant가 없으므로 walk 시에는
    // InvalidRemoteData로 정규화하고, deltaLink 시작 요청의 410만
    // PageOutcome::DeltaExpired로 구분된다(호출부 계약).
    ProviderError::InvalidRemoteData
}

#[cfg(test)]
mod tests {
    use super::*;
    use provider_api::ProviderError as PE;
    use std::sync::Mutex;

    /// 네트워크 없는 transport 이중 — URL·헤더 기록, 응답 큐 소진.
    struct MockTransport {
        queue: Mutex<std::collections::VecDeque<std::result::Result<HttpResponse, PE>>>,
        requests: Mutex<Vec<HttpRequest>>,
    }

    impl MockTransport {
        fn with(responses: Vec<std::result::Result<HttpResponse, PE>>) -> Arc<Self> {
            Arc::new(Self {
                queue: Mutex::new(responses.into()),
                requests: Mutex::new(Vec::new()),
            })
        }
        fn urls(&self) -> Vec<String> {
            self.requests.lock().unwrap().iter().map(|r| r.url.clone()).collect()
        }
    }

    impl HttpTransport for MockTransport {
        fn execute<'life0, 'async_trait>(
            &'life0 self,
            request: HttpRequest,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = ProviderResult<HttpResponse>> + Send + 'async_trait>,
        >
        where
            'life0: 'async_trait,
            Self: 'async_trait,
        {
            Box::pin(async move {
                self.requests.lock().unwrap().push(request);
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

    fn block_on<F: std::future::Future>(fut: F) -> F::Output {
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

    fn tz() -> TzName {
        TzName::new("Asia/Seoul").unwrap()
    }

    #[test]
    fn prefer_header_carries_quoted_timezone() {
        let (name, value) = GraphClient::prefer_timezone(&tz());
        assert_eq!(name, "Prefer");
        assert_eq!(value, "outlook.timezone=\"Asia/Seoul\"", "§3.2 핵심 계약");
    }

    #[test]
    fn fetch_page_attaches_auth_and_prefer_and_parses_links() {
        let mock = MockTransport::with(vec![ok_json(
            r#"{"value":[{"id":"e1"}],"@odata.nextLink":"https://graph.microsoft.com/v1.0/next","@odata.deltaLink":"https://graph.microsoft.com/v1.0/delta"}"#,
        )]);
        let client = GraphClient::with_base(mock.clone(), "https://graph.test");
        let outcome = block_on(client.fetch_page(
            "https://graph.test/me/calendars/cal-1/calendarView/delta",
            "tok-1",
            Some(&tz()),
        ))
        .expect("페이지");
        let requests = mock.requests.lock().unwrap();
        assert_eq!(requests[0].headers[0].0, "Authorization");
        assert_eq!(requests[0].headers[0].1, "Bearer tok-1");
        assert!(
            requests[0].headers.iter().any(|(k, v)| k == "Prefer" && v.contains("Asia/Seoul")),
            "Prefer 헤더 항상 첨부 (§3.2)"
        );
        match outcome {
            PageOutcome::Page(page) => {
                assert_eq!(page.items.len(), 1);
                assert_eq!(page.next_link.as_deref(), Some("https://graph.microsoft.com/v1.0/next"));
                assert_eq!(page.delta_link.as_deref(), Some("https://graph.microsoft.com/v1.0/delta"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn walk_delta_follows_next_links_and_stops_at_final() {
        let mock = MockTransport::with(vec![
            ok_json(r#"{"value":[{"id":"e1"}],"@odata.nextLink":"https://graph.test/page2"}"#),
            ok_json(r#"{"value":[{"id":"e2"},{"id":"e3"}],"@odata.deltaLink":"https://graph.test/delta-link"}"#),
        ]);
        let client = GraphClient::with_base(mock.clone(), "https://graph.test");
        let stream = block_on(client.walk_delta("https://graph.test/page1", "tok", &tz()))
            .expect("순회");
        assert_eq!(stream.items.iter().filter_map(|v| v["id"].as_str()).collect::<Vec<_>>(), ["e1", "e2", "e3"]);
        assert_eq!(stream.delta_link.as_deref(), Some("https://graph.test/delta-link"));
        let urls = mock.urls();
        assert_eq!(urls, ["https://graph.test/page1", "https://graph.test/page2"], "nextLink 순회 (§3.3-2)");
    }

    #[test]
    fn empty_value_array_is_a_legitimate_page_but_missing_value_is_not() {
        // 정상 빈 페이지 — "빈 목록 = 성공"이 허용되는 유일한 형태.
        let parsed = parse_page(br#"{"value":[]}"#).expect("빈 페이지");
        assert!(parsed.items.is_empty());

        // 스키마 위반 — value 부재·빈 본문·JSON 아님 → InvalidRemoteData
        // (§0.2/§0.3, 레거시 빈 객체 관측 반전).
        for body in [br#"{}"#.as_slice(), b"", b"not-json"] {
            let err = parse_page(body).unwrap_err();
            assert!(matches!(err, PE::InvalidRemoteData), "body={:?} err={err:?}", String::from_utf8_lossy(body));
        }
    }

    #[test]
    fn status_normalization_follows_promotion_contract() {
        use std::time::Duration;
        assert!(matches!(normalize_status(401, None), PE::AuthenticationRequired));
        assert!(matches!(normalize_status(403, None), PE::PermissionDenied));
        assert!(matches!(
            normalize_status(429, Some(Duration::from_secs(30))),
            PE::RateLimited { retry_after: Some(_) }
        ));
        assert!(matches!(normalize_status(503, None), PE::ProviderUnavailable));
        assert!(matches!(normalize_status(400, None), PE::InvalidRemoteData));
        assert!(is_scope_denial("Authorization_RequestDenied"), "관리자 미승인 계열 (§3.1)");
        assert!(is_scope_denial("ErrorAccessDenied"));
        assert!(!is_scope_denial("NotFound"));
    }

    #[test]
    fn rejected_response_carries_graph_error_code() {
        let mock = MockTransport::with(vec![Ok(HttpResponse {
            status: 403,
            headers: Vec::new(),
            body: br#"{"error":{"code":"Authorization_RequestDenied","message":"consent required"}}"#.to_vec(),
        })]);
        let client = GraphClient::with_base(mock, "https://graph.test");
        let outcome = block_on(client.fetch_page("https://graph.test/x", "tok", None)).expect("거절 분류");
        match outcome {
            PageOutcome::Rejected(rej) => {
                assert_eq!(rej.status, 403);
                assert_eq!(rej.error_code.as_deref(), Some("Authorization_RequestDenied"));
                assert!(matches!(rej.error, PE::PermissionDenied));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn write_distinguishes_json_no_content_and_rejection() {
        let mock = MockTransport::with(vec![
            ok_json(r#"{"id":"new-1","subject":"생성"}"#),
            Ok(HttpResponse { status: 204, headers: Vec::new(), body: Vec::new() }),
            Ok(HttpResponse { status: 404, headers: Vec::new(), body: br#"{"error":{"code":"ErrorItemNotFound"}}"#.to_vec() }),
        ]);
        let client = GraphClient::with_base(mock, "https://graph.test");

        let created = block_on(client.write(
            HttpMethod::Post,
            "https://graph.test/me/events",
            "tok",
            Some(serde_json::json!({"subject":"생성"})),
        ))
        .expect("생성");
        assert!(matches!(created, WriteOutcome::Json(v) if v["id"] == "new-1"));

        let deleted = block_on(client.write(
            HttpMethod::Delete,
            "https://graph.test/me/events/e1",
            "tok",
            None,
        ))
        .expect("삭제");
        assert!(matches!(deleted, WriteOutcome::NoContent), "204 → NoContent (§3.5)");

        let missing = block_on(client.write(
            HttpMethod::Delete,
            "https://graph.test/me/events/gone",
            "tok",
            None,
        ))
        .expect("거절 분류");
        assert!(matches!(missing, WriteOutcome::Rejected(rej) if rej.status == 404));
    }

    #[test]
    fn urls_follow_contract_routing() {
        let client = GraphClient::with_base(MockTransport::with(vec![]), "https://graph.test");
        // delta — 창 파라미터 + select + top (§3.2/§3.3).
        let delta = client.calendar_delta_url("cal-1", "2026-01-01T00:00:00+09:00", "2026-07-01T00:00:00+09:00");
        assert!(delta.starts_with("https://graph.test/me/calendars/cal-1/calendarView/delta?"));
        assert!(delta.contains("startDateTime=2026-01-01"), "창 시작");
        assert!(delta.contains("endDateTime=2026-07-01"), "창 끝");
        assert!(delta.contains(format!("%24top={EVENT_PAGE_TOP}").as_str()), "$top 인코딩 동치");
        // 기본 캘린더 폴백 (§3.3-5).
        assert!(client.default_delta_url("s", "e").contains("/me/calendar/calendarView/delta?"));
        // 쓰기 라우팅 (§3.4).
        assert_eq!(client.create_event_url(Some("cal-9")), "https://graph.test/me/calendars/cal-9/events");
        assert_eq!(client.create_event_url(None), "https://graph.test/me/events", "지정 없으면 기본");
        assert_eq!(client.event_url("e-1"), "https://graph.test/me/events/e-1", "수정·삭제는 id만 (§3.4)");
        assert_eq!(client.respond_url("e-1", "accept"), "https://graph.test/me/events/e-1/accept");
        assert!(client.master_categories_url().ends_with("/me/outlook/masterCategories"));
        assert!(client.me_url().ends_with("/me"));
        assert!(client.calendars_url().contains("/me/calendars?"));
    }
}
