//! Google OAuth 2.0 — 데스크톱 루프백 PKCE flow (계약 문서 §1.1, PRD §16.4).
//!
//! ## 계약 대응 (§1.1 관측)
//!
//! - **flow**: 임의 포트 루프백 HTTP에서 `?code` 수신 — 실 listen은
//!   application/platform이 [`LoopbackListener`]로 주입하고 이 crate은
//!   port만 정의한다(레거시 google-calendar.js:171-257의 port 분리).
//! - **동의 파라미터**: `access_type=offline`(refresh_token 수신),
//!   `prompt=select_account consent`(다계정 매번 계정 선택기),
//!   `include_granted_scopes=true`(증분 동의 — 빠뜨리면 나중에 tasks만
//!   추가 요구한 새 토큰이 tasks 스코프만 가져 캘린더가 통째로 끊긴다,
//!   google-calendar.js:184-184 관측).
//! - **PKCE(S256)**: MS Graph 관측(§3.1 — 공개 클라이언트 시크릿 불필요)을
//!   Google에도 적용한 [PRD 요구] 방어. verifier는 RFC 7636 §4.1 unreserved
//!   문자 43~128자, challenge = BASE64URL(SHA256(verifier)).
//! - **계정 식별**: 토큰 교환 후 userinfo email을 계정 id로 쓴다. 실패 시
//!   `acct_{timestamp}` 폴백(google-calendar.js:224-229) — 폴백 조립은
//!   application 몫으로 남기고 이 crate은 email 조회만 제공한다.
//! - **token 수명**: 만료 60초 전부터 갱신(ms-graph.js:218 관측 준용 —
//!   재사용 가능한 수명 판정값), 갱신 응답에 refresh_token이 없으면 기존값
//!   유지(로테이션 안전 — ms-graph.js:228·notion.js:214 동일 관측).
//!
//! ## 오류 정규화 (§2.5 NEED_RECONSENT 규약의 캘린더 일반화 — §1.5 [PRD 요구])
//!
//! - `invalid_grant`·`invalid_token` (토큰 사망 — refresh token 폐기·만료·
//!   권한 회수) → [`ProviderError::ReconsentRequired`].
//! - 보유 scope에 필수 scope가 없음 (isScopeErr) →
//!   [`ProviderError::ReconsentRequired`] — §2.5 관측("스코프 오류와 구분하되
//!   사용자가 할 일은 같다")대로 한 variant로 정규화한다.
//! - transport 오류는 그대로 전파한다(네트워크 단절 승격 — §0.1).

use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use domain::AccountId;
use provider_api::{HttpTransport, HttpRequest, HttpMethod, ProviderError, ProviderResult};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

/// 인가 endpoint (Google OAuth 2.0 문서 기준).
pub const AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
/// 토큰 교환·갱신 endpoint.
pub const TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
/// 계정 email 조회 endpoint (§1.1 — oauth2.userinfo.get 관측).
pub const USERINFO_ENDPOINT: &str = "https://www.googleapis.com/oauth2/v2/userinfo";

/// 기본 연결 스코프 (§1.1 관측: calendar.events + calendar.readonly +
/// userinfo.email — google-calendar.js:69-73).
pub const SCOPE_CALENDAR_EVENTS: &str = "https://www.googleapis.com/auth/calendar.events";
pub const SCOPE_CALENDAR_READONLY: &str = "https://www.googleapis.com/auth/calendar.readonly";
pub const SCOPE_USERINFO_EMAIL: &str = "https://www.googleapis.com/auth/userinfo.email";

/// 기본 연결이 요구하는 스코프 집합.
pub const DEFAULT_SCOPES: [&str; 3] = [
    SCOPE_CALENDAR_EVENTS,
    SCOPE_CALENDAR_READONLY,
    SCOPE_USERINFO_EMAIL,
];

/// 만료 판정 여유(초) — 만료 60초 전부터 갱신 (ms-graph.js:218 관측 준용).
pub const EXPIRY_SKEW_SECS: i64 = 60;

/// OAuth client 자격 (§1.1 — 환경변수 > google-credentials.json 공급은
/// application 몫. `installed`/`web` 콘솔 형식 모두 허용 관측도 application이
/// 정규화해 넣는다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthConfig {
    pub client_id: String,
    /// 공개 클라이언트(PKCE)면 None — MS Graph §3.1과 동일 형태. 레거시
    /// GOOGLE_CLIENT_ID/SECRET처럼 시크릿이 있으면 포함해 전송한다.
    pub client_secret: Option<String>,
}

/// PKCE 쌍 (RFC 7636 §4.1–4.2, S256).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

/// RFC 7636 unreserved 문자집합 (§4.1 — ALPHA / DIGIT / "-" / "." / "_" / "~").
const PKCE_CHARSET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";

fn rand_chars(len: usize) -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    (0..len)
        .map(|_| PKCE_CHARSET[rng.gen_range(0..PKCE_CHARSET.len())] as char)
        .collect()
}

/// BASE64URL-ENCODE (RFC 7636 §4.2 — padding 없음).
fn base64url_nopad(data: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(data)
}

impl Pkce {
    /// 새 verifier(64자)·challenge(S256) 발급.
    pub fn generate() -> Self {
        let verifier = rand_chars(64);
        Self::from_verifier(verifier)
    }

    /// 주어진 verifier로 challenge를 계산한다 (RFC 7636 App. B 벡터 검증용).
    pub fn from_verifier(verifier: impl Into<String>) -> Self {
        let verifier = verifier.into();
        let digest = Sha256::digest(verifier.as_bytes());
        Self { verifier, challenge: base64url_nopad(&digest) }
    }
}

/// CSRF 방지 state 발급 — §6.1 관측(Notion state 검증) 준용의 Google 적용.
pub fn generate_state() -> String {
    rand_chars(32)
}

/// [`LoopbackListener`]가 돌려주는 인가 코드 수신 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopbackRedirect {
    pub code: String,
    /// 요청한 state와의 일치 검증(CSRF)은 호출자(application)가 한다 —
    /// 검증 실패는 레거시 `STATE_MISMATCH`에 상당한다(§6.1 관측 준용).
    pub state: String,
}

/// 루프백 리다이렉트 수신 port — 실 HTTP listen은 application/platform이
/// 소유한다(§1.1의 port 추상화; WSL 브라우저 오픈 google-calendar.js:25-39도
/// platform 영역). 이 crate은 authorize URL 생성과 수신 결과 소비만 한다.
pub trait LoopbackListener: Send + Sync {
    /// 이 listener가 바인딩한 리다이렉트 URI (예: `http://127.0.0.1:{port}/`).
    fn redirect_uri(&self) -> String;

    /// 브라우저 리다이렉트를 기다려 code·state를 회수한다.
    fn wait_for_code<'life0, 'async_trait>(
        &'life0 self,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<LoopbackRedirect>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait;
}

/// OAuth 토큰 묶음 — [`TokenStore`] port의 저장 단위.
///
/// 저장 자체는 secure-store가 하고(PRD §16) 이 crate은 모른다. `scope`는
/// 서버 응답의 원문(공백 구분)이며, 사용자가 나중에 권한을 빼도 남는 발급
/// 시점 문자열이라는 §1.8-4 관측 때문에 **권한 판정의 유일 근거로 쓰지
/// 않는다** — HTTP 403 insufficient 응답이 서버 정본이다(§1.8-4 tasksDenied
/// 관측의 일반화; 이 crate은 403 본문 패턴으로 판정한다).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenSet {
    pub access_token: String,
    /// 갱신 응답에 refresh_token이 없으면 기존값 유지(로테이션 안전 —
    /// §3.1/§6.1 관측 준용).
    pub refresh_token: Option<String>,
    pub scope: String,
    /// 만료 시각(unix 초).
    pub expires_at: i64,
}

impl TokenSet {
    /// 만료 `EXPIRY_SKEW_SECS` 이내면 갱신이 필요하다.
    pub fn needs_refresh(&self, now_unix_secs: i64) -> bool {
        now_unix_secs + EXPIRY_SKEW_SECS >= self.expires_at
    }

    /// 보유 scope 문자열에 요구 scope가 전부 포함되는가.
    pub fn has_scopes(&self, required: &[&str]) -> bool {
        let owned: HashSet<&str> = self.scope.split_whitespace().collect();
        required.iter().all(|s| owned.contains(*s))
    }
}

/// 토큰 저장 port — 구현은 application이 secure-store(PRD §16)로 제공하고
/// 이 crate은 절대 저장하지 않는다. 키는 계정 id(멱등 키 `provider/account`
/// — PRD §16.5).
pub trait TokenStore: Send + Sync {
    fn load<'life0, 'life1, 'async_trait>(
        &'life0 self,
        account_id: &'life1 AccountId,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<Option<TokenSet>>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait;

    fn save<'life0, 'life1, 'life2, 'async_trait>(
        &'life0 self,
        account_id: &'life1 AccountId,
        tokens: &'life2 TokenSet,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<()>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        'life2: 'async_trait,
        Self: 'async_trait;
}

/// 토큰 endpoint 응답 (성공).
#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    scope: String,
    expires_in: i64,
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn form_body(pairs: &[(&str, &str)]) -> Vec<u8> {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs.iter().map(|(k, v)| (*k, *v)))
        .finish()
        .into_bytes()
}

async fn post_token_endpoint(
    transport: &dyn HttpTransport,
    body: Vec<u8>,
) -> ProviderResult<(u16, String)> {
    let request = HttpRequest {
        method: HttpMethod::Post,
        url: TOKEN_ENDPOINT.to_string(),
        headers: vec![(
            String::from("Content-Type"),
            String::from("application/x-www-form-urlencoded"),
        )],
        body: Some(body),
        timeout: None,
    };
    let response = transport.execute(request).await?;
    let text = String::from_utf8_lossy(&response.body).to_string();
    Ok((response.status, text))
}

/// §2.5 isScopeErr 정규식의 하위문자열 판정 (케이스 무시).
fn is_scope_error_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const PATTERNS: [&str; 5] = [
        "insufficientpermissions",
        // "Insufficient Permission" — Google 403 실측 문구(s 없음).
        "insufficient permission",
        "insufficient_scope",
        "access_token_scope_insufficient",
        "insufficient authentication scopes",
    ];
    PATTERNS.iter().any(|p| lower.contains(p))
}

/// §2.5 isAuthErr (토큰 사망) 판정.
fn is_auth_error_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    const PATTERNS: [&str; 4] = [
        "invalid_grant",
        "invalid_token",
        "token has been expired or revoked",
        "unauthorized_client",
    ];
    PATTERNS.iter().any(|p| lower.contains(p))
}

/// 인가 URL 생성 (§1.1 동의 파라미터 계약 전부 포함).
///
/// `scopes`는 공백 구분 단일 파라미터로 인코딩한다(Google 규격). URL
/// 파싱 실패는 내부 결함이므로 [`ProviderError::ProviderUnavailable`]로
/// 정규화한다.
pub fn authorize_url(
    config: &OAuthConfig,
    redirect_uri: &str,
    scopes: &[&str],
    state: &str,
    pkce: &Pkce,
) -> ProviderResult<String> {
    let url = Url::parse_with_params(
        AUTH_ENDPOINT,
        &[
            ("client_id", config.client_id.as_str()),
            ("redirect_uri", redirect_uri),
            ("response_type", "code"),
            ("scope", scopes.join(" ").as_str()),
            ("access_type", "offline"),
            ("prompt", "select_account consent"),
            ("include_granted_scopes", "true"),
            ("state", state),
            ("code_challenge", pkce.challenge.as_str()),
            ("code_challenge_method", "S256"),
        ],
    )
    .map_err(|_| ProviderError::ProviderUnavailable)?;
    Ok(url.into())
}

/// 인가 코드 교환 (§1.1 토큰 교환).
///
/// 스코프 부족 판정은 여기서 하지 않는다 — 계정 id가 확정된 뒤
/// [`ensure_scopes`]로 판정해야 `ReconsentRequired { account_id }`를 채울 수
/// 있기 때문이다(§9.0.2).
pub async fn exchange_code(
    transport: &dyn HttpTransport,
    config: &OAuthConfig,
    redirect_uri: &str,
    code: &str,
    pkce_verifier: &str,
) -> ProviderResult<TokenSet> {
    let mut pairs: Vec<(&str, &str)> = vec![
        ("code", code),
        ("client_id", config.client_id.as_str()),
        ("code_verifier", pkce_verifier),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect_uri),
    ];
    if let Some(secret) = &config.client_secret {
        pairs.push(("client_secret", secret.as_str()));
    }
    let (status, text) = post_token_endpoint(transport, form_body(&pairs)).await?;
    if status != 200 {
        // 교환 실패는 대부분 code 만료·PKCE 불일치 — 사용자가 다시 시도해야
        // 한다. Reconsent(계정 상태 문제)와 구분해 AuthenticationRequired로
        // 정규화한다.
        return Err(ProviderError::AuthenticationRequired);
    }
    let parsed: TokenResponse = serde_json::from_str(&text)
        .map_err(|_| ProviderError::InvalidRemoteData)?;
    Ok(TokenSet {
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token,
        scope: parsed.scope,
        expires_at: unix_now() + parsed.expires_in,
    })
}

/// refresh_token 갱신 (§1.1 토큰 갱신 + §2.5 isAuthErr 정규화).
///
/// 갱신 응답에 refresh_token이 없으면 기존값을 유지한다(§3.1 ms-graph.js:228
/// 관측 준용 — 로테이션 미제공 provider에서 유실 방지). `invalid_grant` 등
/// 토큰 사망은 [`ProviderError::ReconsentRequired`]로 정규화한다(§2.5 —
/// "계정 다시 연결" 배너 일원화, §1.5 [PRD 요구] 캘린더 스코프 동일 적용).
pub async fn refresh_token(
    transport: &dyn HttpTransport,
    config: &OAuthConfig,
    account_id: &AccountId,
    current: &TokenSet,
) -> ProviderResult<TokenSet> {
    let refresh = current
        .refresh_token
        .as_deref()
        .ok_or(ProviderError::AuthenticationRequired)?;
    let mut pairs: Vec<(&str, &str)> = vec![
        ("refresh_token", refresh),
        ("client_id", config.client_id.as_str()),
        ("grant_type", "refresh_token"),
    ];
    if let Some(secret) = &config.client_secret {
        pairs.push(("client_secret", secret.as_str()));
    }
    let (status, text) = post_token_endpoint(transport, form_body(&pairs)).await?;
    if status != 200 {
        // 판정 순서: 토큰 사망(isAuthErr)·스코프 부족(isScopeErr)은 §2.5 규약대로
        // 하나의 ReconsentRequired로 정규화하고, 그 외(서버 장애 등)는 인증 오류로
        // 둔다 — 사용자 안내는 같은 배너, 오류 관측은 구분된다.
        return Err(if is_auth_error_text(&text) || is_scope_error_text(&text) {
            ProviderError::ReconsentRequired { account_id: *account_id }
        } else {
            ProviderError::AuthenticationRequired
        });
    }
    let parsed: TokenResponse = serde_json::from_str(&text)
        .map_err(|_| ProviderError::InvalidRemoteData)?;
    Ok(TokenSet {
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token.or(current.refresh_token.clone()),
        scope: if parsed.scope.is_empty() { current.scope.clone() } else { parsed.scope },
        expires_at: unix_now() + parsed.expires_in,
    })
}

/// 보유 scope에 필수 scope가 없으면 [`ProviderError::ReconsentRequired`]
/// 승격 (§1.1/§2.5 — scope 부족 = 재동의).
pub fn ensure_scopes(tokens: &TokenSet, required: &[&str], account_id: &AccountId) -> ProviderResult<()> {
    if tokens.has_scopes(required) {
        Ok(())
    } else {
        Err(ProviderError::ReconsentRequired { account_id: *account_id })
    }
}

/// 계정 email 조회 (§1.1 — oauth2.userinfo.get; 실패 시 `acct_{timestamp}`
/// 폴백 조립은 application 몫, google-calendar.js:224-229 관측).
pub async fn fetch_account_email(
    transport: &dyn HttpTransport,
    access_token: &str,
) -> ProviderResult<String> {
    let request = HttpRequest {
        method: HttpMethod::Get,
        url: USERINFO_ENDPOINT.to_string(),
        headers: vec![(
            String::from("Authorization"),
            format!("Bearer {access_token}"),
        )],
        body: None,
        timeout: None,
    };
    let response = transport.execute(request).await?;
    if response.status != 200 {
        return Err(ProviderError::AuthenticationRequired);
    }
    #[derive(Deserialize)]
    struct UserInfo {
        #[serde(default)]
        email: Option<String>,
    }
    let info: UserInfo = serde_json::from_slice(&response.body)
        .map_err(|_| ProviderError::InvalidRemoteData)?;
    info.email
        .filter(|e| !e.trim().is_empty())
        .ok_or(ProviderError::InvalidRemoteData)
}

/// 이 모듈의 오류 판정 헬퍼를 검증 공개 — provider의 403 본문 판정과 같은
/// 패턴표를 쓴다(§2.5).
pub fn scope_error_text_matches(text: &str) -> bool {
    is_scope_error_text(text)
}

pub fn auth_error_text_matches(text: &str) -> bool {
    is_auth_error_text(text)
}

// ---------------------------------------------------------------------------
// 테스트 — RFC 7636 벡터·URL 계약·토큰 교환/갱신(mock transport, 네트워크 금지)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use provider_api::{HttpResponse, ProviderError as PE};
    use std::collections::VecDeque;
    use std::sync::Mutex;

    struct MockTransport {
        queue: Mutex<VecDeque<std::result::Result<HttpResponse, PE>>>,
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

    fn config() -> OAuthConfig {
        OAuthConfig { client_id: "client-123".into(), client_secret: None }
    }

    /// RFC 7636 Appendix B — 검증 벡터 재현 (과업 요구).
    #[test]
    fn pkce_rfc7636_appendix_b_vector() {
        let pkce = Pkce::from_verifier("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        assert_eq!(
            pkce.challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            "RFC 7636 App. B: challenge = BASE64URL(SHA256(ASCII(verifier)))"
        );
    }

    #[test]
    fn pkce_generate_produces_valid_verifier_length_and_charset() {
        let pkce = Pkce::generate();
        assert!(
            (43..=128).contains(&pkce.verifier.len()),
            "RFC 7636 §4.1 verifier 길이: {}",
            pkce.verifier.len()
        );
        assert!(
            pkce.verifier.bytes().all(|b| PKCE_CHARSET.contains(&b)),
            "unreserved 문자집합만"
        );
        assert_ne!(pkce.verifier, pkce.challenge, "challenge는 해시라 verifier와 다르다");
        // 결정적 재계산 — 같은 verifier는 같은 challenge.
        assert_eq!(Pkce::from_verifier(pkce.verifier.clone()).challenge, pkce.challenge);
    }

    #[test]
    fn authorize_url_carries_all_consent_params() {
        let pkce = Pkce::from_verifier("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        let url = authorize_url(&config(), "http://127.0.0.1:5173/", &DEFAULT_SCOPES, "st-42", &pkce)
            .expect("URL");
        assert!(url.starts_with(AUTH_ENDPOINT), "endpoint: {url}");
        let parsed = Url::parse(&url).unwrap();
        let get = |k: &str| parsed.query_pairs().find(|(key, _)| key == k).map(|(_, v)| v.to_string());
        assert_eq!(get("response_type").as_deref(), Some("code"));
        assert_eq!(get("client_id").as_deref(), Some("client-123"));
        assert_eq!(get("redirect_uri").as_deref(), Some("http://127.0.0.1:5173/"));
        assert_eq!(get("access_type").as_deref(), Some("offline"), "§1.1 — refresh_token 수신");
        assert_eq!(
            get("prompt").as_deref(),
            Some("select_account consent"),
            "§1.1 — 매번 계정 선택기"
        );
        assert_eq!(
            get("include_granted_scopes").as_deref(),
            Some("true"),
            "§1.1 — 증분 동의(빠뜨리면 캘린더가 통째로 끊긴다)"
        );
        assert_eq!(get("code_challenge_method").as_deref(), Some("S256"));
        assert_eq!(get("code_challenge").as_deref(), Some("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"));
        assert_eq!(get("state").as_deref(), Some("st-42"));
        let scope = get("scope").expect("scope");
        for s in DEFAULT_SCOPES {
            assert!(scope.contains(s), "scope 누락 {s}: {scope}");
        }
    }

    fn token_body() -> String {
        serde_json::json!({
            "access_token": "at-1",
            "expires_in": 3600,
            "refresh_token": "rt-1",
            "scope": format!("{SCOPE_CALENDAR_EVENTS} {SCOPE_USERINFO_EMAIL}"),
            "token_type": "Bearer"
        })
        .to_string()
    }

    #[test]
    fn exchange_code_posts_pkce_and_parses_token_set() {
        let mock = MockTransport::with(vec![Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: token_body().into_bytes(),
        })]);
        let set = block_on(exchange_code(&mock, &config(), "http://127.0.0.1:5173/", "abc", "verifier-xyz"))
            .expect("교환");
        assert_eq!(set.access_token, "at-1");
        assert_eq!(set.refresh_token.as_deref(), Some("rt-1"));
        assert!(set.expires_at > unix_now() + 3500, "expires_in 반영");

        let req = &mock.requests()[0];
        assert_eq!(req.url, TOKEN_ENDPOINT);
        let body = String::from_utf8_lossy(req.body.as_deref().expect("body"));
        assert!(body.contains("grant_type=authorization_code"));
        assert!(body.contains("code_verifier=verifier-xyz"), "PKCE verifier 전송");
        assert!(body.contains("code=abc"));
        assert!(
            !body.contains("client_secret"),
            "공개 클라이언트는 시크릿 없이 교환한다(§3.1 형태 준용)"
        );
    }

    #[test]
    fn exchange_failure_is_authentication_required() {
        let mock = MockTransport::with(vec![Ok(HttpResponse {
            status: 400,
            headers: Vec::new(),
            body: br#"{"error":"invalid_grant"}"#.to_vec(),
        })]);
        let e = block_on(exchange_code(&mock, &config(), "http://127.0.0.1:5173/", "bad", "v"))
            .unwrap_err();
        assert!(matches!(e, PE::AuthenticationRequired));
    }

    #[test]
    fn refresh_merges_and_keeps_refresh_token_when_rotated_out() {
        // 갱신 응답에 refresh_token이 없으면 기존값 유지 (§3.1/§6.1 관측 준용).
        let current = TokenSet {
            access_token: "old".into(),
            refresh_token: Some("rt-keep".into()),
            scope: SCOPE_CALENDAR_EVENTS.to_string(),
            expires_at: unix_now() - 10,
        };
        let mock = MockTransport::with(vec![Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: serde_json::json!({
                "access_token": "new",
                "expires_in": 3600,
                "scope": SCOPE_CALENDAR_EVENTS
            })
            .to_string()
            .into_bytes(),
        })]);
        let account = AccountId::generate();
        let set = block_on(refresh_token(&mock, &config(), &account, &current)).expect("갱신");
        assert_eq!(set.access_token, "new");
        assert_eq!(set.refresh_token.as_deref(), Some("rt-keep"), "로테이션 미제공 시 기존 유지");

        let requests = mock.requests();
        let body =
            String::from_utf8_lossy(requests[0].body.as_deref().expect("body")).to_string();
        assert!(body.contains("grant_type=refresh_token"));
        assert!(body.contains("refresh_token=rt-keep"));
    }

    #[test]
    fn refresh_invalid_grant_promotes_reconsent() {
        // §2.5 isAuthErr — refresh token 폐기는 재동의(계정 다시 연결).
        let current = TokenSet {
            access_token: "old".into(),
            refresh_token: Some("dead".into()),
            scope: String::new(),
            expires_at: unix_now() - 10,
        };
        let mock = MockTransport::with(vec![Ok(HttpResponse {
            status: 400,
            headers: Vec::new(),
            body: br#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#
                .to_vec(),
        })]);
        let account = AccountId::generate();
        let e = block_on(refresh_token(&mock, &config(), &account, &current)).unwrap_err();
        assert!(matches!(e, PE::ReconsentRequired { .. }));
    }

    #[test]
    fn scope_shortfall_is_reconsent_with_account() {
        // §1.1/§2.5 — scope 부족은 계정 재연결로 정규화한다.
        let account = AccountId::generate();
        let tokens = TokenSet {
            access_token: "at".into(),
            refresh_token: None,
            scope: format!("{SCOPE_CALENDAR_READONLY} {SCOPE_USERINFO_EMAIL}"),
            expires_at: unix_now() + 3600,
        };
        let e = ensure_scopes(&tokens, &[SCOPE_CALENDAR_EVENTS], &account).unwrap_err();
        match e {
            PE::ReconsentRequired { account_id } => assert_eq!(account_id, account),
            other => panic!("ReconsentRequired여야 한다: {other:?}"),
        }
        // 전부 보유하면 통과.
        assert!(ensure_scopes(&tokens, &[SCOPE_CALENDAR_READONLY], &account).is_ok());
    }

    #[test]
    fn needs_refresh_applies_sixty_second_skew() {
        let now = unix_now();
        let fresh = TokenSet {
            access_token: String::new(),
            refresh_token: None,
            scope: String::new(),
            expires_at: now + 3600,
        };
        let soon = TokenSet { expires_at: now + 30, ..fresh.clone() };
        let stale = TokenSet { expires_at: now - 1, ..fresh.clone() };
        assert!(!fresh.needs_refresh(now), "여유(60초) 밖은 갱신 불필요");
        assert!(soon.needs_refresh(now), "만료 60초 전부터 갱신(§3.1 준용)");
        assert!(stale.needs_refresh(now));
    }

    #[test]
    fn userinfo_email_is_extracted_or_rejected() {
        let mock = MockTransport::with(vec![Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: br#"{"email":"me@example.com"}"#.to_vec(),
        })]);
        let email = block_on(fetch_account_email(&mock, "at-1")).expect("email");
        assert_eq!(email, "me@example.com");
        let auth = mock.requests()[0]
            .headers
            .iter()
            .find(|(k, _)| k == "Authorization")
            .map(|(_, v)| v.clone())
            .expect("헤더");
        assert_eq!(auth, "Bearer at-1");

        let empty = MockTransport::with(vec![Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: br#"{}"#.to_vec(),
        })]);
        let e = block_on(fetch_account_email(&empty, "at-1")).unwrap_err();
        assert!(matches!(e, PE::InvalidRemoteData));
    }

    #[test]
    fn scope_and_auth_error_patterns_match_contract_regex() {
        // §2.5 정규식 대응 패턴표의 전수 확인.
        assert!(scope_error_text_matches("Request had insufficient authentication scopes"));
        assert!(scope_error_text_matches("Access Not Configured. ACCESS_TOKEN_SCOPE_INSUFFICIENT"));
        assert!(scope_error_text_matches("Insufficient Permission"));
        assert!(!scope_error_text_matches("Calendar busy"));
        assert!(auth_error_text_matches("invalid_grant"));
        assert!(auth_error_text_matches("Token has been expired or revoked"));
        assert!(!auth_error_text_matches("invalid_request"));
    }

    #[test]
    fn token_store_port_roundtrips_in_memory() {
        // port 계약(load/save) 최소 검증 — 실 구현은 application의 secure-store.
        struct MemStore(Mutex<std::collections::HashMap<String, TokenSet>>);
        impl TokenStore for MemStore {
            fn load<'life0, 'life1, 'async_trait>(
                &'life0 self,
                account_id: &'life1 AccountId,
            ) -> Pin<Box<dyn Future<Output = ProviderResult<Option<TokenSet>>> + Send + 'async_trait>>
            where
                'life0: 'async_trait,
                'life1: 'async_trait,
                Self: 'async_trait,
            {
                Box::pin(async move { Ok(self.0.lock().unwrap().get(&account_id.to_string()).cloned()) })
            }
            fn save<'life0, 'life1, 'life2, 'async_trait>(
                &'life0 self,
                account_id: &'life1 AccountId,
                tokens: &'life2 TokenSet,
            ) -> Pin<Box<dyn Future<Output = ProviderResult<()>> + Send + 'async_trait>>
            where
                'life0: 'async_trait,
                'life1: 'async_trait,
                'life2: 'async_trait,
                Self: 'async_trait,
            {
                Box::pin(async move {
                    self.0.lock().unwrap().insert(account_id.to_string(), tokens.clone());
                    Ok(())
                })
            }
        }
        let store = MemStore(Mutex::new(std::collections::HashMap::new()));
        let account = AccountId::generate();
        let set = TokenSet {
            access_token: "a".into(),
            refresh_token: Some("r".into()),
            scope: "s".into(),
            expires_at: 1,
        };
        block_on(store.save(&account, &set)).expect("저장");
        let loaded = block_on(store.load(&account)).expect("로드").expect("존재");
        assert_eq!(loaded, set);
        assert!(block_on(store.load(&AccountId::generate())).expect("로드").is_none());
    }
}
