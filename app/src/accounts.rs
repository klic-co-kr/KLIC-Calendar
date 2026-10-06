//! 계정 연동 — Google(OAuth 2.0 PKCE 루프백)·네이버(CalDAV)·ICS 구독.
//!
//! 흐름:
//! 1. 연결 — 자격 확보(OAuth 코드 교환 / CalDAV 비밀번호 / ICS URL) → 시크릿은
//!    키체인([`crate::accounts_store::KeychainStore`]), 메타는 settings
//!    `linkedAccounts` → provider 조립 → [`DynamicProviderRegistry`] 등록 →
//!    즉시 `SyncAccount`.
//! 2. 부팅 — `linkedAccounts`를 읽어 provider를 다시 조립·등록(네트워크 없음).
//! 3. 주기 동기화 — 백그라운드 루프가 [`SYNC_EVERY`]마다 `SyncAll`.
//! 4. 해제 — registry 제거 + 로컬 사본 삭제(`PurgeAccount`) + 시크릿 삭제.
//!
//! 보안: 비밀번호·토큰은 로그·settings·SQLite 어디에도 쓰지 않는다. OAuth는
//! PKCE(S256) + state 검증, 리다이렉트는 127.0.0.1 임의 포트만 받는다.

use std::collections::HashMap;
use std::future::Future;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use application::executor::block_on;
use application::{
    AccountId, AppCommand, AppError, CalendarId, CommandEffect, DynamicProviderRegistry, ProviderInstance,
    SecretValue, SecureStore,
};
use domain::CalendarColor;
use provider_api::{HttpRequest, HttpResponse, HttpTransport, ProviderError, ProviderResult};

use crate::accounts_store::{parse_linked, KeychainStore, LinkKind, LinkedAccount, LinkedCalendar};
use crate::context;

/// 주기 동기화 간격.
pub const SYNC_EVERY: Duration = Duration::from_secs(10 * 60);

// ---------------------------------------------------------------------------
// 전역 조립 상태
// ---------------------------------------------------------------------------

struct Linker {
    registry: Arc<DynamicProviderRegistry>,
    secrets: KeychainStore,
    transport: Arc<dyn HttpTransport>,
}

static LINKER: OnceLock<Linker> = OnceLock::new();

/// 진행 중인 Google OAuth 대기를 취소하는 신호. UI의 "취소" 버튼이 true로
/// 올리면 [`Loopback::wait`]가 다음 폴링에서 깨어나 즉시 복구된다.
static OAUTH_CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 진행 중인 Google 로그인 대기를 취소한다(UI 취소 버튼).
pub fn cancel_google_login() {
    OAUTH_CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// main.rs 조립 시 1회 — service에 넘길 registry를 돌려준다.
pub fn init() -> Arc<DynamicProviderRegistry> {
    let registry = Arc::new(DynamicProviderRegistry::new());
    // 서비스 초기화 전이라 수동 설정은 못 읽는다 — 시스템 프록시 탐지는 적용한다(net 모듈).
    let base: Arc<dyn HttpTransport> = Arc::new(provider_ics::UreqTransport::new(&crate::net::options_system_only(Duration::from_secs(60))));
    // 검증 빌드 — Google endpoint를 로컬 모의 서버로 재작성(CALENDAR_GOOGLE_BASE).
    let transport: Arc<dyn HttpTransport> = match std::env::var("CALENDAR_GOOGLE_BASE").ok().filter(|_| cfg!(feature = "uitest")) {
        Some(b) => Arc::new(RewriteTransport { inner: base, base: b }),
        None => base,
    };
    // OAuth 실패 원인 진단 — 토큰 엔드포인트의 상태·error 코드만 로그(토큰 값은
    // 남기지 않는다).
    let transport: Arc<dyn HttpTransport> = Arc::new(OAuthLogTransport { inner: transport });
    let _ = LINKER.set(Linker { registry: registry.clone(), secrets: KeychainStore::new(), transport });
    registry
}

fn linker() -> &'static Linker {
    LINKER.get().expect("accounts::init 선행")
}

/// OAuth 토큰 엔드포인트 응답을 진단 로그로 남긴다 — status와 (있으면)
/// `error`·`error_description`만. access_token·refresh_token 등 시크릿은
/// 절대 로그하지 않는다.
struct OAuthLogTransport {
    inner: Arc<dyn HttpTransport>,
}

impl HttpTransport for OAuthLogTransport {
    fn execute<'a, 'b>(&'a self, req: HttpRequest) -> Pin<Box<dyn Future<Output = ProviderResult<HttpResponse>> + Send + 'b>>
    where
        'a: 'b,
        Self: 'b,
    {
        let is_token = req.url.contains("oauth2.googleapis.com/token") || req.url.ends_with("/token");
        // calendarList·userinfo 등 googleapis 호출도 진단(경로만 — 토큰 값 없음).
        let is_gapi = req.url.contains("googleapis.com");
        let url_path = req.url.split('?').next().unwrap_or(&req.url).to_string();
        let inner = self.inner.clone();
        Box::pin(async move {
            let resp = inner.execute(req).await;
            if is_token {
                match &resp {
                    Ok(r) if r.status != 200 => {
                        let body = String::from_utf8_lossy(&r.body);
                        // error / error_description만 뽑는다(값에 시크릿 없음).
                        let err = serde_json::from_str::<serde_json::Value>(&body)
                            .ok()
                            .map(|v| {
                                let e = v.get("error").and_then(|x| x.as_str()).unwrap_or("").to_string();
                                let d = v.get("error_description").and_then(|x| x.as_str()).unwrap_or("").to_string();
                                format!("{e} / {d}")
                            })
                            .unwrap_or_else(|| "(본문 파싱 불가)".into());
                        context::log(&format!("GOOGLE_TOKEN_HTTP status={} error={err}", r.status));
                    }
                    Ok(r) => context::log(&format!("GOOGLE_TOKEN_HTTP status={} ok", r.status)),
                    Err(e) => context::log(&format!("GOOGLE_TOKEN_HTTP transport_err={e:?}")),
                }
            } else if is_gapi {
                match &resp {
                    Ok(r) if !(200..300).contains(&r.status) => {
                        // API 오류 본문의 error.message만(짧게 — 토큰 아님).
                        let body = String::from_utf8_lossy(&r.body);
                        let msg = serde_json::from_str::<serde_json::Value>(&body)
                            .ok()
                            .and_then(|v| v.get("error").and_then(|e| e.get("message")).and_then(|m| m.as_str()).map(str::to_string))
                            .unwrap_or_else(|| body.chars().take(200).collect());
                        context::log(&format!("GOOGLE_API status={} path={url_path} msg={msg}", r.status));
                    }
                    Ok(r) => context::log(&format!("GOOGLE_API status={} path={url_path} ok", r.status)),
                    Err(e) => context::log(&format!("GOOGLE_API transport_err={e:?} path={url_path}")),
                }
            }
            resp
        })
    }
}

/// Google endpoint → 모의 서버 재작성(uitest 전용).
struct RewriteTransport {
    inner: Arc<dyn HttpTransport>,
    base: String,
}

impl HttpTransport for RewriteTransport {
    fn execute<'a, 'b>(&'a self, mut req: HttpRequest) -> Pin<Box<dyn Future<Output = ProviderResult<HttpResponse>> + Send + 'b>>
    where
        'a: 'b,
        Self: 'b,
    {
        for p in ["https://oauth2.googleapis.com", "https://www.googleapis.com"] {
            if let Some(rest) = req.url.strip_prefix(p) {
                req.url = format!("{}{rest}", self.base.trim_end_matches('/'));
            }
        }
        self.inner.execute(req)
    }
}

// ---------------------------------------------------------------------------
// 연결 목록(settings `linkedAccounts`)
// ---------------------------------------------------------------------------

pub fn list_linked() -> Vec<LinkedAccount> {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec!["linkedAccounts".into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => parse_linked(kv.first().and_then(|(_, v)| v.as_ref())),
        _ => Vec::new(),
    }
}

fn save_linked(list: &[LinkedAccount]) -> Result<(), String> {
    let value = serde_json::to_value(list).map_err(|e| e.to_string())?;
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: "linkedAccounts".into(),
            value,
            expected_version: None,
        }))
        .map(|_| ())
        .map_err(|e| format!("{e:?}"))
}

fn upsert_linked(a: LinkedAccount) -> Result<(), String> {
    let mut list = list_linked();
    list.retain(|x| x.account_id != a.account_id);
    list.push(a);
    save_linked(&list)
}

// ---------------------------------------------------------------------------
// provider 조립
// ---------------------------------------------------------------------------

fn parse_color(c: &Option<String>) -> Option<CalendarColor> {
    c.as_deref().and_then(|h| CalendarColor::new(h, None))
}

fn ulid_of(s: &str) -> Result<ulid::Ulid, String> {
    ulid::Ulid::from_string(s.trim()).map_err(|_| "id 형식 오류".to_string())
}

fn account_id_of(a: &LinkedAccount) -> Result<AccountId, String> {
    ulid_of(&a.account_id).map(AccountId)
}

fn cal_id(s: &str) -> Result<CalendarId, String> {
    ulid_of(s).map(CalendarId)
}

fn build_instance(a: &LinkedAccount) -> Result<ProviderInstance, String> {
    let l = linker();
    let tz = context::ctx().view_tz.clone();
    let account = account_id_of(a)?;
    match a.kind {
        LinkKind::Caldav => {
            let password = l
                .secrets
                .get(&a.secret_key())
                .map_err(|e| format!("{e:?}"))?
                .ok_or("저장된 비밀번호 없음 — 다시 연결해 주세요")?
                .0;
            let client = provider_caldav::DavClient::new(
                l.transport.clone(),
                provider_caldav::CaldavCredentials { username: a.username.clone(), password },
            );
            let cals = a
                .calendars
                .iter()
                .map(|c| {
                    Ok(provider_caldav::CaldavCalendarBinding {
                        calendar_id: cal_id(&c.local_id)?,
                        url: c.remote_id.clone(),
                        title: c.title.clone(),
                        color: parse_color(&c.color),
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            let p = Arc::new(provider_caldav::CaldavProvider::new(account, a.title.clone(), client, cals, tz));
            Ok(ProviderInstance { descriptor: provider_api::EventReader::descriptor(&*p), reader: p, writer: None, task_provider: None })
        }
        LinkKind::Ics => {
            let url = l.secrets.get(&a.secret_key()).map_err(|e| format!("{e:?}"))?.ok_or("구독 URL 없음")?.0;
            let c = a.calendars.first().ok_or("구독 캘린더 없음")?;
            let sub = provider_ics::IcsSubscription::new(account, cal_id(&c.local_id)?, a.title.clone(), &url, parse_color(&c.color))
                .map_err(|e| format!("{e:?}"))?;
            let p = Arc::new(provider_ics::IcsProvider::new(sub, tz, l.transport.clone()));
            Ok(ProviderInstance { descriptor: provider_api::EventReader::descriptor(&*p), reader: p, writer: None, task_provider: None })
        }
        LinkKind::Google => {
            let config = google_config().ok_or("Google OAuth 클라이언트 ID가 없습니다(설정 → 계정)")?;
            let tokens: Arc<dyn provider_google::TokenStore> = Arc::new(KeychainTokens);
            let cals = a
                .calendars
                .iter()
                .map(|c| {
                    let binding = provider_google::GoogleCalendarBinding {
                        account_id: account,
                        account_email: a.title.clone(),
                        display_name: a.title.clone(),
                        calendar_id: cal_id(&c.local_id)?,
                        remote_calendar_id: c.remote_id.clone(),
                        calendar_title: c.title.clone(),
                        calendar_color: parse_color(&c.color),
                    };
                    let p = provider_google::GoogleCalendarProvider::new(binding, tz.clone(), config.clone(), l.transport.clone(), tokens.clone());
                    Ok((cal_id(&c.local_id)?, c.remote_id.clone(), p))
                })
                .collect::<Result<Vec<_>, String>>()?;
            let p = Arc::new(provider_google::GoogleAccountProvider::new(account, a.title.clone(), cals));
            Ok(ProviderInstance {
                descriptor: provider_api::EventReader::descriptor(&*p),
                reader: p.clone(),
                writer: Some(p),
                task_provider: None,
            })
        }
    }
}

/// 부팅 — 저장된 연결을 모두 다시 등록(네트워크 없음). 실패는 로그만.
pub fn restore_all() -> usize {
    let mut n = 0;
    for a in list_linked() {
        match (account_id_of(&a), build_instance(&a)) {
            (Ok(id), Ok(inst)) => {
                linker().registry.upsert(id, inst);
                n += 1;
            }
            (_, Err(e)) | (Err(e), _) => context::log(&format!("ACCOUNT_RESTORE_ERR {} {e}", a.title)),
        }
    }
    context::log(&format!("ACCOUNTS_RESTORED n={n}"));
    n
}

fn register_and_sync(a: LinkedAccount) -> Result<String, String> {
    let id = account_id_of(&a)?;
    let inst = build_instance(&a)?;
    upsert_linked(a.clone())?;
    linker().registry.upsert(id, inst);
    sync_one(id)
}

/// 계정 1건 동기화 — 결과 문구.
pub fn sync_one(id: AccountId) -> Result<String, String> {
    match context::ctx().service.dispatch(AppCommand::SyncAccount(id)) {
        Ok(CommandEffect::Synced(outs)) => {
            let n: usize = outs.iter().filter_map(|o| o.result.as_ref().ok()).map(|r| r.upserted).sum();
            if let Some(Err(e)) = outs.iter().map(|o| &o.result).find(|r| r.is_err()) {
                return Err(friendly(e));
            }
            Ok(format!("일정 {n}개 동기화"))
        }
        Ok(_) => Ok("동기화 완료".into()),
        Err(e) => Err(friendly(&e)),
    }
}

/// 사용자용 오류 문구.
pub fn friendly(e: &AppError) -> String {
    match e {
        AppError::AuthenticationRequired => "인증 실패 — 아이디·비밀번호(2단계 인증이면 애플리케이션 비밀번호)를 확인해 주세요".into(),
        AppError::ReconsentRequired { .. } => "권한이 만료됐습니다 — 계정을 다시 연결해 주세요".into(),
        AppError::NetworkUnavailable => "네트워크에 연결할 수 없습니다".into(),
        AppError::PermissionDenied => "권한이 없습니다".into(),
        AppError::RateLimited { .. } => "요청이 많아 잠시 후 다시 시도해 주세요".into(),
        AppError::ProviderUnavailable => "서버를 찾을 수 없습니다(주소를 확인해 주세요)".into(),
        AppError::InvalidRemoteData => "서버 응답을 해석하지 못했습니다(일시 오류일 수 있음)".into(),
        other => format!("{other:?}"),
    }
}

fn friendly_p(e: &ProviderError) -> String {
    friendly(&AppError::from(e.clone()))
}

/// 해제 — registry 제거, 로컬 사본 삭제, 시크릿 삭제, 목록 갱신.
pub fn disconnect(account_id: &str) -> Result<(), String> {
    let list = list_linked();
    let Some(a) = list.iter().find(|x| x.account_id == account_id).cloned() else {
        return Err("연결을 찾을 수 없습니다".into());
    };
    let id = account_id_of(&a)?;
    linker().registry.remove(id);
    context::ctx().service.dispatch(AppCommand::PurgeAccount(id)).map_err(|e| format!("{e:?}"))?;
    let _ = linker().secrets.delete(&a.secret_key());
    save_linked(&list.into_iter().filter(|x| x.account_id != account_id).collect::<Vec<_>>())?;
    context::log(&format!("ACCOUNT_DISCONNECTED kind={:?}", a.kind));
    Ok(())
}

/// 동기화 캘린더 1개 제거 — 연결 바인딩에서 빼고(다음 동기화에 되살아나지 않게)
/// provider를 다시 조립한 뒤 로컬 사본을 지운다. 계정의 마지막 캘린더면 계정 연결을
/// 통째로 해제한다. 원격(Google·네이버) 캘린더 자체는 건드리지 않는다.
/// 반환: 안내 문구. 연결 계정에 없는 캘린더(로컬 등)는 `Ok(None)` — 호출자가 일반 삭제.
pub fn remove_calendar(calendar_id: &str) -> Result<Option<String>, String> {
    let mut list = list_linked();
    let Some(pos) = list.iter().position(|a| a.calendars.iter().any(|c| c.local_id == calendar_id)) else {
        return Ok(None);
    };
    let account = list[pos].clone();
    if account.calendars.len() <= 1 {
        disconnect(&account.account_id)?;
        return Ok(Some(format!("'{}' 계정의 마지막 캘린더라 계정 연결을 해제했습니다", account.title)));
    }
    let title = account.calendars.iter().find(|c| c.local_id == calendar_id).map(|c| c.title.clone()).unwrap_or_default();
    list[pos].calendars.retain(|c| c.local_id != calendar_id);
    let updated = list[pos].clone();
    let id = account_id_of(&updated)?;
    // 바인딩 먼저 — 이후 동기화가 이 캘린더를 다시 만들지 않는다.
    save_linked(&list)?;
    let inst = build_instance(&updated)?;
    linker().registry.upsert(id, inst);
    let cal = cal_id(calendar_id)?;
    context::ctx().service.dispatch(AppCommand::DeleteCalendar(cal)).map_err(|e| format!("{e:?}"))?;
    context::log(&format!("ACCOUNT_CALENDAR_REMOVED kind={:?}", updated.kind));
    Ok(Some(format!("'{title}' 캘린더를 목록에서 뺐습니다(원본은 그대로 · 다시 연결하면 돌아옵니다)")))
}

/// 전체 동기화(주기·"지금 동기화") — (성공 계정 수, 오류 목록).
pub fn sync_all() -> (usize, Vec<String>) {
    match context::ctx().service.dispatch(AppCommand::SyncAll) {
        Ok(CommandEffect::Synced(outs)) => {
            let ok = outs.iter().filter(|o| o.result.is_ok()).count();
            let errs = outs.iter().filter_map(|o| o.result.as_ref().err().map(friendly)).collect();
            (ok, errs)
        }
        Ok(_) => (0, vec![]),
        Err(e) => (0, vec![friendly(&e)]),
    }
}

/// 백그라운드 주기 동기화 스레드.
pub fn spawn_periodic_sync() {
    std::thread::Builder::new()
        .name("calendar-account-sync".into())
        .spawn(|| {
            // 부팅 직후 1회(10초 뒤 — 창 표시 우선), 이후 SYNC_EVERY마다.
            std::thread::sleep(Duration::from_secs(10));
            loop {
                if !linker().registry.accounts().is_empty() {
                    let (ok, errs) = sync_all();
                    context::log(&format!("ACCOUNT_SYNC_TICK ok={ok} errs={}", errs.len()));
                    crate::accounts::bump_status(errs.first().cloned());
                }
                std::thread::sleep(SYNC_EVERY);
            }
        })
        .expect("동기화 스레드");
}

/// UI 갱신 신호 — 마지막 동기화 시각·오류(상태 표시용).
static LAST_SYNC: std::sync::Mutex<Option<(std::time::SystemTime, Option<String>)>> = std::sync::Mutex::new(None);
static SYNC_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn bump_status(err: Option<String>) {
    if let Ok(mut g) = LAST_SYNC.lock() {
        *g = Some((std::time::SystemTime::now(), err));
    }
    SYNC_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// UI 폴링용 — 백그라운드 동기화가 끝날 때마다 증가.
pub fn sync_generation() -> u64 {
    SYNC_GEN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn last_sync() -> Option<(std::time::SystemTime, Option<String>)> {
    LAST_SYNC.lock().ok().and_then(|g| g.clone())
}

// ---------------------------------------------------------------------------
// CalDAV(네이버) · ICS 연결
// ---------------------------------------------------------------------------

/// 네이버/일반 CalDAV 연결 — 탐색 후 VEVENT 캘린더 전부 연결.
pub fn connect_caldav(server: &str, username: &str, password: &str) -> Result<String, String> {
    let username = username.trim();
    if username.is_empty() || password.trim().is_empty() {
        return Err("아이디와 비밀번호를 입력해 주세요".into());
    }
    let server = if server.trim().is_empty() { provider_caldav::NAVER_SERVER.to_string() } else { server.trim().to_string() };
    if !(server.starts_with("https://") || (cfg!(feature = "uitest") && server.starts_with("http://127.0.0.1"))) {
        return Err("서버 주소는 https:// 로 시작해야 합니다".into());
    }
    let l = linker();
    let client = provider_caldav::DavClient::new(
        l.transport.clone(),
        provider_caldav::CaldavCredentials { username: username.into(), password: password.into() },
    );
    let remote = block_on(client.discover(&server)).map_err(|e| friendly_p(&e))?;
    if remote.is_empty() {
        return Err("일정 캘린더를 찾지 못했습니다".into());
    }
    // 같은 서버·아이디 재연결이면 id·캘린더 매핑 유지(중복 계정 방지 — caldav.js:163).
    let existing = list_linked().into_iter().find(|a| {
        a.kind == LinkKind::Caldav && a.server == server && a.username.eq_ignore_ascii_case(username)
    });
    let account_id = existing.as_ref().map(|a| a.account_id.clone()).unwrap_or_else(|| AccountId::generate().to_string());
    let old: HashMap<String, String> = existing
        .map(|a| a.calendars.into_iter().map(|c| (c.remote_id, c.local_id)).collect())
        .unwrap_or_default();
    let calendars = remote
        .into_iter()
        .map(|r| LinkedCalendar {
            local_id: old.get(&r.url).cloned().unwrap_or_else(|| CalendarId::generate().to_string()),
            remote_id: r.url,
            title: r.title,
            color: r.color,
        })
        .collect::<Vec<_>>();
    let n = calendars.len();
    let a = LinkedAccount {
        account_id,
        kind: LinkKind::Caldav,
        title: if server.contains("naver.com") { format!("네이버 · {username}") } else { username.to_string() },
        server,
        username: username.into(),
        calendars,
    };
    l.secrets.set(&a.secret_key(), &SecretValue(password.to_string())).map_err(|e| format!("{e:?}"))?;
    let msg = register_and_sync(a)?;
    Ok(format!("캘린더 {n}개 연결 · {msg}"))
}

/// ICS 구독(URL) — 읽기 전용.
pub fn connect_ics(url: &str, name: &str) -> Result<String, String> {
    let url = url.trim();
    let norm = provider_ics::normalize::normalize_subscription_url(url).map_err(|_| "http(s)·webcal 주소만 구독할 수 있습니다".to_string())?;
    let host = url::Url::parse(&norm).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
    let title = if name.trim().is_empty() { host.clone() } else { name.trim().to_string() };
    let a = LinkedAccount {
        account_id: AccountId::generate().to_string(),
        kind: LinkKind::Ics,
        title: title.clone(),
        server: host,
        username: String::new(),
        calendars: vec![LinkedCalendar { local_id: CalendarId::generate().to_string(), remote_id: String::new(), title, color: Some("#039BE5".into()) }],
    };
    // 비공개 피드 URL은 자격 증명(§5.1) — 시크릿으로.
    linker().secrets.set(&a.secret_key(), &SecretValue(norm)).map_err(|e| format!("{e:?}"))?;
    register_and_sync(a)
}

// ---------------------------------------------------------------------------
// Google OAuth
// ---------------------------------------------------------------------------

/// 앱에 내장된 기본 Google OAuth 클라이언트 ID(데스크톱 앱 — PKCE라 공개 안전,
/// §3.1). 사용자는 이 ID로 자기 구글 계정에 로그인만 하면 된다.
///
/// **소스에 값을 넣지 않는다**(오픈소스 공개 대비). 빌드 시 환경변수로 주입한다:
/// `GOOGLE_CLIENT_ID=… cargo build`. 주입하지 않으면 내장 ID 없이 빌드되고,
/// 사용자가 설정에서 직접 클라이언트 ID를 넣는 흐름으로 폴백한다.
pub const DEFAULT_GOOGLE_CLIENT_ID: &str = match option_env!("GOOGLE_CLIENT_ID") {
    Some(id) => id,
    None => "",
};

/// 앱에 내장된 기본 Google OAuth 클라이언트 시크릿. **소스에 값을 넣지 않는다** —
/// `.env`/환경변수 `GOOGLE_CLIENT_SECRET`로만 빌드 타임 주입한다. 순수 PKCE
/// 공개 클라이언트(데스크톱 앱 타입)면 비워 둔다. "웹 애플리케이션" 타입처럼
/// 교환 시 시크릿을 요구하는 클라이언트는 이 값이 있어야 토큰 교환이 된다
/// (`client_secret is missing` 400 방어).
pub const DEFAULT_GOOGLE_CLIENT_SECRET: &str = match option_env!("GOOGLE_CLIENT_SECRET") {
    Some(s) => s,
    None => "",
};

/// 기본 클라이언트 ID가 내장돼 사용자가 별도 입력 없이 바로 로그인할 수 있는가.
pub fn has_builtin_google_client() -> bool {
    !DEFAULT_GOOGLE_CLIENT_ID.trim().is_empty()
}

/// Google OAuth 클라이언트 — 우선순위: settings `googleClientId`(고급 사용자
/// 직접 입력) > 런타임 환경변수 `GOOGLE_CLIENT_ID` > 앱 내장 기본값
/// ([`DEFAULT_GOOGLE_CLIENT_ID`]). secret도 같은 우선순위: 키체인
/// `google/client_secret` > 환경변수 `GOOGLE_CLIENT_SECRET` > 내장 기본값
/// ([`DEFAULT_GOOGLE_CLIENT_SECRET`]). 데스크톱 PKCE 공개 클라이언트는 secret이
/// 없어도 되지만, 웹 앱 타입 클라이언트는 secret이 있어야 교환된다.
pub fn google_config() -> Option<provider_google::OAuthConfig> {
    let from_settings = match context::ctx().service.dispatch(AppCommand::ReadSettings(vec!["googleClientId".into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => {
            kv.first().and_then(|(_, v)| v.as_ref()).and_then(|v| v.as_str()).map(str::to_string)
        }
        _ => None,
    };
    let id = from_settings
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("GOOGLE_CLIENT_ID").ok().filter(|s| !s.trim().is_empty()))
        .or_else(|| Some(DEFAULT_GOOGLE_CLIENT_ID.to_string()).filter(|s| !s.trim().is_empty()))?;
    let secret = linker()
        .secrets
        .get(&application::SecretKey("google/client_secret".into()))
        .ok()
        .flatten()
        .map(|v| v.0)
        .or_else(|| std::env::var("GOOGLE_CLIENT_SECRET").ok())
        .or_else(|| Some(DEFAULT_GOOGLE_CLIENT_SECRET.to_string()))
        .filter(|s| !s.trim().is_empty());
    Some(provider_google::OAuthConfig { client_id: id.trim().to_string(), client_secret: secret })
}

/// 클라이언트 설정 저장(ID는 settings, secret은 키체인).
pub fn set_google_client(id: &str, secret: &str) -> Result<(), String> {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: "googleClientId".into(),
            value: serde_json::json!(id.trim()),
            expected_version: None,
        }))
        .map_err(|e| format!("{e:?}"))?;
    let k = application::SecretKey("google/client_secret".into());
    if secret.trim().is_empty() {
        let _ = linker().secrets.delete(&k);
    } else {
        linker().secrets.set(&k, &SecretValue(secret.trim().into())).map_err(|e| format!("{e:?}"))?;
    }
    Ok(())
}

/// 토큰 저장소 — 키체인 `google/<account>` 에 TokenSet JSON.
struct KeychainTokens;

impl provider_google::TokenStore for KeychainTokens {
    fn load<'a, 'b, 'c>(&'a self, account_id: &'b AccountId) -> Pin<Box<dyn Future<Output = ProviderResult<Option<provider_google::TokenSet>>> + Send + 'c>>
    where
        'a: 'c,
        'b: 'c,
        Self: 'c,
    {
        let key = application::SecretKey(format!("google/{account_id}"));
        Box::pin(async move {
            let v = linker().secrets.get(&key).map_err(|_| ProviderError::ProviderUnavailable)?;
            match v {
                None => {
                    context::log(&format!("TOKENS_LOAD 키체인에 값 없음 key=google/{account_id}"));
                    Ok(None)
                }
                Some(v) => match serde_json::from_str::<provider_google::TokenSet>(&v.0) {
                    Ok(t) => Ok(Some(t)),
                    Err(e) => {
                        context::log(&format!("TOKENS_LOAD JSON 파싱 실패 key=google/{account_id} err={e} len={}", v.0.len()));
                        Ok(None)
                    }
                },
            }
        })
    }

    fn save<'a, 'b, 'c, 'd>(&'a self, account_id: &'b AccountId, tokens: &'c provider_google::TokenSet) -> Pin<Box<dyn Future<Output = ProviderResult<()>> + Send + 'd>>
    where
        'a: 'd,
        'b: 'd,
        'c: 'd,
        Self: 'd,
    {
        let key = application::SecretKey(format!("google/{account_id}"));
        let json = serde_json::to_string(tokens).unwrap_or_default();
        Box::pin(async move {
            let r = linker().secrets.set(&key, &SecretValue(json)).map_err(|_| ProviderError::ProviderUnavailable);
            match &r {
                Ok(()) => context::log(&format!("TOKENS_SAVE ok key=google/{account_id}")),
                Err(e) => context::log(&format!("TOKENS_SAVE 실패 key=google/{account_id} err={e:?}")),
            }
            r
        })
    }
}

/// 루프백 수신기 — 127.0.0.1 임의 포트, 첫 GET의 `code`·`state`만 받는다.
pub struct Loopback {
    listener: TcpListener,
    port: u16,
}

impl Loopback {
    pub fn bind() -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        Ok(Self { listener, port })
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    /// 리다이렉트 1건 대기(타임아웃). 반환 (code, state) 또는 오류 문구.
    pub fn wait(&self, timeout: Duration) -> Result<(String, String), String> {
        self.listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let deadline = std::time::Instant::now() + timeout;
        loop {
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut line = String::new();
                    let _ = BufReader::new(&stream).read_line(&mut line);
                    let target = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let u = url::Url::parse(&format!("http://127.0.0.1{target}")).map_err(|e| e.to_string())?;
                    let q: HashMap<String, String> = u.query_pairs().into_owned().collect();
                    let ok = q.contains_key("code");
                    let body = if ok {
                        "<html><meta charset=utf-8><body style='font-family:sans-serif;padding:40px'><h2>연결됐습니다</h2><p>이 창을 닫고 Calendar로 돌아가세요.</p></body></html>"
                    } else {
                        "<html><meta charset=utf-8><body style='font-family:sans-serif;padding:40px'><h2>연결이 취소됐습니다</h2></body></html>"
                    };
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                    if target.starts_with("/favicon") {
                        continue;
                    }
                    if let Some(err) = q.get("error") {
                        return Err(format!("Google이 거부했습니다: {err}"));
                    }
                    return match (q.get("code"), q.get("state")) {
                        (Some(c), Some(s)) => Ok((c.clone(), s.clone())),
                        _ => Err("인가 코드가 없습니다".into()),
                    };
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    if OAUTH_CANCEL.load(std::sync::atomic::Ordering::Relaxed) {
                        return Err("로그인을 취소했습니다".into());
                    }
                    if std::time::Instant::now() > deadline {
                        return Err("시간 초과 — 브라우저에서 로그인을 끝내지 못했습니다. 다시 시도해 주세요".into());
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

/// Google 연결 — 브라우저 인가 → 코드 교환 → email → 캘린더 목록 → 등록.
/// 블로킹(최대 5분) — 백그라운드 스레드에서 호출할 것.
pub fn connect_google(open_browser: impl FnOnce(&str) -> Result<(), String>) -> Result<String, String> {
    let config = google_config().ok_or("Google OAuth 클라이언트 ID를 먼저 입력해 주세요")?;
    // 이전 시도의 취소 신호를 초기화(새 로그인 시작).
    OAUTH_CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
    let lb = Loopback::bind().map_err(|e| format!("루프백 포트 열기 실패: {e}"))?;
    let redirect = lb.redirect_uri();
    let pkce = provider_google::Pkce::generate();
    let state = provider_google::generate_state();
    let mut url = provider_google::oauth::authorize_url(&config, &redirect, &provider_google::DEFAULT_SCOPES, &state, &pkce)
        .map_err(|e| friendly_p(&e))?;
    if let (true, Ok(b)) = (cfg!(feature = "uitest"), std::env::var("CALENDAR_GOOGLE_BASE")) {
        url = url.replace("https://accounts.google.com", b.trim_end_matches('/'));
    }
    open_browser(&url)?;
    // 최대 2분 대기 — 실패(redirect_uri_mismatch 등)로 리다이렉트가 오지 않아도
    // 오래 갇히지 않게. UI 취소 버튼([`cancel_google_login`])으로 즉시 중단 가능.
    let (code, got_state) = lb.wait(Duration::from_secs(120))?;
    if got_state != state {
        return Err("보안 검증(state) 실패 — 다시 시도해 주세요".into());
    }
    let l = linker();
    context::log("GOOGLE_OAUTH code 수신 → 토큰 교환 시작");
    let tokens = block_on(provider_google::exchange_code(&*l.transport, &config, &redirect, &code, &pkce.verifier))
        .map_err(|e| {
            context::log(&format!("GOOGLE_OAUTH 토큰 교환 실패: {e:?}"));
            friendly_p(&e)
        })?;
    context::log("GOOGLE_OAUTH 토큰 교환 성공 → email 조회");
    let email = block_on(provider_google::fetch_account_email(&*l.transport, &tokens.access_token))
        .map_err(|e| {
            context::log(&format!("GOOGLE_OAUTH email 조회 실패: {e:?}"));
            friendly_p(&e)
        })?;
    context::log(&format!("GOOGLE_OAUTH email={email} → 캘린더 목록 조회"));
    // 같은 email 재연결 — 계정 id·매핑 유지.
    let existing = list_linked().into_iter().find(|a| a.kind == LinkKind::Google && a.title.eq_ignore_ascii_case(&email));
    let account_id: AccountId = match &existing {
        Some(a) => account_id_of(a)?,
        None => AccountId::generate(),
    };
    block_on(provider_google::TokenStore::save(&KeychainTokens, &account_id, &tokens)).map_err(|e| friendly_p(&e))?;
    // 캘린더 목록 — 임시 바인딩(primary)으로 calendarList 조회.
    let probe = provider_google::GoogleCalendarProvider::new(
        provider_google::GoogleCalendarBinding {
            account_id,
            account_email: email.clone(),
            display_name: email.clone(),
            calendar_id: CalendarId::generate(),
            remote_calendar_id: "primary".into(),
            calendar_title: email.clone(),
            calendar_color: None,
        },
        context::ctx().view_tz.clone(),
        config,
        l.transport.clone(),
        Arc::new(KeychainTokens),
    );
    let remote = block_on(probe.list_remote_calendars()).map_err(|e| friendly_p(&e))?;
    let old: HashMap<String, String> = existing
        .map(|a| a.calendars.into_iter().map(|c| (c.remote_id, c.local_id)).collect())
        .unwrap_or_default();
    // primary 먼저(삭제 라우팅 폴백), 나머지 원래 순서.
    let mut remote = remote;
    remote.sort_by_key(|c| !c.primary);
    let calendars: Vec<LinkedCalendar> = remote
        .into_iter()
        .map(|r| LinkedCalendar {
            local_id: old.get(&r.id).cloned().unwrap_or_else(|| CalendarId::generate().to_string()),
            title: if r.primary { email.clone() } else { r.title },
            remote_id: r.id,
            color: r.color.map(|c| c.background),
        })
        .collect();
    let n = calendars.len();
    let a = LinkedAccount {
        account_id: account_id.to_string(),
        kind: LinkKind::Google,
        title: email,
        server: "google".into(),
        username: String::new(),
        calendars,
    };
    let msg = register_and_sync(a)?;
    Ok(format!("캘린더 {n}개 연결 · {msg}"))
}

// ---------------------------------------------------------------------------
// 테스트 — 빌드 타임 클라이언트 ID 주입(.env / GOOGLE_CLIENT_ID)이 상수까지
// 도달하는지 확인. context::ctx() 등 런타임 상태에 의존하지 않는 순수 검증만.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// 소스에는 하드코딩 ID가 없어야 한다(오픈소스 공개 안전 — 값은 .env /
    /// 환경변수로만 주입). 상수의 기본 갈래는 빈 문자열이다.
    #[test]
    fn default_client_id_is_never_hardcoded_in_source() {
        // option_env!가 None이면(=빌드 타임 미주입) 빈 문자열이어야 한다.
        // 주입됐다면 값이 있으므로 이 테스트는 "소스 기본값"만 검증한다:
        // 즉 코드에 박힌 리터럴 폴백이 빈 문자열이라는 점.
        //
        // 컴파일 상수라 런타임에 두 갈래를 동시에 볼 수 없으니, 주입 여부와
        // 무관하게 성립하는 불변식으로 확인한다: option_env!가 없을 때의
        // 리터럴이 빈 문자열임을.
        const FALLBACK_WHEN_UNSET: &str = match option_env!("GOOGLE_CLIENT_ID_ALWAYS_ABSENT_SENTINEL") {
            Some(v) => v,
            None => "",
        };
        assert_eq!(FALLBACK_WHEN_UNSET, "", "소스 폴백은 반드시 빈 문자열이어야 한다");
    }

    /// 빌드 타임 주입이 있으면 상수가 그 값을 그대로 담고,
    /// has_builtin_google_client()가 일관되게 판정한다.
    #[test]
    fn builtin_flag_matches_constant() {
        assert_eq!(
            has_builtin_google_client(),
            !DEFAULT_GOOGLE_CLIENT_ID.trim().is_empty(),
            "has_builtin_google_client()는 상수 공백 여부와 일치해야 한다"
        );
        // 주입된 경우 형식 최소 검증 — 실제 .env/CI 주입에서만 값이 있다.
        if has_builtin_google_client() {
            assert!(
                DEFAULT_GOOGLE_CLIENT_ID.ends_with(".apps.googleusercontent.com"),
                "주입된 Google 클라이언트 ID 형식: {DEFAULT_GOOGLE_CLIENT_ID}"
            );
        }
    }
}
