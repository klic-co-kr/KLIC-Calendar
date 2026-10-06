//! # calendar — app crate = composition root (PRD §5·§6, §22 step 6)
//!
//! 이 crate가 하는 것은 **조립**뿐이다(§7 — 비즈니스 호출·저장소 직접
//! 질의 금지):
//!
//! 1. 데이터 루트 결정(early access 별도 루트 가칭 `%APPDATA%/Calendar-RS`,
//!    병록 규칙 §28.1 — 레거시 루트와 이름이 달라 접촉 없음. 크레이트명과
//!    달리 **브랜딩 없는 중립명**을 쓴다 — 레거시 브랜딩은 UI에서 제거됐다)
//! 2. `storage::Store::open` — WAL 개시 + 마이그레이션 부팅 1회(§7.1)
//! 3. port 구현체를 [`ApplicationPorts`]에 주입해 [`ApplicationService`] 조립
//!    — Phase 4는 provider 미연결(빈 registry)
//! 4. Dioxus desktop launch(§22 step 6 — shell + MonthView read path)
//!
//! 실행 모델(§7.1·§10.2): 전 API는 동기 + std::thread다. UI 스레드를 막지
//! 않아야 하는 부팅 복원(§15)·15초 폴링 루프(§32.1)는 전용 std thread에서
//! 돈다.
#![windows_subsystem = "windows"]

mod components;
mod editor_bridge;
mod image_import;
mod locale;
mod migrate;
mod ai_settings;
mod net;
mod external;
mod export;
mod accounts;
mod privacy;
mod notes;
mod icons;
mod note_recovery;
mod key_route;
mod note_styles;
mod note_tabs;
mod note_render;
mod issues;
mod life_icons;
mod life_export;
mod life_import;
mod life_avatars;
mod life_presets;
mod weekly;
mod accounts_store;
mod context;
mod notify;
mod overlay_effect;
mod single_instance;
mod sound;
mod state;
mod styles;
#[cfg(feature = "uitest")]
mod ui_test;
mod theme;
mod toast;
// macOS에선 트레이 훅이 게이트돼 있어(views.rs 판정 기록 — muda 이중
// 버전 Obj-C 클래스 충돌) 이 모듈 전체가 미사용이 된다. 단일 소스 유지를
// 위해 컴파일은 유지하고 맥 빌드의 unused 경고만 억제한다.
#[cfg_attr(target_os = "macos", allow(unused))]
mod tray;
mod viewmodel;
mod undo;
mod views;
mod widget;

use std::sync::Arc;

use application::{
    chrono::{DateTime, FixedOffset, Utc}, sync::OutboxQueue, AppCommand, ApplicationPorts,
    ApplicationService, CommandEffect, NotificationPayload, NotificationSink,
    NOTIFICATION_POLL_INTERVAL, StoreBillRepository, StoreCategoryRepository, StoreEventRepository,
    StoreNotificationQueue, StoreOccasionRepository, StorePersonRepository, StoreSavingGoalRepository,
    StoreSettings, StoreSubscriptionRepository, StoreTaskRepository, UpdateSettingsInput, TzName,
};
// dioxus 파사드가 desktop feature로 전체 crate을 `dioxus::desktop`으로
// 재수출한다 — 별도 `dioxus-desktop` 의존 없이 spike와 동일 API를 쓴다.
use dioxus::desktop::launch::launch_virtual_dom;
use dioxus::desktop::tao::dpi::LogicalSize;
use dioxus::desktop::{Config, WindowBuilder};
use dioxus::prelude::VirtualDom;


/// macOS 최소 네이티브 메뉴 설치 — 무장식 창이라 dioxus `with_menu`는
/// 무시되고(config.rs: decorations 게이트), 메뉴 없는 앱은 wry 0.45
/// key_down 포워더의 performKeyEquivalent에서 널 역참조 abort가 난다
/// (실측 2026-09-10 — Option+Shift+S → wkwebview/mod.rs:1023). 원시
/// NSMenu로 앱 메뉴(종료 ⌘Q)만 최소 구성 — muda 미경유라 트레이
/// muda 0.15.3과의 Obj-C 클래스 등록 충돌도 없다.
#[cfg(target_os = "macos")]
fn install_macos_menu() {
    use objc::runtime::Object;
    use objc::{class, msg_send, sel, sel_impl};
    unsafe {
        let app: *mut Object = msg_send![class!(NSApplication), sharedApplication];
        if app.is_null() {
            return;
        }
        let existing: *mut Object = msg_send![app, mainMenu];
        if !existing.is_null() {
            return; // 이미 메뉴 있음(향상된 조립 시) — 덮지 않는다.
        }
        let nsstring = |s: &str| -> *mut Object {
            let c = std::ffi::CString::new(s).expect("메뉴 제목은 NUL 없음");
            msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()]
        };
        let main_menu: *mut Object = msg_send![class!(NSMenu), new];
        let app_submenu: *mut Object = msg_send![class!(NSMenu), new];
        // ⌘R 흡수 — WKWebView 내장 reload가 dioxus DOM을 날려 백지가
        // 된다(실측 2026-09-11). 대응 action 없는 항목이라 메뉴에서도
        // 무동작, 키 등가 매치로 이벤트가 웹뷰까지 내려가지 않게만 한다.
        let block_reload: *mut Object = msg_send![class!(NSMenuItem), alloc];
        let _: () = msg_send![block_reload,
            initWithTitle: nsstring("새로고침")
            action: objc::runtime::Sel::register("noReload:")
            keyEquivalent: nsstring("r")];
        let _: () = msg_send![app_submenu, addItem: block_reload];
        let quit: *mut Object = msg_send![class!(NSMenuItem), alloc];
        let _: () = msg_send![quit,
            initWithTitle: nsstring("Calendar 종료")
            action: sel!(terminate:)
            keyEquivalent: nsstring("q")];
        let _: () = msg_send![app_submenu, addItem: quit];
        let root: *mut Object = msg_send![class!(NSMenuItem), alloc];
        let nil_action: objc::runtime::Sel = objc::runtime::Sel::register("");
        let _: () = msg_send![root,
            initWithTitle: nsstring("Calendar")
            action: nil_action
            keyEquivalent: nsstring("")];
        let _: () = msg_send![root, setSubmenu: app_submenu];
        let _: () = msg_send![main_menu, addItem: root];
        // 편집 메뉴(오려두기·복사·붙여넣기·모두 선택) — 키 등가가 있어야 WKWebView가
        // ⌘X/⌘C/⌘V/⌘A를 first responder로 전달한다. 메뉴가 없으면 웹뷰 안에서
        // 복사·붙여넣기가 동작하지 않는다(실측 2026-10-02 — 노트 편집기 이미지 붙여넣기
        // 불능의 원인). 되돌리기(⌘Z)는 넣지 않는다: 캘린더 전역 실행 취소(네이티브 키
        // 라우팅)와 충돌하며, 편집기 안의 ⌘Z는 CodeMirror 키맵이 이미 처리한다.
        let edit_menu: *mut Object = msg_send![class!(NSMenu), new];
        let _: () = msg_send![edit_menu, setTitle: nsstring("편집")];
        for (title, action, key) in [
            ("오려두기", "cut:", "x"),
            ("복사", "copy:", "c"),
            ("붙여넣기", "paste:", "v"),
            ("모두 선택", "selectAll:", "a"),
        ] {
            let item: *mut Object = msg_send![class!(NSMenuItem), alloc];
            let _: () = msg_send![item,
                initWithTitle: nsstring(title)
                action: objc::runtime::Sel::register(action)
                keyEquivalent: nsstring(key)];
            let _: () = msg_send![edit_menu, addItem: item];
        }
        let edit_root: *mut Object = msg_send![class!(NSMenuItem), alloc];
        let _: () = msg_send![edit_root,
            initWithTitle: nsstring("편집")
            action: nil_action
            keyEquivalent: nsstring("")];
        let _: () = msg_send![edit_root, setSubmenu: edit_menu];
        let _: () = msg_send![main_menu, addItem: edit_root];
        let _: () = msg_send![app, setMainMenu: main_menu];
    }
}

fn main() {
    // ── 0. UI 검증 브리지 플래그(ui-test) — 임시 데이터 루트 격리 ──
    // ego-browser 드라이버 구동 전용(계획 2026-09-14). 프로세스 수명
    // tempdir을 누수 등록해 라이프타임을 앱과 일치시킨다.
    #[cfg(feature = "uitest")]
    let ui_test_args: Option<ui_test::UiTestArgs> =
        ui_test::parse_args(&std::env::args().collect::<Vec<_>>());

    // ── 1. 데이터 루트(§28.1 병록 회피) ──
    #[allow(unused_mut)]
    let mut dir = context::data_dir();
    #[cfg(feature = "uitest")]
    if let Some(args) = &ui_test_args {
        dir = match &args.data_dir {
            // 재기동 영속성 시나리오 — 드라이버가 수명을 소유한다.
            Some(d) => d.clone(),
            None => {
                let tmp = tempfile::TempDir::new().expect("ui-test tempdir");
                Box::leak(Box::new(tmp)).path().to_path_buf()
            }
        };
    }
    if let Err(e) = std::fs::create_dir_all(&dir) {
        // 콘솔이 없는 windows subsystem — 최후 수단으로 표준 오류에도 남긴다.
        eprintln!("데이터 디렉터리 생성 실패: {e:?}");
        return;
    }
    context::init(dir.clone());

    // 단일 인스턴스 — 이미 실행 중이면 그 창을 앞으로 부르고 끝낸다.
    match single_instance::acquire(&dir) {
        Ok(single_instance::Acquire::Primary(lock)) => {
            // 잠금은 프로세스 수명 동안 유지(해제는 OS가 종료 시).
            Box::leak(Box::new(lock));
        }
        Ok(single_instance::Acquire::Secondary) => {
            context::log("SINGLE_INSTANCE secondary → 기존 창 포커스 신호 후 종료");
            return;
        }
        Err(e) => context::log(&format!("SINGLE_INSTANCE_ERR {e} — 잠금 없이 계속")),
    }

    // ── 2. SQLite open — 마이그레이션 부팅 1회(§7.1, 조립의 일부) ──
    let store = match storage::Store::open(dir.join("calendar.db")) {
        Ok(store) => Arc::new(store),
        Err(e) => {
            context::log(&format!("FATAL store_open {e:?}"));
            return;
        }
    };
    context::log(&format!("STORE_OPENED path={}", dir.join("calendar.db").display()));
    // 일일 자동 백업(Deskcal 관례) — 최근 7일치. 실패는 부팅을 막지 않는다.
    match store.daily_backup(dir.join("backups"), &chrono::Local::now().format("%Y%m%d").to_string(), 7) {
        Ok(Some(p)) => context::log(&format!("BACKUP_CREATED {}", p.display())),
        Ok(None) => {}
        Err(e) => context::log(&format!("BACKUP_ERR {e:?}")),
    }

    // ── 3. port 조립 — provider는 Phase 4에서 미연결(빈 registry) ──
    //
    // 판정 기록: 표시 존은 `Asia/Seoul` 고정. std chrono만으로 Windows
    // 기기 존의 IANA 이름을 얻을 수 없어(iana_time_zone 미도입) v1 타깃
    // 사용자 기준값을 기본으로 채택한다 — 기기 존 해석 helper는 platform
    // crate 과제(Phase 5+)로 기록한다.
    let view_tz = TzName::new("Asia/Seoul").expect("표시 존은 유효한 IANA 이름");
    // 발화 sink — service와 15초 루프의 생활 알림 pass가 같은 인스턴스를
    // 쓴다(fire_due와 같은 토스트 1차·OS 폴백 경로).
    let sink: Arc<dyn NotificationSink> = Arc::new(notify::ToastSink::new());
    let service = Arc::new(ApplicationService::new(ApplicationPorts {
        events: Arc::new(StoreEventRepository::new(store.clone())),
        categories: Arc::new(StoreCategoryRepository::new(store.clone())),
        tasks: Arc::new(StoreTaskRepository::new(store.clone())),
        // 생활 정본(v10) — 같은 Store를 5개 port로 나눠 빌려준다(경조사 v13·
        // 저축 목표 v14 포함).
        bills: Arc::new(StoreBillRepository::new(store.clone())),
        subs: Arc::new(StoreSubscriptionRepository::new(store.clone())),
        people: Arc::new(StorePersonRepository::new(store.clone())),
        occasions: Arc::new(StoreOccasionRepository::new(store.clone())),
        savings: Arc::new(StoreSavingGoalRepository::new(store.clone())),
        notes: Arc::new(application::StoreNoteRepository::new(store.clone())),
        folders: Arc::new(application::StoreFolderStore::new(store.clone())),
        tags: Arc::new(application::StoreTagStore::new(store.clone())),
        // 계정 연동 — 런타임 연결·해제 registry(accounts 모듈 소유).
        providers: accounts::init(),
        settings: Arc::new(StoreSettings::new(store.clone())),
        // D-2 큐 스왑 — §19.8 재시작 복원을 위해 SQLite 영속 큐로 교체했다.
        // InMemoryNotificationQueue는 application 테스트 전용으로 잔존한다.
        queue: Arc::new(StoreNotificationQueue::new(store.clone())),
        // D-3a 토스트 — 발화 1차 경로를 커스텀 토스트 창으로 한다(§32.1).
        // OS 폴백 전환(os_notification)은 D-3b 스코프.
        sink: sink.clone(),
        outbox: Arc::new(OutboxQueue::new(store.clone())),
        view_tz: view_tz.clone(),
    }));
    context::set(context::AppContext { service: service.clone(), view_tz: view_tz.clone() });
    context::log("SERVICE_ASSEMBLED");
    accounts::restore_all();
    accounts::spawn_periodic_sync();
    #[cfg(feature = "uitest")]
    if let Some(args) = &ui_test_args {
        ui_test::serve(args.port);
    }
    context::log("QUEUE_IMPL=sqlite");

    // ── 3.5 레거시 이관(동기 — UI settings hydrate 이전) ──
    // EnsureLocalCalendar를 먼저(이관이 로컬 계정을 찾는다 — 멱등이라
    // boot_restore의 재호출은 무해). run_legacy_migration이 UI 마운트
    // 전에 settings를 기록해야 이관 weekMon 등이 첫 화면에 반영된다.
    // 맥 개발환경(레거시 루트 없음)은 완전 no-op다.
    match service.dispatch(AppCommand::EnsureLocalCalendar) {
        Ok(_) => {}
        Err(e) => context::log(&format!("EnsureLocalCalendar 실패 — {e:?}")),
    }
    #[allow(unused_mut)]
    let mut legacy_roots = migrate::legacy_roots();
    #[cfg(feature = "uitest")]
    if let Some(args) = &ui_test_args {
        // ui-test는 실 사용자 레거시 루트를 읽지 않는다(fixture 루트만).
        legacy_roots = ui_test::legacy_roots_override(args, &dir).unwrap_or_default();
    }
    migrate::run_legacy_migration(&store, &legacy_roots);
    #[cfg(feature = "uitest")]
    if let Some(args) = &ui_test_args {
        ui_test::boot_seed(args);
    }

    boot_restore(service.clone());
    spawn_background_loop(service.clone(), sink.clone(), view_tz.clone());

    // ── 4. Dioxus shell launch(§17.1 Phase 4 완료 조건 — SQLite 스냅샷 표시) ──
    // U2 — 무장식 창(커스텀 타이틀바 components/titlebar.rs). 판정 기록:
    // tao 0.30.8은 무장식 Windows 창의 WM_NCHITTEST 히트테스트를 내장해
    // 별도 undecorated_resizing 플래그 없이 모서리 리사이즈가 동작한다
    // (registry tao event_loop.rs:2155 hit_test). 리사이즈 상실 시 복원은
    // 이 플래그 1줄 원복이다(계획 R3).
    let cfg = Config::new().with_window(
        WindowBuilder::new()
            .with_title("Calendar")
            .with_decorations(false)
            .with_inner_size(LogicalSize::new(1280.0, 820.0))
            // 최소 창 — 이보다 작으면 월 그리드(6행 × 최소 2 lane)가 배율
            // 하한(85%)에서도 들어가지 않는다(viewmodel::ui_scale·month_lanes_for).
            .with_min_inner_size(LogicalSize::new(720.0, 520.0))
            // 본체 "배경만 투명"의 전제 — 투명 창(기본 CSS 배경은 불투명이라
            // 설정을 켜기 전에는 외관 동일).
            .with_transparent(cfg!(target_os = "macos")),
    );
    #[cfg(target_os = "macos")]
    let cfg = cfg.with_background_color((0, 0, 0, 0));
    context::log("LAUNCH shell month-first");
    #[cfg(target_os = "macos")]
    install_macos_menu();
    launch_virtual_dom(VirtualDom::new(views::app), cfg);
}

/// §15·§26 부팅 복원 — overlay 상태 초기화는 app이 유일 호출자다. 결과
/// OverlayEffect는 기존 로그 마커를 유지한 채 overlay_effect 버스로
/// 송신한다(P3 — UI 스레드 drain(widget::register_drain)이 창 생성·소멸로
/// 번역한다). 조립 이후의 1회 명령 시동으로, 저장소 직접 접근이 아니다
/// (판정 기록).
///
/// §9.2 기본 캘린더 시딩 — 부팅 1회 `EnsureLocalCalendar` dispatch(멱등,
/// B-II). 실패는 로그만 남기고 부팅을 차단하지 않는다. 쓰기 UI의
/// calendar FK 게이트와 할 일 패널의 로컬 계정 원본이 이 시딩에 의존한다.
fn boot_restore(service: Arc<ApplicationService>) {
    std::thread::spawn(move || {
        match service.dispatch(AppCommand::EnsureLocalCalendar) {
            Ok(_) => context::log("BOOT_SEED ensure_local_calendar ok"),
            Err(e) => context::log(&format!("BOOT_SEED_ERR {e:?}")),
        }
        match service.dispatch(AppCommand::RestoreOverlay) {
            Ok(CommandEffect::Overlay(effect)) => {
                context::log(&format!(
                    "BOOT_RESTORE mode={:?} placement_saved={}",
                    effect.mode,
                    effect.placement.is_some()
                ));
                // P3 — 복원 결과를 위젯 drain으로 인계(로그 마커 유지).
                crate::overlay_effect::publish(effect);
            }
            Ok(_) => {}
            Err(e) => context::log(&format!("BOOT_RESTORE_ERR {e:?}")),
        }
    });
}

/// §10.4·§32.1 app 루프 — 15초 폴링으로 만료 알림 발화(`fire_due_at`)와
/// outbox 소비(`drain_outbox_at`)를 돌린다. application의 동기 API 모델
/// (§7.1)에 맞춰 std thread로 실행한다. 발화는 D-3a의 토스트 창 경로
/// ([`notify::ToastSink`] → UI 스레드 drain)로 전달된다.
///
/// 생활 마감 알림(스펙 2026-10-04 §8)도 같은 루프에서 [`fire_life_alerts`]
/// 로 발화한다 — LoadLife 재사용, 새 AppCommand 없음.
fn spawn_background_loop(
    service: Arc<ApplicationService>,
    sink: Arc<dyn NotificationSink>,
    view_tz: TzName,
) {
    let poll = NOTIFICATION_POLL_INTERVAL.to_std().expect("폴링 주기는 양수");
    std::thread::Builder::new()
        .name("calendar-background".to_string())
        .spawn(move || loop {
            std::thread::sleep(poll);
            // `fixed_offset()`의 반환은 DateTime<FixedOffset> — service의
            // 시각 주입형 API(§10.4)가 받는 타입이다.
            let now = Utc::now().fixed_offset();
            if let Err(e) = service.fire_due_at(now) {
                context::log(&format!("FIRE_DUE_ERR {e:?}"));
            }
            if let Err(e) = service.drain_outbox_at(now) {
                context::log(&format!("DRAIN_ERR {e:?}"));
            }
            fire_life_alerts(&service, sink.as_ref(), &view_tz, now);
        })
        .expect("백그라운드 루프 스레드 생성");
}

/// 생활 마감 알림 발화 pass (스펙 2026-10-04 §8) — fire_due 직후의 같은
/// 폴링 틱에서 돈다. 판정은 application의 순수 함수(`application::due_alerts`)
/// 가, 발화·중복 억제는 이 함수가 담당한다.
///
/// - **게이트** — fire_due와 같은 조립([`ApplicationService::notification_gate`])
///   으로 alertsEnabled·DND를 동일하게 존중한다. 닫혀 있으면 이번 폴링은
///   건너뛴다(dedup 미기록 — 게이트가 열리는 대로 당일 내 발사).
/// - **dedup** — settings 키 `lifeNotified|{dedup_key}`에 마지막 발사일을
///   저장한다. 저장값 == 오늘이면 스킵. settings는 SQLite 영속이라 15초
///   재폴링과 재시작 모두 당일 1회로 멱등하다.
/// - **발화** — fire_due와 같은 sink(notify::ToastSink — 토스트 1차, OS
///   폴백은 drain·sink 내부)로 보낸다. 실패 시 dedup을 기록하지 않아 다음
///   폴링이 재시도한다(fire_due의 scheduled 잔류 규약과 정합).
///   dedup **조회** 실패 시에는 발사 자체를 건너뛴다 — 조회 없이 쏘면
///   실패가 지속되는 동안 15초마다 재발사된다(스팸 방지 폴백).
///
/// [`NotificationPayload`]의 `event_id`는 생활 알림에 없는 개념이라 채움값
/// (무작위 ULID)이다 — 토스트 표시는 title·fire_at만 읽고, 스누즈는 queue에
/// 없는 id라 NotFound로 조용히 무시된다(toast.rs 규약).
fn fire_life_alerts(
    service: &ApplicationService,
    sink: &dyn NotificationSink,
    view_tz: &TzName,
    now: DateTime<FixedOffset>,
) {
    if !service.notification_gate(now).allows() {
        return;
    }
    let life = match service.dispatch(AppCommand::LoadLife) {
        Ok(CommandEffect::Life(life)) => life,
        Ok(_) => {
            context::log("LIFE_ALERT_LOAD_ERR LoadLife 계약 밖 effect");
            return;
        }
        Err(e) => {
            context::log(&format!("LIFE_ALERT_LOAD_ERR {e:?}"));
            return;
        }
    };
    // 오늘 — 표시 존 기준(manage_life·GetInsights와 같은 경로).
    let today = now.with_timezone(&view_tz.tz()).date_naive();
    let alerts = application::due_alerts(&life, today);
    if alerts.is_empty() {
        return;
    }
    let keys: Vec<String> =
        alerts.iter().map(|a| format!("lifeNotified|{}", a.dedup_key)).collect();
    let today_str = today.to_string();
    // dedup 조회 — 키 일괄 1회 ReadSettings. 값은 이 모듈이 쓴 JSON 문자열
    // (발사일 ISO)이라 as_str 비교로 충분하다.
    let notified: Vec<String> = match service.dispatch(AppCommand::ReadSettings(keys.clone())) {
        Ok(CommandEffect::SettingsSnapshot(snapshot)) => snapshot
            .into_iter()
            .filter(|(k, v)| {
                v.as_ref().and_then(|v| v.as_str()) == Some(today_str.as_str())
                    && keys.iter().any(|key| key == k)
            })
            .map(|(k, _)| k)
            .collect(),
        Ok(_) => {
            context::log("LIFE_ALERT_DEDUP_READ_ERR ReadSettings 계약 밖 effect");
            return;
        }
        Err(e) => {
            context::log(&format!("LIFE_ALERT_DEDUP_READ_ERR {e:?}"));
            return;
        }
    };
    for a in alerts {
        let key = format!("lifeNotified|{}", a.dedup_key);
        if notified.iter().any(|k| k == &key) {
            continue; // 당일 이미 발사 — 재폴링·재시작 무관 스킵
        }
        let payload = NotificationPayload {
            id: key.clone(),
            event_id: application::EventId::generate(),
            title: format!("{} — {}", a.title, a.body),
            fire_at: now,
            original_date: today,
        };
        if let Err(e) = sink.fire(&payload) {
            context::log(&format!("LIFE_ALERT_FIRE_ERR key={key} {e:?}"));
            continue; // dedup 미기록 — 다음 폴링 재시도
        }
        if let Err(e) = service.dispatch(AppCommand::UpdateSettings(UpdateSettingsInput {
            key,
            value: serde_json::Value::String(today_str.clone()),
            expected_version: None, // 마지막 쓰기 승리 — dedup 값은 충돌 여지가 없다
        })) {
            context::log(&format!("LIFE_ALERT_DEDUP_WRITE_ERR {e:?}"));
        }
    }
}

#[cfg(test)]
mod life_alert_pass_tests {
    //! 생활 알림 발화 pass의 조립 수준 계약 — 게이트·당일 dedup·재시작
    //! 멱등(settings 영속). 판정 규칙 자체는 application `life_alerts`
    //! 단위 테스트가 담당한다.

    use super::*;
    use domain::{Bill, BillId};
    use std::sync::Mutex;

    /// 발화 기록 sink — 발화 결과를 메모리에 쌓는다.
    struct RecordingSink(Mutex<Vec<NotificationPayload>>);

    impl NotificationSink for RecordingSink {
        fn fire(&self, payload: &NotificationPayload) -> application::AppResult<()> {
            self.0.lock().expect("기록 잠금").push(payload.clone());
            Ok(())
        }
    }

    /// main()과 같은 port 조립 — store 파일만 tempdir로 격리한다. 같은
    /// 경로를 다시 열면 재시작 시뮬레이션이다.
    fn assemble_service(dir: &std::path::Path) -> Arc<ApplicationService> {
        let store =
            Arc::new(storage::Store::open(dir.join("life-alert.db")).expect("store 열기"));
        Arc::new(ApplicationService::new(ApplicationPorts {
            events: Arc::new(StoreEventRepository::new(store.clone())),
            categories: Arc::new(application::StoreCategoryRepository::new(store.clone())),
            tasks: Arc::new(StoreTaskRepository::new(store.clone())),
            bills: Arc::new(StoreBillRepository::new(store.clone())),
            subs: Arc::new(StoreSubscriptionRepository::new(store.clone())),
            people: Arc::new(StorePersonRepository::new(store.clone())),
            occasions: Arc::new(StoreOccasionRepository::new(store.clone())),
            savings: Arc::new(StoreSavingGoalRepository::new(store.clone())),
            notes: Arc::new(application::StoreNoteRepository::new(store.clone())),
            folders: Arc::new(application::StoreFolderStore::new(store.clone())),
            tags: Arc::new(application::StoreTagStore::new(store.clone())),
            providers: Arc::new(application::InMemoryProviderRegistry::new(Vec::new())),
            settings: Arc::new(StoreSettings::new(store.clone())),
            queue: Arc::new(StoreNotificationQueue::new(store.clone())),
            sink: Arc::new(notify::LoggingSink),
            outbox: Arc::new(OutboxQueue::new(store)),
            view_tz: TzName::new("Asia/Seoul").expect("tz"),
        }))
    }

    /// 결정적 지각 — 2026-10-25 12:00 KST. today = 2026-10-25.
    fn now() -> DateTime<FixedOffset> {
        let kst = FixedOffset::east_opt(9 * 3600).expect("KST 오프셋");
        application::NaiveDate::from_ymd_opt(2026, 10, 25)
            .expect("유효한 날짜")
            .and_hms_opt(12, 0, 0)
            .expect("유효한 시각")
            .and_local_timezone(kst)
            .single()
            .expect("단일 오프셋 해석")
    }

    /// 오늘(due_day 25 = 10-25) 납기 미납 bill — D-0 발화 대상.
    fn 오늘_납기() -> Bill {
        Bill {
            id: BillId::generate(),
            name: "전기".into(),
            due_day: 25,
            amount_hint: None,
            memo: None,
            archived: false,
            tracked_on: None,
        }
    }

    #[test]
    fn 생활_알림은_당일_1회고_재시작에도_멱등하다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let view_tz = TzName::new("Asia/Seoul").expect("tz");
        let n = now();
        let service = assemble_service(dir.path());
        let bill = 오늘_납기();
        service
            .dispatch(AppCommand::LifeUpsertBill(bill.clone()))
            .expect("납기 생성");

        let recorder = RecordingSink(Mutex::new(Vec::new()));
        fire_life_alerts(&service, &recorder, &view_tz, n);
        assert_eq!(recorder.0.lock().expect("잠금").len(), 1, "당일 미납 납기 — 1회 발화");

        // dedup 키에 오늘이 기록됐다.
        let key = format!("lifeNotified|life|bill|{}|2026-10", bill.id);
        match service.dispatch(AppCommand::ReadSettings(vec![key.clone()])) {
            Ok(CommandEffect::SettingsSnapshot(snapshot)) => assert_eq!(
                snapshot[0].1.as_ref().and_then(|v| v.as_str()),
                Some("2026-10-25"),
                "settings dedup 값 = 오늘"
            ),
            other => panic!("ReadSettings 실패: {other:?}"),
        }

        // 재폴링 — 무발화.
        fire_life_alerts(&service, &recorder, &view_tz, n);
        assert_eq!(recorder.0.lock().expect("잠금").len(), 1, "같은 날 재폴링 무발화");

        // 재시작 시뮬레이션 — 같은 store 파일을 새 service로 다시 연다.
        drop(service);
        let restarted = assemble_service(dir.path());
        fire_life_alerts(&restarted, &recorder, &view_tz, n);
        assert_eq!(recorder.0.lock().expect("잠금").len(), 1, "재시작 후에도 당일 1회");
    }

    #[test]
    fn 게이트가_닫힌_폴링은_발화도_dedup도_하지_않는다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let view_tz = TzName::new("Asia/Seoul").expect("tz");
        let n = now();
        let service = assemble_service(dir.path());
        service
            .dispatch(AppCommand::UpdateSettings(UpdateSettingsInput {
                key: "alertsEnabled".into(),
                value: serde_json::json!(false),
                expected_version: None,
            }))
            .expect("alertsEnabled=false");
        service.dispatch(AppCommand::LifeUpsertBill(오늘_납기())).expect("납기 생성");

        let recorder = RecordingSink(Mutex::new(Vec::new()));
        fire_life_alerts(&service, &recorder, &view_tz, n);
        assert!(
            recorder.0.lock().expect("잠금").is_empty(),
            "게이트 닫힘 — 무발화"
        );

        // 게이트 개방 — 같은 날 안이면 바로 발화된다(억제가 놓침이 되지 않는다).
        service
            .dispatch(AppCommand::UpdateSettings(UpdateSettingsInput {
                key: "alertsEnabled".into(),
                value: serde_json::json!(true),
                expected_version: None,
            }))
            .expect("alertsEnabled=true");
        fire_life_alerts(&service, &recorder, &view_tz, n);
        assert_eq!(recorder.0.lock().expect("잠금").len(), 1, "게이트 개방 후 발화");
    }
}
