//! UI 기계 검증 브리지(계획 2026-09-14-ui-verify-ego-browser Phase 1).
//!
//! `--ui-test` 부팅에서만 동작(`uitest` feature 게이트 — production 미포함).
//! 127.0.0.1 전용 최소 HTTP 서버로 ego-browser 드라이버가 실물 스택을
//! 구동한다. 합성 OS 키스트로크가 WKWebView에 전달되지 않는 실측
//! (2026-09-13) 때문에 입력·DOM 관찰은 전부 이 브리지 경로다.
//!
//! 스레딩 계약:
//! - HTTP 파싱·service dispatch는 브리지 스레드에서 직접(service는
//!   Send+Sync — 기존 15초 루프와 동일 계약).
//! - WKWebView evaluate_script·UiState signal 접근은 메인(UI) 스레드
//!   전용 — [`Job`] 큐로 넘겨 app()의 [`register_pump`] use_future가
//!   실행한다(dioxus futures는 메인 로컬 실행기에서 돈다 — 기존 signal
//!   async 접근과 동일 근거).
//!
//! 입력 경로 판정: DOM `element.click()`은 dioxus onclick 핸들러를
//! 탄다(진짜 사용자 경로). 키보드 단축키(t/m/w/d/a·←/→·Esc·Ctrl+K)는
//! wry 네이티브 이벤트라 DOM KeyboardEvent로는 도달하지 않는다 — `/key`는
//! 네이티브 핸들러가 호출하는 것과 같은 `views::apply_shortcut`을 UI
//! 스레드에서 호출한다(OS 키 디코딩만 생략, 판정 로직은 실물).
//!
//! 부팅 인자(`--ui-test` 전제): `--port N`(기본 8765), `--data-dir PATH`
//! (재기동 영속성 검증용 — 없으면 프로세스 수명 tempdir), `--fixture
//! LIST`(쉼표 구분: `seed` = 고정 시드 1회 적재, `legacy` = 내장 레거시
//! Electron 루트를 이관 루트로 주입, 그 외 = 레거시 루트 디렉터리 경로).
//! 계약 문서: `app/src/ui_test/api.md`.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;

use serde_json::{json, Value};

/// UI 스레드에서 실행할 작업 1건 — 응답은 채널로.
pub enum JobKind {
    /// 웹뷰 evaluate_script(래핑됨).
    Eval(String),
    /// UiState signal 스냅숏.
    State,
    /// 메인 창 스크린샷(PNG) — 창 API가 메인 스레드 전용.
    Shot,
    /// 단축키 주입 — views::apply_shortcut(네이티브 핸들러와 동일 경로).
    Key { key: crate::views::ShortcutKey, ctrl: bool, shift: bool, raw: String },
    /// UI 초기화 — 패널 닫기·월/오늘·재로딩(/reset·시드 후).
    ResetUi,
    /// 재로딩만(version bump) — 브리지 스레드 쓰기 후 화면 반영.
    Refresh,
    /// ICS 가져오기(경로) — search_box::import_ics_file UI 경로.
    ImportIcs(String),
    /// 생활 CSV 텍스트 적용 — life_import::parse_life_csv 계획을 service로
    /// 발행하고 생활 스냅샷을 다시 읽는다(대시보드 레이아웃 검증용 합성 데이터).
    LifeCsv(String),
    /// 설정 재하이드레이트 — 브리지 update_setting 후 UI 설정 signal 갱신.
    RehydrateSettings,
    /// 짧은 집중 세션(초) — 완료 경로(사운드·알림·칩 해제) 검증용.
    Focus(i64),
}

pub struct Job {
    pub kind: JobKind,
    pub responder: Sender<Result<Resp, String>>,
}

/// 엔드포인트 응답 — JSON 또는 PNG 바이트.
pub enum Resp {
    Json(Value),
    Png(Vec<u8>),
}

static JOBS: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());

/// app()에 등록하는 UI 펌프 — 큐의 Job을 실행. 서버 미기동이면 큐가
/// 비어 무동작(일반 실행 무증상).
pub fn register_pump(desktop: dioxus::desktop::DesktopContext, mut ui: crate::state::UiState) {
    dioxus::prelude::use_future(move || {
        let desktop = std::rc::Rc::clone(&desktop);
        async move {
            loop {
                let batch: Vec<Job> = {
                    let mut q = JOBS.lock().expect("ui_test 큐 락");
                    q.drain(..).collect()
                };
                for job in batch {
                    match job.kind {
                        JobKind::Shot => {
                            let _ = job.responder.send(Ok(Resp::Png(capture_window(&desktop))));
                        }
                        JobKind::State => {
                            let _ = job.responder.send(Ok(Resp::Json(state_snapshot(&ui))));
                        }
                        JobKind::Key { key, ctrl, shift, raw } => {
                            // 네이티브 핸들러(views.rs)처럼 Escape는 key_route를 먼저 탄다 — 메모 모드
                            // Escape(NoteAction)를 브리지로도 검증할 수 있게(그 외 키는 기존 경로).
                            // raw가 채워졌으면("note":true 요청) 임의 키도 key_route로(⌘⇧M 등 검증용).
                            let note_route = !raw.is_empty();
                            let routed = if matches!(key, crate::views::ShortcutKey::Escape) || note_route {
                                use crate::key_route::{route, KeyCtx, KeyIn, KeyKind, Route};
                                use dioxus::prelude::ReadableExt;
                                let kind = if matches!(key, crate::views::ShortcutKey::Escape) {
                                    KeyKind::Escape
                                } else {
                                    KeyKind::Char(raw.to_lowercase())
                                };
                                let kctx = KeyCtx {
                                    mode: *ui.app_mode.peek(),
                                    composing: *ui.composing.peek(),
                                    typing: *ui.input_focused.peek(),
                                    rich_focused: *ui.rich_focused.peek(),
                                };
                                match route(&kctx, &KeyIn { cmd: ctrl, shift, kind }) {
                                    Route::Note(a) => {
                                        crate::notes::note_action(&mut ui, a);
                                        true
                                    }
                                    Route::Swallow => true,
                                    Route::Legacy => false,
                                }
                            } else {
                                false
                            };
                            if !routed {
                                crate::views::apply_shortcut(&mut ui, key, ctrl);
                            }
                            let _ = job.responder.send(Ok(Resp::Json(json!({ "ok": true }))));
                        }
                        JobKind::ResetUi => {
                            use dioxus::prelude::{ReadableExt, WritableExt};
                            ui.search.set(None);
                            ui.settings_open.set(false);
                            ui.selected.set(None);
                            ui.editor.set(None);
                            ui.drag.set(None);
                            ui.view.set(crate::state::ViewKind::Month);
                            ui.go_today();
                            let v = *ui.version.peek();
                            ui.version.set(v + 1);
                            reload_tasks(&mut ui);
                            let _ = job.responder.send(Ok(Resp::Json(json!({ "ok": true }))));
                        }
                        JobKind::Focus(secs) => {
                            use dioxus::prelude::WritableExt;
                            let now = application::chrono::Utc::now();
                            ui.focus.set(Some(crate::state::FocusSession {
                                label: "검증".into(),
                                started: now,
                                ends: now + application::chrono::Duration::seconds(secs),
                            }));
                            let _ = job.responder.send(Ok(Resp::Json(json!({ "ok": true }))));
                        }
                        JobKind::RehydrateSettings => {
                            use dioxus::prelude::WritableExt;
                            let keys = HYDRATE_KEYS.iter().map(|k| k.to_string()).collect();
                            if let Ok(application::CommandEffect::SettingsSnapshot(snap)) =
                                crate::context::ctx().service.dispatch(application::AppCommand::ReadSettings(keys))
                            {
                                let v = crate::viewmodel::settings_from_snapshot(snap);
                                crate::widget::sync_look(&v);
                                ui.settings.set(Some(v));
                            }
                            let _ = job.responder.send(Ok(Resp::Json(json!({ "ok": true }))));
                        }
                        JobKind::ImportIcs(path) => {
                            crate::components::search_box::import_ics_file(&mut ui, std::path::Path::new(&path));
                            let _ = job.responder.send(Ok(Resp::Json(json!({ "ok": true }))));
                        }
                        JobKind::LifeCsv(text) => {
                            let plan = crate::life_import::parse_life_csv(&text);
                            let service = &crate::context::ctx().service;
                            let mut applied = 0usize;
                            let mut failed = 0usize;
                            for cmd in plan.commands {
                                match service.dispatch(cmd) {
                                    Ok(_) => applied += 1,
                                    Err(_) => failed += 1,
                                }
                            }
                            crate::notes::reload_life(&mut ui);
                            let _ = job.responder.send(Ok(Resp::Json(json!({
                                "ok": true, "applied": applied, "failed": failed, "skipped": plan.skipped
                            }))));
                        }
                        JobKind::Refresh => {
                            use dioxus::prelude::{ReadableExt, WritableExt};
                            let v = *ui.version.peek();
                            ui.version.set(v + 1);
                            reload_tasks(&mut ui);
                            let _ = job.responder.send(Ok(Resp::Json(json!({ "ok": true }))));
                        }
                        JobKind::Eval(js) => {
                            // wry eval 완료 콜백(메인)이 응답 채널로 결과를
                            // 보낸다 — 콜백은 결과를 JSON 문자열로 한 번 감쌀
                            // 수 있어 이중 인코딩을 풀어 봉투를 복원한다.
                            let responder = job.responder;
                            let err_responder = responder.clone();
                            let wrapped = wrap_json_result(&js);
                            let send = desktop
                                .webview
                                .evaluate_script_with_callback(&wrapped, move |raw| {
                                    let parsed = serde_json::from_str::<Value>(&raw)
                                        .unwrap_or(Value::String(raw.clone()));
                                    let v = match &parsed {
                                        Value::String(s) => serde_json::from_str::<Value>(s)
                                            .unwrap_or(parsed.clone()),
                                        _ => parsed,
                                    };
                                    let _ = responder.send(Ok(Resp::Json(v)));
                                });
                            if let Err(e) = send {
                                let _ =
                                    err_responder.send(Err(format!("eval 발행 실패: {e:?}")));
                            }
                        }
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(8)).await;
            }
        }
    });
}

/// 할 일 목록 재조회 — 패널은 마운트 1회만 읽으므로 브리지 쓰기 후 반영.
fn reload_tasks(ui: &mut crate::state::UiState) {
    use dioxus::prelude::WritableExt;
    if let Ok(application::CommandEffect::Tasks(t)) =
        crate::context::ctx().service.dispatch(application::AppCommand::ListTasks)
    {
        ui.tasks.set(t);
    }
}

/// UiState 스냅숏 — 드라이버 `/state` 원료.
fn state_snapshot(ui: &crate::state::UiState) -> Value {
    use dioxus::prelude::ReadableExt;
    let view = format!("{:?}", *ui.view.read());
    let anchor = ui.anchor.read().to_string();
    let settings = ui.settings.read().as_ref().map(|s| {
        json!({
            "week_mon": s.week_mon, "t24": s.t24, "theme": s.theme,
            "accent": s.accent, "design_theme": s.design_theme,
            "color_theme": s.color_theme, "font": s.font, "radius": s.radius,
            "show_weekend": s.show_weekend, "show_week_num": s.show_week_num,
            "show_declined": s.show_declined,
            "widget_order": s.widget_order, "widget_collapsed": s.widget_collapsed,
            "widget_hidden": s.widget_hidden, "ui_zoom": s.ui_zoom,
            "overlap_threshold": s.overlap_threshold,
            "show_lunar": s.show_lunar, "show_solar_terms": s.show_solar_terms,
            "show_holidays_kr": s.show_holidays_kr,
            "widget_opacity": s.widget_opacity, "widget_hover_opacity": s.widget_hover_opacity,
            "widget_on_top": s.widget_on_top, "widget_click_through": s.widget_click_through,
            "secondary_tz": s.secondary_tz, "new_event_single": s.new_event_single,
        })
    });
    let widget = crate::widget::applied_look().map(|a| json!({
        "alpha": a.alpha, "hovered": a.hovered, "opacity": a.look.opacity,
        "hover_opacity": a.look.hover_opacity, "on_top": a.look.on_top,
        "click_through": a.look.click_through, "bg_only": a.look.bg_only, "bg_alpha": a.bg_alpha,
    }));
    let items = ui.items.read().as_ref().map(|r| {
        r.items
            .iter()
            .map(|it| {
                json!({
                    "title": it.event.title,
                    "date": it.occurrence.original_date.to_string(),
                    "all_day": it.event.is_all_day(),
                })
            })
            .collect::<Vec<_>>()
    });
    let all_tasks = ui.tasks.read().clone();
    let tasks = all_tasks
        .iter()
        .map(|t| {
            let parent = t.parent.and_then(|p| all_tasks.iter().find(|x| x.id == p)).map(|x| x.title.clone());
            json!({ "title": t.title, "done": t.status == domain::TaskStatus::Completed,
                    "doing": t.in_progress, "parent": parent, "due": t.due.map(|d| d.to_string()) })
        })
        .collect::<Vec<_>>();
    json!({
        "view": view, "anchor": anchor, "settings": settings, "widget": widget,
        "last_copied": crate::external::last_copied(), "last_opened": crate::external::last_opened(),
        "notice": ui.notice.read().clone(),
        "last_sound": crate::sound::last_played(),
        "items": items.unwrap_or_default(), "tasks": tasks,
        "settings_open": *ui.settings_open.read(),
        "editor_open": ui.editor.read().is_some(),
        "detail_open": ui.selected.read().is_some(),
        "search_open": ui.search.read().is_some(),
        "focus": ui.focus.read().as_ref().map(|f| json!({ "label": f.label, "seconds": (f.ends - f.started).num_seconds() })),
    })
}

/// 메인 창 캡처 — 창 번호로 `screencapture -l`(가려져도 창 내용만 캡처,
/// 신규 의존 금지). 창 크기는 부팅 계약 1280×820(main.rs) 그대로.
fn capture_window(desktop: &dioxus::desktop::DesktopContext) -> Vec<u8> {
    let out = std::env::temp_dir().join(format!("calendar-ui-test-shot-{}.png", std::process::id()));
    let mut cmd = std::process::Command::new("screencapture");
    cmd.args(["-x", "-o"]);
    match window_number(desktop) {
        Some(n) => {
            cmd.arg(format!("-l{n}"));
        }
        None => {
            // 폴백 — 창 외곽 좌표(논리 pt) 영역.
            let w = &desktop.window;
            let sf = w.scale_factor();
            let pos = w.outer_position().map(|p| p.to_logical::<f64>(sf)).unwrap_or_default();
            let size = w.outer_size().to_logical::<f64>(sf);
            cmd.arg(format!("-R{},{},{},{}", pos.x, pos.y, size.width, size.height));
        }
    }
    let _ = cmd.arg(&out).status();
    let bytes = std::fs::read(&out).unwrap_or_default();
    let _ = std::fs::remove_file(&out);
    bytes
}

/// NSWindow windowNumber(맥 전용) — screencapture -l 인자.
#[cfg(target_os = "macos")]
fn window_number(desktop: &dioxus::desktop::DesktopContext) -> Option<i64> {
    use dioxus::desktop::tao::platform::macos::WindowExtMacOS;
    use objc::{msg_send, sel, sel_impl};
    let ns_window = desktop.window.ns_window() as *mut objc::runtime::Object;
    if ns_window.is_null() {
        return None;
    }
    // SAFETY: ns_window는 tao가 소유한 유효 NSWindow(메인 스레드 호출 — pump).
    let n: isize = unsafe { msg_send![ns_window, windowNumber] };
    (n > 0).then_some(n as i64)
}

#[cfg(not(target_os = "macos"))]
fn window_number(_desktop: &dioxus::desktop::DesktopContext) -> Option<i64> {
    None
}

/// `--ui-test` 부팅 인자. `None`이면 일반 실행.
#[derive(Debug, Clone, PartialEq)]
pub struct UiTestArgs {
    pub port: u16,
    pub data_dir: Option<std::path::PathBuf>,
    pub fixtures: Vec<String>,
}

/// 인자 파싱(순수 — 테스트 대상).
pub fn parse_args(args: &[String]) -> Option<UiTestArgs> {
    if !args.iter().any(|a| a == "--ui-test") {
        return None;
    }
    let value = |flag: &str| {
        args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
    };
    Some(UiTestArgs {
        port: value("--port").and_then(|v| v.parse().ok()).unwrap_or(8765),
        data_dir: value("--data-dir").map(std::path::PathBuf::from),
        fixtures: value("--fixture")
            .map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default(),
    })
}

/// 이관 루트 오버라이드 — `legacy` 또는 디렉터리 경로 fixture가 있으면 그
/// 루트만 쓴다(실 사용자 레거시 루트 미접촉). 없으면 `None`(기본 루트).
pub fn legacy_roots_override(args: &UiTestArgs, data_dir: &std::path::Path) -> Option<Vec<std::path::PathBuf>> {
    let mut roots = Vec::new();
    for f in &args.fixtures {
        match f.as_str() {
            "seed" => {}
            "legacy" => {
                let root = data_dir.join("legacy-fixture").join("PlanB Calendar");
                if let Err(e) = write_legacy_fixture(&root) {
                    crate::context::log(&format!("UI_TEST_FIXTURE_ERR {e}"));
                    continue;
                }
                roots.push(root);
            }
            path => roots.push(std::path::PathBuf::from(path)),
        }
    }
    // ui-test는 fixture가 없어도 실 사용자 레거시 루트를 읽지 않는다(격리).
    Some(roots)
}

/// 내장 레거시 Electron 루트(ref/src/main.js 실측 포맷 — migrate.rs 테스트와
/// 동일 형태). todos 3(완료 1) + gt: 미러 1(제외) · 설정 5키 · 위젯 1.
pub fn write_legacy_fixture(root: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(root)?;
    std::fs::write(
        root.join("app-data.json"),
        r#"{"todos":[{"id":"t1","text":"이관 할 일 1","done":false},{"id":"t2","text":"이관 할 일 2","done":true},{"id":"t3","text":"이관 할 일 3","done":false},{"id":"gt:abc","text":"구글 미러","done":false}]}"#,
    )?;
    let inner = json!({
        "weekMon": false, "t24": false, "showWeekNum": true,
        "overlapThreshold": 42, "defaultAlertMin": 15,
    });
    std::fs::write(
        root.join("ui-settings.json"),
        json!({ "kv": { "plan_settings": inner.to_string() } }).to_string(),
    )?;
    std::fs::write(
        root.join("widgets.json"),
        r#"{"instances":[{"id":"w_1","locked":false,"opacity":0.8}]}"#,
    )?;
    Ok(())
}

/// 부팅 시드(`--fixture seed`) — 같은 data-dir 재기동에서 중복 적재 금지
/// (마커 키 `uiTest.seeded`).
pub fn boot_seed(args: &UiTestArgs) {
    if !args.fixtures.iter().any(|f| f == "seed") {
        return;
    }
    let service = &crate::context::ctx().service;
    const MARKER: &str = "uiTest.seeded";
    if let Ok(application::CommandEffect::SettingsSnapshot(kv)) =
        service.dispatch(application::AppCommand::ReadSettings(vec![MARKER.into()]))
    {
        if kv.iter().any(|(_, v)| v.is_some()) {
            return;
        }
    }
    match seed_fixture(service) {
        Ok(()) => {
            let _ = service.dispatch(application::AppCommand::UpdateSettings(
                application::UpdateSettingsInput {
                    key: MARKER.into(),
                    value: json!(true),
                    expected_version: None,
                },
            ));
            crate::context::log("UI_TEST_SEEDED");
        }
        Err((_, e)) => crate::context::log(&format!("UI_TEST_SEED_ERR {e}")),
    }
}

/// 브리지 기동 — main에서 context::set 직후 호출. 블로킹 스레드.
pub fn serve(port: u16) {
    std::thread::spawn(move || {
        let listener = match TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => l,
            Err(e) => {
                crate::context::log(&format!("UI_TEST_BIND_ERR {e}"));
                return;
            }
        };
        crate::context::log(&format!("UI_TEST_READY port={port}"));
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let _ = handle(&mut stream);
        }
    });
}

/// 요청 1건 처리 — 파싱·라우팅·응답.
fn handle(stream: &mut TcpStream) -> std::io::Result<()> {
    let req = parse_request(stream)?;
    match route(&req) {
        Ok(Resp::Json(body)) => {
            let payload = serde_json::to_string(&body).unwrap_or_else(|_| "{}".into());
            write_response(stream, "200 OK", "application/json", payload.as_bytes())
        }
        Ok(Resp::Png(bytes)) => write_response(stream, "200 OK", "image/png", &bytes),
        Err((status, body)) => {
            let payload = serde_json::to_string(&body).unwrap_or_else(|_| "{}".into());
            write_response(stream, status, "application/json", payload.as_bytes())
        }
    }
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)
}

/// 최소 요청 파싱 — 요청행 + Content-Length 본문만(신규 의존 금지).
pub fn parse_request(stream: &mut TcpStream) -> std::io::Result<Request> {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte)?;
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
        if buf.len() > 16 * 1024 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "헤더 과대"));
        }
    }
    let head = String::from_utf8_lossy(&buf[..buf.len() - 4]).to_string();
    let mut lines = head.lines();
    let request_line = lines.next().unwrap_or_default().to_string();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let mut content_length = 0usize;
    for line in lines {
        if let Some(v) = line.split_once(':') {
            if v.0.eq_ignore_ascii_case("content-length") {
                content_length = v.1.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        stream.read_exact(&mut body)?;
    }
    Ok(Request { method, path, body })
}

/// 파싱 결과 — 라우팅 입력.
pub struct Request {
    pub method: String,
    pub path: String,
    pub body: Vec<u8>,
}

/// 라우팅 — UI 큐/서비스 결과를 응답으로. Err는 (상태, JSON).
pub fn route(req: &Request) -> Result<Resp, (&'static str, Value)> {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/ping") => Ok(Resp::Json(json!({ "ok": true }))),
        ("GET", "/state") => run_on_ui(JobKind::State).map_err(ui_err),
        ("GET", "/shot") => run_on_ui(JobKind::Shot).map_err(ui_err),
        ("POST", "/eval") => {
            let body: Value = serde_json::from_slice(&req.body)
                .map_err(|_| ("400 Bad Request", json!({ "error": "본문은 JSON" })))?;
            let js = body
                .get("js")
                .and_then(Value::as_str)
                .ok_or(("400 Bad Request", json!({ "error": "js 필드 없음" })))?
                .to_string();
            let value = eval_value(&js)?;
            Ok(Resp::Json(json!({ "result": value })))
        }
        ("POST", "/click") => {
            let body: Value = serde_json::from_slice(&req.body)
                .map_err(|_| ("400 Bad Request", json!({ "error": "본문은 JSON" })))?;
            let sel = body
                .get("sel")
                .and_then(Value::as_str)
                .ok_or(("400 Bad Request", json!({ "error": "sel 필드 없음" })))?;
            let clicked = eval_value(&format!(
                "(() => {{ const el = document.querySelector('{sel}'); if (!el) return {{found:false}}; el.click(); return {{found:true}}; }})()"
            ))?;
            Ok(Resp::Json(json!({ "clicked": clicked })))
        }
        ("GET", "/db/events") => {
            // 저장소 원본 — 전 기간 LoadRange의 고유 이벤트(반복은 1건).
            use application::chrono::{TimeZone, Utc};
            let window = application::DateRange {
                start: Utc.with_ymd_and_hms(2000, 1, 1, 0, 0, 0).unwrap().into(),
                end: Utc.with_ymd_and_hms(2100, 1, 1, 0, 0, 0).unwrap().into(),
            };
            match crate::context::ctx().service.dispatch(application::AppCommand::LoadRange(window)) {
                Ok(application::CommandEffect::Range(r)) => {
                    let mut seen = std::collections::HashSet::new();
                    let titles: Vec<String> = r
                        .items
                        .into_iter()
                        .filter(|i| seen.insert(i.event.id))
                        .map(|i| i.event.title)
                        .collect();
                    Ok(Resp::Json(json!({ "count": titles.len(), "titles": titles })))
                }
                Ok(_) => Err(("500 Internal Server Error", json!({ "error": "예상 외 효과" }))),
                Err(e) => Err(("500 Internal Server Error", json!({ "error": format!("{e:?}") }))),
            }
        }
        ("GET", "/db/settings") => {
            // 하이드레이트 키 원본 대조 — ReadSettings dispatch(서비스 경로).
            let keys: Vec<String> = HYDRATE_KEYS.iter().map(|k| k.to_string()).collect();
            match crate::context::ctx().service.dispatch(
                application::AppCommand::ReadSettings(keys),
            ) {
                Ok(application::CommandEffect::SettingsSnapshot(kv)) => Ok(Resp::Json(json!({
                    "settings": kv.into_iter()
                        .filter_map(|(k, v)| v.map(|v| (k, v)))
                        .collect::<serde_json::Map<String, Value>>()
                }))),
                Ok(_) => Err(("500 Internal Server Error", json!({ "error": "예상 외 효과" }))),
                Err(e) => Err(("500 Internal Server Error", json!({ "error": format!("{e:?}") }))),
            }
        }
        ("POST", "/dispatch") => dispatch_route(req),
        ("POST", "/key") => {
            let body: Value = serde_json::from_slice(&req.body)
                .map_err(|_| ("400 Bad Request", json!({ "error": "본문은 JSON" })))?;
            let raw = body
                .get("key")
                .and_then(Value::as_str)
                .ok_or(("400 Bad Request", json!({ "error": "key 필드 없음" })))?;
            let key = parse_key(raw)
                .ok_or(("400 Bad Request", json!({ "error": "지원하지 않는 key" })))?;
            let ctrl = body.get("ctrl").and_then(Value::as_bool).unwrap_or(false);
                                        let shift = body.get("shift").and_then(Value::as_bool).unwrap_or(false);
                            let note = body.get("note").and_then(Value::as_bool).unwrap_or(false);
                            run_on_ui(JobKind::Key { key, ctrl, shift, raw: if note { raw.to_string() } else { String::new() } }).map_err(ui_err)
        }
        ("POST", "/reset") => {
            reset_data(&crate::context::ctx().service)?;
            seed_fixture(&crate::context::ctx().service)?;
            run_on_ui(JobKind::ResetUi).map_err(ui_err)
        }
        _ => Err(("404 Not Found", json!({ "error": "알 수 없는 엔드포인트" }))),
    }
}

/// /dispatch — 드라이버용 AppCommand 주입(브리지 스레드 직접).
fn dispatch_route(req: &Request) -> Result<Resp, (&'static str, Value)> {
    let body: Value = serde_json::from_slice(&req.body)
        .map_err(|_| ("400 Bad Request", json!({ "error": "본문은 JSON" })))?;
    let cmd = body
        .get("cmd")
        .and_then(Value::as_str)
        .ok_or(("400 Bad Request", json!({ "error": "cmd 필드 없음" })))?;
    // ctx 접근은 유효 cmd 검증 후(단위 테스트 무 AppContext 환경 방어).
    if cmd == "seed" || cmd == "seed_stress" {
        let service = &crate::context::ctx().service;
        if cmd == "seed" { seed_fixture(service)? } else { seed_stress(service)? }
        // 브리지 스레드 쓰기는 UI version을 올리지 않는다 — 화면 반영.
        let _ = run_on_ui(JobKind::Refresh);
        return Ok(Resp::Json(json!({ "ok": true })));
    }
    if cmd == "event_in" {
        // 지금 기준 상대 시각 timed 일정 — 상태바 카운트다운 시나리오(S11).
        // {minutes: 시작까지 분(음수=이미 시작), duration: 분, title}
        let service = &crate::context::ctx().service;
        let minutes = body.get("minutes").and_then(Value::as_i64).unwrap_or(10);
        let duration = body.get("duration").and_then(Value::as_i64).unwrap_or(30).max(1);
        let title = body.get("title").and_then(Value::as_str).unwrap_or("상대 시각 일정").to_string();
        create_relative_event(service, minutes, duration, &title)?;
        let _ = run_on_ui(JobKind::Refresh);
        return Ok(Resp::Json(json!({ "ok": true })));
    }
    if cmd == "import_ics" {
        // 파일 선택 대화상자 없이 경로로 가져오기(S28).
        let path = body.get("path").and_then(Value::as_str).unwrap_or_default().to_string();
        let _ = run_on_ui(JobKind::ImportIcs(path));
        return Ok(Resp::Json(json!({ "ok": true })));
    }
    if cmd == "seed_month" {
        // 새 로컬 캘린더 하나를 만들고 지정 월을 임의 일정으로 빽빽이 채운다
        // ({title?, year?, month?}) — 밀도·겹침 레이아웃 확인용. 결정적(고정 시드).
        let service = &crate::context::ctx().service;
        let title = body.get("title").and_then(Value::as_str).unwrap_or("10월 샘플 일정").to_string();
        let year = body.get("year").and_then(Value::as_i64).unwrap_or(2026) as i32;
        let month = body.get("month").and_then(Value::as_u64).unwrap_or(10) as u32;
        let n = seed_month(service, &title, year, month)?;
        let _ = run_on_ui(JobKind::Refresh);
        return Ok(Resp::Json(json!({ "ok": true, "events": n })));
    }
    if cmd == "seed_categories" {
        // 카테고리 보충 + 지정 캘린더({calendar})의 일정에 제목 기반 배정.
        // 이름이 같은 카테고리는 새로 만들지 않고 재사용한다(재실행 안전).
        let service = &crate::context::ctx().service;
        let calendar = body.get("calendar").and_then(Value::as_str).unwrap_or("10월 샘플 일정").to_string();
        let (made, assigned) = seed_categories(service, &calendar)?;
        let _ = run_on_ui(JobKind::Refresh);
        return Ok(Resp::Json(json!({ "ok": true, "created": made, "assigned": assigned })));
    }
    if cmd == "seed_notes" {
        // 문서·스크린샷용 합성 자유 메모(마크다운) — 실제 노트와 무관한 고정 문구.
        let service = &crate::context::ctx().service;
        let n = seed_notes(service)?;
        let _ = run_on_ui(JobKind::Refresh);
        return Ok(Resp::Json(json!({ "ok": true, "notes": n })));
    }
    if cmd == "life_csv" {
        // 생활 CSV 텍스트(내보내기 형식) 적용 — 파일 대화상자 없이 합성 데이터 주입.
        let text = body.get("text").and_then(Value::as_str).unwrap_or_default().to_string();
        return run_on_ui(JobKind::LifeCsv(text)).map_err(ui_err);
    }
    if cmd == "focus" {
        let secs = body.get("seconds").and_then(Value::as_i64).unwrap_or(2).clamp(1, 3600);
        return run_on_ui(JobKind::Focus(secs)).map_err(ui_err);
    }
    if cmd == "widget_hover" {
        // hover-reveal 검증 — 커서 폴링 대신 호버 강제({on: true|false|null}).
        crate::widget::set_hover_override(body.get("on").and_then(Value::as_bool));
        return Ok(Resp::Json(json!({ "ok": true })));
    }
    let effect = match cmd {
        "update_setting" => {
            let service = &crate::context::ctx().service;
            let key =
                body.get("key").and_then(Value::as_str).unwrap_or_default().to_string();
            let value = body.get("value").cloned().unwrap_or(Value::Null);
            service.dispatch(application::AppCommand::UpdateSettings(
                application::UpdateSettingsInput { key, value, expected_version: None },
            ))
        }
        "set_overlay" => {
            let service = &crate::context::ctx().service;
            let mode = body.get("mode").and_then(Value::as_str).unwrap_or("Widget");
            let mode = match mode {
                "Disabled" => application::OverlayMode::Disabled,
                "DesktopLocked" => application::OverlayMode::DesktopLocked,
                _ => application::OverlayMode::Widget,
            };
            service.dispatch(application::AppCommand::SetOverlayMode(mode))
        }
        _ => return Err(("400 Bad Request", json!({ "error": "알 수 없는 cmd" }))),
    };
    match effect {
        // SetOverlayMode 효과는 UI 경로(dispatch_write)와 같은 overlay_effect
        // 버스로 발행 — 위젯 창 생성·소멸(S7).
        Ok(application::CommandEffect::Overlay(o)) => {
            crate::overlay_effect::publish(o);
            Ok(Resp::Json(json!({ "ok": true })))
        }
        Ok(_) => {
            if cmd == "update_setting" {
                let _ = run_on_ui(JobKind::RehydrateSettings);
            }
            Ok(Resp::Json(json!({ "ok": true })))
        }
        Err(e) => Err(("500 Internal Server Error", json!({ "error": format!("{e:?}") }))),
    }
}

fn create_relative_event(
    service: &application::ApplicationService,
    minutes: i64,
    duration: i64,
    title: &str,
) -> Result<(), (&'static str, Value)> {
    use application::chrono::{Duration, Timelike, Utc};
    let err = |e: String| ("500 Internal Server Error", json!({ "error": e }));
    let _ = service.dispatch(application::AppCommand::EnsureLocalCalendar);
    let cal = match service.dispatch(application::AppCommand::ListCalendars) {
        Ok(application::CommandEffect::Calendars(c)) => c.into_iter().next(),
        _ => None,
    }
    .ok_or_else(|| err("캘린더 없음".into()))?;
    let tz = crate::context::ctx().view_tz.clone();
    let now = Utc::now().with_timezone(&tz.tz());
    let now = now.with_second(0).and_then(|t| t.with_nanosecond(0)).unwrap_or(now);
    let start = (now + Duration::minutes(minutes)).fixed_offset();
    let end = start + Duration::minutes(duration);
    let when = application::EventTime::timed(start, end, tz).map_err(|e| err(format!("{e:?}")))?;
    let mut ev = domain::Event::new(domain::EventId::generate(), cal.source.clone(), cal.id, title, when);
    // "제목 | 장소" 형식이면 장소 분리(S23 회의 링크).
    if let Some((t, loc)) = title.split_once(" | ") {
        ev.title = t.to_string();
        ev.location = Some(domain::Location::new(loc));
    }
    service
        .dispatch(application::AppCommand::CreateEvent(application::CreateEventInput { event: ev }))
        .map_err(|e| err(format!("{e:?}")))?;
    Ok(())
}

/// `/key` 문자열 → 단축키. 단일 문자, `ArrowLeft`/`Left`, `ArrowRight`/
/// `Right`, `Escape`/`Esc`.
pub fn parse_key(raw: &str) -> Option<crate::views::ShortcutKey> {
    use crate::views::ShortcutKey;
    match raw {
        "ArrowLeft" | "Left" => Some(ShortcutKey::Left),
        "ArrowRight" | "Right" => Some(ShortcutKey::Right),
        "Escape" | "Esc" => Some(ShortcutKey::Escape),
        "Undo" => Some(ShortcutKey::Undo),
        "Redo" => Some(ShortcutKey::Redo),
        "PageUp" => Some(ShortcutKey::Left),
        "PageDown" => Some(ShortcutKey::Right),
        "Home" => Some(ShortcutKey::Char("t".into())),
        "Delete" | "Backspace" => Some(ShortcutKey::Delete),
        s if s.chars().count() == 1 => Some(ShortcutKey::Char(s.to_string())),
        _ => None,
    }
}

/// `/reset` 데이터 초기화 — 전 이벤트·할 일 삭제(service 경로). 설정은
/// 삭제 command가 없어 유지한다 — 완전 격리는 재기동(Global Constraint 3).
fn reset_data(service: &application::ApplicationService) -> Result<(), (&'static str, Value)> {
    use application::chrono::{TimeZone, Utc};
    let err = |e: String| ("500 Internal Server Error", json!({ "error": e }));
    let window = application::DateRange {
        start: Utc.with_ymd_and_hms(2000, 1, 1, 0, 0, 0).unwrap().into(),
        end: Utc.with_ymd_and_hms(2100, 1, 1, 0, 0, 0).unwrap().into(),
    };
    if let Ok(application::CommandEffect::Range(r)) =
        service.dispatch(application::AppCommand::LoadRange(window))
    {
        let mut seen = std::collections::HashSet::new();
        for item in r.items {
            if seen.insert(item.event.id) {
                service
                    .dispatch(application::AppCommand::DeleteEvent(item.event.id))
                    .map_err(|e| err(format!("{e:?}")))?;
            }
        }
    }
    if let Ok(application::CommandEffect::Tasks(tasks)) =
        service.dispatch(application::AppCommand::ListTasks)
    {
        for t in tasks {
            service
                .dispatch(application::AppCommand::DeleteTask(t.id))
                .map_err(|e| err(format!("{e:?}")))?;
        }
    }
    Ok(())
}

/// 시드 이벤트 제목 — 드라이버 단언과 공유(api.md 참조).
pub const SEED_EVENT_TITLES: [&str; 5] =
    ["시드 단일 타임드", "시드 겹침 타임드", "시드 다일 종일", "시드 자정 넘김", "시드 주간 반복"];
pub const SEED_TASK_TITLES: [&str; 3] = ["시드 할 일 1", "시드 할 일 2", "시드 완료 할 일"];

/// 고정 시드 적재 — 이벤트 5종(단일 timed·겹침 timed·다일 종일·자정 넘김·
/// 주간 반복 3회) + 할 일 3종(1건 완료), 2026-09-14~19(KST).
fn seed_fixture(
    service: &application::ApplicationService,
) -> Result<(), (&'static str, Value)> {
    use application::chrono::{FixedOffset, TimeZone};
    let tz = crate::context::ctx().view_tz.clone();
    // 로컬 기본 캘린더 확보(EnsureLocalCalendar 멱등).
    if let Err(e) = service.dispatch(application::AppCommand::EnsureLocalCalendar) {
        return Err(("500 Internal Server Error", json!({ "error": format!("{e:?}") })));
    }
    let calendars = match service.dispatch(application::AppCommand::ListCalendars) {
        Ok(application::CommandEffect::Calendars(cals)) => cals,
        _ => return Err(("500 Internal Server Error", json!({ "error": "캘린더 조회 실패" }))),
    };
    let Some(cal) = calendars.first() else {
        return Err(("500 Internal Server Error", json!({ "error": "캘린더 없음" })));
    };
    let offset = FixedOffset::east_opt(9 * 3600).expect("KST");
    let mk_event = |title: &str, when: application::EventTime| {
        domain::Event::new(
            domain::EventId::generate(),
            cal.source.clone(),
            cal.id,
            title,
            when,
        )
    };
    let d = |m: u32, day: u32| application::NaiveDate::from_ymd_opt(2026, m, day).expect("시드 날짜");
    let kst = |d: u32, h: u32, mi: u32| {
        offset.with_ymd_and_hms(2026, 9, d, h, mi, 0).unwrap()
    };
    let timed = |s: application::chrono::DateTime<FixedOffset>, mins: i64| {
        application::EventTime::timed(s, s + application::chrono::Duration::minutes(mins), tz.clone())
            .expect("시드 timed")
    };
    let mut recurring = mk_event(SEED_EVENT_TITLES[4], timed(kst(14, 10, 0), 60));
    let mut rule = domain::Recurrence::new(domain::Frequency::Weekly, 1).expect("주간 규칙");
    rule.count = Some(3);
    recurring.recurrence = Some(rule);
    let events = vec![
        mk_event(SEED_EVENT_TITLES[0], timed(kst(16, 10, 0), 60)),
        mk_event(SEED_EVENT_TITLES[1], timed(kst(16, 10, 30), 60)),
        mk_event(
            SEED_EVENT_TITLES[2],
            application::EventTime::all_day(d(9, 17), d(9, 20)).expect("시드 allday"),
        ),
        mk_event(SEED_EVENT_TITLES[3], timed(kst(18, 23, 30), 60)),
        recurring,
    ];
    for ev in events {
        if let Err(e) = service.dispatch(application::AppCommand::CreateEvent(
            application::CreateEventInput { event: ev },
        )) {
            return Err(("500 Internal Server Error", json!({ "error": format!("{e:?}") })));
        }
    }
    let account = cal.source.account_id;
    for (i, title) in SEED_TASK_TITLES.iter().enumerate() {
        let created = service.dispatch(application::AppCommand::CreateTask(
            application::CreateTaskInput {
                account_id: account,
                title: title.to_string(),
                notes: None,
                due: Some(d(9, 18)),
                tasklist: None,
                parent: None,
            },
        ));
        match created {
            Ok(application::CommandEffect::TaskCreated(t)) if i == 2 => {
                if let Err(e) = service.dispatch(application::AppCommand::CompleteTask(t.id)) {
                    return Err(("500 Internal Server Error", json!({ "error": format!("{e:?}") })));
                }
            }
            Ok(_) => {}
            Err(e) => {
                return Err(("500 Internal Server Error", json!({ "error": format!("{e:?}") })))
            }
        }
    }
    Ok(())
}

/// 레이아웃 스트레스 시드 — 밀집 셀·긴 제목·겹치는 다일·주 경계 횡단(2026-09).
/// 월/주/일 뷰가 깨지는 경계 조건을 재현하는 고정 데이터.
/// 새 로컬 캘린더 + 한 달 치 임의 일정. 평일 4~6건(겹침 포함)·주말 2~3건,
/// 며칠짜리 종일 일정 몇 개. LCG 고정 시드라 재실행해도 같은 모양이다.
fn seed_month(
    service: &application::ApplicationService,
    cal_title: &str,
    year: i32,
    month: u32,
) -> Result<usize, (&'static str, Value)> {
    use application::chrono::{Datelike, Duration, FixedOffset, TimeZone};
    let err = |e: String| ("500 Internal Server Error", json!({ "error": e }));
    let tz = crate::context::ctx().view_tz.clone();
    let cal = match service.dispatch(application::AppCommand::CreateCalendar(
        application::CreateCalendarInput { title: cal_title.to_string(), color: "#14B8A6".to_string() },
    )) {
        Ok(application::CommandEffect::Calendar(c)) => c,
        other => return Err(err(format!("캘린더 생성 실패: {other:?}"))),
    };
    let kst = FixedOffset::east_opt(9 * 3600).expect("KST");
    let mut seed: u64 = 20261006;
    let mut rnd = move |n: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    const TITLES: [&str; 24] = [
        "팀 스탠드업", "디자인 리뷰", "고객 미팅", "주간 회의", "코드 리뷰", "1:1 면담", "점심 약속",
        "치과 예약", "운동", "스프린트 계획", "기획 회의", "독서 모임", "병원 검진", "장보기",
        "영어 스터디", "배포 점검", "채용 면접", "세미나", "저녁 약속", "프로젝트 동기화",
        "교육 이수", "보고서 작성", "정산 마감", "산책",
    ];
    let first = application::NaiveDate::from_ymd_opt(year, month, 1).ok_or_else(|| err("월 오류".into()))?;
    let mut day = first;
    let mut specs: Vec<(String, application::EventTime)> = Vec::new();
    while day.month() == month {
        let weekend = day.weekday().number_from_monday() >= 6;
        let count = if weekend { 2 + rnd(2) } else { 4 + rnd(3) };
        for _ in 0..count {
            let hour = 8 + rnd(13) as u32;
            let minute = [0u32, 15, 30, 45][rnd(4) as usize];
            let mins = [30i64, 45, 60, 90, 120][rnd(5) as usize];
            let start = kst
                .with_ymd_and_hms(day.year(), day.month(), day.day(), hour, minute, 0)
                .single()
                .ok_or_else(|| err("시각 오류".into()))?;
            let when = application::EventTime::timed(start, start + Duration::minutes(mins), tz.clone())
                .map_err(|e| err(format!("{e:?}")))?;
            specs.push((TITLES[rnd(TITLES.len() as u64) as usize].to_string(), when));
        }
        day = day.succ_opt().ok_or_else(|| err("날짜 오류".into()))?;
    }
    for (title, from, len) in [
        ("출장 — 부산", 7u32, 3i64), ("연차", 13, 2), ("프로젝트 집중 주간", 19, 5), ("워크숍", 26, 2),
    ] {
        if let Some(a) = application::NaiveDate::from_ymd_opt(year, month, from) {
            let when = application::EventTime::all_day(a, a + Duration::days(len)).map_err(|e| err(format!("{e:?}")))?;
            specs.push((title.to_string(), when));
        }
    }
    let total = specs.len();
    for (title, when) in specs {
        let ev = domain::Event::new(domain::EventId::generate(), cal.source.clone(), cal.id, &title, when);
        service
            .dispatch(application::AppCommand::CreateEvent(application::CreateEventInput { event: ev }))
            .map_err(|e| err(format!("{e:?}")))?;
    }
    Ok(total)
}

/// 카테고리 보충 + 제목→카테고리 배정. 대상은 이름이 `cal_title`인 캘린더의
/// 일정뿐이다(다른 캘린더 일정은 건드리지 않는다).
fn seed_categories(
    service: &application::ApplicationService,
    cal_title: &str,
) -> Result<(usize, usize), (&'static str, Value)> {
    use application::chrono::Duration;
    let err = |e: String| ("500 Internal Server Error", json!({ "error": e }));
    let existing = match service.dispatch(application::AppCommand::ListCategories) {
        Ok(application::CommandEffect::Categories(c)) => c,
        other => return Err(err(format!("카테고리 조회 실패: {other:?}"))),
    };
    // (이름, 아이콘 키, 색) — 이미 있는 이름은 건너뛴다.
    const WANT: [(&str, &str, &str); 8] = [
        ("업무", "briefcase", "#039BE5"), ("개인", "user", "#10B981"), ("운동", "dumbbell", "#F97316"), ("약속", "calendar-check", "#EC4899"),
        ("건강", "heart", "#EF4444"), ("공부", "book", "#8B5CF6"), ("쇼핑", "cart", "#EAB308"),
        ("여행", "plane", "#06B6D4"),
    ];
    let mut by_name: std::collections::HashMap<String, domain::CategoryId> =
        existing.iter().map(|c| (c.name.clone(), c.id)).collect();
    let mut made = 0usize;
    for (name, icon, color) in WANT {
        if by_name.contains_key(name) {
            continue;
        }
        match service.dispatch(application::AppCommand::CreateCategory(application::usecases::manage_categories::CreateCategoryInput {
            name: name.to_string(), icon: icon.to_string(), color: color.to_string(),
        })) {
            Ok(application::CommandEffect::Category(c)) => {
                by_name.insert(c.name.clone(), c.id);
                made += 1;
            }
            other => return Err(err(format!("카테고리 생성 실패({name}): {other:?}"))),
        }
    }
    let cal = match service.dispatch(application::AppCommand::ListCalendars) {
        Ok(application::CommandEffect::Calendars(c)) => c.into_iter().find(|c| c.title == cal_title),
        _ => None,
    }
    .ok_or_else(|| err(format!("캘린더 없음: {cal_title}")))?;
    let tz = crate::context::ctx().view_tz.clone();
    let lo = application::NaiveDate::from_ymd_opt(2026, 9, 20).expect("날짜");
    let window = application::DateRange {
        start: tz.resolve_wall_clock(lo.and_hms_opt(0, 0, 0).expect("자정")),
        end: tz.resolve_wall_clock((lo + Duration::days(60)).and_hms_opt(0, 0, 0).expect("자정")),
    };
    let items = match service.dispatch(application::AppCommand::LoadRange(window)) {
        Ok(application::CommandEffect::Range(r)) => r.items,
        other => return Err(err(format!("범위 조회 실패: {other:?}"))),
    };
    let cat_of = |title: &str| -> &'static str {
        match title {
            "독서 모임" | "영어 스터디" | "세미나" | "교육 이수" => "공부",
            "치과 예약" | "병원 검진" => "건강",
            "운동" | "산책" => "운동",
            "점심 약속" | "저녁 약속" => "약속",
            "장보기" => "쇼핑",
            "연차" => "개인",
            t if t.starts_with("출장") => "여행",
            _ => "업무",
        }
    };
    let mut assigned = 0usize;
    let mut seen = std::collections::HashSet::new();
    for it in items.iter().filter(|i| i.event.calendar_id == cal.id) {
        if !seen.insert(it.event.id) {
            continue; // 같은 일정의 다른 회차
        }
        let Some(cid) = by_name.get(cat_of(&it.event.title)).copied() else { continue };
        service
            .dispatch(application::AppCommand::SetEventCategory { event_id: it.event.id, category_id: Some(cid) })
            .map_err(|e| err(format!("{e:?}")))?;
        assigned += 1;
    }
    Ok((made, assigned))
}

fn seed_notes(service: &application::ApplicationService) -> Result<usize, (&'static str, Value)> {
    use application::chrono::{FixedOffset, TimeZone};
    let kst = FixedOffset::east_opt(9 * 3600).expect("KST");
    let day = application::NaiveDate::from_ymd_opt(2026, 10, 6).expect("날짜");
    let notes: [(&str, &str); 6] = [
        ("주간 회의 안건 정리", "# 주간 회의 안건\n\n- [x] 지난 주 액션 아이템 점검\n- [x] 10월 릴리스 일정 확정\n- [ ] 디자인 리뷰 피드백 반영\n- [ ] 배포 체크리스트 갱신\n\n## 결정 사항\n\n| 항목 | 담당 | 기한 |\n|---|---|---|\n| 릴리스 후보 빌드 | 팀 A | 10/14 |\n| 문서 정리 | 팀 B | 10/18 |\n\n> 다음 회의는 **10월 13일** 오전 10시.\n"),
        ("파스타 레시피", "# 토마토 바질 파스타\n\n1. 물 1L에 소금 10g을 넣고 면을 8분 삶는다\n2. 마늘 3쪽을 올리브유에 볶는다\n3. 토마토소스를 넣고 5분간 졸인다\n4. 면과 바질을 넣어 마무리\n\n*팁: 면수 한 국자를 소스에 넣으면 농도가 맞는다.*\n"),
        ("여행 준비물 점검", "# 제주 2박 3일\n\n- [x] 항공권 예매\n- [x] 숙소 예약\n- [ ] 렌터카\n- [ ] 우산 · 보조배터리\n\n## 일정\n\n**1일차** 공항 → 협재 해변 → 흑돼지 저녁\n**2일차** 한라산 둘레길 → 카페 투어\n"),
        ("운동 루틴 기록", "# 주 4회 루틴\n\n| 요일 | 운동 | 시간 |\n|---|---|---|\n| 월 | 상체 | 50분 |\n| 수 | 하체 | 50분 |\n| 금 | 러닝 5km | 35분 |\n| 일 | 스트레칭 | 20분 |\n"),
        ("읽고 싶은 책 목록", "# 읽을 책\n\n- 데이터 중심 애플리케이션 설계\n- 클린 아키텍처\n- 보통의 존재\n- 달러구트 꿈 백화점\n"),
        ("아이디어 스크래치", "# 아이디어\n\n```rust\nfn main() {\n    println!(\"hello, calendar\");\n}\n```\n\n#아이디어 #메모\n"),
    ];
    let err = |e: String| ("500 Internal Server Error", json!({ "error": e }));
    // 폴더(+레일 아이콘) — 노트 순서와 1:1. 아이콘 키는 icons::FOLDER_ICONS 중 하나.
    const FOLDERS: [(&str, &str); 6] = [
        ("업무", "briefcase"), ("요리", "utensils"), ("여행", "plane"),
        ("운동", "heart"), ("독서", "book"), ("아이디어", "lightbulb"),
    ];
    let mut folder_ids = Vec::new();
    let mut icons = crate::notes::FolderIcons::new();
    for (name, icon) in FOLDERS {
        match service.dispatch(application::AppCommand::CreateFolder { name: name.to_string(), parent: None }) {
            Ok(application::CommandEffect::Folder(f)) => {
                icons.insert(f.id, icon.to_string());
                folder_ids.push(f.id);
            }
            other => return Err(err(format!("폴더 생성 실패({name}): {other:?}"))),
        }
    }
    // 노트 → 폴더(제목 순서: 회의→업무, 파스타→요리, 여행→여행, 운동→운동, 책→독서, 스크래치→아이디어).
    let folder_of = [0usize, 1, 2, 3, 4, 5];
    let mut n = 0;
    for (i, (title, body)) in notes.iter().enumerate() {
        let now = kst.with_ymd_and_hms(2026, 10, 6, 9 + i as u32, 10, 0).single().expect("시각");
        let note = domain::Note::new(domain::NoteKind::Memo, day, None, *title, *body, now);
        let id = note.id;
        service
            .dispatch(application::AppCommand::SaveNote(note))
            .map_err(|e| err(format!("{e:?}")))?;
        service
            .dispatch(application::AppCommand::SetNoteFolder { id, folder: Some(folder_ids[folder_of[i]]) })
            .map_err(|e| err(format!("{e:?}")))?;
        n += 1;
    }
    if !crate::notes::write_folder_icons(&icons) {
        return Err(err("폴더 아이콘 저장 실패".into()));
    }
    Ok(n)
}

fn seed_stress(
    service: &application::ApplicationService,
) -> Result<(), (&'static str, Value)> {
    use application::chrono::{FixedOffset, TimeZone};
    let tz = crate::context::ctx().view_tz.clone();
    if let Err(e) = service.dispatch(application::AppCommand::EnsureLocalCalendar) {
        return Err(("500 Internal Server Error", json!({ "error": format!("{e:?}") })));
    }
    let calendars = match service.dispatch(application::AppCommand::ListCalendars) {
        Ok(application::CommandEffect::Calendars(cals)) => cals,
        _ => return Err(("500 Internal Server Error", json!({ "error": "캘린더 조회 실패" }))),
    };
    let Some(cal) = calendars.first() else {
        return Err(("500 Internal Server Error", json!({ "error": "캘린더 없음" })));
    };
    let kst = FixedOffset::east_opt(9 * 3600).expect("KST");
    let d = |m: u32, day: u32| application::NaiveDate::from_ymd_opt(2026, m, day).expect("날짜");
    let timed = |day: u32, h: u32, mi: u32, mins: i64| {
        let s = kst.with_ymd_and_hms(2026, 9, day, h, mi, 0).unwrap();
        application::EventTime::timed(s, s + application::chrono::Duration::minutes(mins), tz.clone())
            .expect("stress timed")
    };
    let mut specs: Vec<(String, application::EventTime)> = vec![
        ("분기 전사 워크숍 — 아주 긴 제목이 셀 폭을 밀어내는지 확인하는 이벤트".into(),
         application::EventTime::all_day(d(9, 21), d(9, 26)).expect("ad")),
        ("출장".into(), application::EventTime::all_day(d(9, 23), d(10, 1)).expect("ad")),
        ("휴가".into(), application::EventTime::all_day(d(9, 24), d(9, 25)).expect("ad")),
        ("월말 마감 주간".into(), application::EventTime::all_day(d(9, 28), d(10, 3)).expect("ad")),
        ("긴제목없는띄어쓰기없는문자열ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".into(), timed(10, 9, 0, 60)),
    ];
    for (i, (h, m)) in [(9, 0), (9, 30), (10, 0), (11, 0), (13, 0), (14, 30), (16, 0), (18, 0)]
        .iter()
        .enumerate()
    {
        specs.push((format!("회의 {} — 프로젝트 동기화 미팅", i + 1), timed(22, *h, *m, 90)));
    }
    for (i, (h, m)) in [(10, 0), (10, 0), (10, 15), (10, 30)].iter().enumerate() {
        specs.push((format!("겹침 {}", i + 1), timed(29, *h, *m, 60)));
    }
    for (title, when) in specs {
        let ev = domain::Event::new(domain::EventId::generate(), cal.source.clone(), cal.id, &title, when);
        if let Err(e) = service.dispatch(application::AppCommand::CreateEvent(
            application::CreateEventInput { event: ev },
        )) {
            return Err(("500 Internal Server Error", json!({ "error": format!("{e:?}") })));
        }
    }
    Ok(())
}

/// 하이드레이트 키 원본(views.rs register_settings_hydrate와 동일 목록).
const HYDRATE_KEYS: [&str; 58] = [
    "weekMon", "t24", "overlapThreshold", "theme", "accent", "sbsOrder", "alertsEnabled",
    "alertSound", "defaultAlertMin", "dndEnabled", "dndStart", "dndEnd", "allDayAlert",
    "widgetOrder", "widgetCollapsed", "widgetHidden", "showWeekend", "showDeclined",
    "showWeekNum", "designTheme", "colorTheme", "font", "radius", "monthWeeks", "hourHeight", "focusLog", "calendarSets", "globalQuickAdd", "widgetCalendars", "modulePalette", "moduleBlocking", "moduleInsights", "view", "uiZoom",
    "showLunar", "showSolarTerms", "showHolidaysKr", "widgetOpacity", "widgetHoverOpacity",
    "widgetOnTop", "widgetClickThrough", "secondaryTz", "widgetBgOnly", "appOpacity", "appBgOnly", "appHoverReveal", "ddayEvents", "workStart", "workEnd", "workShade", "defaultDuration", "eventTemplates", "newEventOn", "linkedAccounts", "googleClientId",
    "lifeCalBills", "lifeCalSubs", "lifeCalBirthdays",
];

/// evaluate_script 결과에서 값만 추출(봉투 ok 판정 포함).
fn eval_value(js: &str) -> Result<Value, (&'static str, Value)> {
    let resp = run_on_ui(JobKind::Eval(js.to_string())).map_err(ui_err)?;
    let Resp::Json(v) = resp else {
        return Err(("500 Internal Server Error", json!({ "error": "예상 외 응답" })));
    };
    if v.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(v.get("value").cloned().unwrap_or(Value::Null))
    } else {
        Err((
            "500 Internal Server Error",
            json!({ "error": v.get("error").and_then(Value::as_str).unwrap_or("평가 오류") }),
        ))
    }
}

fn ui_err(e: String) -> (&'static str, Value) {
    ("500 Internal Server Error", json!({ "error": e }))
}

/// evaluate_script 결과를 JSON으로 회수하는 래퍼 — 예외도 JSON 봉투로.
fn wrap_json_result(js: &str) -> String {
    let escaped = js.replace('\\', "\\\\").replace('\'', "\\'").replace('\n', "\\n");
    format!(
        "(() => {{ try {{ const __r = eval('{escaped}'); return JSON.stringify({{ok:true, value:__r === undefined ? null : __r}}); }} catch(e) {{ return JSON.stringify({{ok:false, error:String(e)}}); }} }})()"
    )
}

/// UI 스레드 작업 큐 투입 + 응답 대기.
fn run_on_ui(kind: JobKind) -> Result<Resp, String> {
    let (tx, rx) = channel();
    JOBS
        .lock()
        .expect("ui_test 큐 락")
        .push_back(Job { kind, responder: tx });
    match rx.recv_timeout(std::time::Duration::from_secs(5)) {
        Ok(result) => result,
        Err(_) => Err("UI 펌프 응답 시간 초과(앱 미기동?)".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 라우팅은_핑과_404를_가린다() {
        assert!(route(&Request {
            method: "GET".into(),
            path: "/ping".into(),
            body: vec![]
        })
        .is_ok());
        assert!(matches!(
            route(&Request { method: "GET".into(), path: "/nope".into(), body: vec![] }),
            Err(("404 Not Found", _))
        ));
    }

    #[test]
    fn eval_click_본문_검증은_큐_대기_전에_거부한다() {
        let bad = Request {
            method: "POST".into(),
            path: "/eval".into(),
            body: br#"{"notjs":1}"#.to_vec(),
        };
        assert!(matches!(route(&bad), Err(("400 Bad Request", _))));
        let click = Request {
            method: "POST".into(),
            path: "/click".into(),
            body: br#"{}"#.to_vec(),
        };
        assert!(matches!(route(&click), Err(("400 Bad Request", _))));
    }

    #[test]
    fn js_래퍼는_이스케이프를_살린다() {
        let wrapped = wrap_json_result("document.title");
        assert!(wrapped.contains("eval('document.title')"), "{wrapped}");
        let multiline = wrap_json_result("(() => {\n  return 1;\n})()");
        assert!(!multiline.contains('\n'), "개행 이스케이프: {multiline:?}");
    }

    #[test]
    fn 인자_파싱은_포트_데이터루트_fixture를_읽는다() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(parse_args(&a(&["calendar"])), None);
        let p = parse_args(&a(&["c", "--ui-test"])).unwrap();
        assert_eq!((p.port, p.data_dir.clone(), p.fixtures.len()), (8765, None, 0));
        let p = parse_args(&a(&[
            "c", "--ui-test", "--port", "9000", "--data-dir", "/tmp/x", "--fixture", "seed, legacy",
        ]))
        .unwrap();
        assert_eq!(p.port, 9000);
        assert_eq!(p.data_dir.as_deref(), Some(std::path::Path::new("/tmp/x")));
        assert_eq!(p.fixtures, vec!["seed".to_string(), "legacy".to_string()]);
    }

    #[test]
    fn key_파서는_단축키만_받는다() {
        use crate::views::ShortcutKey;
        assert_eq!(parse_key("w"), Some(ShortcutKey::Char("w".into())));
        assert_eq!(parse_key("Esc"), Some(ShortcutKey::Escape));
        assert_eq!(parse_key("ArrowLeft"), Some(ShortcutKey::Left));
        assert_eq!(parse_key("F5"), None);
        assert!(matches!(
            route(&Request { method: "POST".into(), path: "/key".into(), body: br#"{"key":"F5"}"#.to_vec() }),
            Err(("400 Bad Request", _))
        ));
    }

    #[test]
    fn 레거시_fixture는_이관_계약_포맷이다() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("PlanB Calendar");
        write_legacy_fixture(&root).unwrap();
        let inv = migration::legacy::scan_legacy_roots(&[root]);
        assert!(inv.found.len() >= 3, "app-data·ui-settings·widgets 탐지: {:?}", inv.found);
        // legacy 루트 오버라이드 — ui-test는 실 사용자 루트를 읽지 않는다.
        let args = UiTestArgs { port: 1, data_dir: None, fixtures: vec![] };
        assert_eq!(legacy_roots_override(&args, dir.path()), Some(vec![]));
    }

    #[test]
    fn dispatch_알수없는_cmd는_거부다() {
        assert!(matches!(
            route(&Request {
                method: "POST".into(),
                path: "/dispatch".into(),
                body: br#"{"cmd":"nuke"}"#.to_vec(),
            }),
            Err(("400 Bad Request", _))
        ));
    }
}
