//! ICS 구독 provider — v1 첫 contract provider (PRD §22, 계약 문서 §5).
//!
//! OAuth 없이 Event 정규화·시간대·반복·종일·읽기경로·캐싱 모델을 검증하는
//! 최소 provider다(PRD §22 "왜 ICS부터인가"). 읽기 전용이므로
//! [`EventReader`]만 구현한다(PRD §9 port 분리 — 쓰기 스텁 강제 없음).
//!
//! 동기화 행동 계약 (계약 문서 §5.3):
//! - 매 조회마다 전체 다운로드 → 파싱 → 창 필터. cursor는 항상 `None` —
//!   ICS에는 증분 토큰이 없으므로 다음 동기화도 창 전체다.
//! - revision/cursor 부재 → `Revision::Unversioned`(§0.5)가 기본이되,
//!   feed가 SEQUENCE를 제공하면 `Revision::Sequence(n)`으로 승격한다
//!   (레거시 미추출 대비 개선 — PRD §8.2의 개정 추상 활용).
//! - **삭제 감지**: 이전 동기화의 UID 집합 대비 소멸 UID를 tombstone 후보로
//!   리포트한다. 레거시는 삭제 개념이 없어 feed에서 사라진 일정이 화면에
//!   그대로 남았다 — 이 리포트로 application이 tombstone을 확정한다.
//! - **조건부 GET(신규)**: ETag/Last-Modified를 캐시해 If-None-Match/
//!   If-Modified-Since를 보내고 304면 캐시 본문을 재파싱한다. 계약 문서
//!   §5.2 관측(레거시 조건부 GET 없음 — 매번 전체 다운로드)의 PRD 요구
//!   해소이며, `delta_sync` capability는 cursor가 없어 `false`로 유지한다
//!   (캐싱과 증분은 다른 개념 — §5.6 표기 준수).
//!
//! 오류 계약 (§5.5): URL 스킴 위반·HTTP != 200·타임아웃은 구독 단위 실패로
//! 정규화한다. 네트워크 단절은 [`ProviderError::NetworkUnavailable`]로
//! 승격해 전체 실패로 만든다(§0.1 — "빈 목록 = 성공" 금지). 단, 파싱
//! 단계의 개별 라인·이벤트 오염은 스킵 + 통계로 degrade한다(§5.3과 같은
//! 방향) — 한 이벤트의 오염이 feed 전체를 죽여서도 안 되고, 전체 오염은
//! 통계로 관측되어야 하기 때문이다.

use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use domain::{
    AccountId, Calendar, CalendarColor, CalendarId, Event, ProviderKind, SourceRef, TimeRange,
    TzName,
};
use provider_api::{
    Account, EventReader, HttpTransport, HttpRequest, HttpMethod, ProviderCapabilities,
    ProviderDescriptor, ProviderError, ProviderResult, SyncPage, SyncRequest,
};

use crate::normalize::{
    collect_vevents, group_events, normalize_group, normalize_subscription_url,
};
use crate::parser::{parse_components, ParseStats};

/// ICS 요청 타임아웃 — 레거시 15초 관측값 (계약 문서 §5.2/§5.5).
pub const ICS_TIMEOUT: Duration = Duration::from_secs(15);
/// 레거시 UA (ics.js:63 관측값 유지).
pub const USER_AGENT: &str = "PlanCalendar/1.0";
/// 수용 콘텐츠 타입 — 일부 발행기가 text/plain으로 서빙한다 (§5.2 관측).
pub const ACCEPT: &str = "text/calendar, text/plain, */*";

/// 구독 정의 — URL 자체가 자격증명이다 (계약 문서 §5.1).
///
/// 저장소(PRD §17.1 `ics-subscriptions`)가 application 소유이고 이 타입은
/// 그 레코드의 provider 주입 형태다. account/calendar ID는 application이
/// 구독 시점에 발급해 고정한다 — provider가 재시작마다 ID를 새로 만들면
/// 저장된 이벤트와의 조인이 깨진다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcsSubscription {
    pub account_id: AccountId,
    pub calendar_id: CalendarId,
    pub name: String,
    /// 정규화된 URL (`webcal://` → `https://` 치환 완료).
    pub url: String,
    /// 구독 단위 로컬 색 (§5.1 — PALETTE 순환 할당은 application 몫).
    pub color: Option<CalendarColor>,
}

impl IcsSubscription {
    /// URL 스킴 검증·치환을 통과한 구독 생성. 위반 스킴은
    /// [`ProviderError::ProviderUnavailable`]로 거부한다(§5.1 — http(s)만
    /// 허용, 레거시 에러 동작 유지).
    pub fn new(
        account_id: AccountId,
        calendar_id: CalendarId,
        name: impl Into<String>,
        url: &str,
        color: Option<CalendarColor>,
    ) -> ProviderResult<Self> {
        Ok(Self {
            account_id,
            calendar_id,
            name: name.into(),
            url: normalize_subscription_url(url)?,
            color,
        })
    }
}

/// [`IcsProvider::sync_with_report`]의 확장 결과 — trait 계약([`SyncPage`])
/// 은 유지하고 tombstone 후보·파싱 통계를 덧붙인다.
///
/// 판정 기록: `SyncPage`는 provider-api 소유라 tombstone 필드를 넣을 수
/// 없다(이 crate 소유권 밖). tombstone 확정은 application의 몫이므로
/// application은 구체 타입 [`IcsProvider`]를 통해 이 메서드를 호출한다.
#[derive(Debug, Clone, PartialEq)]
pub struct SyncOutcome {
    pub page: SyncPage,
    /// 이전 동기화에는 있었으나 이번 feed에서 사라진 UID — tombstone 후보.
    /// 첫 동기화는 비교 기준이 없어 항상 비어 있다.
    pub removed_uids: Vec<String>,
    /// 파싱·정규화 통계 (조용한 스킵의 관측 장치 — §0.2 방어).
    pub stats: ParseStats,
}

/// 조건부 GET 캐시 (§5.2 [PRD 요구] 해소).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct FeedCache {
    etag: Option<String>,
    last_modified: Option<String>,
    body: Vec<u8>,
}

/// 단일 ICS 구독의 읽기 provider.
pub struct IcsProvider {
    sub: IcsSubscription,
    /// 존 표기가 없는 DT·종일 이벤트의 창 판정 해석 존. 레거시 "TZID 무시·
    /// 로컬 해석"(§5.4)의 신구조 대응물로, application이 기기/사용자 존을
    /// 주입한다. TZID가 있는 값은 이 존과 무관하게 원본 존으로 해석된다.
    display_tz: TzName,
    transport: Arc<dyn HttpTransport>,
    cache: Mutex<Option<FeedCache>>,
    /// 이전 동기화 UID 스냅샷 — tombstone 후보 산출 기준.
    seen_uids: Mutex<Option<HashSet<String>>>,
}

impl IcsProvider {
    pub fn new(
        sub: IcsSubscription,
        display_tz: TzName,
        transport: Arc<dyn HttpTransport>,
    ) -> Self {
        Self {
            sub,
            display_tz,
            transport,
            cache: Mutex::new(None),
            seen_uids: Mutex::new(None),
        }
    }

    /// 동기화 본체 — fetch(+조건부 GET) → 파싱 → 정규화 → 창 필터 →
    /// tombstone 후보 산출.
    ///
    /// 판정 기록 2건:
    /// - **요청 계정 불일치는 오류다.** 빈 결과로 응답하면 "빈 목록 = 성공"
    ///   오판(§0.2 사고 재현)이 되므로 [`ProviderError::ProviderUnavailable`]
    ///   을 올린다.
    /// - **빈/역전 창은 빈 페이지다.** 창은 원격 데이터가 아니라 로컬 입력이므로
    ///   §0.1·§0.2 승격 대상이 아니다 — fetch 없이 빈 페이지로 응답한다.
    pub async fn sync_with_report(&self, request: SyncRequest) -> ProviderResult<SyncOutcome> {
        if request.account_id != self.sub.account_id {
            return Err(ProviderError::ProviderUnavailable);
        }
        let window = match TimeRange::new(request.time_min, request.time_max) {
            Ok(w) => w,
            Err(_) => {
                return Ok(SyncOutcome {
                    page: SyncPage { events: Vec::new(), next_cursor: None },
                    removed_uids: Vec::new(),
                    stats: ParseStats::default(),
                })
            }
        };

        let body = self.fetch().await?;

        let mut stats = ParseStats::default();
        let text = String::from_utf8_lossy(&body);
        let roots = parse_components(&text, &mut stats);
        let mut comps = Vec::new();
        collect_vevents(&roots, &mut comps);
        let events: Vec<_> = comps
            .iter()
            .filter_map(|c| crate::normalize::parse_vevent(c, &self.display_tz, &mut stats))
            .collect();
        let groups = group_events(events, &mut stats);

        let mut normalized: Vec<Event> = groups
            .iter()
            .filter_map(|g| {
                normalize_group(g, request.account_id, self.sub.calendar_id, &self.display_tz, &mut stats)
            })
            // 창 필터 — 반복은 규칙 전개로 판정(§10.4, 창 경계 가로지름 포함).
            .filter(|e| e.overlaps_range(&window, &self.display_tz))
            .collect();
        normalized.sort_by_key(|e| e.sort_key(&self.display_tz));

        // tombstone 후보 — 창 필터 후 집합 기준 (창을 바꾸면 소멸 판정도
        // 창을 따른다 — windowing 정책은 application이 일관되게 유지한다).
        let uids_now: HashSet<String> = normalized
            .iter()
            .filter_map(|e| e.source.remote_id.clone())
            .collect();
        let mut seen = self.seen_uids.lock().expect("seen_uids 락");
        let removed_uids = match seen.as_ref() {
            Some(prev) => prev.difference(&uids_now).cloned().collect(),
            None => Vec::new(),
        };
        *seen = Some(uids_now);

        Ok(SyncOutcome {
            page: SyncPage { events: normalized, next_cursor: None },
            removed_uids,
            stats,
        })
    }

    /// 조건부 GET 본문 획득. 304면 캐시 본문을 돌려준다.
    async fn fetch(&self) -> ProviderResult<Vec<u8>> {
        let cached = self.cache.lock().expect("cache 락").clone();
        let mut headers = vec![
            (String::from("User-Agent"), String::from(USER_AGENT)),
            (String::from("Accept"), String::from(ACCEPT)),
        ];
        if let Some(etag) = cached.as_ref().and_then(|c| c.etag.as_ref()) {
            headers.push((String::from("If-None-Match"), etag.clone()));
        }
        if let Some(lm) = cached.as_ref().and_then(|c| c.last_modified.as_ref()) {
            headers.push((String::from("If-Modified-Since"), lm.clone()));
        }
        let request = HttpRequest {
            method: HttpMethod::Get,
            url: self.sub.url.clone(),
            headers,
            body: None,
            timeout: Some(ICS_TIMEOUT),
        };
        let response = self.transport.execute(request).await?;

        match response.status {
            200 => {
                // 조건부 재검증 성공(304 아닌 200)이면 캐시를 교체한다.
                let find_header = |name: &str| {
                    response
                        .headers
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(name))
                        .map(|(_, v)| v.clone())
                        .filter(|v| !v.trim().is_empty())
                };
                let entry = FeedCache {
                    etag: find_header("ETag"),
                    last_modified: find_header("Last-Modified"),
                    body: response.body.clone(),
                };
                *self.cache.lock().expect("cache 락") = Some(entry);
                Ok(response.body)
            }
            304 => cached
                .map(|c| c.body)
                .filter(|b| !b.is_empty())
                .ok_or(ProviderError::InvalidRemoteData),
            // URL 자체가 자격증명(§5.1) — 401/403은 자격 문제로 정규화한다.
            401 | 403 => Err(ProviderError::AuthenticationRequired),
            429 => Err(ProviderError::RateLimited { retry_after: response.retry_after() }),
            _ => Err(ProviderError::InvalidRemoteData),
        }
    }
}

impl EventReader for IcsProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor {
            provider: ProviderKind::Ics,
            display_name: self.sub.name.clone(),
        }
    }

    fn capabilities(&self) -> ProviderCapabilities {
        // 계약 문서 §5.6 — read만 true. delta_sync는 cursor 부재로 false
        // (조건부 GET은 캐싱이지 증분이 아니다 — 표기 준수 판정).
        ProviderCapabilities::read_only()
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
                account_id: self.sub.account_id,
                provider: ProviderKind::Ics,
                title: self.sub.name.clone(),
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
            if account != self.sub.account_id {
                // 미연결 계정 조회 — 오류가 아니라 "그런 계정 없음"의 빈 목록.
                // 자기 계정의 실패가 아니므로 §0.2 승격 대상이 아니다.
                return Ok(Vec::new());
            }
            Ok(vec![Calendar {
                id: self.sub.calendar_id,
                source: SourceRef::new(ProviderKind::Ics, self.sub.account_id, None),
                title: self.sub.name.clone(),
                color: self.sub.color.clone().unwrap_or_else(CalendarColor::default_palette),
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

// ---------------------------------------------------------------------------
// 테스트 — mock transport로 sync 계약 전수 (네트워크 금지, PRD §19.2)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use domain::CalendarId;
    use provider_api::{HttpResponse, ProviderError as PE};

    const SYNTHETIC: &str = include_str!("../../../docs/phase0/fixtures/synthetic-edge-cases.ics");

    /// 네트워크 없는 transport 이중 — 응답 큐를 소진하고 요청을 기록한다.
    struct MockTransport {
        queue: Mutex<std::collections::VecDeque<std::result::Result<HttpResponse, PE>>>,
        seen: Mutex<Vec<HttpRequest>>,
    }

    impl MockTransport {
        fn with(responses: Vec<std::result::Result<HttpResponse, PE>>) -> Self {
            Self {
                queue: Mutex::new(responses.into()),
                seen: Mutex::new(Vec::new()),
            }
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

    fn response(status: u16, body: &str) -> HttpResponse {
        HttpResponse { status, headers: Vec::new(), body: body.as_bytes().to_vec() }
    }

    fn fixture_response(body: &str) -> HttpResponse {
        HttpResponse {
            status: 200,
            headers: vec![("ETag".to_string(), "\"synthetic-v1\"".to_string())],
            body: body.as_bytes().to_vec(),
        }
    }

    /// (provider, mock) 쌍 — 요청 기록 단언을 위해 mock을 함께 돌려준다.
    fn provider_and_mock(
        responses: Vec<std::result::Result<HttpResponse, PE>>,
    ) -> (IcsProvider, Arc<MockTransport>) {
        let mock = Arc::new(MockTransport::with(responses));
        let sub = IcsSubscription::new(
            AccountId::generate(),
            CalendarId::generate(),
            "미국 공휴일",
            "webcal://example.com/holidays.ics",
            None,
        )
        .expect("URL 정규화");
        let provider =
            IcsProvider::new(sub, TzName::new("Asia/Seoul").unwrap(), mock.clone());
        (provider, mock)
    }

    fn provider_with(responses: Vec<std::result::Result<HttpResponse, PE>>) -> IcsProvider {
        provider_and_mock(responses).0
    }

    fn window_request(account: AccountId) -> SyncRequest {
        let tz = TzName::new("Asia/Seoul").unwrap();
        let start = tz.resolve_wall_clock(
            chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap(),
        );
        let end = tz.resolve_wall_clock(
            chrono::NaiveDate::from_ymd_opt(2028, 1, 1).unwrap().and_hms_opt(0, 0, 0).unwrap(),
        );
        SyncRequest { account_id: account, time_min: start, time_max: end, cursor: None, trim_window: false }
    }

    /// 토큰 없는 최소 블로커 — 테스트 퓨처는 실 IO가 없어 Pending 없이
    /// 완료된다(mock transport·순수 파싱만 사용). 뼈대 dev-dep 고정
    /// (tokio 없음, 의존 추가 금지)을 준수하기 위한 판단이다.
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

    #[test]
    fn sync_returns_normalized_events_within_window() {
        block_on(async {
            let provider = provider_with(vec![Ok(fixture_response(SYNTHETIC))]);
            let account = provider.sub.account_id;
            let outcome =
                provider.sync_with_report(window_request(account)).await.expect("동기화");

        // 마스터 8건 (e1..e8) — e4 예외는 독립 이벤트가 아니라 override다.
        assert_eq!(outcome.page.events.len(), 8);
        assert_eq!(outcome.page.next_cursor, None, "ICS는 cursor 없음 (§5.3)");
        assert!(outcome.removed_uids.is_empty(), "첫 동기화엔 tombstone 없음");
        assert_eq!(outcome.stats.vevents_seen, 9, "마스터 8 + 예외 1");
        // 읽기 전용 capability 계약 (§5.6).
        let caps = provider.capabilities();
        assert!(caps.read);
        assert!(!caps.create && !caps.update && !caps.delete);
        assert!(!caps.delta_sync, "조건부 GET은 delta가 아니다 (§5.6)");
        // 반복 이벤트의 규칙이 정본으로 옮겨졌는지 (§8.3).
        let weekly = outcome
            .page
            .events
            .iter()
            .find(|e| e.source.remote_id.as_deref() == Some("syn-e3-weekly-exdate@example.com"))
            .expect("e3");
        let rule = weekly.recurrence.as_ref().expect("규칙");
        assert_eq!(rule.exdates.len(), 2);
        })
    }

    #[test]
    fn disappeared_uid_is_reported_as_tombstone_candidate() {
        block_on(async {
            let provider = provider_with(vec![
                Ok(fixture_response(SYNTHETIC)),
                Ok(fixture_response(
                    &SYNTHETIC.replace("syn-e6-floating@example.com", "gone@example.com"),
                )),
            ]);
            let account = provider.sub.account_id;
            provider.sync_with_report(window_request(account)).await.expect("첫 동기화");
            let second = provider.sync_with_report(window_request(account)).await.expect("두번째");
            assert_eq!(
                second.removed_uids,
                vec!["syn-e6-floating@example.com".to_string()],
                "소멸 UID → tombstone 후보 리포트"
            );
        })
    }

    #[test]
    fn conditional_get_sends_validators_and_uses_304_cache() {
        block_on(async {
        let (provider, mock) = provider_and_mock(vec![
            Ok(fixture_response(SYNTHETIC)),
            // 304 — 본문 없음. 캐시 본문으로 재파싱해야 한다.
            Ok(HttpResponse { status: 304, headers: Vec::new(), body: Vec::new() }),
        ]);
        let account = provider.sub.account_id;
        let first = provider.sync_with_report(window_request(account)).await.expect("첫 동기화");
        let second = provider.sync_with_report(window_request(account)).await.expect("재검증");

        let reqs = mock.requests();
        assert_eq!(reqs.len(), 2);
        let validators = &reqs[1].headers;
        assert!(
            validators.iter().any(|(k, v)| k == "If-None-Match" && v == "\"synthetic-v1\""),
            "ETag 재검증 헤더: {validators:?}"
        );
        assert_eq!(second.page.events.len(), first.page.events.len(), "304 → 캐시 본문 재파싱");
        })
    }

    #[test]
    fn error_statuses_are_normalized_per_contract() {
        block_on(async {
        // 401 — URL 자격증명 거부 (§5.1/§0.3).
        let p = provider_with(vec![Ok(response(401, ""))]);
        let e = p.sync_with_report(window_request(p.sub.account_id)).await.unwrap_err();
        assert!(matches!(e, PE::AuthenticationRequired));

        // 429 — Retry-After 파싱 (§0.3).
        let p = provider_with(vec![Ok(HttpResponse {
            status: 429,
            headers: vec![("Retry-After".to_string(), "30".to_string())],
            body: Vec::new(),
        })]);
        let e = p.sync_with_report(window_request(p.sub.account_id)).await.unwrap_err();
        assert!(matches!(e, PE::RateLimited { retry_after: Some(_) }));

        // 500 — 원격 데이터 부정합 (§5.5 HTTP != 200).
        let p = provider_with(vec![Ok(response(500, ""))]);
        let e = p.sync_with_report(window_request(p.sub.account_id)).await.unwrap_err();
        assert!(matches!(e, PE::InvalidRemoteData));

        // 네트워크 단절 — 승격 (§0.1: 빈 목록으로 삼키지 않는다).
        let p = provider_with(vec![Err(PE::NetworkUnavailable)]);
        let e = p.sync_with_report(window_request(p.sub.account_id)).await.unwrap_err();
        assert!(matches!(e, PE::NetworkUnavailable));
        })
    }

    #[test]
    fn foreign_account_and_bad_window_are_rejected_without_fetch() {
        block_on(async {
        // 미연결 계정 — 오류 (빈 목록 = 성공 방지, §0.2).
        let (p, mock) = provider_and_mock(vec![]);
        let e = p.sync_with_report(window_request(AccountId::generate())).await.unwrap_err();
        assert!(matches!(e, PE::ProviderUnavailable));
        assert!(mock.requests().is_empty(), "fetch 없이 거부");

        // 역전 창 — 로컬 입력 오류, fetch 없이 빈 페이지.
        let (p, mock) = provider_and_mock(vec![]);
        let tz = TzName::new("Asia/Seoul").unwrap();
        let now = tz.resolve_wall_clock(
            chrono::NaiveDate::from_ymd_opt(2026, 9, 8).unwrap().and_hms_opt(0, 0, 0).unwrap(),
        );
        let req = SyncRequest {
            account_id: p.sub.account_id,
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
    fn accounts_and_calendars_describe_single_subscription() {
        block_on(async {
            let p = provider_with(vec![]);
            let accounts = p.accounts().await.expect("계정");
            assert_eq!(accounts.len(), 1);
            assert_eq!(accounts[0].provider, ProviderKind::Ics);

            let calendars = p.calendars(p.sub.account_id).await.expect("캘린더");
            assert_eq!(calendars.len(), 1);
            assert_eq!(calendars[0].id, p.sub.calendar_id);
            assert_eq!(calendars[0].title, "미국 공휴일");
            assert!(calendars[0].visible);

            // 미연결 계정 조회 — 빈 목록.
            let others = p.calendars(AccountId::generate()).await.expect("빈 목록");
            assert!(others.is_empty());
        })
    }

    #[test]
    fn descriptor_carries_provider_kind_and_name() {
        block_on(async {
            let p = provider_with(vec![]);
            let d = p.descriptor();
            assert_eq!(d.provider, ProviderKind::Ics);
            assert_eq!(d.display_name, "미국 공휴일");
        })
    }
}
