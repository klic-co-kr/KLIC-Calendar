//! 설정 → 계정 탭 — Google(OAuth)·네이버(CalDAV)·ICS 구독 연결·동기화·해제.
//!
//! 네트워크·브라우저 대기는 UI 스레드를 막지 않도록 std 스레드에서 돌리고,
//! 결과는 정적 슬롯에 두어 UI가 폴링한다(토스트·위젯 drain과 같은 패턴).

#![allow(non_snake_case)]

use std::sync::Mutex;

use dioxus::prelude::*;

use crate::accounts;
use crate::accounts_store::{LinkKind, LinkedAccount};
use crate::components::set_card::{sc_head, Logo, ProvLogo};
use crate::icons::{IcChevronRight, IcRefresh};
use crate::state::UiState;

/// 진행 중 작업 표시·결과.
#[derive(Debug, Clone, PartialEq)]
enum Job {
    Idle,
    Running(String),
    Done(Result<String, String>),
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);

fn set_job(j: Job) {
    if let Ok(mut g) = JOB.lock() {
        *g = Some(j);
    }
}

fn job() -> Job {
    JOB.lock().ok().and_then(|g| g.clone()).unwrap_or(Job::Idle)
}

/// 백그라운드 실행 — 진행 문구 표시 후 결과 기록.
fn run_bg(label: &str, f: impl FnOnce() -> Result<String, String> + Send + 'static) {
    if matches!(job(), Job::Running(_)) {
        return;
    }
    set_job(Job::Running(label.to_string()));
    std::thread::spawn(move || {
        let r = f();
        match &r {
            Ok(m) => crate::context::log(&format!("ACCOUNT_JOB_OK {m}")),
            Err(e) => crate::context::log(&format!("ACCOUNT_JOB_ERR {e}")),
        }
        set_job(Job::Done(r));
        accounts::bump_status(None);
    });
}

/// 브라우저 열기 — 검증 빌드는 실제 브라우저 대신 인가 URL을 직접 GET(모의 서버가
/// 즉시 루프백으로 리다이렉트).
fn open_auth(url: &str) -> Result<(), String> {
    if cfg!(feature = "uitest") {
        let u = url.to_string();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let _ = ureq_get(&u);
        });
        return Ok(());
    }
    crate::external::open_url(url)
}

fn ureq_get(url: &str) -> Result<(), String> {
    // 리다이렉트를 따라 루프백까지 — 최소 HTTP GET(std만).
    let mut cur = url.to_string();
    for _ in 0..5 {
        let u = url::Url::parse(&cur).map_err(|e| e.to_string())?;
        let host = u.host_str().ok_or("host")?.to_string();
        let port = u.port_or_known_default().ok_or("port")?;
        use std::io::{Read, Write};
        let mut s = std::net::TcpStream::connect((host.as_str(), port)).map_err(|e| e.to_string())?;
        let path = match u.query() {
            Some(q) => format!("{}?{q}", u.path()),
            None => u.path().to_string(),
        };
        write!(s, "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").map_err(|e| e.to_string())?;
        let mut buf = String::new();
        let _ = s.read_to_string(&mut buf);
        match buf.lines().find(|l| l.to_ascii_lowercase().starts_with("location:")) {
            Some(l) => cur = l[9..].trim().to_string(),
            None => return Ok(()),
        }
    }
    Ok(())
}

pub fn AccountsPanel() -> Element {
    let mut ui = use_context::<UiState>();
    let mut tick = use_signal(|| 0u64);
    let mut linked = use_signal(accounts::list_linked);
    let mut form = use_signal(|| None::<LinkKind>);
    let mut f_server = use_signal(|| provider_caldav::NAVER_SERVER.to_string());
    let mut f_user = use_signal(String::new);
    let mut f_pass = use_signal(String::new);
    let mut f_url = use_signal(String::new);
    let mut f_name = use_signal(String::new);
    let mut g_client = use_signal(|| accounts::google_config().map(|c| c.client_id).unwrap_or_default());
    let mut g_secret = use_signal(String::new);
    // 작업 결과 폴링 — 끝나면 목록·화면 갱신.
    use_future(move || async move {
        let mut last = job();
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            let now = job();
            if now != last {
                if let Job::Done(r) = &now {
                    linked.set(accounts::list_linked());
                    let v = *ui.version.peek() + 1;
                    ui.version.set(v);
                    if r.is_ok() {
                        form.set(None);
                        f_pass.set(String::new());
                    }
                    // 캘린더 목록 재조회(사이드바).
                    if let Ok(application::CommandEffect::Calendars(c)) =
                        crate::context::ctx().service.dispatch(application::AppCommand::ListCalendars)
                    {
                        ui.calendars.set(crate::components::calendar_list::apply_color_overrides(c));
                    }
                }
                last = now;
                let t = *tick.peek() + 1;
                tick.set(t);
            }
        }
    });
    let _ = *tick.read();
    let cur = job();
    let busy = matches!(cur, Job::Running(_));
    let list = linked.read().clone();
    let has_list = !list.is_empty();
    let open = *form.read();
    // (문구, 오류 여부) — 계정 줄마다 같은 마지막 동기화 상태를 보인다.
    let sync_state: Option<(String, bool)> = accounts::last_sync().map(|(t, e)| {
        let mins = t.elapsed().map(|d| d.as_secs() / 60).unwrap_or(0);
        let ago = if mins == 0 { "방금 전".to_string() } else { format!("{mins}분 전") };
        match e {
            Some(e) => (format!("마지막 동기화: {ago} · 오류: {e}"), true),
            None => (format!("마지막 동기화: {ago}"), false),
        }
    });
    let kind_label = |k: LinkKind| match k {
        LinkKind::Google => "Google",
        LinkKind::Caldav => "CalDAV",
        LinkKind::Ics => "ICS 구독",
    };
    rsx! {
        div { class: "acct-panel sc-page", "data-testid": "acct-panel",
            // 연결 버튼 3종.
            div { class: "sc",
                {sc_head("연동", "캘린더 연결", "사용하는 캘린더를 연결하여 일정을 한 곳에서 관리하세요.")}
                div { class: "sc-prov",
                    button { class: if open == Some(LinkKind::Google) { "sc-prov-btn active" } else { "sc-prov-btn" },
                        "data-testid": "acct-add-google",
                        onclick: move |_| form.set(if open == Some(LinkKind::Google) { None } else { Some(LinkKind::Google) }),
                        ProvLogo { kind: Logo::Google }
                        div { class: "sc-prov-text",
                            div { class: "sc-prov-name", "Google 캘린더" }
                            div { class: "sc-prov-sub", "일정, 메모 동기화" }
                        }
                        IcChevronRight {} }
                    button { class: if open == Some(LinkKind::Caldav) { "sc-prov-btn active" } else { "sc-prov-btn" },
                        "data-testid": "acct-add-naver",
                        onclick: move |_| form.set(if open == Some(LinkKind::Caldav) { None } else { Some(LinkKind::Caldav) }),
                        ProvLogo { kind: Logo::Naver }
                        div { class: "sc-prov-text",
                            div { class: "sc-prov-name", "네이버 캘린더" }
                            div { class: "sc-prov-sub", "일정 동기화(읽기 전용)" }
                        }
                        IcChevronRight {} }
                    button { class: if open == Some(LinkKind::Ics) { "sc-prov-btn active" } else { "sc-prov-btn" },
                        "data-testid": "acct-add-ics",
                        onclick: move |_| form.set(if open == Some(LinkKind::Ics) { None } else { Some(LinkKind::Ics) }),
                        ProvLogo { kind: Logo::Ics }
                        div { class: "sc-prov-text",
                            div { class: "sc-prov-name", "ICS 구독(URL)" }
                            div { class: "sc-prov-sub", "외부 캘린더 추가" }
                        }
                        IcChevronRight {} }
                }
                match open {
                    Some(LinkKind::Google) => rsx! {
                        div { class: "acct-form",
                            if accounts::has_builtin_google_client() {
                                // 클라이언트 ID가 앱에 내장됨 — 사용자는 로그인·승인만.
                                div { class: "set-note",
                                    "연결을 누르면 브라우저에서 Google 계정으로 로그인·승인하면 됩니다. 로그인 토큰은 이 기기의 macOS 키체인에만 저장됩니다."
                                }
                                button { class: "btn primary", disabled: busy, "data-testid": "acct-g-connect",
                                    onclick: move |_| {
                                        run_bg("브라우저에서 Google 로그인을 기다리는 중…", move || accounts::connect_google(open_auth));
                                    },
                                    "Google로 로그인" }
                            } else {
                                // 내장 ID가 없는 빌드 — 고급 사용자가 직접 입력.
                                div { class: "set-note",
                                    "Google Cloud 콘솔에서 만든 "
                                    b { "데스크톱 앱" }
                                    " OAuth 클라이언트 ID를 넣고 연결을 누르면 브라우저에서 로그인합니다. 토큰은 macOS 키체인에 저장됩니다."
                                }
                                input { class: "set-input", placeholder: "클라이언트 ID (….apps.googleusercontent.com)", "data-testid": "acct-g-client",
                                    value: "{g_client}",
                                    onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                                    oncompositionstart: move |_| ui.set_composing(true),
                                    oncompositionend: move |_| ui.set_composing(false),
                                    oninput: move |e| g_client.set(e.value()) }
                                input { class: "set-input", r#type: "password", placeholder: "클라이언트 보안 비밀번호(선택)", "data-testid": "acct-g-secret",
                                    value: "{g_secret}",
                                    onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                                    oncompositionstart: move |_| ui.set_composing(true),
                                    oncompositionend: move |_| ui.set_composing(false),
                                    oninput: move |e| g_secret.set(e.value()) }
                                button { class: "btn primary", disabled: busy, "data-testid": "acct-g-connect",
                                    onclick: move |_| {
                                        let (id, sec) = (g_client.read().clone(), g_secret.read().clone());
                                        if id.trim().is_empty() {
                                            set_job(Job::Done(Err("클라이언트 ID를 입력해 주세요".into())));
                                            return;
                                        }
                                        if let Err(e) = accounts::set_google_client(&id, &sec) {
                                            set_job(Job::Done(Err(e)));
                                            return;
                                        }
                                        run_bg("브라우저에서 Google 로그인을 기다리는 중…", move || accounts::connect_google(open_auth));
                                    },
                                    "Google로 로그인" }
                            }
                        }
                    },
                    Some(LinkKind::Caldav) => rsx! {
                        div { class: "acct-form nv-login",
                            div { class: "nv-head",
                                ProvLogo { kind: Logo::Naver }
                                div {
                                    div { class: "nv-title", "네이버 계정으로 로그인" }
                                    div { class: "nv-sub", "네이버 캘린더(CalDAV)는 일정 읽기 전용입니다. 비밀번호는 이 기기의 키체인에만 저장됩니다." }
                                }
                            }
                            // 네이버는 일정 조회 OAuth가 없고 CalDAV가 아이디 + (앱) 비밀번호 방식이라 안내를 붙인다.
                            ol { class: "nv-steps",
                                li { "네이버 로그인 후 " b { "보안설정 → 2단계 인증" } "을 켭니다(이미 켰다면 건너뜀)." }
                                li { "2단계 인증 " b { "관리 → 애플리케이션 비밀번호 생성" } "에서 비밀번호를 만듭니다." }
                                li { "아래에 네이버 아이디와 그 비밀번호를 넣고 로그인합니다. 2단계 인증을 쓰지 않으면 네이버 비밀번호를 그대로 넣습니다." }
                            }
                            button { class: "btn nv-open", r#type: "button", "data-testid": "acct-c-open-naver", title: "2단계 인증 관리 → 애플리케이션 비밀번호 관리",
                                onclick: move |_| { let _ = crate::external::open_url("https://nid.naver.com/user2/help/externalAuth"); },
                                crate::icons::IcExternal {} "네이버 보안설정 열기" }
                            div { class: "nv-fields",
                                input { class: "set-input", placeholder: "네이버 아이디", "data-testid": "acct-c-user", value: "{f_user}", autocomplete: "username",
                                    onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                                    oncompositionstart: move |_| ui.set_composing(true),
                                    oncompositionend: move |_| ui.set_composing(false),
                                    oninput: move |e| f_user.set(e.value()) }
                                input { class: "set-input", r#type: "password", placeholder: "비밀번호 / 애플리케이션 비밀번호", "data-testid": "acct-c-pass", value: "{f_pass}", autocomplete: "current-password",
                                    onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                                    oncompositionstart: move |_| ui.set_composing(true),
                                    oncompositionend: move |_| ui.set_composing(false),
                                    oninput: move |e| f_pass.set(e.value()),
                                    onkeydown: move |e| {
                                        if e.key() == Key::Enter && !busy {
                                            let (s, u, p) = (f_server.read().clone(), f_user.read().clone(), f_pass.read().clone());
                                            run_bg("네이버 캘린더에 연결하는 중…", move || accounts::connect_caldav(&s, &u, &p));
                                        }
                                    } }
                            }
                            details { class: "nv-adv",
                                summary { "고급 설정" }
                                input { class: "set-input", placeholder: "서버", "data-testid": "acct-c-server", value: "{f_server}",
                                    onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                                    oncompositionstart: move |_| ui.set_composing(true),
                                    oncompositionend: move |_| ui.set_composing(false),
                                    oninput: move |e| f_server.set(e.value()) }
                            }
                            button { class: "btn primary nv-go", disabled: busy, "data-testid": "acct-c-connect",
                                onclick: move |_| {
                                    let (s, u, p) = (f_server.read().clone(), f_user.read().clone(), f_pass.read().clone());
                                    run_bg("네이버 캘린더에 연결하는 중…", move || accounts::connect_caldav(&s, &u, &p));
                                },
                                "네이버로 로그인" }
                        }
                    },
                    Some(LinkKind::Ics) => rsx! {
                        div { class: "acct-form",
                            div { class: "set-note", "공휴일·팀 일정 등 공개/비공개 iCal(.ics) 주소를 구독합니다(읽기 전용). 네이버·구글 캘린더의 '비공개 주소'도 됩니다." }
                            input { class: "set-input", placeholder: "https:// 또는 webcal:// 주소", "data-testid": "acct-i-url", value: "{f_url}",
                                onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                                oncompositionstart: move |_| ui.set_composing(true),
                                oncompositionend: move |_| ui.set_composing(false),
                                oninput: move |e| f_url.set(e.value()) }
                            input { class: "set-input", placeholder: "이름(선택)", "data-testid": "acct-i-name", value: "{f_name}",
                                onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                                oncompositionstart: move |_| ui.set_composing(true),
                                oncompositionend: move |_| ui.set_composing(false),
                                oninput: move |e| f_name.set(e.value()) }
                            button { class: "btn primary", disabled: busy, "data-testid": "acct-i-connect",
                                onclick: move |_| {
                                    let (u, n) = (f_url.read().clone(), f_name.read().clone());
                                    run_bg("구독을 가져오는 중…", move || accounts::connect_ics(&u, &n));
                                },
                                "구독" }
                        }
                    },
                    None => rsx! {},
                }
                match cur {
                    Job::Running(m) => rsx! {
                        div { class: "acct-status run", "data-testid": "acct-status",
                            span { "⏳ {m}" }
                            button { class: "btn", "data-testid": "acct-cancel",
                                onclick: move |_| accounts::cancel_google_login(),
                                "취소" }
                        }
                    },
                    Job::Done(Ok(m)) => rsx! { div { class: "acct-status ok", "data-testid": "acct-status", "✓ {m}" } },
                    Job::Done(Err(e)) => rsx! { div { class: "acct-status err", "data-testid": "acct-status", "⚠ {e}" } },
                    Job::Idle => rsx! {},
                }
            }
            // 연결 목록.
            div { class: if has_list { "sc has-aside" } else { "sc" },
                {sc_head("계정 상태", "연결된 계정", "연결된 계정의 동기화 상태를 확인하고, 필요할 때 수동으로 동기화할 수 있습니다. 10분마다 자동 동기화됩니다.")}
                if has_list {
                    div { class: "sc-aside",
                        button { class: "btn sc-btn tint", disabled: busy, "data-testid": "acct-sync-all",
                            onclick: move |_| run_bg("모든 계정 동기화 중…", || {
                                let (ok, errs) = accounts::sync_all();
                                if errs.is_empty() { Ok(format!("계정 {ok}개 동기화 완료")) } else { Err(errs.join(" / ")) }
                            }),
                            IcRefresh {} "지금 동기화" }
                    }
                }
                if !has_list {
                    div { class: "set-empty", strong { "연결된 계정이 없습니다" } span { "위에서 Google 캘린더, 네이버 캘린더, ICS 구독 중 하나를 연결하세요." } }
                }
                for a in list {
                    AccountRow { key: "{a.account_id}", account: a.clone(), kind: a.kind, kind_label: kind_label(a.kind), sync: sync_state.clone(), busy }
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct AccountRowProps {
    account: LinkedAccount,
    kind: LinkKind,
    kind_label: &'static str,
    sync: Option<(String, bool)>,
    busy: bool,
}

fn AccountRow(p: AccountRowProps) -> Element {
    let AccountRowProps { account, kind, kind_label, sync, busy } = p;
    let mut confirm = use_signal(|| false);
    let id = account.account_id.clone();
    let id2 = id.clone();
    let cals = account.calendars.iter().map(|c| c.title.clone()).collect::<Vec<_>>().join(", ");
    let logo = match kind {
        LinkKind::Google => Logo::Google,
        LinkKind::Caldav => Logo::Naver,
        LinkKind::Ics => Logo::Ics,
    };
    rsx! {
        div { class: "sc-acct", "data-testid": "acct-row",
            ProvLogo { kind: logo }
            div { class: "sc-acct-meta",
                div { class: "sc-acct-title", "{account.title}" }
                div { class: "sc-acct-sub", "{kind_label} · 캘린더 {account.calendars.len()}개 · {cals}" }
            }
            if let Some((text, is_err)) = sync {
                span { class: "sc-acct-state", title: "{text}",
                    span { class: if is_err { "sc-dot err" } else { "sc-dot" } }
                    "{text}"
                }
            }
            button { class: "btn", disabled: busy, title: "이 계정 동기화",
                onclick: move |_| {
                    let id = id.clone();
                    run_bg("동기화 중…", move || {
                        let a = accounts::list_linked().into_iter().find(|x| x.account_id == id).ok_or("계정 없음")?;
                        let aid = application::AccountId(ulid::Ulid::from_string(&a.account_id).map_err(|e| e.to_string())?);
                        accounts::sync_one(aid)
                    });
                },
                IcRefresh {} "동기화" }
            if *confirm.read() {
                button { class: "btn danger", "data-testid": "acct-disconnect-confirm",
                    onclick: move |_| {
                        let id = id2.clone();
                        run_bg("연결 해제 중…", move || accounts::disconnect(&id).map(|_| "연결을 해제했습니다(이 기기의 사본 삭제, 원본은 그대로)".to_string()));
                    },
                    "정말 해제" }
                button { class: "btn", onclick: move |_| confirm.set(false), "취소" }
            } else {
                button { class: "btn", "data-testid": "acct-disconnect", title: "연결 해제 — 이 기기에 받아 둔 일정만 지웁니다",
                    onclick: move |_| confirm.set(true), "해제" }
            }
        }
    }
}
