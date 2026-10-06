//! Dioxus UI — AppShell(Sidebar+Topbar+RouterOutlet)과 보기 뷰 뼈대
//! (PRD §11, §17.1 Phase 4, §22 step 6).
//!
//! 데이터 경로: 표시 변경 → `AppCommand::LoadRange` → 반환된
//! [`LoadRangeResult`]를 signal로 구독 → ViewModel 배치 후 렌더.
//! UI는 provider·저장소를 절대 직접 쓰지 않는다(§3 P0, §11.2).
//!
//! 판정 기록 2건:
//! - `dioxus_desktop` 크레이트는 의존 목록에 없지만 `dioxus 0.6`(desktop
//!   feature) 파사드가 `dioxus::desktop`으로 전체를 재수출한다 — manifest
//!   고정 지시를 유지하며 이 경로로만 접근한다(spike 선례와 동일 API).
//! - rsx `for`/`if` 본문에는 `let` 문을 쓸 수 없다(0.6 파서) — 렌더 입력
//!   은 rsx! 앞에서 전부 전개한다(*Render 구조체들).
//! - component 함수는 dioxus 관례상 파스칼 케이스다(레거시 없는 신규
//!   관례) — 모듈 단위 allow(non_snake_case).

#![allow(non_snake_case)]

use std::sync::atomic::{AtomicU64, Ordering};

use application::chrono::{Datelike, Duration, NaiveDate};
use application::{AppCommand, OccurrenceItem, OverlayMode, TzName};
use dioxus::desktop::tao::event::{ElementState, Event, WindowEvent};
use dioxus::desktop::tao::keyboard::Key;
use dioxus::desktop::{use_window, use_wry_event_handler};
use dioxus::prelude::*;

use crate::components::calendar_list::CalendarList;
use crate::components::drag;
use crate::components::grid_drag::{self, GridGhost};
use crate::components::event_editor::EventEditor;
use crate::components::mini_calendar::MiniCalendar;
use crate::components::search_box::SearchBox;
use crate::components::status_bar::StatusBar;
use crate::components::task_panel::TaskPanel;
use crate::components::titlebar::TitleBar;
use crate::context;
use crate::state::{AppMode, DragState, EventDraft, UiState, ViewKind};
use crate::styles::CSS;
use crate::theme;
#[cfg(not(target_os = "macos"))]
use crate::tray;
use crate::viewmodel;


// ---------------------------------------------------------------------------
// 루트 — AppShell
// ---------------------------------------------------------------------------

/// AppShell — hook 등록 순서 고정(tray → keyboard → load effect).
pub fn app() -> Element {
    use_context_provider(|| {
        let tz = context::ctx().view_tz.clone();
        UiState::new(viewmodel::today(&tz))
    });
    let mut ui = use_context::<UiState>();
    let desktop = use_window();

    // §32.2 tray — hook은 component 본문에서 순서대로 등록해야 한다.
    // macOS 게이트(판정 기록): 의존 그래프에 muda 0.11.5(tao/dioxus
    // 재수출 메뉴바)와 muda 0.15.3(tray-icon 0.19.3)이 공존해 둘 다
    // `MudaMenuItem` Obj-C 클래스를 등록하려다 후등록이 panic한다
    // (실측 2026-09-09 — muda-0.15.3 macos/mod.rs:934). Windows는 Obj-C
    // 경로가 없어 무증상. 트레이는 Windows 타깃 기능이므로 macOS 실행
    // (개발·UI 검증)에서만 훅 등록을 건너뛴다 — Windows 빌드 경로 불변.
    #[cfg(not(target_os = "macos"))]
    {
        tray::init_icon();
        tray::menu_hook(desktop.clone());
        tray::icon_hook(desktop.clone());
    }
    // §32.1 토스트 — 백그라운드 fire_due 스레드의 발화를 채널로 받아
    // 토스트 창을 만드는 drain 훅(D-3a, 세부는 crate::toast).
    crate::toast::register_drain(desktop.clone());
    // UI 검증 브리지 펌프(uitest feature — 미기동 시 무동작).
    #[cfg(feature = "uitest")]
    crate::ui_test::register_pump(desktop.clone(), ui);
    // §26 overlay — 부팅 복원·명령 경로의 OverlayEffect를 받아 위젯 창의
    // 생성·소멸을 하는 drain 훅(P3, 세부는 crate::widget).
    crate::widget::register_drain(desktop.clone());
    // 번들 글꼴 — `/fonts/<파일>` 요청을 theme::font_asset 고정 표에서 응답
    // (원격 글꼴 로딩 없음 — KLIC-Todak DESIGN.md §3).
    theme::use_font_handler();
    crate::note_render::use_attachment_handler();
    // 생활 인물 아바타 — 첨부와 같은 asset handler 계약(/life-avatars/…).
    crate::life_avatars::use_avatar_handler();
    // 메모 편집기 번들 — 루트에서 1회(스펙 3.1). 각 편집기는 mount만 호출.
    use_hook(|| {
        document::eval(crate::editor_bridge::BUNDLE);
    });
    // 전역 툴팁 — 웹뷰가 title 말풍선을 안 띄우므로 이벤트 위임으로 대신한다(아이콘 버튼 설명).
    use_hook(|| {
        document::eval(include_str!("../assets/tooltip.js"));
    });
    // 루트 lang — OS 로케일을 BCP47로 1회 주입(스펙 3.8d — 한자 통합 자형 선택).
    use_hook(|| {
        document::eval(&format!("document.documentElement.lang = {};", serde_json::to_string(crate::locale::current()).unwrap()));
    });
    // 노트 초안 자동 저장 — 루트에서 1회(250ms 주기).
    crate::notes::use_note_autosave();
    // 알림 바는 7초 뒤 저절로 닫힌다(같은 메시지일 때만) — 클릭마다 쌓인 문구가
    // 로그처럼 남지 않게. 오류 배너(ui.error)는 사용자가 닫을 때까지 유지.
    use_effect(move || {
        let Some(msg) = ui.notice.read().clone() else { return };
        let mut notice = ui.notice;
        spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(7)).await;
            if notice.peek().as_deref() == Some(msg.as_str()) {
                notice.set(None);
            }
        });
    });
    // 전역 빠른 추가(Fantastical mini window) — 어느 앱에서든 Ctrl+Alt+Space → 창 앞으로 +
    // 팔레트("내일 3시 회의"). 훅은 무조건 등록하고 설정은 핸들러에서 본다(조건부 훅 금지).
    // 다른 인스턴스가 이미 잡았으면 등록 실패 — 로그만 남긴다.
    {
        let desktop = desktop.clone();
        // 검증 빌드는 다른 조합 — 테스트 키 주입이 사용자가 띄운 본 앱을 깨우지 않게.
        let chord = if cfg!(feature = "uitest") { "Ctrl+Alt+Shift+Space" } else { "Ctrl+Alt+Space" };
        let reg = dioxus::desktop::use_global_shortcut(chord, move |state| {
            if state != dioxus::desktop::HotKeyState::Pressed {
                return;
            }
            if !ui.settings.peek().as_ref().is_none_or(|s| s.global_quick_add && s.palette_enabled) {
                return;
            }
            desktop.window.set_visible(true);
            desktop.window.set_minimized(false);
            desktop.window.set_focus();
            ui.help_open.set(false);
            ui.search.set(Some(String::new()));
            context::log("GLOBAL_QUICK_ADD");
        });
        use_hook(move || {
            if let Err(e) = &reg {
                context::log(&format!("GLOBAL_SHORTCUT_ERR {e:?}"));
            }
        });
    }
    // 단일 인스턴스 — 두 번째 실행의 포커스 신호 폴링(500ms).
    {
        let desktop = desktop.clone();
        use_future(move || {
            let desktop = desktop.clone();
            async move {
                let dir = crate::context::data_dir_current();
                loop {
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    if crate::single_instance::take_focus_signal(&dir) {
                        desktop.window.set_visible(true);
                        desktop.window.set_minimized(false);
                        desktop.window.set_focus();
                        crate::context::log("SINGLE_INSTANCE focus 요청 → 창 복원");
                    }
                }
            }
        });
    }
    // 본체 창 알파(창 모드) — 값이 바뀔 때만 OS 호출.
    {
        let desktop = desktop.clone();
        let mut last = use_signal(|| -1.0f64);
        use_effect(move || {
            let s = ui.settings.read().clone().unwrap_or_default();
            let (win_a, _) = viewmodel::app_alpha(&s, *ui.app_hovered.read());
            if (*last.peek() - win_a).abs() < 1e-6 {
                return;
            }
            last.set(win_a);
            #[cfg(target_os = "macos")]
            {
                use dioxus::desktop::tao::platform::macos::WindowExtMacOS;
                // SAFETY: effect는 UI(메인) 스레드, 메인 창은 앱 수명 동안 유효.
                unsafe { platform_macos::set_window_alpha(desktop.window.ns_window(), win_a) };
            }
            #[cfg(not(target_os = "macos"))]
            let _ = &desktop;
        });
    }
    register_keyboard(ui, desktop.clone());
    register_ui_scale(ui, desktop.clone());
    register_close_flush(ui, desktop.clone());
    register_load_effect(ui);
    register_write_reload(ui);
    register_settings_hydrate(ui);
    register_calendars_load(ui);
    register_categories_load(ui);
    register_life_load(ui);
    register_note_marks(ui);

    // ── 렌더 입력 준비(signal guard를 짧게 — 값은 clone으로 빼낸다) ──
    let items = ui.items.read().clone();
    let is_empty = items.as_ref().is_some_and(|r| r.items.is_empty());
    let error = ui.error.read().clone();
    let has_detail = ui.selected.read().is_some();
    let has_editor = ui.editor.read().is_some();
    let editor_key = ui
        .editor
        .read()
        .as_ref()
        .map(|d| format!("{}-{}-{}", d.date, d.start, d.target.as_ref().map(|e| e.id.to_string()).unwrap_or_default()))
        .unwrap_or_default();
    // B5 칩 드롭 확인 다이얼로그(§3.3 "기존→변경").
    let drag_confirm = matches!(*ui.drag.read(), Some(DragState::ChipDropConfirm { .. }));
    let view = *ui.view.read();
    // 창 전체 모드 — 캘린더 레이아웃은 Calendar 분기에서만, 워크스페이스는 상시 마운트.
    let app_mode = *ui.app_mode.read();
    let settings_open = *ui.settings_open.read();
    // U0 테마 토큰 — designTheme×dark×accent에서 :root 토큰 블록을
    // 만든다(theme.rs — 기존 CSS 본문 구조는 유지, 주입은 이 1곳).
    let settings_snapshot = ui.settings.read().clone().unwrap_or_default();
    let theme_css = theme::root_css(&settings_snapshot);
    // 본체 투명도(peekaboo·Deskcal) — 배경만 모드는 토큰 덮어쓰기, 창 모드는
    // NSWindow alphaValue(아래 effect).
    let (app_win_alpha, app_bg_alpha) = viewmodel::app_alpha(&settings_snapshot, *ui.app_hovered.read());
    let translucent_css = theme::translucent_css(app_bg_alpha);
    // U2 — 사이드바 접기(렌더 게이트)·검색 오버레이 게이트.
    let sidebar_collapsed = *ui.sidebar_collapsed.read();
    let narrow = *ui.narrow.read();
    let drawer_open = *ui.drawer_open.read();
    let search_open = ui.search.read().is_some();
    // 타임블로킹 드래그 중 — appwrap 클래스로 열 hover 하이라이트(CSS).
    // memo — 미리보기 자리(hover)가 바뀌어도 셸 전체가 다시 그려지지 않게.
    let task_dragging = *use_memo(move || ui.task_drag.read().is_some()).read();

    rsx! {
        // dioxus 0.6 — style 요소의 텍스트 자식은 렌더에서 사라진다(실측:
        // <style dioxus-id>가 빈 채로 나와 전체 CSS 미적용 — 바 레이어
        // static·wrap으로 월 그리드 보더 지그재그). raw 주입은
        // dangerous_inner_html 경로뿐이다.
        style { dangerous_inner_html: "{theme::FONT_FACE_CSS}" }
        style { dangerous_inner_html: "{CSS}" }
        style { dangerous_inner_html: "{crate::note_styles::NOTE_CSS}" }
        style { dangerous_inner_html: "{theme_css}" }
        style { dangerous_inner_html: "{translucent_css}" }
        div {
            "data-app-alpha": "{app_win_alpha:.2}",
            "data-app-bg-alpha": "{app_bg_alpha:.2}",
            onmouseenter: move |_| if !*ui.app_hovered.peek() { ui.app_hovered.set(true) },
            onmouseleave: move |_| if *ui.app_hovered.peek() { ui.app_hovered.set(false) },
            class: format!(
                "appwrap{}{}",
                if task_dragging { " taskdrag-on" } else { "" },
                if narrow { " narrow" } else { "" }
            ),
            // U2 커스텀 타이틀바 — 무장식 창의 이동·최소/최대/닫기.
            TitleBar {},
            div { class: "app",
                // B-III 리뷰 MEDIUM #2 — 그리드 밖(오버레이·사이드바 등)에서
                // mouseup하면 셀 onmouseup이 발화하지 않아 드래그 잔존·하이라이트
                // 고정이 생긴다. 버블링 말단에서 잔존 상태만 폐기한다 — 그리드
                // 안 릴리스는 셀 핸들러가 먼저 상태를 정리하므로 여기는 무작동.
                // 편집기 팝오버 기준점 — 캡처 없이 버블 말단에서 기록(셀·블록·버튼
                // 어디서 눌러도 여기 도달; stop_propagation한 칩·바는 open 경로가
                // 따로 기록하지 않아도 mouseup이 버블된다).
                onmousedown: move |e| {
                    let p = e.client_coordinates();
                    ui.last_pointer.set(Some((p.x, p.y, std::time::Instant::now())));
                    // 바깥 클릭 = 편집기 닫기(Google 팝오버 관례). 편집기 안의
                    // mousedown은 편집기가 전파를 막아 여기 오지 않는다. 같은
                    // 동작의 click이 다른 칸이면 그 칸 편집기가 새로 열린다.
                    if ui.editor.peek().is_some() {
                        ui.editor.set(None);
                    }
                    if *ui.quick_menu.peek() {
                        ui.quick_menu.set(false);
                    }
                    // 생활 팝오버도 같은 바깥 닫기 계약(팝오버 안 mousedown은
                    // 전파를 끊어 여기 오지 않는다 — life_dashboard LifePopCard).
                    if ui.life_pop.peek().is_some() {
                        ui.life_pop.set(None);
                    }
                },
                onmouseup: move |e| {
                    // 드롭 지점 기록 — 이동 확인 팝오버(DropConfirm)의 앵커.
                    // 편집기 last_pointer와 같은 슬롯 재사용(1500ms 필터 공유).
                    let p = e.client_coordinates();
                    ui.last_pointer.set(Some((p.x, p.y, std::time::Instant::now())));
                    drag::release_outside(&mut ui);
                    // 시간 그리드 밖 릴리스 — 그리드 드래그 취소.
                    ui.grid_drag.set(None);
                    // 타임블로킹 잔존 폐기(B-III 패턴 준용 — 그리드 밖 mouseup).
                    ui.task_drag.set(None);
                },
                // 메모 워크스페이스 — 상시 마운트, 표시는 props(hidden)로. **반드시 이 Calendar
                // 분기(if, else 없음)의 앞에 둔다**: 뒤에 두면 분기가 비는 순간 dioxus 0.7.10
                // diff가 이 형제 컴포넌트의 재렌더를 건너뛴다(실측 2026-10-02 — 모드 전환 후
                // 빈 화면의 원인). 순서는 기능이 아니라 격결 조건이다.
                crate::components::note_workspace::NoteWorkspace { hidden: app_mode != AppMode::Notes }
                // 생활 대시보드 — NoteWorkspace와 마찬가지로 캘린더 분기 **앞**에 둔다.
                // 처음엔 분기 뒤에 뒀으나(초안) 라이프 진입 시 콘텐츠가 아예 마운트되지
                // 않았다(실측 2026-10-05 — 캘린더 분기 뒤의 조건부 슬롯은 None→Some
                // 생성이 건너뛰어진다: 같은 dioxus 0.7.10 diff 함정, 위 격결 주석 참조).
                // 캘린더 분기 자체(`if app_mode == AppMode::Calendar`)와 NoteWorkspace
                // 위치는 불변이다.
                if app_mode == AppMode::Life {
                    div { class: "main life-main",
                        crate::components::life_dashboard::LifeDashboard {}
                    }
                }
                // 메모 모드에선 캘린더 레이아웃(사이드바·main)을 그리지 않는다 — 캘린더 상태는
                // 신호에 있으므로 복귀 시 그대로다. 노트 모달(note)도 이 분기 안이라 메모 모드에서
                // 자동으로 렌더되지 않는다(set_mode가 먼저 note_close로 확정 — 유실 없음).
                if app_mode == AppMode::Calendar {
                // 넓은 창: 사이드바 접기 토글. 좁은 창: 서랍(오버레이) — ☰로 연다.
                if narrow {
                    if drawer_open {
                        div { class: "drawer-backdrop", onclick: move |_| ui.drawer_open.set(false) }
                        div { class: "drawer", Sidebar {} }
                    }
                } else if !sidebar_collapsed {
                    Sidebar {}
                }
                div { class: "main",
                Topbar {}
                if let Some(err) = error {
                    div { class: "errorbar",
                        span { "명령 실패: {err}" }
                        button {
                            class: "errorbar-close",
                            title: "닫기",
                            onclick: move |_| ui.error.set(None),
                            "✕"
                        }
                    }
                }
                if let Some(msg) = ui.notice.read().clone() {
                    div { class: "noticebar", role: "status",
                        span { "{viewmodel::tidy_notice(&msg)}" }
                        button {
                            class: "errorbar-close",
                            title: "닫기",
                            onclick: move |_| ui.notice.set(None),
                            "✕"
                        }
                    }
                }
                div { class: "content",
                    match view {
                        ViewKind::Month => rsx! { MonthView {} },
                        ViewKind::Week => rsx! { WeekView {} },
                        ViewKind::Day => rsx! { DayView {} },
                        ViewKind::Agenda => rsx! { AgendaView {} },
                        ViewKind::Year => rsx! { YearView {} },
                        ViewKind::Quarter => rsx! { QuarterView {} },
                        ViewKind::Board => rsx! { crate::components::task_board::TaskBoard {} },
                    }
                }
                if has_detail {
                    EventDetail {}
                }
                if has_editor {
                    // 열린 초안이 바뀌면(다른 칸 클릭) 재마운트 — 새 위치·새 폼.
                    EventEditor { key: "{editor_key}" }
                }
                if drag_confirm {
                    drag::DropConfirm {}
                }
                if let Some(issue) = ui.issue.read().clone() {
                    crate::components::issue_hub::IssueHubPanel { key: "{issue.id}", issue }
                }
                if let Some(t) = ui.note.read().clone() {
                    crate::components::note_panel::NotePanel {
                        key: "{t.kind:?}-{t.date}-{t.event_id.map(|e| e.to_string()).unwrap_or_default()}",
                        target: t,
                    }
                }
                } // end Calendar 분기
            }
                // 설정 패널은 모드 공통 — 캘린더 분기 안에 있으면 노트 모드에서 안 열렸다(실사용).
                if settings_open {
                    SettingsPanel {}
                }
                // AI 패널 — 우측 고정 열(노트·캘린더 공통).
                if *ui.ai_open.read() && !*ui.focus_mode.read() {
                    crate::components::ai_panel::AiPanel {} // 집중 모드에서는 숨김(V14)
                } else if !*ui.focus_mode.read() {
                    // 닫힘 — 오른쪽 가장자리 중앙 호버 손잡이(같은 원형, 왼쪽 화살표).
                    crate::components::ai_panel::AiEdgeHandle {}
                }
        }
        // 하단 상태바 — 전폭(사이드바 아래까지).
        StatusBar {}
        if ui.hover.read().is_some() {
            HoverCard {}
        }
        if *ui.help_open.read() {
            ShortcutHelp {}
        }
        // U2 검색 오버레이 — Ctrl+K 토글·Esc 체인 첫 순위 닫힘.
        if search_open {
            SearchBox {}
        }
        }
    }
}

// ---------------------------------------------------------------------------
// 읽기 경로 — LoadRange dispatch
// ---------------------------------------------------------------------------

/// B4 worker → UI 결과 릴레이. `gen`은 발행 순번(0은 미로딩 초기값)이고
/// `result`는 dispatch 1회의 결과다. 판정 기록: dioxus 0.6 기본 `Signal`
/// (UnsyncStorage)은 !Send라 스레드로 옮길 수 없다 — 결과 타입만
/// `SyncStorage` signal에 실어 UI effect가 `ui` signal에 반영한다(계획 B4
/// 폴백의 signal 릴레이 변형 — 채널 폴백과 동일한 소비 구조).
#[derive(Clone)]
struct LoadOutcome {
    gen: u64,
    result: Option<Result<application::LoadRangeResult, String>>,
}

/// LoadRange 발행 번호 — 최신 요청만 반영하기 위한 단조 토큰(0은 미로딩).
/// component hook이 아닌 모듈 정적 변수로 둔다 — 쓰기 후 재로딩
/// (`register_write_reload`)도 같은 토큰을 올려 in-flight 워커를 폐기해야
/// 하기 때문이다(B-III 리뷰 MEDIUM #1: bump 없이 완료된 워커는 gen 대조를
/// 통과해 쓰기 이후의 신선한 `ui.items`를 쓰기 이전 스냅샷으로 되돌린다).
static LOAD_GENERATION: AtomicU64 = AtomicU64::new(0);

/// 표시(view·anchor) 변경 → LoadRange → 스냅샷 signal 갱신 (B4 백그라운드화).
///
/// dispatch는 `std::thread::spawn` 워커에서 실행한다 — main.rs
/// `spawn_background_loop`과 같은 §7.1 std thread 모델로 UI 스레드를 막지
/// 않는다(§10.2). generation 토큰(단조 발행 번호)으로 최신 요청만 반영해
/// 연속 ←/→ 시 이전 요청의 stale 결과는 폐기된다. `sync_required` 제안
/// (§10.4 근접창)은 provider가 없어 로그만 남긴다. 로딩 표시는 기존
/// `!loaded` 규약을 유지한다. LoadRange 창 계약(Month=42 등)은 무변경 —
/// 실행 위치만 바뀌었다.
/// 노트 마커(점·📝) — 로드 창이 바뀔 때마다 그 범위 노트를 다시 읽는다.
fn register_note_marks(mut ui: UiState) {
    use_effect(move || {
        let _ = ui.items.read();
        crate::notes::reload_marks(&mut ui);
    });
}

fn register_load_effect(mut ui: UiState) {
    let view = ui.view;
    let anchor = ui.anchor;
    // worker 결과 릴레이 — SyncStorage라 worker 스레드에서 set 가능하고,
    // set은 이 값을 구독 중인 UI effect를 깨운다.
    let outcome = use_hook(|| SyncSignal::new_maybe_sync(LoadOutcome { gen: 0, result: None }));
    // 조회 창에 관여하는 설정만 구독(memo는 값이 바뀔 때만 알린다) — 테마·글꼴 등 다른
    // 설정 클릭은 재조회를 일으키지 않는다.
    let window_settings = use_memo(move || {
        ui.settings.read().as_ref().map_or((true, 6), |s| (s.week_mon, viewmodel::clamp_month_weeks(s.month_weeks)))
    });
    use_effect(use_reactive!(|(view, anchor)| {
        let gen = LOAD_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        let ctx = context::ctx();
        let tz = ctx.view_tz.clone();
        // U1 F9 — weekMon이 Week 창 계약에 관여한다. effect 본문에서
        // 직접 read해 settings signal을 구독(토글·hydrate 시 이 창 계산이
        // 재발행된다). use_reactive 자체는 신호를 구독하지 않는다(0.6 —
        // 판정 기록, 본문 read가 구독이다).
        let (week_mon, month_weeks) = *window_settings.read();
        let window = viewmodel::window_for_weeks(*view.read(), *anchor.read(), week_mon, month_weeks, &tz);
        let mut relay = outcome;
        std::thread::spawn(move || {
            let result =
                match ctx.service.dispatch(application::AppCommand::LoadRange(window)) {
                    Ok(application::CommandEffect::Range(result)) => Some(Ok(result)),
                    Ok(_) => return,
                    Err(e) => Some(Err(format!("{e:?}"))),
                };
            // stale 폐기 — 최신 발행 번호가 아니면 릴레이에 실지 않는다.
            if gen != LOAD_GENERATION.load(Ordering::SeqCst) {
                context::log(&format!("LOAD_RANGE_STALE gen={gen} 폐기(worker)"));
                return;
            }
            relay.set(LoadOutcome { gen, result });
        });
    }));
    // 릴레이 소비 — UI effect가 `ui` signal에 반영한다(기존 성공·실패 규약).
    use_effect(move || {
        let outcome = outcome.read().clone();
        let Some(result) = outcome.result else { return };
        if outcome.gen == 0 || outcome.gen != LOAD_GENERATION.load(Ordering::SeqCst) {
            context::log(&format!("LOAD_RANGE_STALE gen={}(UI) 폐기", outcome.gen));
            return;
        }
        match result {
            Ok(result) => {
                if let Some(need) = &result.sync_required {
                    context::log(&format!(
                        "SYNC_REQUIRED {start:?}..{end:?} (provider 미연결 — 보류)",
                        start = need.start,
                        end = need.end
                    ));
                }
                let count = result.items.len();
                let mut result = result;
                crate::privacy::apply_items(&mut result.items);
                ui.items.set(Some(result));
                ui.error.set(None);
                context::log(&format!("LOAD_RANGE items={count}"));
            }
            Err(msg) => {
                context::log(&format!("LOAD_RANGE_ERR {msg}"));
                ui.error.set(Some(msg));
            }
        }
    });
}

// ---------------------------------------------------------------------------
// 쓰기 후 재로딩 — version 구독 (B-II)
// ---------------------------------------------------------------------------

/// 쓰기 성공(`dispatch_write`의 version bump) → 현재 창 LoadRange 재호출.
/// 판정 기록 3건:
/// - `register_load_effect`는 보존 제약상 무변경이라 별도 effect로 둔다.
///   초기 version은 0(부팅) — 0일 때는 재호출하지 않아 읽기 경로와
///   이중 로드되지 않는다.
/// - view·anchor는 `peek`로 **추적 없이** 읽는다 — 보기 전환(←/→·M/W/D)
///   시 이 effect가 재실행되면 `register_load_effect`와 이중 로드가
///   되기 때문이다. 추적 대상은 version뿐이다.
/// - dispatch 전에 발행 번호(`LOAD_GENERATION`)를 올려 in-flight 읽기
///   워커를 폐기한다(B-III 리뷰 MEDIUM #1, 택 (a) — 변경 최소). 재로딩이
///   최신 데이터를 직접 갖고 오므로 폐기는 안전하고, stale 워커의 늦은
///   덮어쓰기는 없다.
/// - 카테고리 쓰기(Create/Update/Delete/SetEventCategory)도 같은 version
///   bump로 이 effect를 거친다 — 배정 변경·삭제 해제 후 셀·agenda의
///   아이콘/점 갱신 근거(Task 11). 사이드바 목록 재조회는 `dispatch_write`
///   쪽 `refresh_categories`가 맡는다.
fn register_write_reload(mut ui: UiState) {
    let version = ui.version;
    let view = ui.view;
    let anchor = ui.anchor;
    use_effect(move || {
        // version을 effect 본문에서 직접 읽어 "구독"한다 — 구 use_reactive
        // 방식(렌더 시점 스냅샷 비교)은 app 컴포넌트가 version을 읽지 않아
        // 재렌더가 없으면 effect가 재실행되지 않았다(실측: 쓰기 후 ←/→로만
        // 갱신되던 원인). dioxus 0.6에서 effect 본문의 signal read는 그
        // signal 쓰기에 effect를 재실행시킨다.
        let v = *version.read();
        if v == 0 {
            return;
        }
        LOAD_GENERATION.fetch_add(1, Ordering::SeqCst);
        let ctx = context::ctx();
        let tz = ctx.view_tz.clone();
        // U1 F9 — weekMon을 무추적(peek)으로 읽는다: 이 effect의 구독은
        // version뿐(이중 로드 방지 — 위 판정 기록), weekMon 토글은
        // dispatch_write의 version bump로 이 effect를 거치며 그 시점 값이
        // 이미 갱신돼 있다(update_setting이 적용 후 반영).
        let week_mon = ui.settings.peek().as_ref().map_or(true, |s| s.week_mon);
        // N주 월 보기도 같은 창으로(6주 창으로 다시 읽으면 달력 월 밖 주의 일정이 사라졌다).
        let month_weeks = ui.settings.peek().as_ref().map_or(6, |s| viewmodel::clamp_month_weeks(s.month_weeks));
        let window = viewmodel::window_for_weeks(*view.peek(), *anchor.peek(), week_mon, month_weeks, &tz);
        match ctx.service.dispatch(application::AppCommand::LoadRange(window)) {
            Ok(application::CommandEffect::Range(result)) => {
                let count = result.items.len();
                context::log(&format!("RELOAD_WRITE items={count}"));
                let mut result = result;
                crate::privacy::apply_items(&mut result.items);
                ui.items.set(Some(result));
                ui.error.set(None);
            }
            Ok(_) => {}
            Err(e) => {
                let msg = format!("{e:?}");
                context::log(&format!("RELOAD_RANGE_ERR {msg}"));
                ui.error.set(Some(msg));
            }
        }
    });
}

// ---------------------------------------------------------------------------
// 키보드 — 레거시 SHORTCUTS 뼈대 (§3.2: T, ←/→, M/W/D + 아젠다 A)
// ---------------------------------------------------------------------------

/// 창 크기 적응 — 리사이즈마다 웹뷰 배율(viewmodel::ui_scale)을 맞추고,
/// 배율 적용 후 CSS 크기로 좁은 창(서랍 사이드바)·월 lane 수를 갱신한다.
/// 폰트·간격·그리드가 한 비율로 같이 커지고 줄어 레이아웃 비율이 유지된다.
/// 메인 창 이벤트만 처리(위젯·토스트 창 리사이즈 무시).
fn register_ui_scale(mut ui: UiState, desktop: dioxus::desktop::DesktopContext) {
    use dioxus::desktop::tao::dpi::PhysicalSize;
    use std::cell::Cell;
    let last = std::rc::Rc::new(Cell::new(0.0f64));
    let last_size = std::rc::Rc::new(Cell::new(desktop.window.inner_size()));
    // 판정 기록: 이벤트 콜백 안의 `window.inner_size()`는 맥에서 직전 크기를
    // 돌려준다(실측 — 1800×1100 리사이즈 중 1280×820) — Resized 페이로드를 쓴다.
    let apply = {
        let desktop = std::rc::Rc::clone(&desktop);
        let last = std::rc::Rc::clone(&last);
        let last_size = std::rc::Rc::clone(&last_size);
        move |ui: &mut UiState, physical: PhysicalSize<u32>| {
            last_size.set(physical);
            let size = physical.to_logical::<f64>(desktop.window.scale_factor());
            // 창 크기 자동 배율 × 사용자 배율(설정 uiZoom — 상태바 −/+·Ctrl+=/-/0).
            let user = ui.settings.peek().as_ref().map_or(1.0, |v| v.ui_zoom);
            let scale = viewmodel::effective_scale(viewmodel::ui_scale(size.width, size.height), user);
            if (last.get() - scale).abs() > f64::EPSILON {
                last.set(scale);
                if let Err(e) = desktop.webview.zoom(scale) {
                    context::log(&format!("UI_SCALE_ERR {e:?}"));
                }
                ui.ui_scale.set(scale);
            }
            let (css_w, css_h) = (size.width / scale, size.height / scale);
            let narrow = css_w < viewmodel::NARROW_CSS_WIDTH;
            if *ui.narrow.peek() != narrow {
                ui.narrow.set(narrow);
                if !narrow {
                    ui.drawer_open.set(false);
                }
            }
            if (*ui.css_height.peek() - css_h).abs() > 0.5 {
                ui.css_height.set(css_h);
            }
            let lanes = viewmodel::month_lanes_for(css_h);
            if *ui.month_lanes.peek() != lanes {
                ui.month_lanes.set(lanes);
            }
        }
    };
    // 첫 표시 + 사용자 배율 변경 시 — 마지막 창 크기로 다시 적용.
    let first = apply.clone();
    let sizes = std::rc::Rc::clone(&last_size);
    use_effect(move || {
        let _ = ui.settings.read().as_ref().map(|v| v.ui_zoom);
        first(&mut ui, sizes.get());
    });
    let main_id = desktop.window.id();
    let on_event = apply;
    use_wry_event_handler(move |event, _| {
        let Event::WindowEvent { window_id, event: win, .. } = event else { return };
        if *window_id != main_id {
            return;
        }
        match win {
            WindowEvent::Resized(size) => on_event(&mut ui, *size),
            WindowEvent::ScaleFactorChanged { new_inner_size, .. } => on_event(&mut ui, **new_inner_size),
            _ => {}
        }
    });
}

/// 창 닫기·앱 종료 확정(스펙 4장 2번) — 열린 문서를 모두 확정하고, 확정에
/// 실패한 문서는 복구 파일(`note-drafts/`)로 남겨 다음 부팅 때 복원한다.
/// 종료 직전 1회. LoopDestroyed 시점엔 Dioxus 런타임이 정리됐을 수 있어
/// 그 이벤트는 건드리지 않는다(P11). ⌘Q(terminate:)·트레이 "종료"는 이 훅을
/// 거치지 않는다 — 초안 자동 저장(1초)이 경계라 미저장 손실은 마지막 1초 입력
/// 분으로 한정된다(Task 14 QA 과제).
fn register_close_flush(mut ui: UiState, desktop: dioxus::desktop::DesktopContext) {
    let main_id = desktop.window.id();
    use_wry_event_handler(move |event, _| {
        let Event::WindowEvent { window_id, event: win, .. } = event else { return };
        if *window_id != main_id {
            return; // 토스트·위젯 창의 닫기는 무시(본체 창만 확정 시점).
        }
        if let WindowEvent::CloseRequested = win {
            crate::notes::flush_all(&mut ui);
        }
    });
}

fn register_keyboard(mut ui: UiState, desktop_ctx: dioxus::desktop::DesktopContext) {
    let desktop_ctx = std::rc::Rc::clone(&desktop_ctx);
    // 설정 모달 텍스트 입력 중 m/w/d/a·←/→가 전역 바인딩을 그대로 트리거하는
    // 것은 B 트랙부터의 선존재 노출 — 포커스 대상 필터는 후속 트랙 과제다.
    // U2 F8 — Ctrl 조합 검출: wry `KeyEvent::modifiers`는 플랫폼별 신뢰성
    // 차이가 있어 `ModifiersChanged`로 상태를 추적하고 조합 키는
    // `key_without_modifiers()`로 매칭한다(계획 U2 — 1줄이 아닌 구조 변경).
    use dioxus::desktop::tao::keyboard::ModifiersState;
    let mods = std::cell::Cell::new(ModifiersState::empty());
    use_wry_event_handler(move |event, _| {
        let Event::WindowEvent { event: win, .. } = event else {
            return;
        };
        let WindowEvent::KeyboardInput { event: key, .. } = win else {
            // F8 — 수식어 상태 추적(Ctrl+K 감지의 근거 signal).
            if let WindowEvent::ModifiersChanged(m) = win {
                mods.set(*m);
            }
            return;
        };
        if key.state != ElementState::Pressed {
            return;
        }
        // Ctrl 조합 — 검색 토글(Ctrl+K)만. 다른 조합은 소비만(뷰 단축키가
        // Ctrl 변형으로 발화하지 않게).
        // F5 — WKWebView reload로 백지가 되는 것을 앱 경로에서 소비
        // (⌘R은 네이티브 메뉴 키 흡수로 차단 — main.rs install_macos_menu).
        if let Key::F5 = key.logical_key {
            return;
        }
        // F12 — WKWebView 검사기 토글(devtools feature·디버그 빌드).
        // 무장식 창이라 dioxus 기본 Help 메뉴 경로가 없다(menubar 게이트).
        // ⌘⇧I(devtools feature·디버그 빌드) — F12는 맥에서 미디어 키라
        // 앱에 도달하지 않는다.
        #[cfg(all(feature = "devtools", debug_assertions))]
        if mods.get().super_key()
            && mods.get().shift_key()
            && matches!(key.key_without_modifiers(), Key::Character(c) if c.eq_ignore_ascii_case("i"))
        {
            use std::sync::atomic::{AtomicBool, Ordering};
            static OPEN: AtomicBool = AtomicBool::new(false);
            let now_open = !OPEN.load(Ordering::Relaxed);
            OPEN.store(now_open, Ordering::Relaxed);
            let wv = &desktop_ctx.webview;
            if now_open {
                wv.open_devtools();
            } else {
                wv.close_devtools();
            }
            return;
        }
        // 메모 워크스페이스·IME 가드(스펙 2.5·3.8a) — 기존 경로보다 먼저.
        let kin = crate::key_route::KeyIn {
            cmd: mods.get().control_key() || mods.get().super_key(),
            shift: mods.get().shift_key(),
            kind: match key.key_without_modifiers() {
                Key::Character(c) => crate::key_route::KeyKind::Char(c.to_string()),
                _ => match &key.logical_key {
                    Key::Escape => crate::key_route::KeyKind::Escape,
                    Key::Enter => crate::key_route::KeyKind::Enter,
                    Key::ArrowLeft => crate::key_route::KeyKind::ArrowLeft,
                    Key::ArrowRight => crate::key_route::KeyKind::ArrowRight,
                    Key::Delete | Key::Backspace => crate::key_route::KeyKind::Delete,
                    // IME 처리 키 — Windows는 Process/Unidentified, macOS는 Unidentified가
                    // 일반 키에도 쓰이므로 Process만.
                    #[cfg(windows)]
                    Key::Process | Key::Unidentified(_) => crate::key_route::KeyKind::ImeProcess,
                    #[cfg(not(windows))]
                    Key::Process => crate::key_route::KeyKind::ImeProcess,
                    _ => crate::key_route::KeyKind::Other,
                },
            },
        };
        let kctx = crate::key_route::KeyCtx {
            mode: *ui.app_mode.peek(),
            composing: *ui.composing.peek(),
            typing: *ui.input_focused.peek(),
            rich_focused: *ui.rich_focused.peek(),
        };
        match crate::key_route::route(&kctx, &kin) {
            crate::key_route::Route::Swallow => return,
            crate::key_route::Route::Note(a) => {
                crate::notes::note_action(&mut ui, a);
                return;
            }
            crate::key_route::Route::Legacy => {}
        }
        // 뷰 단축키 판정은 apply_shortcut 단일 경로 — ui-test 브리지 /key도
        // 같은 함수를 탄다(계획 ui-verify Phase 1 Task 2).
        // 기존 판정 보존 — Ctrl 조합은 key_without_modifiers(F8), 그 외는
        // logical_key.
        // ⌘ = / - / 0 도 배율(맥 관례) — ⌘ 조합은 그 세 키만 ctrl로 취급.
        // 실행 취소 — Ctrl/⌘+Z, 다시 실행 — Ctrl/⌘+Shift+Z·Ctrl+Y.
        if mods.get().control_key() || mods.get().super_key() {
            if let Key::Character(c) = key.key_without_modifiers() {
                let c = c.to_ascii_lowercase();
                if c == "z" || c == "y" {
                    let redo = c == "y" || mods.get().shift_key();
                    apply_shortcut(&mut ui, if redo { ShortcutKey::Redo } else { ShortcutKey::Undo }, false);
                    return;
                }
            }
        }
        let cmd_zoom = mods.get().super_key()
            && matches!(key.key_without_modifiers(), Key::Character(ref c) if { let s: &str = c; ["=", "+", "-", "_", "0"].contains(&s) });
        let ctrl = mods.get().control_key() || cmd_zoom;
        let raw = if ctrl { key.key_without_modifiers() } else { key.logical_key.clone() };
        let sk = match raw {
            Key::ArrowLeft => Some(ShortcutKey::Left),
            Key::ArrowRight => Some(ShortcutKey::Right),
            Key::Escape => Some(ShortcutKey::Escape),
            // Deskcal 관례 — PageUp/PageDown 이전·다음 기간, Home 오늘.
            Key::PageUp => Some(ShortcutKey::Left),
            Key::PageDown => Some(ShortcutKey::Right),
            Key::Home => Some(ShortcutKey::Char("t".into())),
            // Compass 키보드 동등성 — 열린 일정 삭제(텍스트 입력 중엔 무시).
            Key::Delete | Key::Backspace => Some(ShortcutKey::Delete),
            Key::Character(c) => {
                let s: &str = &c;
                Some(ShortcutKey::Char(s.to_string()))
            }
            _ => None,
        };
        match sk {
            Some(sk) => apply_shortcut(&mut ui, sk, ctrl),
            // Ctrl 조합의 비문자 키도 소비만(기존 동작 — 뷰 단축키 미발화).
            None => {}
        }
    });
}

/// 일정 클릭 = 편집(사용자 결정 2026-09-30) — 호버 카드가 상세 보기를 맡는다.
pub(crate) fn open_event(ui: &mut UiState, item: &OccurrenceItem) {
    ui.hover.set(None);
    ui.selected.set(None);
    let mut d = EventDraft::from_event(&item.event);
    if item.event.recurrence.is_some() {
        d.occurrence = Some(item.occurrence.original_date);
    }
    ui.editor.set(Some(d));
}

/// 호버 시작 — 드래그 중·에디터 열림 중에는 카드를 띄우지 않는다.
pub(crate) fn hover_on(ui: &mut UiState, item: &OccurrenceItem, e: &MouseEvent) {
    if ui.drag.peek().is_some() || ui.editor.peek().is_some() || ui.task_drag.peek().is_some() {
        return;
    }
    let p = e.client_coordinates();
    ui.hover.set(Some((item.clone(), p.x, p.y)));
}

pub(crate) fn hover_off(ui: &mut UiState) {
    if ui.hover.peek().is_some() {
        ui.hover.set(None);
    }
}

/// 사용자 배율 한 단계 변경(+1/-1) 또는 초기화(0) — 설정 영속.
pub(crate) fn set_user_zoom(ui: &mut UiState, dir: i32) {
    let cur = ui.settings.peek().as_ref().map_or(1.0, |v| v.ui_zoom);
    let next = viewmodel::zoom_step(cur, dir);
    if (next - cur).abs() < 1e-9 {
        return;
    }
    update_setting(ui, "uiZoom", serde_json::json!(next), move |v| v.ui_zoom = next);
}

/// 앱 단축키 입력(플랫폼 키 이벤트에서 정규화).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ShortcutKey {
    Char(String),
    Left,
    Right,
    Escape,
    Undo,
    Redo,
    /// Delete·Backspace — 편집기/상세에 열린 일정 삭제(실행 취소 가능).
    Delete,
}

/// 단축키 판정 — Ctrl+K 팔레트, Esc 체인(검색→설정→상세), 뷰 전환
/// T/M/W/D/A, ←/→ 이동. 네이티브 키 핸들러와 ui-test `/key`의 공용 경로.
pub(crate) fn apply_shortcut(ui: &mut UiState, key: ShortcutKey, ctrl: bool) {
    // 실행 취소 — 텍스트 입력 중엔 입력칸의 기본 되돌리기에 양보.
    if matches!(key, ShortcutKey::Undo | ShortcutKey::Redo) {
        if !*ui.input_focused.read() {
            run_undo(ui, key == ShortcutKey::Redo);
        }
        return;
    }
    if ctrl {
        // 배율 — Ctrl(+⌘) = / - / 0. 팔레트 모듈 토글과 무관.
        if let ShortcutKey::Char(c) = &key {
            let dir = match c.as_str() {
                "=" | "+" => Some(1),
                "-" | "_" => Some(-1),
                "0" => Some(0),
                _ => None,
            };
            if let Some(dir) = dir {
                set_user_zoom(ui, dir);
                return;
            }
            // 캘린더 세트(Fantastical ⌃1·⌃2) — Ctrl+1~3.
            if let Some(n @ 1..=3) = c.parse::<u8>().ok() {
                if !*ui.input_focused.read() {
                    crate::components::calendar_list::apply_set(ui, n);
                }
                return;
            }
        }
        // 모듈 토글(계획 command-palette Task 3) — 비활성이면 Ctrl+K
        // 무시하고 열려 있던 검색까지 닫는다.
        let palette_on = ui.settings.read().as_ref().map_or(true, |v| v.palette_enabled);
        if !palette_on {
            if ui.search.read().is_some() {
                ui.search.set(None);
            }
            return;
        }
        if let ShortcutKey::Char(c) = &key {
            if c.eq_ignore_ascii_case("k") {
                let next = if ui.search.read().is_some() { None } else { Some(String::new()) };
                ui.search.set(next);
            }
        }
        return;
    }
    // 검색 열림 중 쿼리 입력 보호 — 뷰 단축키·이동을 억제한다(Esc만 닫기).
    if ui.search.read().is_some() {
        if key == ShortcutKey::Escape {
            ui.search.set(None);
        }
        return;
    }
    // 폴리싱 큐(§8.7) — 텍스트 입력 포커스 중 뷰 단축키·이동 억제. Esc는
    // 아래 체인 그대로 통과(패널 닫기 허용).
    let typing = *ui.input_focused.read();
    match key {
        ShortcutKey::Delete if !typing => {
            // 반복 일정의 회차에서 열었으면 그 날만 뺀다(Killendar 날짜별 예외) — 전체
            // 삭제는 편집기 "모두 삭제" 버튼으로만(키 한 번에 시리즈가 사라지지 않게).
            let skip = ui.editor.read().as_ref().and_then(|d| {
                let (t, occ) = (d.target.as_ref()?, d.occurrence?);
                viewmodel::skip_occurrence(t, occ).map(|e| (e, occ))
            });
            if let Some((event, occ)) = skip {
                let title = event.title.clone();
                if dispatch_write(ui, AppCommand::UpdateEvent(application::UpdateEventInput { event })) {
                    ui.selected.set(None);
                    ui.editor.set(None);
                    ui.notice.set(Some(format!("'{title}'의 {} 회차만 삭제했습니다. Ctrl+Z로 되돌릴 수 있습니다.", occ.format("%-m월 %-d일"))));
                }
                return;
            }
            let target = ui
                .editor
                .read()
                .as_ref()
                .and_then(|d| d.target.as_ref().map(|e| (e.id, e.title.clone())))
                .or_else(|| ui.selected.read().as_ref().map(|i| (i.event.id, i.event.title.clone())));
            if let Some((id, title)) = target {
                if dispatch_write(ui, AppCommand::DeleteEvent(id)) {
                    ui.selected.set(None);
                    ui.editor.set(None);
                    ui.notice.set(Some(format!("'{title}' 일정을 삭제했습니다. Ctrl+Z로 되돌릴 수 있습니다.")));
                }
            }
        }
        ShortcutKey::Left if !typing => ui.shift(-1),
        ShortcutKey::Right if !typing => ui.shift(1),
        // Esc 체인(U2 개정: 검색→설정→상세) — 검색은 위 분기가 소비.
        ShortcutKey::Escape => {
            if *ui.quick_menu.read() {
                ui.quick_menu.set(false);
            } else if *ui.help_open.read() {
                ui.help_open.set(false);
            } else if *ui.ai_open.read() {
                ui.ai_open.set(false); // 패널 닫힘 = 대기 제안 전부 중단(bridge 계약)
            } else if ui.note.read().is_some() {
                // 모달을 곧장 지우지 않고 확정을 거친다(P4) — NotePanel의 close가 처리.
                ui.note_close.set(Some(crate::state::AfterClose::Nothing));
            } else if ui.issue.read().is_some() {
                ui.issue.set(None);
            } else if *ui.settings_open.read() {
                ui.settings_open.set(false);
            } else if ui.editor.read().is_some() {
                ui.editor.set(None);
            } else if ui.life_pop.read().is_some() {
                ui.life_pop.set(None);
            } else {
                ui.selected.set(None);
            }
        }
        ShortcutKey::Char(c) if !typing => match c.as_str() {
            "t" | "T" => ui.go_today(),
            "m" | "M" => ui.view.set(ViewKind::Month),
            "w" | "W" => ui.view.set(ViewKind::Week),
            "d" | "D" => ui.view.set(ViewKind::Day),
            "a" | "A" => ui.view.set(ViewKind::Agenda),
            "y" | "Y" => ui.view.set(ViewKind::Year),
            "q" | "Q" => ui.view.set(ViewKind::Quarter),
            "b" | "B" => ui.view.set(ViewKind::Board),
            // Google Calendar 관례(wigolo 조사) — J/K 다음·이전 기간, C 새 일정.
            "r" | "R" if ui.note.read().is_none() => {
                let d = *ui.anchor.read();
                crate::notes::open_weekly(ui, d);
            }
            "l" | "L" if ui.note.read().is_none() => {
                let d = *ui.anchor.read();
                crate::notes::open_daily(ui, d);
            }
            "j" | "J" => ui.shift(1),
            "k" | "K" => ui.shift(-1),
            "c" | "C" | "n" | "N" if ui.editor.read().is_none() => {
                let anchor = *ui.anchor.read();
                ui.selected.set(None);
                ui.editor.set(Some(EventDraft::new_event(anchor)));
            }
            "?" => {
                let next = !*ui.help_open.read();
                ui.help_open.set(next);
            }
            // G = 날짜로 이동(caltui `:`·Proton `g`) — 팔레트를 "g " 접두로 연다.
            "g" | "G" if ui.settings.read().as_ref().map_or(true, |v| v.palette_enabled) => {
                ui.help_open.set(false);
                ui.search.set(Some("g ".into()));
            }
            // `/` = 검색(Google·Deskcal 관례) — 팔레트 모듈이 꺼져 있으면 무시.
            "/" if ui.settings.read().as_ref().map_or(true, |v| v.palette_enabled) => {
                ui.help_open.set(false);
                ui.search.set(Some(String::new()));
            }
            _ => {}
        },
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Sidebar · Topbar
// ---------------------------------------------------------------------------

/// 탭 렌더 입력 — rsx 본문에서 계산하지 않는다(0.6 파서 제한).
struct TabRender {
    kind: ViewKind,
    label: &'static str,
    cls: &'static str,
}

fn tab_renders(view: ViewKind) -> Vec<TabRender> {
    ViewKind::TABS
        .iter()
        .map(|t| TabRender {
            kind: *t,
            label: t.label(),
            cls: if *t == view { "tab active" } else { "tab" },
        })
        .collect()
}

/// U3 필터 게이트 — 로드 스냅샷 items에 캘린더 표시·카테고리 필터를 적용해
/// 돌린다. 로드 전(빈 스냅샷)은 빈 벡터. 카테고리 필터는 세션 상태
/// `ui.category_filter`(다중 선택 합집합 — 빈 집합은 전체 표시)다.
fn filtered_items(ui: &UiState) -> Vec<OccurrenceItem> {
    let items = ui.items.read().clone().map(|r| r.items).unwrap_or_default();
    let calendars = ui.calendars.read().clone();
    let items = viewmodel::filter_visible_calendars(items, &calendars);
    let filter = ui.category_filter.read().clone();
    viewmodel::filter_by_category(items, &filter)
}

fn Sidebar() -> Element {
    rsx! {
        div { class: "sidebar",
            // §1 Sidebar — 앱 아이콘+Calendar.
            div { class: "brand",
                // 앱 아이콘 — 이모지 대신 인라인 SVG(토큰 색 준수).
                span { class: "brand-icon",
                    svg {
                        xmlns: "http://www.w3.org/2000/svg",
                        width: "17", height: "17", view_box: "0 0 16 16",
                        fill: "none",
                        rect {
                            x: "1.75", y: "3", width: "12.5", height: "11.25", rx: "2.5",
                            stroke: "var(--accent)", "stroke-width": "1.5",
                        },
                        path {
                            d: "M5 1.5v3M11 1.5v3M1.75 7h12.5",
                            stroke: "currentColor", "stroke-width": "1.5",
                            "stroke-linecap": "round",
                        },
                    }
                }
                span { class: "brand-name", "Calendar" }
            }
            // 보기 전환은 상단 segmented 탭·M/W/D/A 단축키가 담당 — 사이드바
            // 중복 목록은 제거(사용자 결정 2026-09-30).
            // U3 미니 월력 — 무간섭(별도 앵커, LOAD_GENERATION 무접촉).
            MiniCalendar {}
            // 캘린더 목록 — 추가·표시 토글·색 변경·카테고리 필터(components/calendar_list).
            CalendarList {}
            // D-day 카운트다운(한국 D-Day 앱 관례) — 태그된 일정이 있을 때만.
            crate::components::dday_panel::DdayPanel {}
            // §11 AppShell 하위 — 할 일 패널(B-II)은 사이드바 하단에 둔다.
            TaskPanel {}
        }
    }
}

/// 일정 호버 카드 — 포인터 옆에 상세(제목·시간·캘린더·장소·설명·참석자).
/// 클릭 불가(pointer-events none) — 아래 일정 클릭(편집)을 막지 않는다.
/// 화면 밖으로 나가면 포인터 반대편으로 뒤집는다(마운트 후 1회 측정).
fn HoverCard() -> Element {
    let ui = use_context::<UiState>();
    let Some((item, x, y)) = ui.hover.read().clone() else {
        return rsx! {};
    };
    let tz = context::ctx().view_tz.clone();
    let calendars = ui.calendars.read().clone();
    let ev = &item.event;
    let color = viewmodel::event_color(ev, &calendars);
    let range = viewmodel::friendly_range(&item, &tz);
    let cal = calendars.iter().find(|c| c.id == ev.calendar_id).map(|c| c.title.clone()).unwrap_or_default();
    let location = ev.location.as_ref().map(|l| l.display_name.clone()).unwrap_or_default();
    let reminders = ev.reminders.len();
    let attendees: Vec<String> = ev
        .attendees
        .iter()
        .take(4)
        .map(|a| a.name.clone().unwrap_or_else(|| a.email.clone()))
        .collect();
    let more = ev.attendees.len().saturating_sub(4);
    let recurring = ev.is_recurring();
    let repeat_text = ev.recurrence.as_ref().map(viewmodel::recurrence_summary).unwrap_or_default();
    let meeting = viewmodel::meeting_link(ev);
    // 메모 미리보기 — 3줄·140자까지(카드 크기 고정).
    let memo: String = {
        let d = ev.description.clone().unwrap_or_default();
        let lines: Vec<&str> = d.lines().filter(|l| !l.trim().is_empty()).take(3).collect();
        let joined = lines.join("\n");
        if joined.chars().count() > 140 {
            format!("{}…", joined.chars().take(140).collect::<String>())
        } else {
            joined
        }
    };
    let (left, top) = (x + 14.0, y + 12.0);
    use_effect(move || {
        document::eval(&format!(
            "requestAnimationFrame(() => {{ const el = document.querySelector('.hovercard'); if (!el) return; \
             const r = el.getBoundingClientRect(); \
             if (r.right > innerWidth - 8) el.style.left = Math.max(8, {x} - r.width - 14) + 'px'; \
             if (r.bottom > innerHeight - 28) el.style.top = Math.max(8, {y} - r.height - 12) + 'px'; \
             el.classList.add('shown'); }})"
        ));
    });
    rsx! {
        div { class: "hovercard", role: "tooltip", style: "left:{left}px;top:{top}px;--ev:{color}",
            div { class: "hc-title",
                span { class: "hc-dot" }
                span { "{ev.title}" }
                // 카테고리 배지 — 배정 일정만(제목 옆 아이콘+이름).
                if let Some(cat) = viewmodel::category_of(&ui.categories.read(), ev.category_id) {
                    span { class: "cat-badge",
                        { crate::icons::CategoryIcon(&cat.icon, &cat.color, 12) }
                        "{cat.name}"
                    }
                }
            }
            div { class: "hc-row", "{range}" }
            if recurring {
                div { class: "hc-row dim", "↻ {repeat_text}" }
            }
            if !cal.is_empty() {
                div { class: "hc-row dim", "캘린더 · {cal}" }
            }
            if let Some(m) = &meeting {
                div { class: "hc-row hc-meet", "🎥 {m.service} 회의 — 편집기·상태바에서 참가" }
            } else if !location.is_empty() {
                div { class: "hc-row", "📍 {location}" }
            }
            if !attendees.is_empty() {
                div { class: "hc-row dim",
                    "참석 · {attendees.join(\", \")}"
                    if more > 0 { " 외 {more}명" }
                }
            }
            if !memo.is_empty() {
                div { class: "hc-row hc-memo", crate::icons::IcMemo {} " {memo}" }
            }
            if reminders > 0 {
                div { class: "hc-row dim", "🔔 알림 {reminders}개" }
            }
            div { class: "hc-hint", "클릭해서 편집" }
        }
    }
}

/// 단축키 도움말 — 정적 목록(apply_shortcut과 같은 목록을 유지할 것).
fn ShortcutHelp() -> Element {
    let mut ui = use_context::<UiState>();
    use_drop(move || {
        ui.set_input_focused(false);
        ui.set_composing(false);
    });
    // 검색 가능한 단축키 목록(Compass 범례·Killendar F1 오버레이) — 키·설명 부분일치.
    let mut q = use_signal(String::new);
    let groups = viewmodel::help_rows(&q.read());
    let empty = groups.is_empty();
    rsx! {
        div { class: "modal-overlay", onclick: move |_| ui.help_open.set(false),
            div { class: "help", role: "dialog", "aria-label": "단축키",
                onclick: move |e| e.stop_propagation(),
                div { class: "settings-head",
                    span { class: "settings-title", "단축키" }
                    button { class: "settings-close", title: "닫기", onclick: move |_| ui.help_open.set(false), "✕" }
                }
                div { class: "help-search",
                    input { class: "set-input", r#type: "search", "data-testid": "help-search",
                        placeholder: "단축키·기능 검색 (예: 이동, 집중, csv)",
                        "aria-label": "단축키 검색",
                        autofocus: true,
                        value: "{q}",
                        onfocus: move |_| ui.set_input_focused(true),
                        onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                        oncompositionstart: move |_| ui.set_composing(true),
                        oncompositionend: move |_| ui.set_composing(false),
                        oninput: move |e| q.set(e.value()),
                    }
                }
                div { class: "help-body",
                    for (group, rows) in groups {
                        div { key: "{group}", class: "help-group",
                            div { class: "help-group-title", "{group}" }
                            for (k, desc) in rows {
                                div { key: "{group}-{k}-{desc}", class: "help-row",
                                    span { class: "help-desc", "{desc}" }
                                    span { class: "about-kbd", "{k}" }
                                }
                            }
                        }
                    }
                    if empty {
                        div { class: "set-empty", strong { "일치하는 항목이 없습니다" } span { "다른 단어로 찾아보세요." } }
                    }
                }
            }
        }
    }
}

/// 월 선택 팝오버(사용자 요청) — 연도 ± · 12개월 · 오늘. Topbar·미니 캘린더가 함께 쓴다.
#[derive(Props, Clone, PartialEq)]
pub struct MonthPickerProps {
    label: String,
    anchor: application::chrono::NaiveDate,
}

pub fn MonthPicker(p: MonthPickerProps) -> Element {
    let mut ui = use_context::<UiState>();
    let mut open = use_signal(|| false);
    let mut year = use_signal(|| p.anchor.year());
    rsx! {
        button { class: "tb-title-btn", title: "월 선택",
            onclick: move |_| {
                let v = !*open.peek();
                year.set(p.anchor.year());
                open.set(v);
            },
            span { "{p.label}" } span { class: "tb-chev", "⌄" }
        }
        if *open.read() {
            div { class: "ym-pop", role: "dialog", "aria-label": "월 선택",
                div { class: "ym-head",
                    button { class: "btn", title: "이전 연도", onclick: move |_| { let y = *year.peek() - 1; year.set(y); }, "‹" }
                    span { class: "ym-year", "{year}" }
                    button { class: "btn", title: "다음 연도", onclick: move |_| { let y = *year.peek() + 1; year.set(y); }, "›" }
                }
                div { class: "ym-grid",
                    for m in 1..=12u32 {
                        {
                            let cur = p.anchor.year() == *year.read() && p.anchor.month() == m;
                            let go = move |_| {
                                let d = application::chrono::NaiveDate::from_ymd_opt(*year.peek(), m, 1)
                                    .unwrap_or(p.anchor);
                                ui.anchor.set(d);
                                open.set(false);
                            };
                            rsx! {
                                button { key: "ym-{m}", class: if cur { "ym-m cur" } else { "ym-m" },
                                    onclick: go, "{m}월" }
                            }
                        }
                    }
                }
                button { class: "ym-today", onclick: move |_| { ui.go_today(); open.set(false); }, "오늘" }
            }
        }
    }
}

fn Topbar() -> Element {
    let mut ui = use_context::<UiState>();
    let anchor = *ui.anchor.read();
    let view = *ui.view.read();
    let mut title = viewmodel::view_title(view, anchor);
    // N주 월 보기 — "2026년 9월 28일 – 10월 25일".
    let mweeks = ui.settings.read().as_ref().map_or(6, |v| viewmodel::clamp_month_weeks(v.month_weeks));
    if view == ViewKind::Month && mweeks < 6 {
        let wm = ui.settings.read().as_ref().is_none_or(|v| v.week_mon);
        title = viewmodel::weeks_title(viewmodel::week_start_on(anchor, wm), mweeks);
    }
    // 주 뷰 + 주 번호 표시 — "2026년 9월 · 40주"(ISO, 그 주 목요일 기준).
    if view == ViewKind::Week && ui.settings.read().as_ref().is_some_and(|v| v.show_week_num) {
        let wm = ui.settings.read().as_ref().is_none_or(|v| v.week_mon);
        let start = viewmodel::week_start_on(anchor, wm);
        let thu = start + Duration::days(if wm { 3 } else { 4 });
        title.push_str(&format!(" · {}주", thu.iso_week().week()));
    }
    // 동기화·위젯 상태는 하단 상태바(components/status_bar)로 이전.
    let tabs = tab_renders(view);
    rsx! {
        div { class: "topbar",
            // U2 부록 — 사이드바 접기 토글러.
            button { class: "tb-icon", title: "사이드바 표시/숨김",
                onclick: move |_| {
                    if *ui.narrow.read() {
                        let next = !*ui.drawer_open.read();
                        ui.drawer_open.set(next);
                    } else {
                        let next = !*ui.sidebar_collapsed.read();
                        ui.sidebar_collapsed.set(next);
                    }
                },
                "☰" }
            div { class: "tb-nav",
                button { class: "btn", title: "이전", onclick: move |_| ui.shift(-1), "‹" }
                button { class: "btn", onclick: move |_| ui.go_today(), "오늘" }
                button { class: "btn", title: "다음", onclick: move |_| ui.shift(1), "›" }
            }
            // §1 Topbar — 타이틀(20px w700)+쉐브론. 클릭하면 월 선택 팝오버(MonthPicker).
            div { class: "tb-title", MonthPicker { label: title, anchor } }
            div { class: "tb-spacer" }
            // segmented 뷰 필 — 활성은 .tab.active accent pill(白字).
            div { class: "tb-tabs",
                for tab in tabs {
                    button {
                        key: "tab-{tab.label}",
                        class: "{tab.cls}",
                        onclick: move |_| ui.view.set(tab.kind),
                        "{tab.label}"
                    }
                }
            }
            // §2 #10 — "+ 새 일정": 앵커 날짜 프리필로 에디터를 연다.
            button { class: "btn primary",
                onclick: move |_| {
                    ui.selected.set(None);
                    ui.editor.set(Some(EventDraft::new_event(anchor)));
                },
                "+ 새 일정" }
            // 알림·설정은 타이틀바(창 버튼 옆)로 이동 — components/titlebar.rs.
        }
    }
}

// ---------------------------------------------------------------------------
// MonthView — Phase 4 우선 뷰 (§3.1 6주 그리드 + 칩 + "+N" 뼈대)
// ---------------------------------------------------------------------------

/// 월 셀 렌더 입력.
#[derive(Clone)]
struct CellRender {
    key: String,
    cls: String,
    daynum: String,
    date: NaiveDate,
    /// 한국 달력 주석(공휴일·절기·음력) 한 줄 — 비면 미표시.
    annot: String,
    /// 툴팁(음력 전체 표기 포함).
    annot_title: String,
    /// 그 날 마감 미완료 할 일(배지 수·툴팁).
    tasks: Vec<String>,
    /// 생활 합성 칩(스펙 §7) — 납기·구독 회차. 뷰당 1회 전개한 맵에서 조회.
    chips: Vec<viewmodel::LifeChip>,
}

fn MonthView() -> Element {
    let mut ui = use_context::<UiState>();
    let tz = context::ctx().view_tz.clone();
    let anchor = *ui.anchor.read();
    let settings = ui.settings.read().clone().unwrap_or_default();
    let week_mon = settings.week_mon;
    let show_weekend = settings.show_weekend;
    let show_week_num = settings.show_week_num;
    let weeks = viewmodel::clamp_month_weeks(settings.month_weeks);
    let grid = viewmodel::month_grid_weeks(anchor, &tz, week_mon, weeks);
    // U3 — 카테고리 필터 게이트(filtered_items) 적용 후 배치.
    let items = filtered_items(&ui);
    let cals = ui.calendars.read().clone();
    // 열 계획 — 표시 순서(월0 인덱스) ↔ 그리드 내 실제 위치(회전 공식).
    // show_weekend=false면 토·일 제외, weekMon 회전은 헤더·셀·바가 같은
    // 계획을 소비해 정렬을 보장한다.
    let cols = viewmodel::month_columns(week_mon, show_weekend);
    let planned: Vec<(usize, usize)> = cols
        .iter()
        .enumerate()
        .map(|(pos, &w)| (if week_mon { w } else { (w + 1) % 7 }, pos))
        .collect();
    // 그리드 열 → 표시 위치(숨은 열 = usize::MAX).
    let mut pos_of_grid = [usize::MAX; 7];
    for &(g, pos) in &planned {
        pos_of_grid[g] = pos;
    }
    // 요일 헤더 — 실제 요일 기반 색(일=danger·토=info).
    let dow_cells: Vec<(&str, &str)> = cols
        .iter()
        .map(|&w| {
            let cls = if w == 6 { "dow sun" } else if w == 5 { "dow sat" } else { "dow" };
            (viewmodel::dow_name_mon0(w), cls)
        })
        .collect();
    // 전체 표시 열 수(주번호 열 포함) — CSS 그리드 템플릿 인라인 오버라이드.
    // 주번호 열은 좁은 고정 폭 — 날짜 열과 같은 1fr이면 한 칸을 통째로 낭비한다.
    let grid_cols_style = format!(
        "grid-template-columns:{}repeat({},minmax(0,1fr));",
        if show_week_num { "36px " } else { "" },
        planned.len()
    );
    // B5 드래그 중 표시 — 드롭 후보 셀 하이라이트.
    let drag_hover = match ui.drag.read().clone() {
        Some(DragState::RangeSelect { hover_date, .. })
        | Some(DragState::ChipDrag { hover_date, .. }) => Some(hover_date),
        _ => None,
    };
    // 월 그리드 — 셀은 daynum·드래그 타깃만, 바·칩·"+N"은 행 레이어에서
    // 통합 lane(viewmodel::month_row_layouts)으로 배치한다. 셀 안 플로우
    // 배치를 하지 않으므로 긴 제목·밀집·다일 바가 행 높이/열 폭을 흔들지 않는다.
    // 창 높이에 맞춘 lane 수(register_ui_scale) — 행 최소 높이와 짝.
    let lanes = if weeks >= 6 { *ui.month_lanes.read() } else { viewmodel::month_lanes_for_rows(*ui.css_height.read(), weeks) };
    let layouts = viewmodel::month_row_layouts_rows(&items, grid[0].date, &tz, lanes, weeks);
    let grid_dates: Vec<NaiveDate> = grid.iter().map(|c| c.date).collect();
    let annots = viewmodel::day_annotations(&grid_dates, viewmodel::kr_opts(&settings), false);
    let task_map = viewmodel::open_tasks_by_date(&ui.tasks.read());
    // 생활 오버레이(Task 12 — 스펙 §7) — 표시 창(그리드 첫~끝 셀의 달)을 렌더당
    // 1회 전개해 날짜 맵으로. 셀은 이 맵만 본다(셀마다 재전개 없음).
    let life_map = match ui.life.read().clone() {
        Some(life) => {
            let toggles = *ui.life_cal.read();
            let first = grid[0].date;
            let last = grid[grid.len() - 1].date;
            viewmodel::chips_by_date(viewmodel::life_chips(
                &life,
                viewmodel::today(&tz),
                (first.year(), first.month(), last.year(), last.month()),
                toggles.bills,
                toggles.subs,
                toggles.birthdays,
            ))
        }
        None => std::collections::BTreeMap::new(),
    };
    // R8 — 생활 칩은 mlayer의 lane 행들 뒤 추가 행에 놓인다. 셀 플로우 배치는
    // .mlayer(top:28px 절대 레이어)의 lane 0 바에 가려졌다. 행 최소 높이엔 칩
    // 행 수(하루 최대 칩 수 — 같은 날 여러 항목은 세로 스택)를 더 적립해
    // mlayer가 다음 행으로 넘치지 않게 한다(칩이 없으면 기존 높이 그대로).
    let chip_rows = life_map.values().map(Vec::len).max().unwrap_or(0);
    let mrow_min = viewmodel::month_row_min_px(lanes, chip_rows);
    let chip_row = lanes + 1;
    let flash = *ui.flash_date.read();
    let cells: Vec<CellRender> = grid
        .iter()
        .zip(annots.iter())
        .map(|(cell, annot)| {
            let mut cls = String::from("mcell");
            if annot.is_holiday() {
                cls.push_str(" holiday");
            }
            if !cell.in_month {
                cls.push_str(" out");
            }
            if cell.is_today {
                cls.push_str(" today");
            }
            if drag_hover == Some(cell.date) {
                cls.push_str(" drag-target");
            }
            if flash == Some(cell.date) {
                cls.push_str(" flash");
            }
            // 주말 색 — 실제 요일 기준(회전·열 제외와 무관).
            match cell.date.weekday().num_days_from_monday() {
                6 => cls.push_str(" wk-sun"),
                5 => cls.push_str(" wk-sat"),
                _ => {}
            }
            CellRender {
                key: cell.date.to_string(),
                cls,
                // N주 보기 — 달이 바뀌는 1일엔 "10월 1일"로 월을 알린다.
                daynum: if weeks < 6 && cell.date.day() == 1 {
                    format!("{}월 1일", cell.date.month())
                } else {
                    cell.date.day().to_string()
                },
                date: cell.date,
                annot: annot.compact(),
                annot_title: [annot.holiday.clone(), annot.term.map(str::to_string), annot.lunar_full.clone()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · "),
                tasks: task_map.get(&cell.date).cloned().unwrap_or_default(),
                chips: life_map.get(&cell.date).cloned().unwrap_or_default(),
            }
        })
        .collect();
    /// 레이어 슬롯 1개 — 바 / 칩 / "+N".
    #[derive(Clone)]
    enum SlotKind {
        Bar { cls: String, colors: String, title: String },
        Chip { cell_date: NaiveDate },
        More { date: NaiveDate, label: String },
    }
    #[derive(Clone)]
    struct Slot {
        key: String,
        pos: String,
        kind: SlotKind,
        item: Option<OccurrenceItem>,
        /// 호버 카드용 복제(rsx 클로저 이동 충돌 회피).
        hover: Option<OccurrenceItem>,
    }
    // 표시 열의 그리드 범위(연속) — 주말 숨김 때 바 클리핑 기준.
    let (vis_lo, vis_hi) = (planned[0].0, planned[planned.len() - 1].0);
    let wn_offset = usize::from(show_week_num);
    let last_lane = lanes - 1;
    struct MonthRow {
        key: String,
        style: String,
        weeknum: Option<String>,
        cells: Vec<CellRender>,
        slots: Vec<Slot>,
        /// life 칩 슬롯 — (표시 위치, 칩들) 비어 있지 않은 열만(R8 — mlayer
        /// 추가 행에서 소비. cells는 셀 렌더 루프가 소비해 미리 떼어 둔다).
        lslots: Vec<(usize, Vec<viewmodel::LifeChip>)>,
    }
    let rows: Vec<MonthRow> = layouts
        .into_iter()
        .enumerate()
        .map(|(ri, layout)| {
            let mut slots = Vec::new();
            for p in &layout.visible {
                // 주말 숨김 클리핑 — 숨은 구간으로 잘린 끝은 cap 없이 이어짐 표시.
                let (cs, ce) = (p.start_col.max(vis_lo), p.end_col.min(vis_hi));
                if cs > ce || pos_of_grid[cs] == usize::MAX || pos_of_grid[ce] == usize::MAX {
                    continue;
                }
                let pos = format!(
                    "grid-row:{};grid-column:{}/{};",
                    p.lane + 1,
                    pos_of_grid[cs] + 1 + wn_offset,
                    pos_of_grid[ce] + 2 + wn_offset,
                );
                let key = format!("s-{}-{}", p.item.event.id, p.item.occurrence.original_date);
                let kind = if p.is_bar {
                    let color = viewmodel::event_color(&p.item.event, &cals);
                    let mut cls = String::from("mbar");
                    if viewmodel::all_day_past(&p.item.occurrence.when, viewmodel::today(&tz))
                        || viewmodel::event_phase(&p.item.occurrence.when, application::chrono::Utc::now()).0
                    {
                        cls.push_str(" past");
                    }
                    if !p.continues_before && cs == p.start_col {
                        cls.push_str(" cap-start");
                    }
                    if !p.continues_after && ce == p.end_col {
                        cls.push_str(" cap-end");
                    }
                    let mut colors = format!("--ev:{color}{}", theme::ev_ink_vars(&color));
                    let mut title = p.item.event.title.clone();
                    if let Some((f, label)) = viewmodel::allday_progress(
                        &p.item.occurrence.when,
                        grid[ri * 7 + cs].date,
                        grid[ri * 7 + ce].date,
                        viewmodel::today(&tz),
                    ) {
                        cls.push_str(" inprog");
                        colors.push_str(&format!(";--prog:{:.1}%", f * 100.0));
                        title = format!("{title} · {label}");
                    }
                    SlotKind::Bar { cls, colors, title }
                } else {
                    SlotKind::Chip { cell_date: grid[ri * 7 + p.start_col].date }
                };
                slots.push(Slot { key, pos, kind, item: Some(p.item.clone()), hover: Some(p.item.clone()) });
            }
            for (g, &n) in layout.hidden.iter().enumerate() {
                if n == 0 || pos_of_grid[g] == usize::MAX {
                    continue;
                }
                slots.push(Slot {
                    key: format!("more-{ri}-{g}"),
                    pos: format!(
                        "grid-row:{};grid-column:{};",
                        last_lane + 1,
                        pos_of_grid[g] + 1 + wn_offset
                    ),
                    kind: SlotKind::More {
                        date: grid[ri * 7 + g].date,
                        label: format!("+{n}개 더"),
                    },
                    item: None,
                    hover: None,
                });
            }
            // 주번호 — 행의 목요일 ISO 주(회전 불변: 그리드 상 목요일 위치).
            let weeknum = show_week_num.then(|| {
                let thu = if week_mon { grid[ri * 7 + 3].date } else { grid[ri * 7 + 4].date };
                viewmodel::iso_week_label(thu)
            });
            let row_cells: Vec<CellRender> =
                planned.iter().map(|&(g, _)| cells[ri * 7 + g].clone()).collect();
            let lslots: Vec<(usize, Vec<viewmodel::LifeChip>)> = row_cells
                .iter()
                .enumerate()
                .filter(|(_, c)| !c.chips.is_empty())
                .map(|(ci, c)| (ci, c.chips.clone()))
                .collect();
            MonthRow {
                key: format!("mrow-{ri}"),
                style: grid_cols_style.clone(),
                weeknum,
                cells: row_cells,
                slots,
                lslots,
            }
        })
        .collect();
    let mgrid_cls = if drag_hover.is_some() { "mgrid dragging" } else { "mgrid" };
    rsx! {
        div { class: "monthview",
            div { class: "dowrow", style: "{grid_cols_style}",
                if show_week_num {
                    div { class: "dow wn", "주" }
                }
                for (name, cls) in dow_cells {
                    div { class: cls, "{name}" }
                }
            }
            div { class: "{mgrid_cls}", style: "--mrow-min:{mrow_min}px;grid-template-rows:repeat({weeks},minmax(var(--mrow-min, 112px),1fr))",
                for row in rows {
                    div { class: "mrow", key: "{row.key}", style: "{row.style}",
                        if let Some(wn) = &row.weeknum {
                            div { class: "weeknum", key: "wn-{row.key}", "{wn}" }
                        }
                        for cell in row.cells {
                            div { key: "{cell.key}", class: "{cell.cls}",
                                "data-date": "{cell.key}",
                                // B5 드래그 상태머신(components::drag) — mousedown으로
                                // 범위 선택을 시작하고, hover로 드롭 후보를 따라가며,
                                // mouseup으로 확정한다. 칩 mousedown은 stop_propagation
                                // 이라 여기에 도달하지 않는다.
                                onmousedown: move |e| drag::cell_press(&mut ui, e, cell.date),
                                onmouseenter: move |e| drag::cell_hover(&mut ui, e, cell.date),
                                onmouseup: move |_| {
                                    if !task_drop_on_day(&mut ui, cell.date) {
                                        drag::cell_release(&mut ui, cell.date)
                                    }
                                },
                                // 빈 칸 클릭 → 생성 팝오버(해당 날짜 프리필, B-II).
                                // 드래그 종료 직후의 합성 클릭은 폐기한다.
                                onclick: move |_| {
                                    if drag::synthetic_click(&mut ui) {
                                        return;
                                    }
                                    // 설정 `newEventOn` — 기본 더블클릭, 옵션 클릭.
                                    if !blank_click_should_open(&mut ui, cell.date, 0) {
                                        return;
                                    }
                                    ui.selected.set(None);
                                    ui.editor.set(Some(EventDraft::new_event(cell.date)));
                                },
                                div { class: "dayline", title: "{cell.annot_title}",
                                    if !cell.annot.is_empty() {
                                        span { class: "dannot", "{cell.annot}" }
                                    }
                                    if !cell.tasks.is_empty() {
                                        span { class: "mtask", "data-testid": "mtask",
                                            title: "할 일 마감\n{cell.tasks.join(\"\\n\")}",
                                            // 클릭 = 그 날 일 뷰(셀 편집기 열기와 구분).
                                            onmousedown: move |e| e.stop_propagation(),
                                            onclick: move |e| {
                                                e.stop_propagation();
                                                ui.view.set(ViewKind::Day);
                                                ui.anchor.set(cell.date);
                                            },
                                            "☐ {cell.tasks.len()}"
                                        }
                                    }
                                    {
                                        let has = ui.note_marks.read().daily.contains(&cell.date);
                                        rsx! {
                                            button {
                                                class: if has { "daynote has" } else { "daynote" },
                                                "data-testid": "month-daily-note",
                                                title: if has { "업무일지 열기" } else { "업무일지 쓰기" },
                                                "aria-label": if has { "업무일지 열기" } else { "업무일지 쓰기" },
                                                onmousedown: move |e| e.stop_propagation(),
                                                onclick: move |e| {
                                                    e.stop_propagation();
                                                    crate::notes::open_daily(&mut ui, cell.date);
                                                },
                                                crate::icons::IcMemo {}
                                            }
                                        }
                                    }
                                    div { class: "daynum", "{cell.daynum}" }
                                }
                            }
                        }
                        // lane 레이어 — 셀 위 절대 배치, 셀 그리드와 같은 열 계획.
                        // 레이어는 pointer-events 없음(셀 클릭·드래그 통과), 슬롯만 auto.
                        // R8: life 칩(스펙 §7)도 여기 마지막 행에 얹는다 — 이벤트가
                        // 아닌 합성물(납기·구독 회차)이라 lane 계산 밖이고, 셀 플로우에
                        // 두면 lane 0 바에 가려졌다. 드래그 불가(LifeChipNode가
                        // mousedown을 차단해 셀 드래그 상태머신에 들지 않는다).
                        if !row.slots.is_empty() || !row.lslots.is_empty() {
                            // lane 행은 20px 고정(기존 grid-auto-rows와 동일 수치를
                            // 명시 트랙으로), 마지막 칩 트랙은 1fr — 레이어가 셀 바닥
                            // (.mlayer bottom:0)까지 뻗고 칩 슬롯이 그 바닥에 붙는다
                            // (lane 개수·"+N개 더" 유무와 무관하게 생활 칩은 항상 셀
                            // 맨 아래). 같은 날 칩 여러 개 = 세로 스택, 행 최소 높이가
                            // 칩 행 수를 적립해 넘침 없다.
                            div {
                                class: "mlayer",
                                style: "{row.style}grid-template-rows:repeat({lanes},20px) 1fr;grid-auto-rows:min-content;",
                                for slot in row.slots {
                                    match slot.kind.clone() {
                                        SlotKind::Bar { cls, colors, title } => rsx! {
                                            div { key: "{slot.key}", class: "{cls}",
                                                style: "{slot.pos}{colors}",
                                                // title 속성 금지 — 바는 onmouseenter로 상세 카드
                                                // (HoverCard)를 띄운다. title까지 걸면 전역 툴팁
                                                // (assets/tooltip.js)이 함께 떠 미리보기가 2중으로
                                                // 겹치던 결함(2026-10-04).
                                                onmousedown: move |e| e.stop_propagation(),
                                                onclick: move |e| {
                                                    e.stop_propagation();
                                                    if let Some(it) = slot.item.clone() {
                                                        open_event(&mut ui, &it);
                                                    }
                                                },
                                                onmouseenter: move |e| {
                                                    if let Some(it) = slot.hover.clone() {
                                                        hover_on(&mut ui, &it, &e);
                                                    }
                                                },
                                                onmouseleave: move |_| hover_off(&mut ui),
                                                "{title}"
                                            }
                                        },
                                        SlotKind::Chip { cell_date } => rsx! {
                                            div { key: "{slot.key}", class: "mslot", style: "{slot.pos}",
                                                if let Some(item) = slot.item.clone() {
                                                    Chip { item: item, tz: tz.clone(), cell_date: Some(cell_date) }
                                                }
                                            }
                                        },
                                        SlotKind::More { date, label } => rsx! {
                                            // "+N개 더" → 당일 Day 뷰(계획 §1 MonthView).
                                            div { key: "{slot.key}", class: "more", style: "{slot.pos}",
                                                onmousedown: move |e| e.stop_propagation(),
                                                onclick: move |e| {
                                                    e.stop_propagation();
                                                    ui.selected.set(None);
                                                    ui.view.set(ViewKind::Day);
                                                    ui.anchor.set(date);
                                                },
                                                "{label}"
                                            }
                                        },
                                    }
                                }
                                // life 칩 행 — lane 행들 뒤의 추가 행(lane 계산은
                                // 그대로, append-only). 래퍼(.lslot)는 pointer-events
                                // 없음으로 셀 클릭·드래그를 통과시키고 칩만 받는다.
                                for (ci, chips) in row.lslots {
                                    div {
                                        key: "lslot-{row.key}-{ci}",
                                        class: "lslot",
                                        style: "grid-row:{chip_row};grid-column:{ci + 1 + wn_offset};",
                                        for c in chips {
                                            LifeChipNode { key: "lc-{c.id}-{c.date}", chip: c }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// WeekView · DayView(sbs 스텁) · AgendaView
// ---------------------------------------------------------------------------

/// 주간 열 렌더 입력(C-1) — 헤더·종일 밴드·시간 그리드 블록 분리.
struct WeekColRender {
    key: String,
    label: String,
    today: bool,
    /// 타임블로킹 드롭 시각 프리필 대상 날짜(계획 time-blocking Task 3).
    date: NaiveDate,
    /// 시간 그리드 절대 배치 블록(lane 분할 결과) — lane 병렬 모드에서 소비.
    events: Vec<viewmodel::WeekEventRender>,
    /// lane 상한([`viewmodel::WEEK_MAX_LANES`])을 넘긴 겹침의 "+N" 묶음.
    more: Vec<viewmodel::WeekOverflow>,
    /// 스택 폴백(칸폭 < `overlapThreshold`) 모드에서 소비하는 timed 회차 —
    /// 기존 칩 경로(상세·클릭)를 그대로 쓴다.
    timed: Vec<OccurrenceItem>,
}

/// C-1 겹침 폴백 판정용 7열 고정분할 계산 폭 — 가정(A6 승인): 뷰포트
/// 1280 − 사이드바 232 − 콘텐츠 패딩 24 − 시간 눈금 열 48 = 976, 976/7.
/// 리사이즈 측정은 하지 않는다. 이 폭이 레거시 `overlapThreshold`(기본 84)
/// 미만이면 lane 병렬 대신 스택 렌더로 폴백한다.
const WEEK_COL_WIDTH_PX: f64 = 976.0 / 7.0;

/// 주간 7열 시간 그리드(C-1) — 0-23 눈금 열 + 이벤트 절대 배치(top: 분 기반
/// %, height: duration 기반 %). 종일 밴드는 ④ 리뷰 HIGH 반려분 수정으로 고정
/// 높이의 별도 행(`.wbandrow`)으로 분리했다 — 기존에는 열 안 플로우 `.band`가
/// `.wtimegrid`를 밀었지만 `.wgutter`는 top 0 고정이라 종일 존재 시 블록
/// top%가 전체 어긋났고, 열별 밴드 유무가 열 간 기준선을 불일치시켰다. 밴드
/// 행은 주 전체 최대 종일 칩 수의 공통 높이로 모든 열이 같은 오프셋을 갖고,
/// 그 아래 그리드 행(`.wgridrow`)의 gutter·daycol 시작점이 항상 일치한다.
/// timed는 [`viewmodel::week_layout`]의 lane 분할로 얹는다. `weekMon`은
/// [`viewmodel::week_start_on`]으로, 라벨은 `t24`로 반영한다. LoadRange 창은
/// 기존 계약(주=7일, 월요일 고정)을 유지한다 — 따라서 `weekMon=false`의
/// 표시 주(일요일 시작)는 창과 앵커가 결정적으로 어긋나 열 공백이 항상
/// 발생한다(첫 열(일요일)이 창 끝 경계에 걸린다). Month 그리드(월요일
/// 고정)와도 앵커가 어긋남 — C-3에서 창 재하이드레이트 과제.
fn WeekView() -> Element {
    let mut ui = use_context::<UiState>();
    let gdrag_cls = grid_drag::active_class(&ui);
    let tz = context::ctx().view_tz.clone();
    let settings = ui.settings.read().clone().unwrap_or_default();
    let anchor = *ui.anchor.read();
    let start = viewmodel::week_start_on(anchor, settings.week_mon);
    let days: Vec<NaiveDate> = (0..7).map(|i| start + Duration::days(i)).collect();
    // 주말 숨김 = 근무 주(rust-calendar Work Week) — 그리드 열(0..7) → 표시 위치.
    let pos_of: [Option<usize>; 7] = {
        let mut m = [None; 7];
        let mut p = 0;
        for (g, d) in days.iter().enumerate() {
            let weekend = matches!(d.weekday(), application::chrono::Weekday::Sat | application::chrono::Weekday::Sun);
            if settings.show_weekend || !weekend {
                m[g] = Some(p);
                p += 1;
            }
        }
        m
    };
    let ncols = pos_of.iter().filter(|x| x.is_some()).count();
    let wcols_style = format!("--wcols:{ncols};");
    let items = filtered_items(&ui);
    let cals = ui.calendars.read().clone();
    let buckets = viewmodel::bucket_by_date(&items, &tz);
    let today = viewmodel::today(&tz);
    let fallback = WEEK_COL_WIDTH_PX < f64::from(settings.overlap_threshold);
    let cols: Vec<WeekColRender> = days
        .iter()
        .enumerate()
        .filter(|(g, _)| pos_of[*g].is_some())
        .map(|(_, d)| d)
        .map(|d| {
            let day_items: Vec<OccurrenceItem> =
                buckets.get(d).into_iter().flatten().cloned().collect();
            let timed: Vec<OccurrenceItem> = day_items
                .into_iter()
                .filter(|i| !i.event.is_all_day() && !viewmodel::is_long_timed(i))
                .collect();
            let (events, more) = viewmodel::cap_week_lanes(
                viewmodel::week_layout(*d, &timed, &tz, settings.t24),
                viewmodel::WEEK_MAX_LANES,
            );
            WeekColRender {
                key: d.to_string(),
                label: viewmodel::day_label(*d),
                today: *d == today,
                date: *d,
                events,
                more,
                timed,
            }
        })
        .collect();
    // 헤더 행은 본문 행과 별도 벡터로 — cols를 두 루프가 소비하는 이동 충돌 회피.
    let week_annots = viewmodel::day_annotations(&days, viewmodel::kr_opts(&settings), true);
    // (key, label, today, 주석, 공휴일)
    let vis_annots: Vec<viewmodel::DayAnnot> = week_annots
        .iter()
        .enumerate()
        .filter(|(g, _)| pos_of[*g].is_some())
        .map(|(_, a)| a.clone())
        .collect();
    let week_hol = if settings.show_holidays_kr {
        let y = start.year();
        (y..=y + 1).flat_map(domain::holidays_kr::korean_holidays).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    // (key, label, today, 주석, 공휴일, 요일 색 클래스 — 월 그리드와 같은 규칙)
    let heads: Vec<(String, String, bool, String, bool, &'static str)> = cols
        .iter()
        .zip(vis_annots.iter())
        .map(|(c, a)| {
            let tone = match viewmodel::day_tone(c.date, &week_hol) {
                "red" => " red",
                "sat" => " sat",
                _ => "",
            };
            (c.key.clone(), c.label.clone(), c.today, a.compact(), a.is_holiday(), tone)
        })
        .collect();
    // 시간 눈금 0-23 — `t24` 반영 라벨.
    let hours: Vec<String> = (0..24).map(|h| gutter_label(h, settings.t24)).collect();
    // 보조 시간대 — 주 첫날 기준 변환(주 중 DST 전환은 드물어 첫날 라벨로 충분,
    // 일 뷰는 그 날짜로 정확히).
    let sec_tz = viewmodel::secondary_tz(&settings.secondary_tz, &tz);
    let sec_hours: Vec<String> = sec_tz
        .as_ref()
        .map(|z| viewmodel::secondary_hour_labels(start, &tz, z, settings.t24))
        .unwrap_or_default();
    let gutter_style = if sec_tz.is_some() { "--gutter-w:96px" } else { "" };
    let gutter_head: Option<(String, String)> =
        sec_tz.as_ref().map(|z| (viewmodel::tz_abbrev(start, &tz), viewmodel::tz_abbrev(start, z)));
    let hour_rows: Vec<(String, Option<String>)> =
        hours.iter().enumerate().map(|(i, h)| (h.clone(), sec_hours.get(i).cloned())).collect();
    // 종일 밴드 — 여러 날 종일은 열을 가로지르는 바 하나로, 월 그리드와 같은
    // 통합 lane 배치(month_row_layouts의 첫 행 = 이 주)를 쓴다. 열마다 칩을
    // 반복하던 기존 방식은 같은 이벤트가 열마다 다른 줄에 찍혀 어긋났다.
    let allday_items: Vec<OccurrenceItem> =
        items.iter().filter(|i| i.event.is_all_day() || viewmodel::is_long_timed(i)).cloned().collect();
    let band_layout = viewmodel::month_row_layouts(
        &allday_items,
        start,
        &tz,
        viewmodel::MONTH_VISIBLE_LANES,
    )
    .into_iter()
    .next()
    .unwrap_or_default();
    let band_lanes = band_layout.lanes_used;
    let band_h = week_band_row_h(band_lanes);
    #[derive(Clone)]
    struct BandSlot {
        key: String,
        cls: String,
        style: String,
        title: String,
        item: Option<OccurrenceItem>,
        hover: Option<OccurrenceItem>,
        more_date: Option<NaiveDate>,
    }
    // 숨긴 열로 잘린 바 — 보이는 첫·끝 열로 클리핑(없으면 제외).
    let clip = |a: usize, b: usize| -> Option<(usize, usize)> {
        let s = (a..=b).find_map(|g| pos_of[g])?;
        let e = (a..=b).rev().find_map(|g| pos_of[g])?;
        Some((s, e))
    };
    let mut band_slots: Vec<BandSlot> = band_layout
        .visible
        .iter()
        .filter_map(|p| clip(p.start_col, p.end_col).map(|c| (p, c)))
        .map(|(p, (vs, ve))| {
            // 숨긴 주말로 잘렸으면 그쪽 끝은 둥근 캡 없이 이어짐으로 둔다.
            let clipped_start = pos_of[p.start_col].is_none();
            let clipped_end = pos_of[p.end_col].is_none();
            let color = viewmodel::event_color(&p.item.event, &cals);
            let mut cls = String::from("mbar");
                    if viewmodel::all_day_past(&p.item.occurrence.when, viewmodel::today(&tz))
                        || viewmodel::event_phase(&p.item.occurrence.when, application::chrono::Utc::now()).0
                    {
                        cls.push_str(" past");
                    }
            if !p.continues_before && !clipped_start {
                cls.push_str(" cap-start");
            }
            if !p.continues_after && !clipped_end {
                cls.push_str(" cap-end");
            }
            let mut title = p.item.event.title.clone();
            let mut prog = String::new();
            if let Some((f, label)) = viewmodel::allday_progress(
                &p.item.occurrence.when,
                days[p.start_col],
                days[p.end_col],
                viewmodel::today(&tz),
            ) {
                cls.push_str(" inprog");
                prog = format!(";--prog:{:.1}%", f * 100.0);
                title = format!("{title} · {label}");
            }
            BandSlot {
                key: format!("wb-{}-{}", p.item.event.id, p.item.occurrence.original_date),
                cls,
                style: format!(
                    "grid-row:{};grid-column:{}/{};--ev:{color}{prog}{}",
                    p.lane + 1,
                    vs + 2,
                    ve + 3,
                    theme::ev_ink_vars(&color)
                ),
                title,
                item: Some(p.item.clone()),
                hover: Some(p.item.clone()),
                more_date: None,
            }
        })
        .collect();
    for (c, &n) in band_layout.hidden.iter().enumerate() {
        let Some(pc) = pos_of[c] else { continue };
        if n > 0 {
            band_slots.push(BandSlot {
                key: format!("wb-more-{c}"),
                cls: "more".into(),
                style: format!(
                    "grid-row:{};grid-column:{};",
                    viewmodel::MONTH_VISIBLE_LANES,
                    pc + 2
                ),
                title: format!("+{n}개 더"),
                item: None,
                hover: None,
                more_date: Some(days[c]),
            });
        }
    }
    let band_rows_style = format!(
        "height:{band_h}px;grid-template-rows:repeat({},20px);",
        band_lanes.max(1)
    );
    let band_span = format!("grid-row:1/{};", band_lanes.max(1) + 1);
    // 첫 표시 스크롤 — 오늘이 보이는 주면 지금 −2시간, 아니면 07:00 부근.
    use_effect(move || {
        document::eval(
            "requestAnimationFrame(() => { const c = document.querySelector('.content'); \
             const g = document.querySelector('.wgridrow'); if (!c || !g) return; \
             const off = g.getBoundingClientRect().top - c.getBoundingClientRect().top + c.scrollTop; \
             const st = document.querySelector('.wsticky'); \
             const nl = document.querySelector('.nowline'); \
             const h = nl ? Math.max(0, parseFloat(nl.style.top) / 100 * 24 - 2) : 7; \
             const hp = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--hour-h')) || 42; \
             c.scrollTop = Math.max(0, off + h * hp - (st ? st.offsetHeight : 0) - 14); })",
        );
    });
    // ④ 리뷰 LOW — DST 자정 중복·공백으로 `week_layout`이 timed 회차를 생략한
    // 수(열 합계). 판정은 호출부 몫으로, 0보다 크면 1행만 남긴다.
    let skipped: usize = cols
        .iter()
        .map(|c| c.timed.len().saturating_sub(c.events.len()))
        .sum();
    if skipped > 0 {
        context::log(&format!(
            "WEEK_LAYOUT_SKIPPED n={skipped} — 열 창 미판정(DST 자정 중복·공백) 또는 클리핑 소실 회차 생략"
        ));
    }
    rsx! {
        div { class: "weekview", style: "{gutter_style};{wcols_style}",
            div { class: "wsticky",
                div { class: "wthead",
                    div { class: "wgutter wgutter-head",
                        if let Some((a, b)) = &gutter_head {
                            span { class: "gh-tz", "{b}" }
                            span { class: "gh-tz main", "{a}" }
                        }
                    }
                    for h in heads {
                        // RSI 22 — 요일(작게) + 날짜(크게, 오늘은 accent 배지). 원 라벨은 data-label.
                        div { key: "h-{h.0}",
                            class: format!("wday{}{}{}", if h.2 { " today" } else { "" }, if h.4 { " holiday" } else { "" }, h.5),
                            "data-label": "{h.1}",
                            "aria-label": "{h.1}",
                            span { class: "wday-dow", "{viewmodel::weekday_ko(&h.0)}" }
                            span { class: "wday-num", "{viewmodel::day_num(&h.0)}" }
                            if !h.3.is_empty() {
                                span { class: "wannot", "{h.3}" }
                            }
                            {
                                let day = NaiveDate::parse_from_str(&h.0, "%Y-%m-%d").ok();
                                let has = day.is_some_and(|d| ui.note_marks.read().daily.contains(&d));
                                rsx! {
                                    if let Some(day) = day {
                                        button {
                                            class: if has { "daynote has" } else { "daynote" },
                                            "data-testid": "week-daily-note",
                                            title: if has { "업무일지 열기" } else { "업무일지 쓰기 (L)" },
                                            "aria-label": if has { "업무일지 열기" } else { "업무일지 쓰기" },
                                            onmousedown: move |e| e.stop_propagation(),
                                            onclick: move |e| {
                                                e.stop_propagation();
                                                crate::notes::open_daily(&mut ui, day);
                                            },
                                            crate::icons::IcMemo {}
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if band_h > 0.0 {
                    // 종일 밴드 행 — 모든 열(밴드 없는 열 포함)이 같은 고정
                    // 높이를 공유해 아래 그리드 행의 시작 오프셋이 열과
                    // 무관하게 일치한다. 주 전체 종일 0건이면 행 자체를
                    // 생략한다(gutter·grid 정렬은 그리드 행만으로 성립).
                    div { class: "wbandrow", style: "{band_rows_style}",
                        div { class: "wgutter", style: "{band_span}" }
                        for (i, col) in cols.iter().enumerate() {
                            div { key: "b-{col.key}",
                                class: if col.today { "wband today" } else { "wband" },
                                style: "{band_span}grid-column:{i + 2};",
                            }
                        }
                        for slot in band_slots {
                            div { key: "{slot.key}", class: "{slot.cls}", style: "{slot.style}",
                                title: "{slot.title}",
                                onclick: move |e| {
                                    e.stop_propagation();
                                    if let Some(d) = slot.more_date {
                                        ui.selected.set(None);
                                        ui.view.set(ViewKind::Day);
                                        ui.anchor.set(d);
                                    } else if let Some(it) = slot.item.clone() {
                                        open_event(&mut ui, &it);
                                    }
                                },
                                onmouseenter: move |e| {
                                    if let Some(it) = slot.hover.clone() {
                                        hover_on(&mut ui, &it, &e);
                                    }
                                },
                                onmouseleave: move |_| hover_off(&mut ui),
                                "{slot.title}"
                            }
                        }
                    }
                }
            }
            div { class: "wtimebody{gdrag_cls}",
                onmouseup: move |_| grid_drag::release(&mut ui),
                div { class: "wgridrow",
                    div { class: "wgutter",
                        for (g, sg) in hour_rows {
                            div { class: "whour",
                                if let Some(sg) = sg {
                                    span { class: "whour-sec", "{sg}" }
                                }
                                span { class: "whour-main", "{g}" }
                            }
                        }
                    }
                    for col in cols {
                        div { key: "{col.key}",
                            class: if col.today { "wdaycol today" } else { "wdaycol" },
                            "data-date": "{col.key}",
                            if fallback {
                                // 겹침 폴백 — lane 병렬 대신 기존 칩 스택 렌더.
                                for item in col.timed {
                                    Chip { item: item, tz: tz.clone() }
                                }
                            } else {
                                div { class: "wtimegrid",
                                    onmousedown: move |e| grid_drag::grid_press(&mut ui, e, col.date),
                                    onmousemove: move |e| {
                                        task_hover(&mut ui, &e, col.date);
                                        grid_drag::grid_hover(&mut ui, e, col.date)
                                    },
                                    // 타임블로킹 드롭 — 끄는 동안 블록은 포인터를 통과시켜(CSS)
                                    // 좌표가 항상 이 그리드 기준이다.
                                    onmouseup: move |e| task_drop(&mut ui, &e, col.date),
                                    if settings.work_shade {
                                        for (i, (top, h)) in viewmodel::offhours_bands_kr(col.date, viewmodel::work_hours(&settings), settings.show_holidays_kr).into_iter().enumerate() {
                                            div { key: "off-{i}", class: "offhours", style: "top:{top}%;height:{h}%" }
                                        }
                                    }
                                    for block in col.events {
                                        WeekBlock { render: block, date: col.date }
                                    }
                                    for (i, m) in col.more.iter().enumerate() {
                                        div { key: "more-{i}",
                                            class: "wblock wmore",
                                            title: "겹친 일정 {m.count}개 더 — 일 보기로 열기",
                                            style: format!(
                                                "top:{:.4}%; height:{:.4}%; left:{:.4}%; width:{:.4}%;",
                                                m.start_min as f64 / 14.4,
                                                (m.duration_min.max(30)) as f64 / 14.4,
                                                m.lane as f64 * 100.0 / m.lane_count as f64,
                                                100.0 / m.lane_count as f64,
                                            ),
                                            onmousedown: move |e| e.stop_propagation(),
                                            onclick: {
                                                let d = col.date;
                                                move |e: MouseEvent| {
                                                    e.stop_propagation();
                                                    ui.selected.set(None);
                                                    ui.view.set(ViewKind::Day);
                                                    ui.anchor.set(d);
                                                }
                                            },
                                            span { class: "wmore-label", "+{m.count}" }
                                        }
                                    }
                                    GridGhost { date: col.date }
                                    TaskGhost { date: col.date }
                                    if col.today {
                                        NowLine {}
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// 현재 시각선 — 오늘 열의 시간 그리드 위(분 단위 top%). 자체 30초 틱으로
/// 갱신한다(주 뷰 전체를 다시 그리지 않는다).
fn NowLine() -> Element {
    let mut tick = use_signal(|| 0u64);
    use_future(move || async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let n = *tick.peek() + 1;
            tick.set(n);
        }
    });
    let _ = *tick.read();
    let tz = context::ctx().view_tz.clone();
    let now = application::chrono::Utc::now().with_timezone(&tz.tz());
    use application::chrono::Timelike;
    let minute = now.hour() * 60 + now.minute();
    let top = minute as f64 / 1440.0 * 100.0;
    let label = format!("{:02}:{:02}", now.hour(), now.minute());
    rsx! {
        div { class: "nowline", style: "top:{top:.4}%", title: "지금 {label}",
            span { class: "nowline-dot" }
        }
    }
}

/// 종일 밴드 행 높이 — lane 20px × lane 수 + 상하 여백 4px. 0이면 행 생략.
fn week_band_row_h(lanes: usize) -> f64 {
    if lanes == 0 {
        return 0.0;
    }
    lanes as f64 * 20.0 + 4.0
}

/// Day sbs 열 렌더 입력(C-2) — rsx 본문 전개용(0.6 파서 제한). `order`·
/// `pos`는 ←/→ 열 이동 버튼의 재정렬 계산에 쓴다.
struct DayColRender {
    key: String,
    title: String,
    color: String,
    provider: String,
    /// 말단 "기타" 열 — 이동 버튼이 없다.
    misc: bool,
    empty: bool,
    items: Vec<OccurrenceItem>,
    pos: usize,
    /// ←/→ onclick 클로저가 각자 소유하는 순서 복사본.
    order_left: Vec<String>,
    order_right: Vec<String>,
    can_left: bool,
    can_right: bool,
}

/// sbs 열 이동(C-2) — 현재 열 순서에서 `pos`를 `dir`칸 스왑하고 레거시
/// `sbsOrder` 키로 영속화한다. SettingsSnapshot에는 버전 필드가 없어 CAS
/// `expected_version`은 `None`(마지막-쓰기-승리, UpdateSettingsInput 계약)을
/// 쓴다 — hydrate 버전을 알 수 있는 경로가 없어 작은 쪽 선택. 쓰기 성공은
/// dispatch_write의 version bump 규약을 따르고, 즉시 렌더를 위해
/// `ui.settings`의 `sbs_order`도 함께 갱신한다.
fn move_sbs_col(ui: &mut UiState, order: &[String], pos: usize, dir: i32) {
    let target = pos as i64 + dir as i64;
    if target < 0 || target as usize >= order.len() {
        return;
    }
    let mut next: Vec<String> = order.to_vec();
    next.swap(pos, target as usize);
    let ok = dispatch_write(
        ui,
        AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: "sbsOrder".to_string(),
            value: serde_json::json!(next.clone()),
            expected_version: None,
        }),
    );
    if ok {
        let mut settings = ui.settings;
        let mut guard = settings.write();
        if let Some(v) = guard.as_mut() {
            v.sbs_order = Some(next);
        }
    }
}

/// 일간 보기 — Day side-by-side(C-2). 날짜 헤더는 유지하고 본문을 캘린더별
/// 열 grid로 바꾼다([`viewmodel::sbs_columns`] 그룹핑). 열 헤더는 캘린더명 +
/// provider 마크 텍스트(가정 A4 — 3중신호 제외), ←/→ 열 이동은
/// [`move_sbs_col`]로 `sbsOrder` 영속화. 종일은 열 위 공통 밴드. visible
/// 캘린더가 1개 이하면 기존 스텁과 시각적으로 동일한 단일 열(가정 A2 — sbs
/// 토글 없음). LoadRange 창은 기존 계약(Day=1일)을 유지한다 — 이 뷰는 같은
/// `LoadRangeResult`를 재배치할 뿐이다.
fn DayView() -> Element {
    let mut ui = use_context::<UiState>();
    let gdrag_cls = grid_drag::active_class(&ui);
    let tz = context::ctx().view_tz.clone();
    let anchor = *ui.anchor.read();
    let items = filtered_items(&ui);
    let buckets = viewmodel::bucket_by_date(&items, &tz);
    let day_items: Vec<OccurrenceItem> =
        buckets.get(&anchor).into_iter().flatten().cloned().collect();
    let label = viewmodel::day_label(anchor);
    let calendars = ui.calendars.read().clone();
    let settings = ui.settings.read().clone().unwrap_or_default();
    let day_hol = if settings.show_holidays_kr { domain::holidays_kr::korean_holidays(anchor.year()) } else { Vec::new() };
    let day_annot = viewmodel::day_annotations(&[anchor], viewmodel::kr_opts(&settings), true)
        .pop()
        .unwrap_or_default();
    let day_annot_text = [day_annot.holiday.clone(), day_annot.term.map(str::to_string), day_annot.lunar_full.clone()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    let visible_count = calendars.iter().filter(|c| c.visible).count();
    let single = visible_count <= 1;
    // 단일 열 모드는 기존 스텁과 동일하게 전체 회차를 한 목록으로 렌더한다.
    let (single_allday, single_timed): (Vec<OccurrenceItem>, Vec<OccurrenceItem>) =
        day_items.clone().into_iter().partition(|i| i.event.is_all_day());
    let day_blocks = viewmodel::week_layout(anchor, &single_timed, &tz, settings.t24);
    let day_sec = viewmodel::secondary_tz(&settings.secondary_tz, &tz);
    let day_sec_hours: Vec<String> = day_sec
        .as_ref()
        .map(|z| viewmodel::secondary_hour_labels(anchor, &tz, z, settings.t24))
        .unwrap_or_default();
    let day_hours: Vec<(String, Option<String>)> = (0..24)
        .map(|h| (gutter_label(h, settings.t24), day_sec_hours.get(h as usize).cloned()))
        .collect();
    let day_gutter_style = if day_sec.is_some() { "--gutter-w:96px" } else { "" };
    let day_is_today = anchor == viewmodel::today(&tz);
    // 생활 오버레이(Task 12 — 스펙 §7) — 일 뷰 창은 앵커의 달 한 개. 렌더당
    // 1회 전개하고 당일 날짜만 걸러 일정 목록 맨 아래 생활 그룹에 얹는다
    // (셀마다 재전개 없음).
    let day_life: Vec<viewmodel::LifeChip> = match ui.life.read().clone() {
        Some(life) => {
            let toggles = *ui.life_cal.read();
            viewmodel::life_chips(
                &life,
                viewmodel::today(&tz),
                (anchor.year(), anchor.month(), anchor.year(), anchor.month()),
                toggles.bills,
                toggles.subs,
                toggles.birthdays,
            )
        }
        None => Vec::new(),
    }
    .into_iter()
    .filter(|c| c.date == anchor)
    .collect();
    // sbs 모드 — 종일은 공통 밴드, timed만 캘린더별 열로.
    let (allday, timed): (Vec<OccurrenceItem>, Vec<OccurrenceItem>) =
        day_items.into_iter().partition(|i| i.event.is_all_day());
    let has_allday = !allday.is_empty();
    let cols: Vec<viewmodel::SbsColRender> =
        viewmodel::sbs_columns(&timed, &calendars, settings.sbs_order.as_deref());
    let ncols = cols.len();
    // 캘린더 열의 현재 순서 — 기타 열은 제외(재정렬 대상 아님).
    let order: Vec<String> = cols
        .iter()
        .filter_map(|c| c.calendar.as_ref().map(|cal| cal.id.to_string()))
        .collect();
    let last = order.len().saturating_sub(1);
    let day_cols: Vec<DayColRender> = cols
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let misc = c.calendar.is_none();
            // ←/→ 클로저가 각자 소유할 순서 복사본 — col.order 이동 충돌 회피.
            let order_left = order.clone();
            let order_right = order.clone();
            DayColRender {
                key: c
                    .calendar
                    .as_ref()
                    .map(|cal| cal.id.to_string())
                    .unwrap_or_else(|| "misc".to_string()),
                title: c.title,
                color: c.color,
                provider: c.provider,
                misc,
                empty: c.items.is_empty(),
                items: c.items,
                pos: i,
                order_left,
                order_right,
                can_left: !misc && i > 0,
                can_right: !misc && i < last,
            }
        })
        .collect();
    use_effect(move || {
        document::eval(
            "requestAnimationFrame(() => { const c = document.querySelector('.content'); \
             const g = document.querySelector('.daygrid'); if (!c || !g) return; \
             const nl = g.querySelector('.nowline'); \
             const h = nl ? Math.max(0, parseFloat(nl.style.top) / 100 * 24 - 2) : 7; \
             const off = g.getBoundingClientRect().top - c.getBoundingClientRect().top + c.scrollTop; \
             const hp = parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--hour-h')) || 42; \
             c.scrollTop = Math.max(0, off + h * hp - 40); })",
        );
    });
    rsx! {
        div { class: "dayview", style: "{day_gutter_style}",
            // RSI 23 — 주 헤더와 같은 문법: 큰 날짜 + "9월 · 수요일"(오늘은 배지). 원 라벨은 data-label.
            div { class: format!("dayhead{}{}", match viewmodel::day_tone(anchor, &day_hol) { "red" => " red", "sat" => " sat", _ => "" },
                    if anchor == viewmodel::today(&tz) { " today" } else { "" }),
                "data-label": "{label}",
                span { class: "dayhead-num", "{anchor.day()}" }
                span { class: "dayhead-meta", "{anchor.month()}월 · {viewmodel::weekday_ko(&anchor.to_string())}요일" }
                if !day_annot_text.is_empty() {
                    span { class: "tag dannot-full", "{day_annot_text}" }
                }
            }
            if single {
                // 단일 캘린더 — 주 뷰와 같은 시간 그리드 1열(종일 밴드 + 0~24시 +
                // lane 겹침 + 현재 시각선). 목록 대신 하루의 흐름이 보인다.
                // life 칩은 밴드에 섞지 않는다 — 일정 목록 맨 아래 생활 그룹으로.
                if !single_allday.is_empty() {
                    div { class: "band dayband",
                        for item in single_allday {
                            Chip { item: item, tz: tz.clone() }
                        }
                    }
                }
                // 생활 그룹 — 일정 목록(종일 밴드) 막아래. 그리드 뒤가 아니라
                // 여기(밴드와 시간 그리드 사이)가 사용자가 보는 "목록 하단"이다.
                if !day_life.is_empty() {
                    div { class: "day-life",
                        for c in day_life {
                            LifeChipNode { key: "lc-{c.id}-{c.date}", chip: c, boxed: true }
                        }
                    }
                }
                div { class: "wgridrow daygrid{gdrag_cls}",
                    onmouseup: move |_| grid_drag::release(&mut ui),
                    div { class: "wgutter",
                        for (g, sg) in day_hours {
                            div { class: "whour",
                                if let Some(sg) = sg {
                                    span { class: "whour-sec", "{sg}" }
                                }
                                span { class: "whour-main", "{g}" }
                            }
                        }
                    }
                    div { class: if day_is_today { "wdaycol today" } else { "wdaycol" },
                        "data-date": "{anchor}",
                        div { class: "wtimegrid",
                            // 빈 시간 클릭(30분 스냅 1시간) 또는 끌어서 범위 → 에디터.
                            onmousedown: move |e| grid_drag::grid_press(&mut ui, e, anchor),
                            onmousemove: move |e| {
                                task_hover(&mut ui, &e, anchor);
                                grid_drag::grid_hover(&mut ui, e, anchor)
                            },
                            onmouseup: move |e| task_drop(&mut ui, &e, anchor),
                            if settings.work_shade {
                                for (i, (top, h)) in viewmodel::offhours_bands_kr(anchor, viewmodel::work_hours(&settings), settings.show_holidays_kr).into_iter().enumerate() {
                                    div { key: "off-{i}", class: "offhours", style: "top:{top}%;height:{h}%" }
                                }
                            }
                            for block in day_blocks {
                                WeekBlock { render: block, date: anchor }
                            }
                            GridGhost { date: anchor }
                            TaskGhost { date: anchor }
                            if day_is_today {
                                NowLine {}
                            }
                        }
                    }
                }
            } else {
                if has_allday {
                    // 종일 공통 밴드 — 열 위. life 칩은 밴드에 섞지 않는다 —
                    // 일정 목록 맨 아래 생활 그룹으로(스펙 §7).
                    div { class: "band dayband",
                        for item in allday {
                            Chip { item: item, tz: tz.clone() }
                        }
                    }
                }
                // 생활 그룹 — sbs 목록 막아래(밴드·daycols 사이).
                if !day_life.is_empty() {
                    div { class: "day-life",
                        for c in day_life {
                            LifeChipNode { key: "lc-{c.id}-{c.date}", chip: c, boxed: true }
                        }
                    }
                }
                div { class: "daycols", style: "grid-template-columns:repeat({ncols},1fr)",
                    for col in day_cols {
                        div { key: "{col.key}", class: "daycol",
                            div { class: "daycol-head",
                                span { class: "daycol-swatch", style: "background:{col.color}" }
                                span { class: "daycol-title", "{col.title}" }
                                span { class: "daycol-provider", "{col.provider}" }
                                if !col.misc {
                                    button {
                                        class: "colmove",
                                        disabled: !col.can_left,
                                        title: "열을 왼쪽으로 이동",
                                        onclick: move |_| move_sbs_col(&mut ui, &col.order_left, col.pos, -1),
                                        "←"
                                    }
                                    button {
                                        class: "colmove",
                                        disabled: !col.can_right,
                                        title: "열을 오른쪽으로 이동",
                                        onclick: move |_| move_sbs_col(&mut ui, &col.order_right, col.pos, 1),
                                        "→"
                                    }
                                }
                            }
                            for item in col.items {
                                Chip { item: item, tz: tz.clone() }
                            }
                            if col.empty {
                                div { class: "daycol-empty", "이 날의 일정이 없습니다." }
                            }
                        }
                    }
                }
            }

        }
    }
}

/// 아젠다 — 앵커부터 [`viewmodel::AGENDA_DAYS`]일을 날짜별 목록으로.
struct AgendaGroupRender {
    today: bool,
    key: String,
    label: String,
    /// 공휴일·절기·음력 한 줄(설정 반영).
    annot: String,
    holiday: bool,
    /// U4 — 행 카드 렌더 입력(시각 열·제목·캘린더 점).
    rows: Vec<AgendaRowRender>,
}

/// 아젠다 행 카드 — §1 AgendaView 매핑.
struct AgendaRowRender {
    key: String,
    time: String,
    cls: &'static str,
    title: String,
    dot: String,
    item: OccurrenceItem,
    hover: OccurrenceItem,
}

/// 연 뷰 한 달 렌더 입력.
struct YearMonthRender {
    key: String,
    title: String,
    this_month: bool,
    cells: Vec<YearCellRender>,
}

struct YearCellRender {
    key: String,
    date: NaiveDate,
    cls: String,
    num: String,
    tip: String,
}

/// 연 뷰(oss-insights #5) — 12개월 미니 그리드. 날짜 칸은 일정 수로
/// 4단계 음영(GitHub 기여 그래프 관례), 클릭 → 그 날 일 뷰, 달 제목 클릭 → 월 뷰.
/// 분기 뷰 — 3개월을 나란히, 날짜마다 일정 제목 최대 3줄(+N). 날짜 클릭 = 일 뷰,
/// 월 제목 클릭 = 월 뷰(rust-calendar Quarter·Fantastical quarter view).
fn QuarterView() -> Element {
    let mut ui = use_context::<UiState>();
    let tz = context::ctx().view_tz.clone();
    let anchor = *ui.anchor.read();
    let settings = ui.settings.read().clone().unwrap_or_default();
    let items = filtered_items(&ui);
    let cals = ui.calendars.read().clone();
    let buckets = viewmodel::bucket_by_date(&items, &tz);
    let dows = viewmodel::dow_headers(settings.week_mon);
    struct QCell {
        key: String,
        date: NaiveDate,
        cls: String,
        num: String,
        annot: String,
        titles: Vec<(String, String)>,
        more: usize,
    }
    struct QMonth {
        key: String,
        title: String,
        cells: Vec<QCell>,
    }
    let months: Vec<QMonth> = viewmodel::quarter_months(anchor, &tz, settings.week_mon)
        .into_iter()
        .map(|(first, grid)| {
            let dates: Vec<NaiveDate> = grid.iter().map(|c| c.date).collect();
            let annots = viewmodel::day_annotations(&dates, viewmodel::kr_opts(&settings), false);
            let cells = grid
                .iter()
                .zip(annots)
                .map(|(c, a)| {
                    let mut cls = String::from("qcell");
                    if !c.in_month {
                        cls.push_str(" out");
                    }
                    if c.is_today {
                        cls.push_str(" today");
                    }
                    if a.is_holiday() || c.date.weekday() == application::chrono::Weekday::Sun {
                        cls.push_str(" red");
                    } else if c.date.weekday() == application::chrono::Weekday::Sat {
                        cls.push_str(" sat");
                    }
                    let day_items: Vec<&OccurrenceItem> = if c.in_month {
                        buckets.get(&c.date).map(|v| v.iter().collect()).unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    let titles = day_items
                        .iter()
                        .take(3)
                        .map(|it| (it.event.title.clone(), viewmodel::event_color(&it.event, &cals)))
                        .collect();
                    QCell {
                        key: c.date.to_string(),
                        date: c.date,
                        cls,
                        num: c.date.day().to_string(),
                        annot: if c.in_month { a.compact() } else { String::new() },
                        titles,
                        more: day_items.len().saturating_sub(3),
                    }
                })
                .collect();
            QMonth { key: first.to_string(), title: format!("{}월", first.month()), cells }
        })
        .collect();
    rsx! {
        div { class: "quarterview",
            for m in months {
                div { key: "{m.key}", class: "qmonth",
                    button { class: "qmonth-title",
                        onclick: move |_| {
                            ui.anchor.set(NaiveDate::parse_from_str(&m.key, "%Y-%m-%d").unwrap_or(anchor));
                            ui.view.set(ViewKind::Month);
                        },
                        "{m.title}"
                    }
                    div { class: "qgrid",
                        for d in dows.iter() {
                            span { class: "qdow", "{d}" }
                        }
                        for c in m.cells {
                            div { key: "{c.key}", class: "{c.cls}", "data-date": "{c.key}",
                                onclick: move |_| {
                                    ui.anchor.set(c.date);
                                    ui.view.set(ViewKind::Day);
                                },
                                div { class: "qhead",
                                    span { class: "qnum", "{c.num}" }
                                    if !c.annot.is_empty() {
                                        span { class: "qannot", title: "{c.annot}", "{c.annot}" }
                                    }
                                }
                                // 좁은 칸 — 제목 대신 색 막대(툴팁에 제목), 넘치면 +N.
                                for (t, col) in c.titles.iter() {
                                    div { class: "qev", style: "--ev:{col}", title: "{t}" }
                                }
                                if c.more > 0 {
                                    div { class: "qmore", "+{c.more}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn YearView() -> Element {
    let mut ui = use_context::<UiState>();
    let tz = context::ctx().view_tz.clone();
    let settings = ui.settings.read().clone().unwrap_or_default();
    let anchor = *ui.anchor.read();
    let today = viewmodel::today(&tz);
    let items = filtered_items(&ui);
    let density = viewmodel::density_counts(&items, &tz);
    let dows: Vec<&str> = if settings.week_mon {
        vec!["월", "화", "수", "목", "금", "토", "일"]
    } else {
        vec!["일", "월", "화", "수", "목", "금", "토"]
    };
    // 공휴일(설정 켬) — 연 단위 1회 계산.
    let holidays = if settings.show_holidays_kr {
        domain::holidays_kr::korean_holidays(anchor.year())
    } else {
        Vec::new()
    };
    let months: Vec<YearMonthRender> = viewmodel::year_months(anchor, &tz, settings.week_mon)
        .into_iter()
        .map(|(first, grid)| YearMonthRender {
            key: first.to_string(),
            title: format!("{}월", first.month()),
            this_month: first.year() == today.year() && first.month() == today.month(),
            cells: grid
                .into_iter()
                .map(|c| {
                    let n = if c.in_month { density.get(&c.date).copied().unwrap_or(0) } else { 0 };
                    let mut cls = format!("ycell h{}", viewmodel::heat_level(n));
                    if !c.in_month {
                        cls.push_str(" out");
                    }
                    if c.is_today {
                        cls.push_str(" today");
                    }
                    let wd = c.date.weekday().num_days_from_monday();
                    if c.in_month && wd == 6 {
                        cls.push_str(" sun");
                    } else if c.in_month && wd == 5 {
                        cls.push_str(" sat");
                    }
                    let hol = if c.in_month { domain::holidays_kr::holiday_label(c.date, &holidays) } else { None };
                    if hol.is_some() {
                        cls.push_str(" hol");
                    }
                    let mut tip = String::new();
                    if let Some(h) = &hol {
                        tip = format!("{} {h}", c.date.format("%m/%d"));
                    }
                    if n > 0 {
                        tip = if tip.is_empty() { format!("{} · 일정 {n}개", c.date.format("%m/%d")) } else { format!("{tip} · 일정 {n}개") };
                    }
                    YearCellRender {
                        key: c.date.to_string(),
                        date: c.date,
                        cls,
                        num: c.date.day().to_string(),
                        tip,
                    }
                })
                .collect(),
        })
        .collect();
    // 이전 뷰(주·일)의 시각 스크롤이 남지 않게 맨 위부터.
    use_effect(move || {
        document::eval("requestAnimationFrame(() => { const c = document.querySelector('.content'); if (c) c.scrollTop = 0; })");
    });
    rsx! {
        div { class: "yearview",
            for m in months {
                div { key: "{m.key}", class: if m.this_month { "ymonth current" } else { "ymonth" },
                    button { class: "ymonth-title",
                        onclick: move |_| {
                            ui.anchor.set(NaiveDate::parse_from_str(&m.key, "%Y-%m-%d").unwrap_or(anchor));
                            ui.view.set(ViewKind::Month);
                        },
                        "{m.title}"
                    }
                    div { class: "ygrid",
                        for d in dows.iter() {
                            span { class: "ydow", "{d}" }
                        }
                        for c in m.cells {
                            div { key: "{c.key}", class: "{c.cls}", title: "{c.tip}",
                                "data-date": "{c.key}",
                                onclick: move |_| {
                                    ui.anchor.set(c.date);
                                    ui.view.set(ViewKind::Day);
                                },
                                "{c.num}"
                            }
                        }
                    }
                }
            }
        }
    }
}

fn AgendaView() -> Element {
    let mut ui = use_context::<UiState>();
    let tz = context::ctx().view_tz.clone();
    let anchor = *ui.anchor.read();
    let items = filtered_items(&ui);
    let buckets = viewmodel::bucket_by_date(&items, &tz);
    // U4 — 캘린더 점 색(목록 미로드 시 이벤트색 폴백).
    let calendars = ui.calendars.read().clone();
    let settings = ui.settings.read().clone().unwrap_or_default();
    let mut groups: Vec<AgendaGroupRender> = Vec::new();
    for i in 0..viewmodel::AGENDA_DAYS {
        let d = anchor + Duration::days(i);
        if let Some(v) = buckets.get(&d) {
            if !v.is_empty() {
                let rows: Vec<AgendaRowRender> = v
                    .iter()
                    .map(|item| AgendaRowRender {
                        key: format!("{}-{}", item.event.id, item.occurrence.original_date),
                        time: viewmodel::agenda_time_label(item, &tz),
                        cls: {
                            let (past, on) = viewmodel::event_phase(&item.occurrence.when, application::chrono::Utc::now());
                            let past = past || viewmodel::all_day_past(&item.occurrence.when, viewmodel::today(&tz));
                            if on.is_some() { "arow ongoing" } else if past { "arow past" } else { "arow" }
                        },
                        title: item.event.title.clone(),
                        dot: viewmodel::event_color(&item.event, &calendars),
                        item: item.clone(),
                        hover: item.clone(),
                    })
                    .collect();
                let annot = viewmodel::day_annotations(&[d], viewmodel::kr_opts(&settings), true)
                    .pop()
                    .unwrap_or_default();
                groups.push(AgendaGroupRender {
                    today: d == viewmodel::today(&tz),
                    key: d.to_string(),
                    label: viewmodel::day_label(d),
                    annot: annot.compact(),
                    holiday: annot.is_holiday(),
                    rows,
                });
            }
        }
    }
    let no_group = groups.is_empty();
    rsx! {
        div { class: "agendaview",
            if no_group {
                div { class: "empty", "다가올 일정이 없습니다." }
            }
            for g in groups {
                div { key: "{g.key}", class: "agroup",
                    div { class: format!("agroup-head{}{}", if g.today { " today" } else { "" }, if g.holiday { " holiday" } else { "" }),
                        "{g.label}"
                        if !g.annot.is_empty() {
                            span { class: "agroup-annot", "{g.annot}" }
                        }
                        if g.today { span { class: "agroup-today", "오늘" } }
                    }
                    for r in g.rows {
                        div { key: "{r.key}", class: "{r.cls}",
                            onclick: move |_| open_event(&mut ui, &r.item),
                            onmouseenter: move |e| hover_on(&mut ui, &r.hover, &e),
                            onmouseleave: move |_| hover_off(&mut ui),
                            span { class: "arow-time", "{r.time}" }
                            span { class: "arow-title", "{r.title}" }
                            // 카테고리 배정 일정 — 점 대신 아이콘. 배경 점의
                            // inline style은 미배정 분기에만 나간다(아이콘 치환 시
                            // inline background가 CSS를 이긴다).
                            if let Some(cat) = viewmodel::category_of(&ui.categories.read(), r.item.event.category_id) {
                                span { class: "arow-dot cat-chip",
                                    { crate::icons::CategoryIcon(&cat.icon, &cat.color, 12) }
                                }
                            } else {
                                span { class: "arow-dot", style: "background:{r.dot}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Chip · EventDetail — 상세 팝오버 (B-II에서 편집·삭제 연결)
// ---------------------------------------------------------------------------

#[derive(Props, Clone, PartialEq)]
struct ChipProps {
    item: OccurrenceItem,
    tz: TzName,
    /// 월 그리드 드래그 원본 셀(B5) — `None`이면 드래그 없음(주·일·아젠다
    /// 칩은 기존대로 상세 열림만 한다).
    #[props(default)]
    cell_date: Option<NaiveDate>,
}

fn Chip(props: ChipProps) -> Element {
    let mut ui = use_context::<UiState>();
    let ChipProps { item, tz, cell_date } = props;
    let key = format!("{}-{}", item.event.id, item.occurrence.original_date);
    let title = if ui.note_marks.read().has_meeting(&item) {
        format!("📝 {}", item.event.title)
    } else {
        item.event.title.clone()
    };
    let time = viewmodel::time_label(&item, &tz);
    let color = viewmodel::event_color(&item.event, &ui.calendars.read());
    // 색은 --ev 하나만 넘기고 표면·글자 톤은 CSS(color-mix)가 테마별로 정한다.
    // 시점 상태(oss-insights #4) — 월·아젠다 칩도 지난 시간 일정은 가라앉힌다.
    let chip_past = viewmodel::event_phase(&item.occurrence.when, application::chrono::Utc::now()).0
        || viewmodel::all_day_past(&item.occurrence.when, viewmodel::today(&tz));
    let ev_ink = theme::ev_ink_vars(&color);
    // 카테고리 배정 — 아래 `item.event` 이동(drag_event) 전에 Copy 값만 뽑는다.
    let category_id = item.event.category_id;
    let picked = item.clone();
    let hover_item = item.clone();
    let drag_event = item.event;
    rsx! {
        div {
            key: "{key}",
            class: if chip_past { "chip past" } else { "chip" },
            style: "--ev:{color}{ev_ink}",
            // B5 칩 드래그 — 월 그리드에서만 시작한다. 상태머신이
            // stop_propagation으로 셀 press를 막는다.
            onmousedown: move |e| {
                if let Some(from) = cell_date {
                    drag::chip_press(&mut ui, e, drag_event.clone(), from);
                }
            },
            onclick: move |e| {
                // 셀 onclick(생성 팝오버)로의 전파 차단 — 칩 클릭은 상세.
                e.stop_propagation();
                // 드래그 종료 직후의 합성 클릭 폐기(확인 다이얼로그는 유지).
                if drag::synthetic_click(&mut ui) {
                    return;
                }
                open_event(&mut ui, &picked);
            },
            onmouseenter: move |e| hover_on(&mut ui, &hover_item, &e),
            onmouseleave: move |_| hover_off(&mut ui),
            // 카테고리 배정 일정 — 색 점 대신 카테고리 아이콘(계획 2026-10-04).
            // 미배정·목록에 없는 id(삭제)는 기존 점 그대로.
            if let Some(cat) = viewmodel::category_of(&ui.categories.read(), category_id) {
                span { class: "chip-dot cat-chip",
                    { crate::icons::CategoryIcon(&cat.icon, &cat.color, 10) }
                }
            } else {
                span { class: "chip-dot" }
            }
            span { class: "chip-time", "{time}" }
            span { class: "chip-title", "{title}" }
        }
    }
}

/// 상세 팝오버 렌더 입력.
struct DetailRender {
    title: String,
    range: String,
    provider: String,
    recurring: &'static str,
    /// 카테고리 배지(제목 옆) — 배정 일정만 Some.
    cat: Option<application::Category>,
}

/// 상세 팝오버 — 제목·시간·provider 표시 + 편집·삭제(B-II).
///
/// 판정 기록: 캘린더 표시명은 표시하지 않는다(provider 라벨로 대체).
/// 편집은 `ui.editor`에 `EventDraft::from_event` 프리필을 넘기고, 삭제는
/// `dispatch_write`로 DeleteEvent — 컴포넌트 자체는 저장소를 모른다(§11.2).
fn EventDetail() -> Element {
    let mut ui = use_context::<UiState>();
    let selected = ui.selected.read().clone();
    let tz = context::ctx().view_tz.clone();
    let detail: Option<DetailRender> = selected.as_ref().map(|item| DetailRender {
        title: item.event.title.clone(),
        range: viewmodel::range_label(item, &tz),
        provider: item.event.source.provider.as_str().to_string(),
        recurring: if item.event.is_recurring() { "반복" } else { "단일" },
        cat: viewmodel::category_of(&ui.categories.read(), item.event.category_id).cloned(),
    });
    let edit_target = selected.as_ref().map(|item| item.event.clone());
    let delete_id = selected.as_ref().map(|item| item.event.id);
    rsx! {
        if let Some(d) = detail {
            div { class: "detail",
                div { class: "detail-head",
                    span { class: "detail-title",
                        strong { "{d.title}" }
                        // 카테고리 배지 — 배정 일정만.
                        if let Some(cat) = &d.cat {
                            span { class: "cat-badge",
                                { crate::icons::CategoryIcon(&cat.icon, &cat.color, 12) }
                                "{cat.name}"
                            }
                        }
                    }
                    button {
                        class: "detail-close",
                        onclick: move |_| ui.selected.set(None),
                        "✕"
                    }
                }
                div { class: "detail-row", "{d.range}" }
                div { class: "detail-row dim", "provider: {d.provider} · {d.recurring}" }
                div { class: "detail-actions",
                    button {
                        class: "btn",
                        onclick: move |_| {
                            if let Some(event) = edit_target.clone() {
                                ui.editor.set(Some(EventDraft::from_event(&event)));
                                ui.selected.set(None);
                            }
                        },
                        "편집"
                    }
                    button {
                        class: "btn danger",
                        onclick: move |_| {
                            if let Some(id) = delete_id {
                                if dispatch_write(&mut ui, AppCommand::DeleteEvent(id)) {
                                    ui.selected.set(None);
                                }
                            }
                        },
                        "삭제"
                    }
                }
            }
        }
    }
}


// ---------------------------------------------------------------------------
// LifeChip — 생활 캘린더 합성 칩 (Task 12 — 스펙 §7)
// ---------------------------------------------------------------------------

#[derive(Props, Clone, PartialEq)]
struct LifeChipProps {
    chip: viewmodel::LifeChip,
    /// 일일 상세(일 뷰) 전용 — 생활 아이콘(`IcLife`) 사각 박스를 접두로 얹어
    /// 일정 칩과 읽히게 구분한다. 월 그리드 셀 칩은 기존 작은 알약 그대로
    /// (기본 false — 셀 밀도 유지).
    #[props(default)]
    boxed: bool,
}

/// 생활 합성 칩 — 이벤트가 아니다(스펙 §7): 저장 없이 매 렌더 전개하며,
/// 드래그 상태머신에 들지 않고(mousedown 차단 — 칩/블록/행은 앱 드래그
/// 상태머신 소유, life 칩은 드래그 불가), 클릭은 생활 모드 점프다. 기존
/// 이벤트 칩(`Chip`)과 클래스·계층을 섞지 않는다 — `lchip` 전용(styles.rs).
/// 일일 상세에선 `boxed`로 아이콘 사각 박스를 얹고 일정 목록 맨 아래
/// 생활 그룹(`.day-life`)으로 내린다.
fn LifeChipNode(props: LifeChipProps) -> Element {
    let mut ui = use_context::<UiState>();
    let LifeChipProps { chip, boxed } = props;
    let cls = match chip.kind {
        viewmodel::LifeChipKind::Bill => "lchip bill",
        viewmodel::LifeChipKind::Subscription => "lchip sub",
        viewmodel::LifeChipKind::Birthday => "lchip bday",
    };
    let cls = if boxed { format!("{cls} boxed") } else { cls.to_string() };
    let title = match chip.kind {
        viewmodel::LifeChipKind::Bill => "생활납기 · 생활 화면에서 열기",
        viewmodel::LifeChipKind::Subscription => "구독 결제일 · 생활 화면에서 열기",
        viewmodel::LifeChipKind::Birthday => "생일 · 생활 화면에서 열기",
    };
    rsx! {
        div {
            key: "lc-{chip.id}-{chip.date}",
            class: cls,
            // 생일 칩은 uitest 표식(life-birthday-chip), 나머지는 일반 표식.
            "data-testid": if chip.kind == viewmodel::LifeChipKind::Birthday {
                "life-birthday-chip"
            } else {
                "life-chip"
            },
            title: "{title}",
            // 셀 드래그 상태머신(B5·시간 그리드) 진입 차단 — life 칩은
            // 드래그 원본이 아니다(최근 커밋의 네이티브 드래그 차단 규칙 준용).
            onmousedown: move |e| e.stop_propagation(),
            onclick: move |e| {
                // 셀 onclick(생성 팝오버)로의 전파 차단 + 생활 점프.
                e.stop_propagation();
                crate::notes::set_mode(&mut ui, AppMode::Life);
            },
            if boxed {
                span { class: "lchip-ic", { crate::icons::IcLife() } }
            }
            "{chip.label}"
        }
    }
}

// ---------------------------------------------------------------------------
// 쓰기 경로 — dispatch_write (§11.2 — UI는 dispatch()만 사용한다)
// ---------------------------------------------------------------------------

/// 쓰기 명령의 공용 발행 경로 — B-I 이후 쓰기 컴포넌트가 같은 규약으로
/// dispatch한다. 성공은 errorbar 클리어 + `version` 단조 증가로 알리고
/// (쓰기 후 재로드 판정 근거), 실패는 errorbar 문구로 승격한다(§27 —
/// AppError가 UI가 받는 유일한 오류 타입). 성공 여부를 반환해 호출부가
/// 팝오버 닫기 등 후속 UI 상태를 결정한다.
pub(crate) fn dispatch_write(ui: &mut UiState, command: application::AppCommand) -> bool {
    // 표시용 마스킹·줄 필터를 저장본 기준으로 되돌린다(원격에 가린 값이 쓰이지 않게).
    let command = crate::privacy::restore_for_write(command);
    // 실행 취소 기록 준비(일정 생성·수정·삭제만) — 성공 시 commit.
    let pending = crate::undo::prepare(&command);
    let ok = dispatch_write_inner(ui, command);
    if ok {
        if let Some(p) = pending {
            crate::undo::commit(p);
        }
    }
    ok
}

/// 빈 칸 클릭 — 새 일정을 열어야 하면 true(단일 클릭 모드 또는 더블클릭 두 번째).
/// 더블클릭 모드의 첫 클릭은 기록만 한다.
pub(crate) fn blank_click_should_open(ui: &mut UiState, date: NaiveDate, minute: u32) -> bool {
    let single = ui.settings.peek().as_ref().is_some_and(|v| v.new_event_single);
    let now = std::time::Instant::now();
    let dbl = viewmodel::is_double_click(*ui.last_blank_click.peek(), date, minute, now);
    if dbl {
        ui.last_blank_click.set(None);
    } else {
        ui.last_blank_click.set(Some((date, minute, now)));
    }
    viewmodel::blank_click_opens(single, dbl)
}

/// 실행 취소·다시 실행 — 결과를 알림 바로, 화면 재로딩.
pub(crate) fn run_undo(ui: &mut UiState, redo: bool) {
    let r = if redo { crate::undo::redo() } else { crate::undo::undo() };
    match r {
        Ok(Some(msg)) => {
            ui.error.set(None);
            ui.editor.set(None);
            ui.notice.set(Some(msg));
            let next = *ui.version.peek() + 1;
            ui.version.set(next);
        }
        Ok(None) => ui.notice.set(Some(if redo { "다시 실행할 작업이 없습니다" } else { "실행 취소할 작업이 없습니다" }.to_string())),
        Err(e) => ui.error.set(Some(format!("실행 취소 실패: {e}"))),
    }
}

fn dispatch_write_inner(ui: &mut UiState, command: application::AppCommand) -> bool {
    // 카테고리 쓰기 — 성공 후 사이드바 섹션·에디터 드롭다운의 목록을
    // 재조회한다(Task 11). 배정(SetEventCategory)은 목록 자체를 바꾸지
    // 않지만 규약 단순화를 위해 함께 재조회한다(저빈도 쓰기 — 읽기 1회).
    // 일정 목록의 색·아이콘 반영은 version bump → register_write_reload의
    // LoadRange 재발행이 담당한다(커맨드 무관 — 별도 목록 불필요).
    let category_write = matches!(
        command,
        application::AppCommand::CreateCategory(_)
            | application::AppCommand::UpdateCategory(_)
            | application::AppCommand::DeleteCategory(_)
            | application::AppCommand::SetEventCategory { .. }
    );
    // 생활 쓰기 재로딩은 명령 나열이 아니라 효과 타입으로 판정한다 —
    // service가 생활 쓰기 성공에 `CommandEffect::Life`(최신 스냅샷)를
    // 돌려주므로 새 생활 쓰기 변형이 추가돼도 이 경로 수정 없이
    // 재로딩된다(tool_policy의 컴파일 게이트와 같은 결함 차단).
    match context::ctx().service.dispatch(command) {
        // OverlayEffect 응답(SetOverlayMode 등) — widget drain으로 단일
        // fan-out한다(P4). 부팅 복원(main.rs)과 같은 overlay_effect 버스
        // 경유다. version bump·배너 규약은 다른 쓰기와 동일하게 유지한다 —
        // 토글은 저빈도·사용자 가시 동작이라 거부 Err의 errorbar 승격이
        // 필요하다(고빈도 배치 저장은 dispatch_overlay 전용 경로로 분리,
        // R1).
        Ok(application::CommandEffect::Overlay(overlay)) => {
            crate::overlay_effect::publish(overlay);
            // 읽기 경로의 성공 규약(views.rs register_load_effect)과 동일 —
            // 쓰기 성공 후 배너가 남지 않는다.
            ui.error.set(None);
            let next = *ui.version.read() + 1;
            ui.version.set(next);
            true
        }
        // 생활 쓰기 — dispatch가 돌려준 최신 스냅샷으로 ui.life를 곧바로
        // 갱신한다(스펙 §5). version bump는 `register_write_reload`의
        // 캘린더 LoadRange 재발행을 태우는 건 다른 쓰기와 같다.
        Ok(application::CommandEffect::Life(snapshot)) => {
            ui.error.set(None);
            ui.life.set(Some(snapshot));
            let next = *ui.version.read() + 1;
            ui.version.set(next);
            // 트레이 생활 요약 줄(v15) — 쓰기 직후 갱신. 맥은 트레이 항목이
            // 없어(훅 게이트) 함수 안에서 조용히 무시된다.
            crate::tray::refresh_summary();
            true
        }
        // 생활 가져오기 — 스냅샷 갱신은 Life와 같고, 보고(적용·건너뜀)만
        // 추가다. 건너뜀 행은 오류가 아니라 계약(무효·중복·고아 행 스킵)이라
        // noticebar 요약으로 알린다(무음 스킵 방지).
        Ok(application::CommandEffect::LifeImported { report, snapshot }) => {
            ui.error.set(None);
            ui.life.set(Some(snapshot));
            let applied = report.bills
                + report.payments
                + report.subs
                + report.sub_payments
                + report.people
                + report.checkins
                + report.occasions
                + report.savings;
            ui.notice
                .set(Some(format!("가져오기 완료: {applied}건 적용, {}건 건너뜀", report.skipped)));
            let next = *ui.version.read() + 1;
            ui.version.set(next);
            crate::tray::refresh_summary();
            true
        }
        Ok(_) => {
            // 읽기 경로의 성공 규약(views.rs register_load_effect)과 동일 —
            // 쓰기 성공 후 배너가 남지 않는다.
            ui.error.set(None);
            if category_write {
                refresh_categories(ui);
            }
            let next = *ui.version.read() + 1;
            ui.version.set(next);
            true
        }
        Err(e) => {
            let msg = format!("{e:?}");
            context::log(&format!("DISPATCH_ERR {msg}"));
            ui.error.set(Some(msg));
            false
        }
    }
}

/// `SetOverlayPlacement` 전용 발행 경로(bundle P4, R1) — 위젯 드래그/리사이즈
/// 종료마다 cooldown(250ms)으로 발화되는 고빈도 쓰기다. `dispatch_write`의
/// version bump는 전체 뷰 리로드 폭주를, errorbar 승격은 드래그 중 배너
/// 플래시를 유발하므로 **둘 다 하지 않는다** — 성공은 overlay_effect 버스로
/// effect를 전달하고(drain의 멱등 게이트가 흡수한다) 로그 1행, 실패는 로그만
/// 남긴다. UiState를 받지 않는 이유이기도 하다 — 위젯 dom(widget.rs, 별도
/// VirtualDom)에서 호출되는 경로다.
pub(crate) fn dispatch_overlay(placement: application::OverlayPlacement) {
    match context::ctx().service.dispatch(AppCommand::SetOverlayPlacement(placement)) {
        Ok(application::CommandEffect::Overlay(overlay)) => {
            context::log("OVERLAY_PLACEMENT_DISPATCH_OK");
            crate::overlay_effect::publish(overlay);
        }
        Ok(_) => context::log("OVERLAY_PLACEMENT_DISPATCH_UNEXPECTED_EFFECT"),
        Err(e) => context::log(&format!("OVERLAY_PLACEMENT_DISPATCH_ERR {e:?}")),
    }
}

// ---------------------------------------------------------------------------
// 설정 하이드레이트 — ReadSettings dispatch (C-1)
// ---------------------------------------------------------------------------

/// 마운트 1회 — C 관련 레거시 키의 현재값을 `ReadSettings`로 읽어
/// `ui.settings`에 반영한다. 파싱은 viewmodel 순수 함수
/// (`viewmodel::settings_from_snapshot`)가 하고, 상태는 표기만 담는다(§11.2).
/// 설정 쓰기는 C-3 범위다. effect 안에서 signal을 읽지 않으므로(추적 의존
/// 없음) 무조건 마운트 1회만 실행된다 — 기존 load·reload effect와 무충돌.
fn register_settings_hydrate(mut ui: UiState) {
    use_effect(move || {
        // 레거시 키 화이트리스트 명칭 그대로(신규 키 금지) — C-1 소비분 +
        // C-2 sbsOrder + C-3 확장 키(SettingsValues 표기 필드에 대응하는 분.
        // 일반 탭 토글 3종(showWeekend·showDeclined·showWeekNum)도 패널
        // 재오픈 유지(C-3 ④ 리뷰 MEDIUM)로 표기 필드가 생겨 함께 읽는다).
        let keys = vec![
            "weekMon".to_string(),
            "t24".to_string(),
            "overlapThreshold".to_string(),
            "theme".to_string(),
            "accent".to_string(),
            "sbsOrder".to_string(),
            "alertsEnabled".to_string(),
            "alertSound".to_string(),
            "defaultAlertMin".to_string(),
            "dndEnabled".to_string(),
            "dndStart".to_string(),
            "dndEnd".to_string(),
            "allDayAlert".to_string(),
            "widgetOrder".to_string(),
            "widgetCollapsed".to_string(),
            "widgetHidden".to_string(),
            "showWeekend".to_string(),
            "showDeclined".to_string(),
            "showWeekNum".to_string(),
            // U0 신규 키(유일) — 계획 §3 "hydrate 키 추가". 이 목록에
            // 없으면 ReadSettings가 designTheme을 읽지 않아 영속값이
            // 무시된다(적대검토 확정).
            "designTheme".to_string(),
            // 테마 탭(KLIC-Todak 외관) — 컬러 테마·글꼴.
            "colorTheme".to_string(),
            "font".to_string(),
            "radius".to_string(),
            "monthWeeks".to_string(),
            "hourHeight".to_string(),
            "focusLog".to_string(),
            "calendarSets".to_string(),
            "globalQuickAdd".to_string(),
            "widgetCalendars".to_string(),
            // 모듈 토글(계획 v1.1 3종 — command-palette부터 순차 추가).
            "modulePalette".to_string(),
            "moduleBlocking".to_string(),
            "moduleInsights".to_string(),
            "uiZoom".to_string(),
            "showLunar".to_string(),
            "showSolarTerms".to_string(),
            "showHolidaysKr".to_string(),
            "widgetOpacity".to_string(),
            "widgetHoverOpacity".to_string(),
            "widgetOnTop".to_string(),
            "widgetClickThrough".to_string(),
            "secondaryTz".to_string(),
            "widgetBgOnly".to_string(),
            "appOpacity".to_string(),
            "appBgOnly".to_string(),
            "appHoverReveal".to_string(),
            "ddayEvents".to_string(),
            "workStart".to_string(),
            "workEnd".to_string(),
            "workShade".to_string(),
            "defaultDuration".to_string(),
            "eventTemplates".to_string(),
            "newEventOn".to_string(),
            // 생활 캘린더 오버레이 토글(스펙 §7 — Task 12) + 생일 칩(v14).
            "lifeCalBills".to_string(),
            "lifeCalSubs".to_string(),
            "lifeCalBirthdays".to_string(),
        ];
        match context::ctx().service.dispatch(AppCommand::ReadSettings(keys)) {
            Ok(application::CommandEffect::SettingsSnapshot(snapshot)) => {
                let values = viewmodel::settings_from_snapshot(snapshot);
                crate::widget::sync_look(&values);
                context::log(&format!(
                    "SETTINGS_HYDRATE weekMon={} t24={} overlapThreshold={} theme={}",
                    values.week_mon, values.t24, values.overlap_threshold, values.theme
                ));
                // 생활 오버레이 토글 캐시 — 하이드레이트가 초기값을 넣는다
                // (state::LifeCalToggles — 토글은 이 신호를 즉시 반영).
                ui.life_cal.set(crate::state::LifeCalToggles {
                    bills: values.life_cal_bills,
                    subs: values.life_cal_subs,
                    birthdays: values.life_cal_birthdays,
                });
                ui.settings.set(Some(values));
            }
            Ok(_) => {}
            Err(e) => {
                // 하이드레이트 실패는 기본값 렌더로 폴백한다(기존 errorbar
                // 규약은 명령 실패 배너 몫 — 읽기 하이드레이트는 조용히 로그).
                context::log(&format!("SETTINGS_HYDRATE_ERR {e:?}"));
            }
        }
    });
}

/// 마운트 1회 — `ListCalendars` dispatch 결과를 `ui.calendars`에 반영한다
/// (C-2, `register_settings_hydrate`와 별개 함수). Day sbs 열 순서 폴백
/// (sbsOrder 미설정 시 ListCalendars 순서)과 열 헤더(캘린더명·색·provider)
/// 의 근거다. 읽기 경로라 실패는 조용히 로그 — 빈 목록이면 DayView가 단일
/// 열(스텁 동일)로 폴백한다.
fn register_calendars_load(mut ui: UiState) {
    use_effect(move || {
        match context::ctx().service.dispatch(AppCommand::ListCalendars) {
            Ok(application::CommandEffect::Calendars(calendars)) => {
                let count = calendars.len();
                ui.calendars.set(crate::components::calendar_list::apply_color_overrides(calendars));
                context::log(&format!("CALENDARS_LOAD n={count}"));
            }
            Ok(_) => {}
            Err(e) => {
                context::log(&format!("CALENDARS_LOAD_ERR {e:?}"));
            }
        }
    });
}

/// 카테고리 목록 (재)조회 — 시작 1회(아래 `register_categories_load`) +
/// 카테고리 쓰기 성공 후(`dispatch_write_inner` — Create/Update/Delete/
/// SetEventCategory). 읽기 경로라 실패는 조용히 로그(register_calendars_load
/// 규약 — 빈 목록 유지).
fn refresh_categories(ui: &mut UiState) {
    match context::ctx().service.dispatch(AppCommand::ListCategories) {
        Ok(application::CommandEffect::Categories(list)) => ui.categories.set(list),
        Ok(_) => {}
        Err(e) => context::log(&format!("CATEGORIES_LOAD_ERR {e:?}")),
    }
}

/// 마운트 1회 — 카테고리 초기 로드(register_calendars_load와 같은 규약).
/// 사이드바 섹션(행 렌더)과 에디터 배정 드롭다운(Task 10)의 근거다.
fn register_categories_load(mut ui: UiState) {
    use_effect(move || refresh_categories(&mut ui));
}

/// 마운트 1회 — `LoadLife` dispatch 결과를 `ui.life`에 반영한다(부팅 로드).
/// `notes::reload_life`와 같은 단일 명령·단일 set이지만 쓰기·진입 경로와
/// 무관한 마운트 1회 읽기라 별도 effect로 둔다(`register_calendars_load`
/// 선례). 캘린더 칩(스펙 §7)이 첫 Life 방문 전에 뜨는 근거. 실패는 조용히
/// 로그 — 스냅샷 없음(None) 폴백은 칩·카드 생략뿐이다.
fn register_life_load(mut ui: UiState) {
    use_effect(move || {
        match context::ctx().service.dispatch(AppCommand::LoadLife) {
            Ok(application::CommandEffect::Life(life)) => {
                let bills = life.bills.len();
                ui.life.set(Some(life));
                context::log(&format!("LIFE_LOAD bills={bills}"));
            }
            Ok(_) => {}
            Err(e) => {
                context::log(&format!("LIFE_LOAD_ERR {e:?}"));
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Week 시간 그리드 블록 (C-1)
// ---------------------------------------------------------------------------

/// 시간 눈금 열 라벨 — `t24` 반영(24시간 `HH:00` / 12시간 오전·오후 h).
fn gutter_label(hour: u32, t24: bool) -> String {
    if t24 {
        format!("{hour:02}:00")
    } else if hour == 0 || hour == 12 {
        format!("{} 12", if hour == 0 { "오전" } else { "오후" })
    } else if hour < 12 {
        format!("오전 {hour}")
    } else {
        format!("오후 {}", hour - 12)
    }
}

#[derive(Props, Clone, PartialEq)]
struct WeekBlockProps {
    render: viewmodel::WeekEventRender,
    /// 블록이 놓인 열 날짜(자정 넘김 회차는 열마다 다르다).
    date: NaiveDate,
}

/// 시간 그리드 이벤트 블록 — 절대 배치(top: 분 기반 %, height: duration 기반
/// %, left/width: lane 분할)·`t24` 라벨·칩과 동일한 색 규약. 클릭은 기존
/// 선택 signal(`ui.selected`) 경로를 유지한다. 짧은 블록 가독은 CSS
/// min-height가 담당한다.
fn WeekBlock(props: WeekBlockProps) -> Element {
    let mut ui = use_context::<UiState>();
    let r = props.render;
    let date = props.date;
    let draggable = viewmodel::grid_draggable(&r.item.event);
    let lifted = grid_drag::is_lifted(&ui, &r.item);
    let hour_px = ui.settings.read().as_ref().map_or(42.0, viewmodel::hour_px);
    // 시점 상태는 시간이 흐르며 바뀐다 — 블록별 30초 틱(끝난 블록은 멈춘다).
    let mut phase_tick = use_signal(|| 0u64);
    let ended = viewmodel::event_phase(&r.item.occurrence.when, application::chrono::Utc::now()).0;
    use_future(move || async move {
        if ended {
            return;
        }
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let n = *phase_tick.peek() + 1;
            phase_tick.set(n);
        }
    });
    let _ = *phase_tick.read();
    let (past, progress) =
        viewmodel::event_phase(&r.item.occurrence.when, application::chrono::Utc::now());
    let progress_pct = progress.map(|p| p * 100.0);
    let press_r = r.clone();
    let hover_r = r.clone();
    let resize_r = r.clone();
    let key = format!("{}-{}", r.item.event.id, r.item.occurrence.original_date);
    let title = if ui.note_marks.read().has_meeting(&r.item) {
        format!("📝 {}", r.item.event.title)
    } else {
        r.item.event.title.clone()
    };
    let label = r.label;
    let color = viewmodel::event_color(&r.item.event, &ui.calendars.read());
    let hover_item = r.item.clone();
    // 카테고리 배정 — `r.item` 이동(picked) 전에 Copy 값만 뽑는다(Chip 선례).
    let category_id = r.item.event.category_id;
    let picked = r.item;
    let lane = r.lane;
    let lane_count = r.lane_count.max(1);
    let top = r.start_min as f64 / 1440.0 * 100.0;
    let height = r.duration_min as f64 / 1440.0 * 100.0;
    let left = lane as f64 / lane_count as f64 * 100.0;
    // 겹침은 나란히 — lane 폭 그대로(계단식 1.7배 펼침은 lane이 많을 때 블록이
    // 서로 덮여 시간·제목이 가려졌다). lane 수는 cap_week_lanes가 상한을 둔다.
    let lane_w = 100.0 / lane_count as f64;
    let width = lane_w;
    rsx! {
        div {
            key: "{key}",
            // 45분 미만 — 시간·제목 한 줄(두 줄이면 21px 블록에서 제목이 잘린다).
            class: format!(
                "wblock{}{}{}{}{}",
                if viewmodel::block_is_short(r.duration_min, hour_px) { " short" } else { "" },
                if draggable { " movable" } else { "" },
                if lifted { " lifted" } else { "" },
                if past { " past" } else { "" },
                if progress.is_some() { " ongoing" } else { "" }
            ),
            style: "top:{top:.4}%; height:{height:.4}%; left:{left:.4}%; width:{width:.4}%; --lane-w:{lane_w:.4}%; \
                    --ev:{color}",
            onclick: move |e| {
                // 칩과 동일 — 클릭은 상세 팝오버로.
                e.stop_propagation();
                open_event(&mut ui, &picked);
            },
            onmousedown: move |e| grid_drag::block_press(&mut ui, e, &press_r, date),
            onmousemove: move |e| grid_drag::block_hover(&mut ui, e, &hover_r),
            onmouseenter: move |e| {
                if ui.grid_drag.read().is_none() {
                    hover_on(&mut ui, &hover_item, &e);
                }
            },
            onmouseleave: move |_| hover_off(&mut ui),
            span { class: "wblock-time", "{label}" }
            span { class: "wblock-title",
                // 카테고리 배정 일정 — 제목 앞 아이콘 접두(계획 2026-10-04).
                // 제목 행 안에 넣어 칼럼 배치에서 줄을 새로 만들지 않는다.
                // 블록은 원래 점이 없어 미배정이면 아무것도 추가하지 않는다.
                if let Some(cat) = viewmodel::category_of(&ui.categories.read(), category_id) {
                    span { class: "cat-chip",
                        { crate::icons::CategoryIcon(&cat.icon, &cat.color, 10) }
                    }
                }
                "{title}"
            }
            if let Some(pct) = progress_pct {
                div { class: "wblock-progress", style: "height:{pct:.2}%" }
            }
            if draggable {
                div {
                    class: "wblock-resize",
                    title: "끝 시각 조정",
                    onmousedown: move |e| grid_drag::resize_press(&mut ui, e, &resize_r, date),
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 설정 패널 (C-3)
// ---------------------------------------------------------------------------


/// 일반 탭 즉시 반영(C-3) — `UpdateSettings` dispatch 후 성공 시에만
/// `ui.settings` 로컬 표기를 갱신한다(테마·강조색은 app의 theme::root_css 주입이
/// 다음 렌더에서 즉시 교체). CAS `expected_version`은 `None` — SettingsSnapshot에는
/// 버전 필드가 없어(C-2 판정 준용) 마지막-쓰기-승리(UpdateSettingsInput 계약)를
/// 따른다.
/// 타임블로킹 — 할 일을 시간 그리드 위로 끄는 중: 미리보기 자리 갱신(30분 스냅이 바뀔 때만).
fn task_hover(ui: &mut UiState, e: &MouseEvent, date: NaiveDate) {
    let Some(crate::state::TaskDrag::Active { id, title, hover }) = ui.task_drag.peek().clone() else { return };
    let hour = ui.settings.peek().as_ref().map_or(viewmodel::DEFAULT_HOUR_PX as f64, viewmodel::hour_px);
    let (start, _) = viewmodel::task_drop_slot(e.element_coordinates().y, hour);
    if hover != Some((date, start)) {
        ui.task_drag.set(Some(crate::state::TaskDrag::Active { id, title, hover: Some((date, start)) }));
    }
}

/// 타임블로킹 드롭 — 놓은 자리(30분 스냅, 1시간)로 편집기를 연다. 저장하면 할 일의
/// 마감이 그 날로 옮겨진다(편집기 `from_task`).
fn task_drop(ui: &mut UiState, e: &MouseEvent, date: NaiveDate) {
    let Some(crate::state::TaskDrag::Active { id, title, .. }) = ui.task_drag.peek().clone() else { return };
    ui.task_drag.set(None);
    let hour = ui.settings.peek().as_ref().map_or(viewmodel::DEFAULT_HOUR_PX as f64, viewmodel::hour_px);
    let (start, end) = viewmodel::task_drop_slot(e.element_coordinates().y, hour);
    let mut draft = EventDraft::new_event(date);
    draft.auto_len = false;
    draft.title = title;
    draft.start = viewmodel::fmt_grid_min(start);
    draft.end = viewmodel::fmt_grid_min(end);
    draft.from_task = Some(id);
    ui.grid_drag.set(None);
    ui.selected.set(None);
    ui.editor.set(Some(draft));
}

/// 월 칸에 할 일을 놓으면 마감일만 그 날로 옮긴다(할 일은 날짜 전용). 처리했으면 true.
fn task_drop_on_day(ui: &mut UiState, date: NaiveDate) -> bool {
    let Some(crate::state::TaskDrag::Active { id, title, .. }) = ui.task_drag.peek().clone() else { return false };
    ui.task_drag.set(None);
    ui.drag.set(None);
    let Some(mut task) = ui.tasks.peek().iter().find(|t| t.id == id).cloned() else { return true };
    if task.due == Some(date) {
        return true;
    }
    task.due = Some(date);
    if dispatch_write(ui, AppCommand::UpdateTask(application::UpdateTaskInput { task })) {
        crate::components::task_panel::reload_tasks(ui);
        ui.notice.set(Some(format!("'{title}' 마감을 {}로 옮겼습니다.", date.format("%-m월 %-d일"))));
    }
    true
}

/// 타임블로킹 미리보기 — 끄는 동안 놓일 자리(1시간)를 그리드에 그린다.
#[component]
fn TaskGhost(date: NaiveDate) -> Element {
    let ui = use_context::<UiState>();
    let Some(crate::state::TaskDrag::Active { title, hover: Some((d, start)), .. }) = ui.task_drag.read().clone() else {
        return rsx! {};
    };
    if d != date {
        return rsx! {};
    }
    let end = (start + 60).min(1440);
    let top = start as f64 / 1440.0 * 100.0;
    let height = (end - start) as f64 / 1440.0 * 100.0;
    let label = format!("{} – {}", viewmodel::fmt_grid_min(start), viewmodel::fmt_grid_min(end));
    rsx! {
        div { class: "wghost taskghost", style: "top:{top:.4}%; height:{height:.4}%",
            span { class: "wghost-time", "{label}" }
            span { class: "wghost-title", "{title}" }
        }
    }
}

fn update_setting(
    ui: &mut UiState,
    key: &str,
    value: serde_json::Value,
    apply: impl FnOnce(&mut crate::state::SettingsValues),
) -> bool {
    // 설정 쓰기는 일정 데이터가 아니다 — version을 올리지 않는다(올리면 클릭마다 전체
    // 일정 재조회가 돌았다: 디자인 테마 클릭 1회 = 설정 4건 = LoadRange 8회). 조회 창에
    // 영향을 주는 설정(weekMon·monthWeeks)은 register_load_effect가 memo로 따로 본다.
    let ok = match context::ctx().service.dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
        key: key.to_string(),
        value,
        expected_version: None,
    })) {
        Ok(_) => {
            ui.error.set(None);
            true
        }
        Err(e) => {
            let msg = format!("{e:?}");
            context::log(&format!("SETTINGS_WRITE_ERR {key} {msg}"));
            ui.error.set(Some(msg));
            false
        }
    };
    if ok {
        let mut settings = ui.settings;
        let mut guard = settings.write();
        if let Some(v) = guard.as_mut() {
            apply(v);
            crate::widget::sync_look(v);
        }
    }
    ok
}

/// 다른 모듈용 설정 쓰기 진입점(편집기 D-day 태그 등).
pub(crate) fn update_setting_pub(
    ui: &mut UiState,
    key: &str,
    value: serde_json::Value,
    apply: impl FnOnce(&mut crate::state::SettingsValues),
) -> bool {
    update_setting(ui, key, value, apply)
}

/// 생활 캘린더 오버레이 토글(스펙 §7 — Task 12 파이프, 토글 UI는 Task 14 레일) —
/// `lifeCalBills`/`lifeCalSubs`/`lifeCalBirthdays` 3키를 개별 `UpdateSettings`로
/// 영속화하고 성공분만 `life_cal` 캐시에 반영한다(실패한 키는 캐시도 유지 —
/// 화면과 영속값이 어긋나지 않게). 레일 토글(life_dashboard::LifeRail)이 소비한다.
pub(crate) fn set_life_cal_toggles(ui: &mut UiState, bills: bool, subs: bool, birthdays: bool) {
    let cur = *ui.life_cal.peek();
    if bills != cur.bills
        && update_setting(ui, "lifeCalBills", serde_json::json!(bills), move |s| {
            s.life_cal_bills = bills;
        })
    {
        let mut next = *ui.life_cal.peek();
        next.bills = bills;
        ui.life_cal.set(next);
    }
    if subs != cur.subs
        && update_setting(ui, "lifeCalSubs", serde_json::json!(subs), move |s| {
            s.life_cal_subs = subs;
        })
    {
        let mut next = *ui.life_cal.peek();
        next.subs = subs;
        ui.life_cal.set(next);
    }
    if birthdays != cur.birthdays
        && update_setting(ui, "lifeCalBirthdays", serde_json::json!(birthdays), move |s| {
            s.life_cal_birthdays = birthdays;
        })
    {
        let mut next = *ui.life_cal.peek();
        next.birthdays = birthdays;
        ui.life_cal.set(next);
    }
}

/// 디자인 테마 선택(정본 setDesignTheme) — 컬러 테마 해제 + 글꼴·모서리를 테마
/// 기본으로(`font`·`radius` 빈 값 = 테마 기본 — 테마 성격을 온전히 보이게). 강조색은 유지(DESIGN.md §7: 강조색 변경이 테마를
/// 되돌리지 않고, 테마 변경도 강조색을 지우지 않는다).
pub(crate) fn set_design_theme(ui: &mut UiState, id: &str) {
    let id = id.to_string();
    if update_setting(ui, "designTheme", serde_json::json!(id.clone()), move |s| s.design_theme = id) {
        update_setting(ui, "colorTheme", serde_json::json!(""), |s| s.color_theme.clear());
        update_setting(ui, "font", serde_json::json!(""), |s| s.font.clear());
        update_setting(ui, "radius", serde_json::json!(""), |s| s.radius.clear());
    }
}

/// 라이트↔다크 전환(팔레트) — 시스템 모드면 현재 OS 명암의 반대로 고정. 명암이
/// 맞지 않는 컬러 테마는 해제(정본 setTheme 규칙).
pub(crate) fn toggle_dark(ui: &mut UiState) {
    let cur = ui.settings.peek().clone().unwrap_or_default();
    let os_dark = {
        use dioxus::desktop::tao::window::Theme;
        dioxus::desktop::window().window.theme() == Theme::Dark
    };
    let next = if theme::effective_dark(&cur, os_dark) { "light" } else { "dark" }.to_string();
    if theme::color_theme(&cur.color_theme).is_some() {
        update_setting(ui, "colorTheme", serde_json::json!(""), |s| s.color_theme.clear());
    }
    update_setting(ui, "theme", serde_json::json!(next.clone()), move |s| s.theme = next);
}

/// 강조색 선택(정본 setAccent) — `theme` | 프리셋 id | `#RRGGBB`. 컬러 테마 해제.
fn set_accent(ui: &mut UiState, value: &str) {
    let v = value.to_string();
    if update_setting(ui, "accent", serde_json::json!(v.clone()), move |s| s.accent = v) {
        update_setting(ui, "colorTheme", serde_json::json!(""), |s| s.color_theme.clear());
    }
}

/// 컬러 테마 토글 — 켜진 것을 다시 누르면 해제(정본 clearColorTheme).
fn toggle_color_theme(ui: &mut UiState, id: &str) {
    let cur = ui.settings.peek().as_ref().map(|s| s.color_theme.clone()).unwrap_or_default();
    let next = if cur == id { String::new() } else { id.to_string() };
    update_setting(ui, "colorTheme", serde_json::json!(next.clone()), move |s| s.color_theme = next);
}

/// 알림·위젯 탭의 편집 초안 — 저장 버튼 시점에 일괄 영속화한다(저장 골격).
/// 패널은 열릴 때 새로 마운트되므로 use_signal 초기화 시점에 `ui.settings`
/// 현재값으로 채운다.
#[derive(Clone, PartialEq)]
struct SettingsDraft {
    alerts_enabled: bool,
    alert_sound: String,
    default_alert_min: u32,
    dnd_enabled: bool,
    dnd_start: String,
    dnd_end: String,
    all_day_alert: bool,
    widget_order: String,
    widget_collapsed: bool,
    widget_hidden: bool,
}

impl SettingsDraft {
    /// 표기 필드에 대응하는 키만 옮긴다(파싱은 hydrate 시 viewmodel 몫).
    fn from_settings(v: &crate::state::SettingsValues) -> Self {
        Self {
            alerts_enabled: v.alerts_enabled,
            alert_sound: v.alert_sound.clone(),
            default_alert_min: v.default_alert_min,
            dnd_enabled: v.dnd_enabled,
            dnd_start: v.dnd_start.clone(),
            dnd_end: v.dnd_end.clone(),
            all_day_alert: v.all_day_alert,
            widget_order: v.widget_order.clone(),
            widget_collapsed: v.widget_collapsed,
            widget_hidden: v.widget_hidden,
        }
    }
}

/// 알림 탭 저장 — 7키를 개별 `UpdateSettings`로 영속화하고 성공분만
/// `ui.settings`에 반영한다. 발화(fire_due) 연결은 D 트랙 완료분과의 결합
/// UI로 후속이며, 지금은 저장까지만 한다(A3 승인 — 저장 골격).
fn save_alerts_draft(ui: &mut UiState, d: &SettingsDraft) {
    update_setting(ui, "alertsEnabled", serde_json::json!(d.alerts_enabled), |v| {
        v.alerts_enabled = d.alerts_enabled;
    });
    update_setting(
        ui,
        "alertSound",
        serde_json::json!(d.alert_sound.clone()),
        |v| v.alert_sound = d.alert_sound.clone(),
    );
    update_setting(
        ui,
        "defaultAlertMin",
        serde_json::json!(d.default_alert_min),
        |v| v.default_alert_min = d.default_alert_min,
    );
    update_setting(ui, "dndEnabled", serde_json::json!(d.dnd_enabled), |v| {
        v.dnd_enabled = d.dnd_enabled;
    });
    update_setting(
        ui,
        "dndStart",
        serde_json::json!(d.dnd_start.clone()),
        |v| v.dnd_start = d.dnd_start.clone(),
    );
    update_setting(ui, "dndEnd", serde_json::json!(d.dnd_end.clone()), |v| {
        v.dnd_end = d.dnd_end.clone();
    });
    update_setting(ui, "allDayAlert", serde_json::json!(d.all_day_alert), |v| {
        v.all_day_alert = d.all_day_alert;
    });
}

/// 위젯 탭 저장 — 3키 영속화. 위젯 창 자체는 Phase 6 범위로, 지금은
/// 표시·저장까지만 한다(A3 승인 — 저장 골격).
fn save_widget_draft(ui: &mut UiState, d: &SettingsDraft) {
    update_setting(
        ui,
        "widgetOrder",
        serde_json::json!(d.widget_order.clone()),
        |v| v.widget_order = d.widget_order.clone(),
    );
    update_setting(
        ui,
        "widgetCollapsed",
        serde_json::json!(d.widget_collapsed),
        |v| v.widget_collapsed = d.widget_collapsed,
    );
    update_setting(ui, "widgetHidden", serde_json::json!(d.widget_hidden), |v| {
        v.widget_hidden = d.widget_hidden;
    });
}

/// 설정 패널(C-3) — 5탭 모달 오버레이. 일반은 즉시 반영(기능 구현), 알림·
/// 위젯은 저장 골격, 계정은 ListCalendars 읽기 전용 카드, 정보는 정적.
fn SettingsPanel() -> Element {
    let mut ui = use_context::<UiState>();
    // 닫힘 시 입력 포커스 게이트 해제(언마운트 입력은 blur 미발화).
    use_drop(move || {
        ui.set_input_focused(false);
        ui.set_composing(false);
    });
    let settings = ui.settings.read().clone().unwrap_or_default();
    let mut tab = use_signal(|| 0usize);
    // 시간 통계(계획 time-insights) — 패널 열림당 1회 dispatch. 조건부
    // 훅 금지로 패널 최상단에 둔다(모듈 off여도 쿼리 1회 — 무해).
    let mut insights_report = use_signal(|| None::<application::TimeInsightsReport>);
    // 집계 기간(timeslice 월 요약·Reclaim 통계) — 7·30·90일. 바꾸면 다시 조회.
    let mut insight_days = use_signal(|| 30u32);
    use_effect(move || {
        let days = *insight_days.read();
        match context::ctx().service.dispatch(AppCommand::GetInsights { days }) {
            Ok(application::CommandEffect::Insights(r)) => insights_report.set(Some(r)),
            Ok(_) => {}
            Err(e) => context::log(&format!("INSIGHTS_ERR {e:?}")),
        }
    });
    let days_now = *insight_days.read();
    let (focus_min, focus_count) = viewmodel::focus_total(
        &settings.focus_log,
        viewmodel::today(&context::ctx().view_tz),
        days_now,
    );
    let focus_label = format!("{}시간 {}분", focus_min / 60, focus_min % 60);
    // RSI 21 — 기록이 없으면 시작 방법을 알려 준다.
    let focus_sub = if focus_count == 0 {
        "집중 기록 없음 · Ctrl+K에서 '집중'".to_string()
    } else {
        format!("집중 시간 · {focus_count}회")
    };
    // 알림·위젯 초안 — 마운트 시점의 현재 설정값.
    let draft_init = settings.clone();
    let mut draft = use_signal(move || SettingsDraft::from_settings(&draft_init));
    let draft_v = draft.read().clone();
    // 위젯 토글 — 현재 overlay 모드(§26 상태). 저장 세션(overlay.session)
    // 하이드레이트 전에는 None으로 두고 버튼을 비활성한다.
    let mut overlay_mode = use_signal(|| None::<OverlayMode>);
    // 위젯 토글 하이드레이트 — ReadSettings로 저장 세션을 읽어 현재 모드로
    // 둔다(P4). §26 복원 clamp(DesktopEditing→DesktopLocked)는
    // viewmodel::overlay_mode_from_snapshot 경유(application::restore_session
    // 재사용). effect 안에서 반응 값을 읽지 않으므로 마운트 1회만 실행된다.
    use_effect(move || {
        match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![
            application::OVERLAY_SETTINGS_KEY.to_string(),
        ])) {
            Ok(application::CommandEffect::SettingsSnapshot(snapshot)) => {
                overlay_mode.set(Some(viewmodel::overlay_mode_from_snapshot(&snapshot)));
            }
            Ok(_) => {}
            Err(e) => context::log(&format!("OVERLAY_MODE_HYDRATE_ERR {e:?}")),
        }
    });

    // 통계 렌더 입력(계획 time-insights) — rsx 본문 let·포맷 인자 금지로
    // 문자열·bar 폭을 전부 사전 계산한다.
    let report = insights_report.read().clone();
    let cal_names: std::collections::HashMap<String, String> = ui
        .calendars
        .read()
        .iter()
        .map(|c| (c.id.to_string(), c.title.clone()))
        .collect();
    let (stat_total, stat_count, stat_bars, stat_people, has_report) = match &report {
        Some(r) => (
            format!("{}시간 {}분", r.total_meeting_min / 60, r.total_meeting_min % 60),
            format!("{}건", r.timed_event_count),
            {
                // 막대 폭 = 최대값 대비 %(행 폭 안에서만 — 절대 px는 패널을 넘쳤다).
                let max = r.by_calendar.iter().map(|(_, m)| *m).max().unwrap_or(1).max(1);
                r.by_calendar
                    .iter()
                    .map(|(c, m)| {
                        let name = cal_names.get(c).cloned().unwrap_or_else(|| "기타".into());
                        let pct = ((*m as f64) / (max as f64) * 100.0).max(2.0);
                        (name, format!("{pct:.1}"), format!("{}시간 {}분", m / 60, m % 60))
                    })
                    .collect::<Vec<_>>()
            },
            r.top_attendees
                .iter()
                .map(|(w, m)| (w.clone(), format!("{m}분")))
                .collect::<Vec<_>>(),
            true,
        ),
        None => (String::new(), String::new(), Vec::new(), Vec::new(), false),
    };

    let cur = *tab.read();
    // 동적 탭(계획 time-insights) — 통계 모듈 on이면 "통계" 추가.
    let tabs = viewmodel::settings_tabs(settings.insights_enabled);
    // 외부에서 지정한 초기 탭(설정→AI 직접 열기) — 읽고, 지움은 마운트 후 future로(P6).
    if let Some(idx) = *ui.settings_tab.read() {
        tab.set(idx.min(tabs.len() - 1));
        let mut st = ui.settings_tab;
        use_future(move || async move {
            st.take();
        });
    }

    let active = tabs[cur.min(tabs.len() - 1)];
    let tab_renders: Vec<(&'static str, usize, &'static str)> = tabs
        .iter()
        .enumerate()
        .map(|(i, t)| (*t, i, if i == cur { "settings-tab active" } else { "settings-tab" }))
        .collect();
    // 일반 탭 렌더 입력.
    let view_value = match *ui.view.read() {
        ViewKind::Month => "month",
        ViewKind::Week => "week",
        ViewKind::Day => "day",
        ViewKind::Agenda => "agenda",
        ViewKind::Year => "year",
        ViewKind::Quarter => "quarter",
        ViewKind::Board => "board",
    };
    // 정보 탭.
    let version_line = format!("Calendar v{}", env!("CARGO_PKG_VERSION"));
    // 위젯 토글 렌더 입력 — §26 전이 표에서 현재 상태의 허용 전이만 활성
    // (can_transition 도출). 목표는 Widget↔Disabled 스위치다.
    let overlay_cur = *overlay_mode.read();
    let overlay_target = match overlay_cur {
        Some(OverlayMode::Widget) => OverlayMode::Disabled,
        _ => OverlayMode::Widget,
    };
    let overlay_enabled = overlay_cur.is_some_and(|m| m.can_transition(overlay_target));
    // 테마 탭 렌더 입력(KLIC-Todak 설정 > 외관·글꼴 포트) — rsx 본문 let 금지로
    // 카드별 문자열을 전부 사전 계산한다.
    let os_dark = {
        use dioxus::desktop::tao::window::Theme;
        dioxus::desktop::window().window.theme() == Theme::Dark
    };
    let eff_dark = theme::effective_dark(&settings, os_dark);
    let active_ct = theme::color_theme(&settings.color_theme).map(|c| c.id).unwrap_or("");
    struct ModeCard {
        id: &'static str,
        label: &'static str,
        desc: &'static str,
        cls: &'static str,
        pressed: bool,
    }
    let cur_mode = theme::mode(&settings);
    let mode_cards: Vec<ModeCard> = [
        (theme::Mode::Light, "light", "라이트", "밝은 배경"),
        (theme::Mode::Dark, "dark", "다크", "어두운 배경"),
        (theme::Mode::System, "system", "시스템", "OS 설정 따름"),
    ]
    .into_iter()
    .map(|(m, id, label, desc)| ModeCard {
        id,
        label,
        desc,
        pressed: m == cur_mode,
        cls: if m == cur_mode { "mode-card active" } else { "mode-card" },
    })
    .collect();
    struct DesignCard {
        id: String,
        name: &'static str,
        desc: &'static str,
        cls: &'static str,
        selected: bool,
        pv: theme::Preview,
    }
    let design_cards: Vec<DesignCard> = theme::DESIGN_THEMES
        .iter()
        .map(|t| {
            let selected = settings.design_theme == t.id;
            DesignCard {
                id: t.id.to_string(),
                name: t.name,
                desc: t.description,
                cls: if selected { "design-card active" } else { "design-card" },
                selected,
                pv: theme::design_preview(&settings, t.id, eff_dark),
            }
        })
        .collect();
    struct AccentCard {
        id: &'static str,
        label: &'static str,
        style: String,
        cls: &'static str,
        active: bool,
    }
    let accent_active = |id: &str| active_ct.is_empty() && settings.accent == id;
    let mut accent_cards: Vec<AccentCard> = vec![AccentCard {
        id: theme::THEME_ACCENT,
        label: "테마 기본",
        style: format!(
            "background: linear-gradient(135deg, {} 0 50%, {} 50% 100%)",
            theme::design_theme(&settings.design_theme).colors.accent,
            theme::design_theme(&settings.design_theme).colors.accent_light
        ),
        cls: if accent_active(theme::THEME_ACCENT) { "accent-swatch active" } else { "accent-swatch" },
        active: accent_active(theme::THEME_ACCENT),
    }];
    accent_cards.extend(theme::ACCENTS.iter().map(|a| AccentCard {
        id: a.id,
        label: a.label,
        style: format!("background: {}", if eff_dark { a.light } else { a.primary }),
        cls: if accent_active(a.id) { "accent-swatch active" } else { "accent-swatch" },
        active: accent_active(a.id),
    }));
    let custom_accent = theme::parse_hex_color(&settings.accent).is_some();
    let custom_value = if custom_accent { settings.accent.clone() } else { String::new() };
    let custom_swatch = if custom_accent {
        format!("background:{}", settings.accent)
    } else {
        "background: repeating-conic-gradient(var(--surface-3) 0 25%, var(--surface) 0 50%) 0 0 / 8px 8px".to_string()
    };
    struct CtCard {
        id: &'static str,
        name: &'static str,
        cls: &'static str,
        active: bool,
        sw: [&'static str; 3],
    }
    let ct_cards = |dark: bool| -> Vec<CtCard> {
        theme::COLOR_THEMES
            .iter()
            .filter(|c| c.is_dark == dark)
            .map(|c| CtCard {
                id: c.id,
                name: c.name,
                active: active_ct == c.id,
                cls: if active_ct == c.id { "ct-card active" } else { "ct-card" },
                sw: [c.colors.bg_primary, c.colors.accent, c.colors.text_primary],
            })
            .collect()
    };
    // 현재 명암 쪽을 먼저 보여 준다(정본은 현재 명암만 — 여기는 두 묶음 모두 노출하고
    // 반대쪽을 고르면 그 테마 명암으로 전환된다: 정본 applyTheme isDark 규칙).
    let (ct_first_label, ct_first, ct_second_label, ct_second) = if eff_dark {
        ("다크", ct_cards(true), "라이트", ct_cards(false))
    } else {
        ("라이트", ct_cards(false), "다크", ct_cards(true))
    };
    let has_ct = !active_ct.is_empty();
    struct FontCard {
        id: &'static str,
        name: String,
        desc: &'static str,
        stack: String,
        cls: &'static str,
        testid: String,
    }
    let theme_font = theme::design_theme(&settings.design_theme).default_font;
    let cur_font = theme::effective_font(&settings).id;
    let follow_font = !theme::FONTS.iter().any(|f| f.id == settings.font);
    let mut font_cards: Vec<FontCard> = vec![FontCard {
        id: "",
        name: format!("테마 기본 · {}", theme::FONTS.iter().find(|f| f.id == theme_font).map_or(theme_font, |f| f.name)),
        desc: "디자인 테마를 바꾸면 글꼴도 따라 바뀝니다",
        stack: theme::font_stack(theme_font),
        cls: if follow_font { "font-card active" } else { "font-card" },
        testid: "font-theme".into(),
    }];
    font_cards.extend(theme::FONTS.iter().enumerate().map(|(i, f)| FontCard {
        id: f.id,
        name: f.name.to_string(),
        desc: f.desc,
        stack: f.stack.to_string(),
        cls: if !follow_font && cur_font == f.id { "font-card active" } else { "font-card" },
        testid: format!("font-{i}"),
    }));
    // 위젯 순서 행(알림·위젯 초안 기준).
    let widget_order_rows: Vec<(usize, &'static str, &'static str)> = viewmodel::widget_order_ids(&draft_v.widget_order)
        .into_iter()
        .enumerate()
        .map(|(i, (id, name))| (i, id, name))
        .collect();
    let widget_order_len = widget_order_rows.len();
    // 위젯 표시 캘린더(네이버 위젯 편집) — 선택 없으면 본체 표시 상태를 따른다.
    let wcal_follow = settings.widget_calendars.is_empty();
    let wcal_rows: Vec<(String, String, String, bool)> = ui
        .calendars
        .read()
        .iter()
        .map(|c| {
            let id = c.id.to_string();
            let on = if wcal_follow { c.visible } else { settings.widget_calendars.contains(&id) };
            (id, c.title.clone(), c.color.background.clone(), on)
        })
        .collect();
    // 모서리 둥글기 — 테마 기본 + RADIUS_STEPS. 칩의 샘플 상자는 그 값으로 둥글다.
    struct RadiusCard {
        value: String,
        label: String,
        sample: String,
        cls: &'static str,
        pressed: bool,
        testid: String,
    }
    let theme_radius = theme::design_theme(&settings.design_theme).radius;
    let radius_cur = theme::radius_override(&settings);
    let mut radius_cards = vec![RadiusCard {
        value: String::new(),
        label: format!("테마 기본 · {theme_radius}"),
        sample: theme_radius.to_string(),
        pressed: radius_cur.is_none(),
        cls: if radius_cur.is_none() { "radius-card active" } else { "radius-card" },
        testid: "radius-theme".into(),
    }];
    radius_cards.extend(theme::RADIUS_STEPS.iter().map(|n| RadiusCard {
        value: n.to_string(),
        label: match n {
            0 => "각지게 0".to_string(),
            20 => "둥글게 20".to_string(),
            _ => format!("{n}px"),
        },
        sample: format!("{n}px"),
        pressed: radius_cur == Some(*n),
        cls: if radius_cur == Some(*n) { "radius-card active" } else { "radius-card" },
        testid: format!("radius-{n}"),
    }));
    let radius_now = theme::effective_radius(&settings);

    rsx! {
        // 백드롭 클릭 닫기(도움말·이슈허브와 같은 패턴) — 패널 내부 클릭은 전파를 끊는다.
        div { class: "modal-overlay", onclick: move |_| ui.settings_open.set(false),
            div { class: "settings", onclick: move |e| e.stop_propagation(),
                div { class: "settings-head",
                    span { class: "settings-title", "설정" }
                    button {
                        class: "settings-close",
                        title: "닫기",
                        onclick: move |_| ui.settings_open.set(false),
                        "✕"
                    }
                }
                div { class: "settings-tabs",
                    for t in tab_renders {
                        button {
                            key: "stab-{t.1}",
                            class: "{t.2}",
                            onclick: move |_| tab.set(t.1),
                            "{t.0}"
                        }
                    }
                }
                div { class: "settings-body",
                    match active {
                        // 일반 — 기능 구현. 변경 즉시 UpdateSettings dispatch +
                        // ui.settings 반영(+ theme·accent는 theme::root_css 재주입).
                        "일반" => rsx! {
                            div { class: "set-group",
                                div { class: "set-group-title", "보기" }
                                div { class: "set-fields",
                            div { class: "set-row",
                                label { class: "set-label", "기본 보기" }
                                select {
                                    class: "set-input",
                                    value: "{view_value}",
                                    onchange: move |e| {
                                        let v = e.value();
                                        let kind = match v.as_str() {
                                            "week" => ViewKind::Week,
                                            "day" => ViewKind::Day,
                                            "agenda" => ViewKind::Agenda,
                                            "year" => ViewKind::Year,
                                            "quarter" => ViewKind::Quarter,
                                            "board" => ViewKind::Board,
                                            _ => ViewKind::Month,
                                        };
                                        // 렌더는 기존 ViewKind signal 재사용 — 즉시 전환.
                                        ui.view.set(kind);
                                        update_setting(&mut ui, "view", serde_json::json!(v), |_| {});
                                    },
                                    option { value: "month", "월" }
                                    option { value: "week", "주" }
                                    option { value: "day", "일" }
                                    option { value: "quarter", "분기" }
                                    option { value: "agenda", "아젠다" }
                                    option { value: "year", "연" }
                                }
                            }
                            // 월 보기 주 수(Killendar 월 확대) — 6 = 달력 월, 2~5 = 이번 주부터 N주.
                            div { class: "set-row",
                                label { class: "set-label", "월 보기 범위" }
                                select {
                                    class: "set-input",
                                    "data-testid": "set-month-weeks",
                                    onchange: move |e| {
                                        if let Ok(n) = e.value().parse::<u32>() {
                                            let n = viewmodel::clamp_month_weeks(n) as u32;
                                            update_setting(&mut ui, "monthWeeks", serde_json::json!(n), move |s| s.month_weeks = n);
                                        }
                                    },
                                    for n in viewmodel::MONTH_WEEK_OPTIONS {
                                        option { key: "mw-{n}", value: "{n}", selected: viewmodel::clamp_month_weeks(settings.month_weeks) as u32 == n,
                                            if n == 6 { "달력 월 (6주)" } else { "이번 주부터 {n}주" } }
                                    }
                                }
                            }
                            // 시간 칸 높이(Killendar grid density) — 주·일 시간 그리드.
                            div { class: "set-row",
                                label { class: "set-label", "시간 칸 높이" }
                                select {
                                    class: "set-input",
                                    "data-testid": "set-hour-height",
                                    onchange: move |e| {
                                        if let Ok(n) = e.value().parse::<u32>() {
                                            update_setting(&mut ui, "hourHeight", serde_json::json!(n), move |s| s.hour_height = n);
                                        }
                                    },
                                    for (h, label) in viewmodel::HOUR_HEIGHTS {
                                        option { key: "hh-{h}", value: "{h}", selected: viewmodel::hour_px(&settings) as u32 == h, "{label} ({h}px)" }
                                    }
                                }
                            }
                            // 보조 시간대(Notion Calendar·Vimcal) — 주·일 거터 2열.
                            div { class: "set-row",
                                label { class: "set-label", "보조 시간대" }
                                select {
                                    class: "set-input",
                                    "data-testid": "set-secondary-tz",
                                    value: "{settings.secondary_tz}",
                                    onchange: move |e| {
                                        let v = e.value();
                                        update_setting(&mut ui, "secondaryTz", serde_json::json!(v.clone()), move |s| s.secondary_tz = v);
                                    },
                                    for (id, name) in viewmodel::SECONDARY_TZ_OPTIONS {
                                        option { key: "tz-{id}", value: "{id}", selected: settings.secondary_tz == id, "{name}" }
                                    }
                                }
                            }
                            div { class: "set-row",
                                label { class: "set-label", "근무 시간" }
                                div { class: "set-inline",
                                    input { class: "set-input", r#type: "time", "data-testid": "set-work-start",
                                        value: "{settings.work_start}",
                                        onchange: move |e| {
                                            let v = e.value();
                                            if viewmodel::parse_hhmm_pub(&v).is_some() {
                                                update_setting(&mut ui, "workStart", serde_json::json!(v.clone()), move |s| s.work_start = v);
                                            }
                                        },
                                    }
                                    span { class: "editor-dash", "~" }
                                    input { class: "set-input", r#type: "time", "data-testid": "set-work-end",
                                        value: "{settings.work_end}",
                                        onchange: move |e| {
                                            let v = e.value();
                                            if viewmodel::parse_hhmm_pub(&v).is_some() {
                                                update_setting(&mut ui, "workEnd", serde_json::json!(v.clone()), move |s| s.work_end = v);
                                            }
                                        },
                                    }
                                }
                            }
                            div { class: "set-row",
                                label { class: "set-label", "기본 일정 길이" }
                                select { class: "set-input", "data-testid": "set-default-duration",
                                    value: "{settings.default_duration}",
                                    onchange: move |e| {
                                        if let Ok(n) = e.value().parse::<u32>() {
                                            update_setting(&mut ui, "defaultDuration", serde_json::json!(n), move |s| s.default_duration = n);
                                        }
                                    },
                                    for (n, label) in [(15u32, "15분"), (30, "30분"), (45, "45분"), (60, "1시간"), (90, "1시간 30분"), (120, "2시간")] {
                                        option { key: "dur-{n}", value: "{n}", selected: settings.default_duration == n, "{label}" }
                                    }
                                }
                            }
                                }
                                div { class: "set-tiles",
                            label { class: "set-row set-tile",
                                span { class: "set-label", "월요일에 주 시작" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: settings.week_mon,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "weekMon", serde_json::json!(checked), move |v| v.week_mon = checked);
                                    },
                                }
                            }
                                label { class: "set-row set-tile",
                                    span { class: "set-label", title: "근무 시간 밖·주말을 주·일 뷰에서 흐리게", "근무 외 음영" }
                                    input { class: "set-check", r#type: "checkbox", "data-testid": "set-work-shade",
                                        checked: settings.work_shade,
                                        onchange: move |e| {
                                            let checked = e.checked();
                                            update_setting(&mut ui, "workShade", serde_json::json!(checked), move |v| v.work_shade = checked);
                                        },
                                    }
                                }
                            label { class: "set-row set-tile",
                                span { class: "set-label", "24시간 표기" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: settings.t24,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "t24", serde_json::json!(checked), move |v| v.t24 = checked);
                                    },
                                }
                            }
                                }
                            }
                            div { class: "set-group",
                                div { class: "set-group-title", "달력 표시" }
                                div { class: "set-tiles",
                            label { class: "set-row set-tile",
                                span { class: "set-label", "주말 표시" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: settings.show_weekend,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "showWeekend", serde_json::json!(checked), move |v| v.show_weekend = checked);
                                    },
                                }
                            }
                            label { class: "set-row set-tile",
                                span { class: "set-label", "주 번호 표시" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: settings.show_week_num,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "showWeekNum", serde_json::json!(checked), move |v| v.show_week_num = checked);
                                    },
                                }
                            }
                            label { class: "set-row set-tile",
                                span { class: "set-label", "거부됨 표시" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: settings.show_declined,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "showDeclined", serde_json::json!(checked), move |v| v.show_declined = checked);
                                    },
                                }
                            }
                            label { class: "set-row set-tile",
                                span { class: "set-label", title: "법정 공휴일·대체공휴일", "공휴일 표시" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    "data-testid": "set-show-holidays",
                                    checked: settings.show_holidays_kr,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "showHolidaysKr", serde_json::json!(checked), move |v| v.show_holidays_kr = checked);
                                    },
                                }
                            }
                            // 한국 달력 주석 — 음력·24절기는 옵션, 공휴일은 기본 켬.
                            label { class: "set-row set-tile",
                                span { class: "set-label", "음력 표시" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    "data-testid": "set-show-lunar",
                                    checked: settings.show_lunar,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "showLunar", serde_json::json!(checked), move |v| v.show_lunar = checked);
                                    },
                                }
                            }
                            label { class: "set-row set-tile",
                                span { class: "set-label", "24절기 표시" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    "data-testid": "set-show-terms",
                                    checked: settings.show_solar_terms,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "showSolarTerms", serde_json::json!(checked), move |v| v.show_solar_terms = checked);
                                    },
                                }
                            }
                                }
                            }
                            div { class: "set-group",
                                div { class: "set-group-title", "기능" }
                                div { class: "set-fields",
                            div { class: "set-row",
                                label { class: "set-label", "새 일정" }
                                select { class: "set-input", "data-testid": "set-new-event-on",
                                    value: if settings.new_event_single { "single" } else { "double" },
                                    onchange: move |e| {
                                        let single = e.value() == "single";
                                        update_setting(&mut ui, "newEventOn", serde_json::json!(if single { "single" } else { "double" }), move |v| v.new_event_single = single);
                                    },
                                    option { value: "double", selected: !settings.new_event_single, "더블클릭으로" }
                                    option { value: "single", selected: settings.new_event_single, "클릭으로" }
                                }
                            }
                                }
                                div { class: "set-tiles",
                            // 모듈 토글(계획 v1.1 — 모든 항목 설정에서 disable).
                            label { class: "set-row set-tile",
                                span { class: "set-label", title: "다른 앱을 쓰는 중에도 Ctrl+Alt+Space로 빠른 추가 창", "전역 빠른 추가" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    "data-testid": "set-global-quick-add",
                                    checked: settings.global_quick_add,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "globalQuickAdd", serde_json::json!(checked), move |v| v.global_quick_add = checked);
                                    },
                                }
                            }
                            label { class: "set-row set-tile",
                                span { class: "set-label", "커맨드 팔레트" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: settings.palette_enabled,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "modulePalette", serde_json::json!(checked), move |v| v.palette_enabled = checked);
                                    },
                                }
                            }
                            label { class: "set-row set-tile",
                                span { class: "set-label", "타임블로킹" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: settings.blocking_enabled,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "moduleBlocking", serde_json::json!(checked), move |v| v.blocking_enabled = checked);
                                    },
                                }
                            }
                            label { class: "set-row set-tile",
                                span { class: "set-label", "시간 통계 탭" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: settings.insights_enabled,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "moduleInsights", serde_json::json!(checked), move |v| v.insights_enabled = checked);
                                    },
                                }
                            }
                                }
                            }
                        },
                        // 테마 — KLIC-Todak 외관·글꼴 탭 포트. 모든 변경은 즉시 반영
                        // (UpdateSettings → ui.settings → theme::root_css 재주입).
                        "테마" => rsx! {
                            div { class: "set-group",
                                div { class: "set-group-title", "모드" }
                                div { class: "mode-cards", role: "radiogroup", "aria-label": "명암 모드",
                                    for m in mode_cards {
                                        button { key: "mode-{m.id}", class: "{m.cls}", r#type: "button", role: "radio",
                                            "aria-checked": "{m.pressed}", "data-testid": "theme-mode-{m.id}",
                                            onclick: move |_| {
                                                let v = m.id.to_string();
                                                // 정본 setTheme — 켜진 컬러 테마의 명암이 새 모드와 어긋나면 해제.
                                                let cur = ui.settings.peek().clone().unwrap_or_default();
                                                if let Some(ct) = theme::color_theme(&cur.color_theme) {
                                                    let mut next = cur.clone();
                                                    next.theme = v.clone();
                                                    next.color_theme = String::new();
                                                    if ct.is_dark != theme::effective_dark(&next, os_dark) {
                                                        update_setting(&mut ui, "colorTheme", serde_json::json!(""), |s| s.color_theme.clear());
                                                    }
                                                }
                                                update_setting(&mut ui, "theme", serde_json::json!(v.clone()), move |s| s.theme = v);
                                            },
                                            span { class: "mode-icon", "aria-hidden": "true",
                                                if m.id == "light" {
                                                    svg { xmlns: "http://www.w3.org/2000/svg", width: "18", height: "18", view_box: "0 0 24 24", fill: "none",
                                                        stroke: "currentColor", "stroke-width": "2", "stroke-linecap": "round",
                                                        circle { cx: "12", cy: "12", r: "4.5" }
                                                        path { d: "M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4" }
                                                    }
                                                } else if m.id == "dark" {
                                                    svg { xmlns: "http://www.w3.org/2000/svg", width: "18", height: "18", view_box: "0 0 24 24", fill: "none",
                                                        stroke: "currentColor", "stroke-width": "2", "stroke-linejoin": "round",
                                                        path { d: "M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" }
                                                    }
                                                } else {
                                                    svg { xmlns: "http://www.w3.org/2000/svg", width: "18", height: "18", view_box: "0 0 24 24", fill: "none",
                                                        stroke: "currentColor", "stroke-width": "2", "stroke-linecap": "round",
                                                        rect { x: "2", y: "3", width: "20", height: "14", rx: "2" }
                                                        path { d: "M8 21h8M12 17v4" }
                                                    }
                                                }
                                            }
                                            span { class: "mode-label", "{m.label}" }
                                            span { class: "mode-desc", "{m.desc}" }
                                        }
                                    }
                                }
                            }
                            div { class: "set-group",
                                div { class: "set-group-head",
                                    span { class: "set-group-title", "디자인 테마" }
                                    span { class: "set-hint", "표면감 · 모서리 · 그림자 · 글꼴 · 모션" }
                                }
                                div { class: "design-cards",
                                    for card in design_cards {
                                        button { key: "design-{card.id}", class: "{card.cls}", r#type: "button",
                                            "aria-pressed": "{card.selected}", "aria-label": "디자인 테마 {card.name}",
                                            "data-testid": "design-{card.id}",
                                            onclick: move |_| set_design_theme(&mut ui, &card.id),
                                            div { class: "dt-preview",
                                                style: "background: linear-gradient(135deg, {card.pv.surface}, {card.pv.bg}); color: {card.pv.ink}; font-family: {card.pv.font_stack};",
                                                div { class: "dt-top",
                                                    span { class: "dt-dots",
                                                        span { style: "background:{card.pv.accent}" }
                                                        span { style: "background:{card.pv.surface_2}" }
                                                        span { style: "background:{card.pv.line}" }
                                                    }
                                                    span { class: "dt-badge", style: "background:{card.pv.accent_soft}; color:{card.pv.accent}", "{card.pv.font_label}" }
                                                }
                                                div { class: "dt-card",
                                                    style: "background:{card.pv.surface}; border-color:{card.pv.line}; box-shadow:{card.pv.shadow}; border-radius: max(4px, calc({card.pv.radius} - 4px));",
                                                    div { class: "dt-head",
                                                        div {
                                                            div { class: "dt-title", "9월 일정" }
                                                            div { class: "dt-sub", style: "color:{card.pv.dim}", "이번 주 12건 · 오늘 3건" }
                                                        }
                                                        span { class: "dt-pill", style: "background:{card.pv.accent_soft}; color:{card.pv.accent}", "오늘" }
                                                    }
                                                    div { class: "dt-metrics",
                                                        div { style: "background:{card.pv.surface_2}; border-radius: max(3px, calc({card.pv.radius} - 8px))",
                                                            span { style: "color:{card.pv.dim}", "회의" }
                                                            b { style: "color:{card.pv.accent}", "5" }
                                                        }
                                                        div { style: "background:{card.pv.surface_2}; border-radius: max(3px, calc({card.pv.radius} - 8px))",
                                                            span { style: "color:{card.pv.dim}", "집중" }
                                                            b { "4" }
                                                        }
                                                        div { style: "background:{card.pv.surface_2}; border-radius: max(3px, calc({card.pv.radius} - 8px))",
                                                            span { style: "color:{card.pv.dim}", "마감" }
                                                            b { style: "color:{card.pv.warning}", "2" }
                                                        }
                                                    }
                                                    div { class: "dt-row", style: "background:{card.pv.accent_soft}",
                                                        span { "10:00 주간 회의" }
                                                        span { style: "color:{card.pv.accent}", "진행 중" }
                                                    }
                                                    div { class: "dt-row", style: "background:{card.pv.surface_2}",
                                                        span { "14:00 집중 작업" }
                                                        span { style: "color:{card.pv.dim}", "2시간" }
                                                    }
                                                    div { class: "dt-progress", style: "background:{card.pv.surface_2}",
                                                        span { style: "background:{card.pv.accent}" }
                                                    }
                                                }
                                            }
                                            div { class: "dt-meta",
                                                div { class: "dt-name-row",
                                                    span { class: "dt-name", "{card.name}" }
                                                    if card.selected {
                                                        span { class: "dt-selected", "선택됨" }
                                                    }
                                                }
                                                div { class: "dt-desc", "{card.desc}" }
                                                div { class: "dt-font", style: "font-family: {card.pv.font_stack}", "기본 글꼴 · {card.pv.font_label}" }
                                            }
                                        }
                                    }
                                }
                            }
                            div { class: "set-group",
                                div { class: "set-group-head",
                                    span { class: "set-group-title", "모서리" }
                                    span { class: "set-hint", "카드·모달·버튼·입력칸·일정 블록 둥글기 · 현재 {radius_now}" }
                                }
                                div { class: "radius-cards", role: "radiogroup", "aria-label": "모서리 둥글기",
                                    for r in radius_cards {
                                        button { key: "{r.testid}", class: "{r.cls}", r#type: "button", role: "radio",
                                            "aria-checked": "{r.pressed}", "data-testid": "{r.testid}",
                                            onclick: move |_| {
                                                let v = r.value.clone();
                                                update_setting(&mut ui, "radius", serde_json::json!(v.clone()), move |s| s.radius = v);
                                            },
                                            span { class: "radius-sample", style: "border-top-left-radius: {r.sample}" }
                                            span { class: "radius-label", "{r.label}" }
                                        }
                                    }
                                }
                            }
                            div { class: "set-group",
                                div { class: "set-group-head",
                                    span { class: "set-group-title", "강조 색상" }
                                    span { class: "set-hint", "테마 기본을 고르면 디자인 테마 색을 그대로 따릅니다" }
                                }
                                div { class: "accent-swatches",
                                    for a in accent_cards {
                                        button { key: "accent-{a.id}", class: "{a.cls}", r#type: "button", style: "{a.style}",
                                            title: "{a.label}", "aria-label": "강조색 {a.label}", "aria-pressed": "{a.active}",
                                            "data-testid": "accent-{a.id}",
                                            onclick: move |_| set_accent(&mut ui, a.id),
                                            if a.active {
                                                span { class: "accent-check", "aria-hidden": "true", "✓" }
                                            }
                                        }
                                    }
                                    label { class: "accent-custom",
                                        span { class: if custom_accent { "accent-swatch active" } else { "accent-swatch" }, style: "{custom_swatch}" }
                                        input {
                                            class: "set-input color",
                                            r#type: "text",
                                            placeholder: "#RRGGBB",
                                            "aria-label": "사용자 지정 강조색",
                                            "data-testid": "accent-custom",
                                            onfocus: move |_| ui.set_input_focused(true),
                                            onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                                            oncompositionstart: move |_| ui.set_composing(true),
                                            oncompositionend: move |_| ui.set_composing(false),
                                            value: "{custom_value}",
                                            onchange: move |e| {
                                                let v = e.value();
                                                // 유효한 #RRGGBB만 영속화 — 잘못된 입력은 현재값 유지.
                                                if theme::parse_hex_color(&v).is_some() {
                                                    set_accent(&mut ui, &v);
                                                }
                                            },
                                        }
                                    }
                                }
                            }
                            div { class: "set-group",
                                div { class: "set-group-head",
                                    span { class: "set-group-title", "컬러 테마" }
                                    span { class: "set-hint", "전체 팔레트를 바꿉니다 · 디자인 테마의 모서리·그림자는 유지" }
                                    if has_ct {
                                        button { class: "set-link", r#type: "button", "data-testid": "ct-clear",
                                            onclick: move |_| {
                                                update_setting(&mut ui, "colorTheme", serde_json::json!(""), |s| s.color_theme.clear());
                                            },
                                            "기본으로 복원"
                                        }
                                    }
                                }
                                div { class: "ct-sub", "{ct_first_label}" }
                                div { class: "ct-grid",
                                    for c in ct_first {
                                        button { key: "ct-{c.id}", class: "{c.cls}", r#type: "button", "aria-pressed": "{c.active}",
                                            "data-testid": "ct-{c.id}",
                                            onclick: move |_| toggle_color_theme(&mut ui, c.id),
                                            span { class: "ct-sw",
                                                span { style: "background:{c.sw[0]}" }
                                                span { style: "background:{c.sw[1]}" }
                                                span { style: "background:{c.sw[2]}" }
                                            }
                                            span { class: "ct-name", "{c.name}" }
                                        }
                                    }
                                }
                                div { class: "ct-sub", "{ct_second_label}" }
                                div { class: "ct-grid",
                                    for c in ct_second {
                                        button { key: "ct-{c.id}", class: "{c.cls}", r#type: "button", "aria-pressed": "{c.active}",
                                            "data-testid": "ct-{c.id}",
                                            onclick: move |_| toggle_color_theme(&mut ui, c.id),
                                            span { class: "ct-sw",
                                                span { style: "background:{c.sw[0]}" }
                                                span { style: "background:{c.sw[1]}" }
                                                span { style: "background:{c.sw[2]}" }
                                            }
                                            span { class: "ct-name", "{c.name}" }
                                        }
                                    }
                                }
                            }
                            div { class: "set-group",
                                div { class: "set-group-head",
                                    span { class: "set-group-title", "글꼴" }
                                    span { class: "set-hint", "번들 글꼴 · 원격 로딩 없음" }
                                }
                                div { class: "font-grid",
                                    for f in font_cards {
                                        button { key: "{f.testid}", class: "{f.cls}", r#type: "button", "data-testid": "{f.testid}",
                                            onclick: move |_| {
                                                let v = f.id.to_string();
                                                update_setting(&mut ui, "font", serde_json::json!(v.clone()), move |s| s.font = v);
                                            },
                                            span { class: "font-name", style: "font-family: {f.stack}", "{f.name}" }
                                            span { class: "font-desc", "{f.desc}" }
                                        }
                                    }
                                }
                                div { class: "set-fields font-size-row",
                                    div { class: "set-row",
                                        label { class: "set-label", "화면 배율" }
                                        select { class: "set-input", "data-testid": "set-ui-zoom",
                                            onchange: move |e| {
                                                if let Ok(z) = e.value().parse::<f64>() {
                                                    let z = viewmodel::snap_zoom(z);
                                                    update_setting(&mut ui, "uiZoom", serde_json::json!(z), move |s| s.ui_zoom = z);
                                                }
                                            },
                                            for z in viewmodel::ZOOM_STEPS {
                                                option { key: "zoom-{z}", value: "{z}", selected: (settings.ui_zoom - z).abs() < 1e-9,
                                                    "{(z * 100.0).round()}%" }
                                            }
                                        }
                                    }
                                    div { class: "font-sample",
                                        "가나다라 ABC 123 · 오늘 10:00 주간 회의"
                                    }
                                }
                            }
                            div { class: "set-group",
                                div { class: "set-group-title", "창" }
                                div { class: "set-fields",
                                    div { class: "set-row",
                                        label { class: "set-label", "창 불투명도 {(settings.app_opacity * 100.0).round()}%" }
                                        input {
                                            class: "set-range",
                                            r#type: "range",
                                            "data-testid": "set-app-opacity",
                                    style: "--fill: {((settings.app_opacity * 100.0) - 20.0) / 80.0 * 100.0}%",
                                            min: "20", max: "100", step: "5",
                                            value: "{(settings.app_opacity * 100.0).round()}",
                                            oninput: move |e| {
                                                let v = viewmodel::clamp_opacity(e.value().parse::<f64>().unwrap_or(100.0) / 100.0);
                                                update_setting(&mut ui, "appOpacity", serde_json::json!(v), move |s| s.app_opacity = v);
                                            },
                                        }
                                    }
                                }
                                div { class: "set-tiles set-tiles-sub",
                                    label { class: "set-row set-tile",
                                        span { class: "set-label", title: "배경만 투명하게, 글자·팝오버는 선명하게", "배경만 투명" }
                                        input { class: "set-check", r#type: "checkbox", "data-testid": "set-app-bgonly",
                                            checked: settings.app_bg_only,
                                            onchange: move |e| {
                                                let checked = e.checked();
                                                update_setting(&mut ui, "appBgOnly", serde_json::json!(checked), move |v| v.app_bg_only = checked);
                                            },
                                        }
                                    }
                                    label { class: "set-row set-tile",
                                        span { class: "set-label", title: "커서가 창 위에 있으면 불투명하게", "호버 시 선명" }
                                        input { class: "set-check", r#type: "checkbox", "data-testid": "set-app-hover",
                                            checked: settings.app_hover_reveal,
                                            onchange: move |e| {
                                                let checked = e.checked();
                                                update_setting(&mut ui, "appHoverReveal", serde_json::json!(checked), move |v| v.app_hover_reveal = checked);
                                            },
                                        }
                                    }
                                }
                            }
                        },
                        // 알림 — 저장 골격(A3). 발화 연결은 D 트랙 완료분과의
                        // 결합 UI로 후속이다.
                        "알림" => rsx! {
                            div { class: "set-group",
                                div { class: "set-group-title", "알림" }
                                div { class: "set-tiles",
                            label { class: "set-row set-tile",
                                span { class: "set-label", "알림 사용" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: draft_v.alerts_enabled,
                                    onchange: move |e| draft.with_mut(|d| d.alerts_enabled = e.checked()),
                                }
                            }
                            label { class: "set-row set-tile",
                                span { class: "set-label", "종일 알림" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: draft_v.all_day_alert,
                                    onchange: move |e| draft.with_mut(|d| d.all_day_alert = e.checked()),
                                }
                            }
                                }
                                div { class: if draft_v.alerts_enabled { "set-fields set-dependent" } else { "set-fields set-dependent off" },
                            div { class: "set-row",
                                label { class: "set-label", "알림 사운드" }
                                select {
                                    class: "set-input",
                                    "data-testid": "set-alert-sound",
                                    value: "{draft_v.alert_sound}",
                                    onchange: move |e| {
                                        let v = e.value();
                                        // 고르면 바로 미리 듣기(macOS 알림 설정 관례).
                                        crate::sound::play(&v);
                                        draft.with_mut(move |d| d.alert_sound = v);
                                    },
                                    for (id, name) in crate::sound::options() {
                                        option { key: "snd-{id}", value: "{id}", selected: draft_v.alert_sound == id, "{name}" }
                                    }
                                }
                                button {
                                    class: "btn",
                                    "data-testid": "set-alert-preview",
                                    title: "미리 듣기",
                                    onclick: move |_| crate::sound::play(&draft.read().alert_sound),
                                    svg { xmlns: "http://www.w3.org/2000/svg", width: "12", height: "12", view_box: "0 0 16 16", fill: "currentColor",
                                        "aria-hidden": "true",
                                        path { d: "M5 3.2v9.6a.6.6 0 0 0 .9.5l7.6-4.8a.6.6 0 0 0 0-1L5.9 2.7a.6.6 0 0 0-.9.5Z" }
                                    }
                                    "미리 듣기"
                                }
                            }
                            div { class: "set-row",
                                label { class: "set-label", "기본 알림" }
                                select {
                                    class: "set-input",
                                    "data-testid": "set-default-alert",
                                    onchange: move |e| {
                                        if let Ok(n) = e.value().parse::<u32>() {
                                            draft.with_mut(|d| d.default_alert_min = n);
                                        }
                                    },
                                    for (n, label) in viewmodel::alert_minute_options(draft_v.default_alert_min) {
                                        option { key: "am-{n}", value: "{n}", selected: draft_v.default_alert_min == n, "{label}" }
                                    }
                                }
                            }
                                }
                            }
                            div { class: "set-group",
                                div { class: "set-group-title", "방해 금지" }
                                div { class: "set-tiles",
                            label { class: "set-row set-tile",
                                span { class: "set-label", "방해 금지 사용" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: draft_v.dnd_enabled,
                                    onchange: move |e| draft.with_mut(|d| d.dnd_enabled = e.checked()),
                                }
                            }
                                }
                                div { class: if draft_v.dnd_enabled { "set-fields set-dependent" } else { "set-fields set-dependent off" },
                            div { class: "set-row",
                                label { class: "set-label", "시작" }
                                input {
                                    class: "set-input",
                                    r#type: "time",
                                    onfocus: move |_| ui.set_input_focused(true),
                                    onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                                    oncompositionstart: move |_| ui.set_composing(true),
                                    oncompositionend: move |_| ui.set_composing(false),
                                    value: "{draft_v.dnd_start}",
                                    onchange: move |e| {
                                        let v = e.value();
                                        draft.with_mut(move |d| d.dnd_start = v);
                                    },
                                }
                            }
                            div { class: "set-row",
                                label { class: "set-label", "종료" }
                                input {
                                    class: "set-input",
                                    r#type: "time",
                                    onfocus: move |_| ui.set_input_focused(true),
                                    onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                                    oncompositionstart: move |_| ui.set_composing(true),
                                    oncompositionend: move |_| ui.set_composing(false),
                                    value: "{draft_v.dnd_end}",
                                    onchange: move |e| {
                                        let v = e.value();
                                        draft.with_mut(move |d| d.dnd_end = v);
                                    },
                                }
                            }
                                }
                            }
                            div { class: "set-actions",
                                span { class: "set-note", "변경 사항은 저장을 눌러야 적용됩니다." }
                                button {
                                    class: "btn primary",
                                    onclick: move |_| save_alerts_draft(&mut ui, &draft.read().clone()),
                                    "저장"
                                }
                            }
                        },
                        // 계정 — 읽기 전용(ListCalendars 결과 카드, 편집 없음).
                        // 시간 통계(계획 time-insights) — 순수 소비만.
                        "통계" => rsx! {
                            div { class: "insight-period", role: "radiogroup", "aria-label": "집계 기간",
                                for d in [7u32, 30, 90] {
                                    button { key: "ip-{d}", r#type: "button", role: "radio", "aria-checked": "{days_now == d}",
                                        "data-testid": "insight-days-{d}",
                                        class: if days_now == d { "tab active" } else { "tab" },
                                        onclick: move |_| insight_days.set(d),
                                        "최근 {d}일"
                                    }
                                }
                            }
                            if has_report {
                                div { class: "insight-cards",
                                    div { class: "insight-card",
                                        span { class: "insight-num", "{stat_total}" }
                                        span { class: "insight-label", "최근 {days_now}일 회의 시간" }
                                    }
                                    div { class: "insight-card",
                                        span { class: "insight-num", "{stat_count}" }
                                        span { class: "insight-label", "시간 지정 일정" }
                                    }
                                    div { class: "insight-card", "data-testid": "insight-focus",
                                        span { class: "insight-num", "{focus_label}" }
                                        span { class: "insight-label", "{focus_sub}" }
                                    }
                                }
                                div { class: "set-group",
                                    div { class: "set-group-title", "캘린더별" }
                                    div { class: "insight-bars",
                                        for (cal, w, label) in &stat_bars {
                                            div { class: "insight-bar-row", key: "{cal}",
                                                span { class: "insight-bar-name", "{cal}" }
                                                span { class: "insight-bar-track",
                                                    span { class: "insight-bar", style: "width:{w}%" }
                                                }
                                                span { class: "insight-bar-val", "{label}" }
                                            }
                                        }
                                    }
                                }
                                if !stat_people.is_empty() {
                                    div { class: "set-group",
                                        div { class: "set-group-title", "함께한 시간" }
                                        div { class: "insight-list",
                                            for (who, label) in &stat_people {
                                                div { class: "insight-bar-row", key: "{who}",
                                                    span { class: "insight-bar-name", "{who}" }
                                                    span { class: "insight-bar-val", "{label}" }
                                                }
                                            }
                                        }
                                    }
                                }
                                div { class: "set-note",
                                    "최근 {days_now}일 기준, 반복 일정은 1회로 집계합니다."
                                }
                            }
                            if !has_report {
                                div { class: "set-note", "집계 중…" }
                            }
                        },
                        // 노트 — 템플릿·할 일 연동·Google 반영·휴지통 보존기간(계정 탭에서 승격).
                        "노트" => rsx! {
                            crate::components::note_settings::NoteSettingsPanel {}
                        },
                        // AI — 공급자·모델·키·외부 전송 동의(패널 안 폼에서 이동, 요청 2026-10-05).
                        "AI" => rsx! {
                            crate::components::ai_settings_panel::AiSettingsPanel {}
                        },
                        "계정" => rsx! {
                            div { class: "sc-page",
                                crate::components::accounts_panel::AccountsPanel {}
                                crate::components::privacy_panel::PrivacyPanel {}
                            }
                        },
                        // 위젯 — 표시 토글(P4, 즉시 dispatch) + 저장 골격(A3).
                        "위젯" => rsx! {
                            div { class: "set-group",
                                div { class: "set-group-title", "표시" }
                                div { class: "set-fields",
                            div { class: "set-row",
                                label { class: "set-label", "위젯 순서" }
                                div { class: "order-list", "data-testid": "set-widget-order",
                                    for (i, id, name) in widget_order_rows.clone() {
                                        div { class: "order-item", key: "wo-{id}",
                                            span { class: "order-num", "{i + 1}" }
                                            span { class: "order-name", "{name}" }
                                            button { class: "order-btn", r#type: "button", title: "위로", "aria-label": "{name} 위로",
                                                disabled: i == 0,
                                                onclick: move |_| draft.with_mut(|d| d.widget_order = viewmodel::move_widget_section(&d.widget_order, i, -1)),
                                                svg { xmlns: "http://www.w3.org/2000/svg", width: "14", height: "14", view_box: "0 0 16 16", fill: "none",
                                                    stroke: "currentColor", "stroke-width": "1.6", "stroke-linecap": "round", "stroke-linejoin": "round",
                                                    path { d: "M4 10l4-4 4 4" }
                                                }
                                            }
                                            button { class: "order-btn", r#type: "button", title: "아래로", "aria-label": "{name} 아래로",
                                                disabled: i + 1 == widget_order_len,
                                                onclick: move |_| draft.with_mut(|d| d.widget_order = viewmodel::move_widget_section(&d.widget_order, i, 1)),
                                                svg { xmlns: "http://www.w3.org/2000/svg", width: "14", height: "14", view_box: "0 0 16 16", fill: "none",
                                                    stroke: "currentColor", "stroke-width": "1.6", "stroke-linecap": "round", "stroke-linejoin": "round",
                                                    path { d: "M4 6l4 4 4-4" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                                }
                                div { class: "set-tiles",
                            label { class: "set-row set-tile",
                                span { class: "set-label", "위젯 표시" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: overlay_cur == Some(OverlayMode::Widget),
                                    disabled: !overlay_enabled,
                                    onchange: move |_| {
                                        let Some(cur) = *overlay_mode.read() else { return };
                                        let target = if cur == OverlayMode::Widget {
                                            OverlayMode::Disabled
                                        } else {
                                            OverlayMode::Widget
                                        };
                                        if !cur.can_transition(target) {
                                            return;
                                        }
                                        // 거부 Err는 기존 배너 승격(dispatch_write
                                        // 규약 유지) — 토글은 저빈도·사용자 가시
                                        // 동작이라 errorbar 승격이 필요하다. 배치
                                        // 저장과 달리 version bump는 토글 1회분이라
                                        // 리로드 폭주가 없다.
                                        if dispatch_write(&mut ui, AppCommand::SetOverlayMode(target)) {
                                            overlay_mode.set(Some(target));
                                        }
                                    },
                                }
                            }
                            label { class: "set-row set-tile",
                                span { class: "set-label", "위젯 접힘" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: draft_v.widget_collapsed,
                                    onchange: move |e| draft.with_mut(|d| d.widget_collapsed = e.checked()),
                                }
                            }
                            label { class: "set-row set-tile",
                                span { class: "set-label", "위젯 숨김" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    checked: draft_v.widget_hidden,
                                    onchange: move |e| draft.with_mut(|d| d.widget_hidden = e.checked()),
                                }
                            }
                                }
                            }
                            div { class: "set-group",
                                div { class: "set-group-head",
                                    span { class: "set-group-title", "표시할 캘린더" }
                                    span { class: "set-hint", if wcal_follow { "본체에서 보이는 캘린더를 따릅니다" } else { "위젯 전용 선택" } }
                                    if !wcal_follow {
                                        button { class: "set-link", r#type: "button", "data-testid": "wcal-reset",
                                            onclick: move |_| {
                                                update_setting(&mut ui, "widgetCalendars", serde_json::json!([]), |s| s.widget_calendars.clear());
                                            },
                                            "본체와 같게"
                                        }
                                    }
                                }
                                div { class: "set-tiles",
                                    for (id, title, color, on) in wcal_rows {
                                        label { key: "wcal-{id}", class: "set-row set-tile", "data-testid": "wcal-tile",
                                            span { class: "wcal-dot", style: "background:{color}" }
                                            span { class: "set-label", "{title}" }
                                            input { class: "set-check", r#type: "checkbox", checked: on,
                                                onchange: move |_| {
                                                    let cur = ui.settings.peek().as_ref().map(|s| s.widget_calendars.clone()).unwrap_or_default();
                                                    let vis: Vec<String> = ui.calendars.peek().iter().filter(|c| c.visible).map(|c| c.id.to_string()).collect();
                                                    let next = viewmodel::toggle_widget_calendar(&cur, &vis, &id);
                                                    update_setting(&mut ui, "widgetCalendars", serde_json::json!(next.clone()), move |s| s.widget_calendars = next);
                                                },
                                            }
                                        }
                                    }
                                }
                            }
                            div { class: "set-group",
                                div { class: "set-group-title", "투명도" }
                                div { class: "set-fields",
                            // 오버레이 투명도(peekaboo 방식) — 즉시 적용·영속. 평소/호버
                            // 불투명도를 따로 두고, 커서가 위젯 위에 오면 호버 값으로 드러난다.
                            div { class: "set-row",
                                label { class: "set-label", "평소 불투명도 {(settings.widget_opacity * 100.0).round()}%" }
                                input {
                                    class: "set-range",
                                    r#type: "range",
                                    "data-testid": "set-widget-opacity",
                                    style: "--fill: {((settings.widget_opacity * 100.0) - 20.0) / 80.0 * 100.0}%",
                                    min: "20", max: "100", step: "5",
                                    value: "{(settings.widget_opacity * 100.0).round()}",
                                    oninput: move |e| {
                                        let v = viewmodel::clamp_opacity(e.value().parse::<f64>().unwrap_or(90.0) / 100.0);
                                        update_setting(&mut ui, "widgetOpacity", serde_json::json!(v), move |s| s.widget_opacity = v);
                                    },
                                }
                            }
                            div { class: "set-row",
                                label { class: "set-label", "호버 불투명도 {(settings.widget_hover_opacity * 100.0).round()}%" }
                                input {
                                    class: "set-range",
                                    r#type: "range",
                                    "data-testid": "set-widget-hover-opacity",
                                    style: "--fill: {((settings.widget_hover_opacity * 100.0) - 20.0) / 80.0 * 100.0}%",
                                    min: "20", max: "100", step: "5",
                                    value: "{(settings.widget_hover_opacity * 100.0).round()}",
                                    oninput: move |e| {
                                        let v = viewmodel::clamp_opacity(e.value().parse::<f64>().unwrap_or(100.0) / 100.0);
                                        update_setting(&mut ui, "widgetHoverOpacity", serde_json::json!(v), move |s| s.widget_hover_opacity = v);
                                    },
                                }
                            }
                                }
                                div { class: "set-tiles",
                            label { class: "set-row set-tile",
                                span { class: "set-label", title: "배경만 투명하게, 글자는 선명하게", "배경만 투명" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    "data-testid": "set-widget-bgonly",
                                    checked: settings.widget_bg_only,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "widgetBgOnly", serde_json::json!(checked), move |v| v.widget_bg_only = checked);
                                    },
                                }
                            }
                                }
                            }
                            div { class: "set-group",
                                div { class: "set-group-title", "창 동작" }
                                div { class: "set-tiles",
                            label { class: "set-row set-tile",
                                span { class: "set-label", "항상 위에 표시" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    "data-testid": "set-widget-ontop",
                                    checked: settings.widget_on_top,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "widgetOnTop", serde_json::json!(checked), move |v| v.widget_on_top = checked);
                                    },
                                }
                            }
                            label { class: "set-row set-tile",
                                span { class: "set-label", "클릭 통과(고스트)" }
                                input {
                                    class: "set-check",
                                    r#type: "checkbox",
                                    "data-testid": "set-widget-clickthrough",
                                    checked: settings.widget_click_through,
                                    onchange: move |e| {
                                        let checked = e.checked();
                                        update_setting(&mut ui, "widgetClickThrough", serde_json::json!(checked), move |v| v.widget_click_through = checked);
                                    },
                                }
                            }
                                }
                            }
                            div { class: "set-actions",
                                span { class: "set-note", "위젯 위치·크기는 옮기거나 조절하면 자동 저장됩니다." }
                                button {
                                    class: "btn primary",
                                    onclick: move |_| save_widget_draft(&mut ui, &draft.read().clone()),
                                    "저장"
                                }
                            }
                        },
                        // 정보 — 정적 표기.
                        _ => rsx! {
                            div { class: "about-line", "{version_line}" }
                            div { class: "about-line",
                                "단축키: "
                                span { class: "about-kbd", "T" }
                                " 오늘 · "
                                span { class: "about-kbd", "←/→" }
                                " 이동 · "
                                span { class: "about-kbd", "M/W/D/A" }
                                " 보기 · "
                                span { class: "about-kbd", "Esc" }
                                " 닫기 · "
                                span { class: "about-kbd", "?" }
                                " 단축키 전체"
                            }
                        },
                    }
                }
            }
        }
    }
}
