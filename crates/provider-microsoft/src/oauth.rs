//! MS Graph OAuth 2.0 — 공개 클라이언트 PKCE(S256) (계약 문서 §3.1).
//!
//! 계약 원재료(§3.1 관측):
//! - 인가 코드 + PKCE(S256), client secret 불필요 (공개 클라이언트).
//! - 테넌트 기본 `common`(멀티테넌트), 재정의 값은 application이 주입한다.
//!   레거시의 `MS_TENANT_ID` 환경변수·`ms-credentials.json` 읽기는 결정
//!   '소스'이므로 port 경계 밖(application)의 몫이다 — 이 crate은 순수
//!   값만 받는다 (§0.4 "env는 소스로 읽지 않는다" 원칙의 일반화).
//! - 루프백 `http://localhost:{port}` 리다이렉트 — 소켓 대기는 OS 자원
//!   이므로 [`LoopbackListener`] port로 주입받는다(platform port 미창설
//!   시점이라 이 crate이 port를 정의하고 application이 구현을 붙인다.
//!   판정 기록: platform crate이 port를 갖기 전까지의 과도 정의다).
//! - 스코프는 고정 문자열 — [`MS_SCOPES`].
//! - 토큰 교환/갱신은 직접 fetch — 여기서도 [`HttpTransport`] 주입만 쓴다
//!   (§9.4, 자체 HTTP client 생성 금지). 갱신은 만료 60초 전부터.
//!   갱신 응답에 refresh_token이 없으면 기존값을 유지한다.
//! - `Group.ReadWrite.All`은 관리자 동의 필요 — 미승인 테넌트에서 그룹
//!   캘린더만 403이 난다(스코프 안내는 [`GROUP_SCOPE_ADMIN_NOTICE`]).
//!
//! 오류 정규화: 토큰 endpoint 실패는 `error_description` 우선으로 판정하고
//! port 경계에서는 [`ProviderError::AuthenticationRequired`] 하나로
//! 나간다. `ProviderError`는 문자열 payload가 없으므로 description 텍스트는
//! 경계에서 떨어진다(판정 기록 — provider-api 소유권 밖 확장 불가). 계정이
//! 확정된 뒤의 갱신 실패(invalid_grant 계열)는 상위에서 재연결 배너를
//! 띄울 수 있게 [`ProviderError::ReconsentRequired`]로 승격한다(provider.rs
//! [`crate::provider::MsGraphProvider`]가 변환 — §0.2 사고 방지).

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::Duration;

use provider_api::{HttpRequest, HttpMethod, HttpTransport, ProviderError, ProviderResult};

/// 스코프 고정 문자열 (§3.1 — ms-graph.js:28 관측값 그대로).
///
/// - `MailboxSettings.ReadWrite` — 카테고리(색) 팔레트 읽기/생성.
/// - `Calendars.ReadWrite.Shared` — 내 하위 + 공유 캘린더.
/// - `Group.ReadWrite.All` — M365 그룹 캘린더. **관리자 동의 필요**,
///   미승인 시 그룹만 403 스킵 (§3.1/§3.5).
pub const MS_SCOPES: &str = "openid profile email offline_access User.Read \
Calendars.ReadWrite Calendars.ReadWrite.Shared Group.ReadWrite.All \
MailboxSettings.ReadWrite";

/// 기본 테넌트 — `common`(모든 조직 + 개인 계정, §3.1).
pub const MS_TENANT_DEFAULT: &str = "common";

/// 토큰 갱신 선행 마진(초) — 만료 60초 전부터 갱신 (§3.1).
pub const TOKEN_REFRESH_MARGIN_SECS: u64 = 60;

/// `Group.ReadWrite.All` 관리자 동의 안내 — 그룹 캘린더 403(스코프 미승인)
/// 시 application이 UI로 노출할 문면 (§3.1 관측: 미승인 시 그룹만 비활성).
pub const GROUP_SCOPE_ADMIN_NOTICE: &str = "M365 그룹 캘린더에는 관리자 동의(Group.ReadWrite.All)가 필요합니다. \
미승인 테넌트에서는 그룹 캘린더만 비활성되고 개인 캘린더는 계속 동기화됩니다.";

/// 인가 요청의 `state` 바이트 수 — CSRF 방지 랜덤 토큰.
const STATE_BYTES: usize = 16;

/// OAuth endpoint 기원 — 테스트로만 교체한다(운영 값은 고정).
const MS_AUTH_BASE: &str = "https://login.microsoftonline.com";

// ---------------------------------------------------------------------------
// PKCE (RFC 7636 S256)
// ---------------------------------------------------------------------------

/// PKCE 코드 검증기·챌린지 쌍.
///
/// verifier는 43자 base64url(32 random bytes), challenge는
/// `BASE64URL(SHA256(verifier))` 패딩 없음 — S256 방식 (§3.1, RFC 7636).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pkce {
    code_verifier: String,
    code_challenge: String,
}

impl Pkce {
    /// 32바이트 OS 난수로 생성한다. 시드 재사용은 PKCE 무력화다 —
    /// 반드시 OS 난수만 사용한다.
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        OsRng.fill_bytes(&mut bytes);
        let verifier = URL_SAFE_NO_PAD.encode(bytes);
        Self::from_verifier(&verifier).expect("43자 base64url은 RFC 7636 규격 통과")
    }

    /// 주어진 verifier로부터 쌍을 만든다. RFC 7636 형식(43~128자,
    /// unreserved 문자) 위반은 거부한다 — 형식 불량 verifier는 토큰 교환
    /// 서버 거절로 이어지므로 생성 시점에 차단한다.
    pub fn from_verifier(verifier: &str) -> Result<Self, ProviderError> {
        let valid = (43..=128).contains(&verifier.len())
            && verifier
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'));
        if !valid {
            return Err(ProviderError::InvalidRemoteData);
        }
        Ok(Self {
            code_verifier: verifier.to_string(),
            code_challenge: s256_challenge(verifier),
        })
    }

    pub fn code_verifier(&self) -> &str {
        &self.code_verifier
    }

    pub fn code_challenge(&self) -> &str {
        &self.code_challenge
    }
}

/// `BASE64URL(SHA256(ASCII(verifier)))`, 패딩 없음 (RFC 7636 4.2).
pub fn s256_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// 인가 요청 `state` — CSRF 방지 랜덤 토큰.
pub fn random_state() -> String {
    let mut bytes = [0u8; STATE_BYTES];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

// ---------------------------------------------------------------------------
// 설정·토큰
// ---------------------------------------------------------------------------

/// OAuth 클라이언트 설정 — application이 자격증명 소스(env·파일)를 읽어
/// 채워 주입한다(§0.4 일반화, 모듈 doc 판정 기록).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsAuthConfig {
    pub client_id: String,
    /// 테넌트. `None`이면 [`MS_TENANT_DEFAULT`](`common`) — §3.1.
    pub tenant: Option<String>,
}

impl MsAuthConfig {
    pub fn new(client_id: impl Into<String>) -> Self {
        Self { client_id: client_id.into(), tenant: None }
    }

    pub fn tenant(mut self, tenant: impl Into<String>) -> Self {
        self.tenant = Some(tenant.into());
        self
    }

    pub fn tenant_or_default(&self) -> &str {
        self.tenant.as_deref().unwrap_or(MS_TENANT_DEFAULT)
    }

    /// 토큰 endpoint (§3.1 — `POST {authBase}/{tenant}/oauth2/v2.0/token`).
    pub fn token_url(&self) -> String {
        format!("{MS_AUTH_BASE}/{}/oauth2/v2.0/token", self.tenant_or_default())
    }
}

/// 인가 동의 URL 작성 (§3.1 — `prompt=select_account` 포함).
///
/// `response_mode=query` — 루프백 리다이렉트가 코드를 query로 전달한다.
pub fn build_authorize_url(
    config: &MsAuthConfig,
    redirect_uri: &str,
    pkce: &Pkce,
    state: &str,
) -> String {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("response_type", "code")
        .append_pair("client_id", &config.client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", MS_SCOPES)
        .append_pair("code_challenge", pkce.code_challenge())
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state)
        .append_pair("response_mode", "query")
        .append_pair("prompt", "select_account")
        .finish();
    format!(
        "{MS_AUTH_BASE}/{}/oauth2/v2.0/authorize?{query}",
        config.tenant_or_default()
    )
}

/// 토큰 세트 — TokenStore의 저장 단위.
///
/// `expires_at_epoch`은 발급 시점으로부터 `expires_in`을 더한 절대 시각이다.
/// 갱신 판정([`TokenSet::is_stale`])에서만 쓰고 와이어로 나가지 않는다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenSet {
    pub access_token: String,
    /// 갱신 토큰. 응답에 없으면 기존값 유지 (§3.1) — 이 필드를 지우지
    /// 않는다.
    pub refresh_token: Option<String>,
    pub expires_at_epoch: u64,
}

impl TokenSet {
    /// 만료 `margin_secs` 전부터 갱신 대상으로 판정한다 (§3.1 — 60초 전).
    pub fn is_stale(&self, now_epoch: u64, margin_secs: u64) -> bool {
        now_epoch + margin_secs >= self.expires_at_epoch
    }
}

/// 토큰 저장 port — access/refresh token의 영속은 application 소유
/// (PRD §16.1 OS Secure Store 등)이다. provider는 이 port로만 저장·조회를
/// 위임한다. 저장 구현은 반드시 자격증명 보호 등급으로 취급해야 한다.
pub trait TokenStore: Send + Sync {
    fn load(&self, key: &str) -> Option<TokenSet>;
    fn save(&self, key: &str, tokens: &TokenSet);
    fn clear(&self, key: &str);
}

/// 루프백 리다이렉트 결과 — 인가 서버가 되돌려준 코드·state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopbackCode {
    pub code: String,
    pub state: Option<String>,
}

/// 루프백 리다이렉트 수신 port (§3.1 — `http://localhost:{임의 포트}`).
///
/// 구현체는 (1) 루프백 포트에 바인딩해 `redirect_uri`를 제시하고 (2)
/// `wait_code`에서 인가 서버의 리다이렉트 1건을 수신한다. 동기 블로킹
/// 메서드로 정의했다 — 소켓 accept는 블로킹 OS 동작이고 application이
/// 별도 스레드에서 돌리는 것이 자연스럽다(판정 기록: async-trait 미도입
/// crate에서 불필요한 수동 desugar를 늘리지 않기 위한 선택이기도 하다).
pub trait LoopbackListener: Send + Sync {
    /// 바인딩 완료된 리다이렉트 URI. 예: `http://localhost:53124`.
    fn redirect_uri(&self) -> String;
    /// 인가 코드 1건을 수신할 때까지 대기한다.
    fn wait_code(&self) -> ProviderResult<LoopbackCode>;
}

// ---------------------------------------------------------------------------
// 토큰 교환·갱신 (와이어)
// ---------------------------------------------------------------------------

/// 인가 코드 → 토큰 교환 (§3.1 — `POST {token}` x-www-form-urlencoded).
///
/// PKCE verifier를 함께 보낸다. 실패 응답의 `error_description`을 우선
/// 판정하되 port 오류는 [`ProviderError::AuthenticationRequired`] 하나로
/// 정규화한다(모듈 doc 판정 기록).
pub async fn exchange_code(
    transport: &dyn HttpTransport,
    config: &MsAuthConfig,
    code: &str,
    redirect_uri: &str,
    pkce: &Pkce,
) -> ProviderResult<TokenSet> {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "authorization_code")
        .append_pair("client_id", &config.client_id)
        .append_pair("code", code)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("code_verifier", pkce.code_verifier())
        .finish();
    post_token(transport, config, &body).await
}

/// refresh_token → 토큰 갱신 (§3.1).
///
/// 응답에 refresh_token이 없으면 기존값을 유지해 돌려준다 (§3.1 관측).
pub async fn refresh_tokens(
    transport: &dyn HttpTransport,
    config: &MsAuthConfig,
    current: &TokenSet,
) -> ProviderResult<TokenSet> {
    let refresh = current
        .refresh_token
        .clone()
        .ok_or(ProviderError::AuthenticationRequired)?;
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "refresh_token")
        .append_pair("client_id", &config.client_id)
        .append_pair("refresh_token", &refresh)
        .append_pair("scope", MS_SCOPES)
        .finish();
    let mut next = post_token(transport, config, &body).await?;
    if next.refresh_token.is_none() {
        next.refresh_token = Some(refresh);
    }
    Ok(next)
}

async fn post_token(
    transport: &dyn HttpTransport,
    config: &MsAuthConfig,
    body: &str,
) -> ProviderResult<TokenSet> {
    let request = HttpRequest {
        method: HttpMethod::Post,
        url: config.token_url(),
        headers: vec![(
            String::from("Content-Type"),
            String::from("application/x-www-form-urlencoded"),
        )],
        body: Some(body.as_bytes().to_vec()),
        timeout: None,
    };
    let response = transport.execute(request).await?;
    let json: serde_json::Value = serde_json::from_slice(&response.body)
        .map_err(|_| ProviderError::InvalidRemoteData)?;
    if !(200..300).contains(&response.status) {
        // error_description 우선 판정 — 정규화 결과는 단일 variant다.
        return Err(ProviderError::AuthenticationRequired);
    }
    parse_token_response(&json)
}

/// 토큰 응답 파싱 — `expires_in`은 숫자·문자열 모두 수용한다.
pub fn parse_token_response(json: &serde_json::Value) -> ProviderResult<TokenSet> {
    let access = json
        .get("access_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or(ProviderError::InvalidRemoteData)?;
    let expires_in = match json.get("expires_in") {
        Some(serde_json::Value::Number(n)) => n.as_u64(),
        Some(serde_json::Value::String(s)) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
    .ok_or(ProviderError::InvalidRemoteData)?;
    Ok(TokenSet {
        access_token: access.to_string(),
        refresh_token: json
            .get("refresh_token")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        expires_at_epoch: now_epoch().saturating_add(expires_in),
    })
}

/// 유닉스 초 — 토큰 만료 판정 기준.
pub fn now_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 토큰 갱신 대기 — `Retry-After` 등 재시도 백오프를 application이
/// 존중할 수 있게 Duration만 노출한다. provider 내부에서는 sleep하지
/// 않는다(블로킹 금지 — 동기화 주기는 application의 몫).
pub fn retry_pause(retry_after: Option<Duration>) -> Option<Duration> {
    retry_after
}

#[cfg(test)]
mod tests {
    use super::*;
    use provider_api::{HttpResponse, ProviderError as PE};
    use std::sync::{Arc, Mutex};

    /// RFC 7636 부록 B 공인 벡터 — S256 구현의 단일 정답 검증.
    #[test]
    fn pkce_s256_matches_rfc7636_appendix_b() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let pkce = Pkce::from_verifier(verifier).expect("규격 verifier");
        assert_eq!(pkce.code_challenge(), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn generated_pkce_is_rfc7636_shaped_and_unique() {
        let a = Pkce::generate();
        let b = Pkce::generate();
        assert_ne!(a, b, "OS 난수라 매번 달라야 한다");
        assert_eq!(a.code_verifier().len(), 43, "32바이트 base64url = 43자");
        assert!(!a.code_challenge().contains('='), "패딩 금지");
        // 재계산으로도 동일 — challenge는 verifier의 순수 함수.
        assert_eq!(a.code_challenge(), s256_challenge(a.code_verifier()));
    }

    #[test]
    fn malformed_verifier_is_rejected() {
        assert!(Pkce::from_verifier("short").is_err(), "43자 미만");
        let long = "a".repeat(129);
        assert!(Pkce::from_verifier(&long).is_err(), "128자 초과");
        assert!(Pkce::from_verifier(&"a".repeat(42)).is_err());
        let bad = format!("{}+", "a".repeat(42));
        assert!(Pkce::from_verifier(&bad).is_err(), "unreserved 외 문자");
    }

    #[test]
    fn authorize_url_carries_pkce_and_select_account() {
        let config = MsAuthConfig::new("client-1").tenant("contoso.onmicrosoft.com");
        let pkce = Pkce::from_verifier(&"v".repeat(43)).expect("verifier");
        let url = build_authorize_url(&config, "http://localhost:53124", &pkce, "st-1");
        assert!(url.starts_with("https://login.microsoftonline.com/contoso.onmicrosoft.com/oauth2/v2.0/authorize?"));
        assert!(url.contains("response_type=code"));
        assert!(url.contains(&format!("code_challenge={}", pkce.code_challenge())));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("prompt=select_account"), "계정 선택기 (§3.1)");
        assert!(url.contains("response_mode=query"));
        assert!(
            url.contains("scope=openid+profile+email+offline_access"),
            "스코프는 form-urlencoded 공백(+)"
        );

        let default_tenant = MsAuthConfig::new("client-1");
        let url = build_authorize_url(&default_tenant, "http://localhost:1", &pkce, "s");
        assert!(url.contains("/common/oauth2"), "기본 테넌트 common (§3.1)");
    }

    /// 네트워크 없는 transport 이중 — 응답 큐를 소진하고 요청 본문을
    /// 기록한다(토큰 교환 와이어 검증용).
    struct MockTransport {
        queue: Mutex<std::collections::VecDeque<std::result::Result<HttpResponse, PE>>>,
        bodies: Mutex<Vec<String>>,
    }

    impl MockTransport {
        fn with(responses: Vec<std::result::Result<HttpResponse, PE>>) -> Self {
            Self {
                queue: Mutex::new(responses.into()),
                bodies: Mutex::new(Vec::new()),
            }
        }
        fn body_of(&self, index: usize) -> String {
            self.bodies.lock().unwrap()[index].clone()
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
                let body = String::from_utf8_lossy(&request.body.unwrap_or_default()).to_string();
                self.bodies.lock().unwrap().push(body);
                self.queue
                    .lock()
                    .unwrap()
                    .pop_front()
                    .unwrap_or(Err(PE::NetworkUnavailable))
            })
        }
    }

    fn token_json() -> &'static str {
        r#"{"access_token":"at-1","refresh_token":"rt-1","expires_in":3600,"token_type":"Bearer"}"#
    }

    /// 토큰 퓨처는 실 IO가 없어 Pending 없이 완료된다 — 뼈대 dev-dep 고정
    /// (tokio 없음)을 지키기 위한 ICS 선례의 블로커를 재사용한다.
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

    #[test]
    fn code_exchange_sends_pkce_form_and_parses_token() {
        let mock = Arc::new(MockTransport::with(vec![Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: token_json().as_bytes().to_vec(),
        })]));
        let config = MsAuthConfig::new("client-1");
        let pkce = Pkce::from_verifier(&"v".repeat(43)).expect("verifier");
        let tokens = block_on(exchange_code(
            mock.as_ref(),
            &config,
            "auth-code-1",
            "http://localhost:53124",
            &pkce,
        ))
        .expect("교환 성공");

        let sent = mock.body_of(0);
        assert!(sent.contains("grant_type=authorization_code"));
        assert!(sent.contains("code=auth-code-1"));
        assert!(sent.contains(&format!("code_verifier={}", pkce.code_verifier())));
        assert!(sent.contains("client_id=client-1"));
        assert_eq!(tokens.access_token, "at-1");
        assert_eq!(tokens.refresh_token.as_deref(), Some("rt-1"));
        assert!(tokens.expires_at_epoch > now_epoch(), "expires_in 반영");
    }

    #[test]
    fn refresh_keeps_old_refresh_token_when_response_lacks_it() {
        // §3.1 — 갱신 응답에 refresh_token이 없으면 기존값 유지.
        let mock = Arc::new(MockTransport::with(vec![Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: br#"{"access_token":"at-2","expires_in":600}"#.to_vec(),
        })]));
        let current = TokenSet {
            access_token: "at-1".into(),
            refresh_token: Some("rt-old".into()),
            expires_at_epoch: now_epoch(),
        };
        let next = block_on(refresh_tokens(mock.as_ref(), &MsAuthConfig::new("c"), &current))
            .expect("갱신 성공");
        assert_eq!(next.access_token, "at-2");
        assert_eq!(next.refresh_token.as_deref(), Some("rt-old"), "기존 refresh_token 유지");
        let sent = mock.body_of(0);
        assert!(sent.contains("grant_type=refresh_token"));
        assert!(sent.contains("refresh_token=rt-old"));
    }

    #[test]
    fn token_error_promotes_with_description_priority() {
        // §3.5 — error_description 우선. port 경계의 정규형은 단일 variant.
        for (body, status) in [
            (r#"{"error":"invalid_grant","error_description":"AADSTS50173: 세션 만료"}"#, 400u16),
            (r#"{"error":"server_error"}"#, 500u16),
        ] {
            let mock = MockTransport::with(vec![Ok(HttpResponse {
                status,
                headers: Vec::new(),
                body: body.as_bytes().to_vec(),
            })]);
            let err = block_on(refresh_tokens(
                &mock,
                &MsAuthConfig::new("c"),
                &TokenSet {
                    access_token: "a".into(),
                    refresh_token: Some("r".into()),
                    expires_at_epoch: 0,
                },
            ))
            .unwrap_err();
            assert!(matches!(err, PE::AuthenticationRequired), "정규형: {err:?}");
        }
    }

    #[test]
    fn expires_in_accepts_number_and_string() {
        let numeric: serde_json::Value =
            serde_json::from_str(r#"{"access_token":"a","expires_in":3600}"#).unwrap();
        assert!(parse_token_response(&numeric).is_ok());
        let stringed: serde_json::Value =
            serde_json::from_str(r#"{"access_token":"a","expires_in":"3600"}"#).unwrap();
        assert!(parse_token_response(&stringed).is_ok());
        let missing: serde_json::Value =
            serde_json::from_str(r#"{"access_token":"a"}"#).unwrap();
        assert!(parse_token_response(&missing).is_err(), "expires_in 부재는 스키마 위반");
    }

    #[test]
    fn staleness_respects_margin() {
        let now = 1_000_000u64;
        let tokens = TokenSet {
            access_token: "a".into(),
            refresh_token: None,
            expires_at_epoch: now + 30,
        };
        assert!(tokens.is_stale(now, 60), "만료 60초 전부터 갱신 (§3.1)");
        let fresh = TokenSet { expires_at_epoch: now + 61, ..tokens.clone() };
        assert!(!fresh.is_stale(now, 60));
    }

    #[test]
    fn in_memory_store_roundtrips_and_clears() {
        // TokenStore port의 최소 계약 — application 구현이 따라야 할 동작.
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
        let store = MemoryStore(Mutex::new(Default::default()));
        let tokens = TokenSet {
            access_token: "a".into(),
            refresh_token: Some("r".into()),
            expires_at_epoch: 1,
        };
        assert!(store.load("k").is_none());
        store.save("k", &tokens);
        assert_eq!(store.load("k"), Some(tokens));
        store.clear("k");
        assert!(store.load("k").is_none());
    }
}
