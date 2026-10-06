//! 위젯 창 셸 — Phase 6 P3(bundle).
//!
//! 역할은 **셸**뿐이다: overlay_effect 버스를 drain해 `OverlayEffect.mode`
//! 게이트에 따라 위젯 창의 생성·소멸(멱등)을 하고, 창 조작(스타일·알파·
//! 배치)은 P2 platform port 단일 소유를 따른다(경계 규칙 R2 — widget.rs는
//! dom 컨텐츠+트리거 발행만). 그래서 이 모듈에는 windows crate 심볼·
//! LWA_ALPHA·HWND 직접 접근이 없다 — 창 핸들은 tao `hwnd()`(isize)를
//! platform `NativeWindow`로 재포장해 [`platform::overlay::WindowsWidgetOverlay`]
//! 어댑터에 넘길 뿐이고, 재포장은 platform 어댑터 내부 계약(R4)이다.
//!
//! 스레드 경계(notify.rs R1 선례): effect 발행은 백그라운드 부팅 스레드,
//! 창 생성은 Rc 기반(!Send) 경로라 UI 스레드 drain([`register_drain`])이
//! 받는다.
//!
//! with_transparent 미사용 판정 기록(T1/bundle 스파이크 회피 R2): PRD
//! §12.1 transparent는 **창 알파로 충족**한다 — P2 port
//! `set_opacity`(LWA_ALPHA)가 균일 알파를 준다. per-pixel 투명은 WebView2
//! windowed hosting이 불가(spike ITEM1 실측)하므로
//! `with_transparent(true)`는 무기능이며, 불투명 창 + 균일 알파 CSS 카드 +
//! LWA_ALPHA 조합이 계획 확정안이다.

#![allow(non_snake_case)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use application::chrono::Datelike;
use application::{OverlayMode, OverlayPlacement};
use dioxus::desktop::tao::dpi::LogicalSize;
use dioxus::desktop::tao::window::WindowId;
use dioxus::desktop::{use_window, Config, DesktopContext, WindowBuilder};
use dioxus::prelude::*;

use crate::context;

/// drain 폴링 주기 — overlay_effect 버스 비블로킹 폴링 간격(toast.rs 선례).
const WIDGET_POLL_INTERVAL: Duration = Duration::from_millis(250);

/// 위치 영속 폴링 주기(P4) — 드래그/리사이즈 변화 감지용. drain 폴링보다
/// 촘촘히 — 종료 감지 지연을 cooldown(250ms) 아래로 묶는다.
const PLACEMENT_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// 위젯 창 기본 크기(논리 px) — 저장 placement가 없는 첫 생성의 가칭.
/// 수치 확정은 별도 판정 과제. 저장 placement가 있으면 port set_placement로
/// 덮어쓴다.
const WIDGET_WIDTH: f64 = 320.0;
const WIDGET_HEIGHT: f64 = 420.0;

/// 저장 placement가 없을 때의 기본 투명도 — CSS 카드 알파 0.9와 정합
/// (toast.rs D1 확정안 선례). 실제 적용은 port set_opacity 단일 경로.
const DEFAULT_OPACITY: f32 = 0.9;

/// 현재 위젯 창 개방 여부 — 생성·소멸 멱등 게이트(WIDGET_CREATED 중복
/// 방지). effect는 재발행될 수 있으므로(부팅 복원 + P4 명령 경로) 상태
/// 플래그로 흡수한다.
static WIDGET_OPEN: AtomicBool = AtomicBool::new(false);

/// 열려 있는 위젯 창 id — Disabled 소멸 경로(desktop.close_window)가 쓴다.
/// drain(UI 스레드)만 쓰므로 경합은 없지만 정적 보관을 위해 Mutex를 쓴다.
static WIDGET_WINDOW: Mutex<Option<WindowId>> = Mutex::new(None);

/// Phase 7 — 데스크톱 부착 여부(Explorer 재시작 복구 폴링 게이트).
#[cfg(windows)]
static WIDGET_ATTACHED: AtomicBool = AtomicBool::new(false);
/// Phase 7 — 부착 상태를 가진 port 어댑터 보관(창 재생성마다 교체).
#[cfg(windows)]
static WIDGET_OVERLAY_ADAPTER: Mutex<Option<std::sync::Arc<platform::overlay::WindowsWidgetOverlay>>> =
    Mutex::new(None);

/// 창 head — 불투명 배경 위 균일 알파 CSS 카드 단일 선언(claim 6: 배경
/// rgba 균일 알파 1종). per-pixel 합성을 유발하는 그림자·알파 그라디언트는
/// 없다(WebView2 windowed hosting 불가 — 모듈 문서 판정 기록).
/// U5 토큰 정합 — 배경 계열을 정본 klicDark(bgPrimary #09090b·surface
/// #18181b)에 맞췄다. F7 제한: 별도 창은 생성 시 1회의 정적 토큰표다 —
/// 라이브 테마 변경을 따르지 않는다(계획 §3 U5 명시). 창 알파 230·
/// 배치·폴링 상수는 불변(보존 제약 8 — CSS head 문자열만).
const WIDGET_HEAD: &str = r#"<style>
  /* 불투명 배경 — 균일 알파는 카드 1종에서만 선언한다 */
  html, body { margin: 0; width: 100%; height: 100%; background: var(--wbody, #09090b); }
  * { font-family: 'Pretendard', 'Pretendard Variable', 'Apple SD Gothic Neo', 'Malgun Gothic', 'Segoe UI', sans-serif;
      box-sizing: border-box; }
  .wcard { width: 100%; height: 100vh; padding: 14px 16px;
           background: rgba(24, 24, 27, var(--wbg, 0.9)); color: #fafafa;
           border-radius: var(--wradius, 0); text-shadow: 0 1px 2px rgba(0,0,0,.35);
           display: flex; flex-direction: column; gap: 10px; }
  .wcard-title { font-size: 13.5px; font-weight: 700; }
  .wcard-item { font-size: 12px; color: rgba(250,250,250,.82);
                overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .wcard-item.dim { color: rgba(250,250,250,.38); }
  .wt { color: rgba(250,250,250,.5); margin-right: 4px; }
  .wsec { display: flex; flex-direction: column; gap: 4px; min-height: 0; }
  .wsec-head { font-size: 11px; font-weight: 600; color: rgba(250,250,250,.55);
               border-bottom: 1px solid rgba(250,250,250,.12); padding-bottom: 3px; }
  .wmini { display: grid; grid-template-columns: repeat(7, 1fr); gap: 1px;
           font-size: 9.5px; }
  .wmini-cell { text-align: center; padding: 1.5px 0; color: rgba(250,250,250,.75); }
  .wmini-cell.out { color: rgba(250,250,250,.18); }
  .wmini-cell.hol { color: #ff7a6b; }
  .wdd { display: inline-block; min-width: 42px; text-align: center; font-weight: 800; font-size: 10.5px;
         border-radius: 5px; padding: 0 4px; background: rgba(46,107,255,.28); color: #cfe0ff; }
  .wdd.today { background: #e5484d; color: #fff; }
  .wmini-cell.today { background: #2E6BFF; border-radius: 3px; color: #fff;
                      font-weight: 700; }
</style>"#;

// ── 오버레이 투명도(peekaboo 참고) ────────────────────────────────────
//
// 평소/호버 불투명도 분리 + hover-reveal(커서 폴링 — 클릭 통과 중에는 DOM
// hover 이벤트가 안 오므로 전역 커서 좌표를 창 rect와 비교한다) + 항상 위 +
// 클릭 통과(고스트). 설정 변경은 메인 창 → [`sync_look`] → 정적 슬롯 →
// 위젯 창 [`look_loop`]가 폴링해 즉시 반영한다(별도 VirtualDom이라 signal
// 공유 불가 — A6 props 원칙과 같은 이유로 정적 버스를 쓴다).

/// 위젯 외관 설정 스냅숏.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetLook {
    pub opacity: f64,
    pub hover_opacity: f64,
    pub on_top: bool,
    pub click_through: bool,
    /// 배경만 투명(mac 투명 창) — 창 알파는 1.0, 카드 배경 알파만 조절.
    pub bg_only: bool,
}

impl Default for WidgetLook {
    fn default() -> Self {
        Self { opacity: 0.9, hover_opacity: 1.0, on_top: false, click_through: false, bg_only: true }
    }
}

impl WidgetLook {
    pub fn from_settings(s: &crate::state::SettingsValues) -> Self {
        Self {
            opacity: s.widget_opacity,
            hover_opacity: s.widget_hover_opacity,
            on_top: s.widget_on_top,
            click_through: s.widget_click_through,
            bg_only: s.widget_bg_only,
        }
    }
}

/// 실제 적용 결과(검증·상태바용) — alpha는 OS 창에서 되읽은 값(mac).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AppliedLook {
    pub look: WidgetLook,
    pub hovered: bool,
    /// OS 창 알파(되읽기).
    pub alpha: f64,
    /// 카드 배경 알파(CSS `--wbg`).
    pub bg_alpha: f64,
}

static WIDGET_LOOK: Mutex<Option<WidgetLook>> = Mutex::new(None);
static WIDGET_APPLIED: Mutex<Option<AppliedLook>> = Mutex::new(None);
/// ui-test 전용 호버 강제(None=실측 커서). 실사용 경로는 항상 None.
static HOVER_OVERRIDE: Mutex<Option<bool>> = Mutex::new(None);

/// 설정 → 위젯 외관 슬롯 갱신(메인 창 설정 쓰기·하이드레이트 경로에서 호출).
pub fn sync_look(s: &crate::state::SettingsValues) {
    // 위젯·토스트 새 창이 앱 글꼴을 따르게(생성 시점 적용).
    crate::theme::set_current_font(s);
    // 알림 사운드도 같은 동기화 지점에서 반영(설정 쓰기·하이드레이트 공용).
    crate::sound::set_current(&s.alert_sound);
    if let Ok(mut g) = WIDGET_LOOK.lock() {
        *g = Some(WidgetLook::from_settings(s));
    }
}

fn current_look() -> WidgetLook {
    WIDGET_LOOK.lock().ok().and_then(|g| *g).unwrap_or_default()
}

/// 마지막 적용 결과(위젯이 닫혀 있으면 None).
pub fn applied_look() -> Option<AppliedLook> {
    WIDGET_APPLIED.lock().ok().and_then(|g| *g)
}

/// ui-test — 호버 강제/해제.
#[cfg_attr(not(feature = "uitest"), allow(dead_code))]
pub fn set_hover_override(v: Option<bool>) {
    if let Ok(mut g) = HOVER_OVERRIDE.lock() {
        *g = v;
    }
}

/// 목표 알파(순수) — 호버면 호버 불투명도, 아니면 평소 불투명도.
pub fn target_alpha(look: &WidgetLook, hovered: bool) -> f64 {
    if hovered {
        look.hover_opacity
    } else {
        look.opacity
    }
}

/// 점-사각형 포함(순수, 물리 좌표). 우·하 경계는 배타.
pub fn point_in_rect(p: (f64, f64), origin: (i32, i32), size: (u32, u32)) -> bool {
    let (x0, y0) = (origin.0 as f64, origin.1 as f64);
    p.0 >= x0 && p.1 >= y0 && p.0 < x0 + size.0 as f64 && p.1 < y0 + size.1 as f64
}

/// 배경만 투명 경로 사용 여부(순수) — mac에서만 투명 창을 만든다.
pub fn uses_bg_only(look: &WidgetLook) -> bool {
    look.bg_only && cfg!(target_os = "macos")
}

/// (창 알파, 카드 배경 알파) 분배(순수). 배경만 모드는 창을 불투명(1.0)으로
/// 두고 목표 알파를 배경에만, 아니면 창 알파 + 배경 기본 0.9.
pub fn split_alpha(look: &WidgetLook, hovered: bool) -> (f64, f64) {
    let a = target_alpha(look, hovered);
    if uses_bg_only(look) {
        (1.0, a)
    } else {
        (a, 0.9)
    }
}

/// 창 균일 알파 적용 + 되읽기. mac=NSWindow alphaValue, Windows=port set_opacity.
fn apply_window_alpha(window: &dioxus::desktop::tao::window::Window, alpha: f64) -> f64 {
    #[cfg(target_os = "macos")]
    {
        use dioxus::desktop::tao::platform::macos::WindowExtMacOS;
        let ns = window.ns_window();
        // SAFETY: 위젯 창 dom의 future는 UI(메인) 스레드에서 돈다 — ns는 살아 있는 창.
        unsafe {
            platform_macos::set_window_alpha(ns, alpha);
            return platform_macos::window_alpha(ns);
        }
    }
    #[cfg(windows)]
    {
        use dioxus::desktop::tao::platform::windows::WindowExtWindows;
        use platform::overlay::{DesktopOverlay, NativeWindow, WindowsWidgetOverlay};
        let o = WindowsWidgetOverlay::new(NativeWindow(window.hwnd()));
        if let Err(e) = o.set_opacity(alpha as f32) {
            context::log(&format!("WIDGET_OPACITY_ERR {e}"));
        }
        return alpha;
    }
    #[allow(unreachable_code)]
    {
        let _ = window;
        alpha
    }
}

/// 외관 폴링 루프 — 설정 변화·커서 호버를 감지해 알파·항상 위·클릭 통과를
/// 변화분만 적용한다(OS 호출 최소화).
async fn look_loop(desktop: DesktopContext) {
    let mut prev: Option<(WidgetLook, bool)> = None;
    loop {
        let look = current_look();
        let forced = HOVER_OVERRIDE.lock().ok().and_then(|g| *g);
        let hovered = forced.unwrap_or_else(|| {
            match (desktop.cursor_position(), desktop.outer_position()) {
                (Ok(c), Ok(o)) => {
                    let sz = desktop.outer_size();
                    point_in_rect((c.x, c.y), (o.x, o.y), (sz.width, sz.height))
                }
                _ => false,
            }
        });
        if prev != Some((look, hovered)) {
            let old = prev.map(|p| p.0);
            if old.map(|o| o.on_top) != Some(look.on_top) {
                desktop.window.set_always_on_top(look.on_top);
                #[cfg(target_os = "macos")]
                {
                    use dioxus::desktop::tao::platform::macos::WindowExtMacOS;
                    // SAFETY: look_loop와 같은 UI 스레드·살아 있는 창.
                    unsafe { platform_macos::set_all_spaces(desktop.window.ns_window(), look.on_top) };
                }
            }
            if old.map(|o| o.click_through) != Some(look.click_through) {
                if let Err(e) = desktop.window.set_ignore_cursor_events(look.click_through) {
                    context::log(&format!("WIDGET_CLICK_THROUGH_ERR {e}"));
                }
            }
            let (win_a, bg_a) = split_alpha(&look, hovered);
            let alpha = apply_window_alpha(&desktop.window, win_a);
            let _ = desktop.webview.evaluate_script(&format!(
                "document.documentElement.style.setProperty('--wbg', '{bg_a:.2}')"
            ));
            if let Ok(mut g) = WIDGET_APPLIED.lock() {
                *g = Some(AppliedLook { look, hovered, alpha, bg_alpha: bg_a });
            }
            context::log(&format!(
                "WIDGET_LOOK alpha={alpha:.2} hovered={hovered} on_top={} click_through={}",
                look.on_top, look.click_through
            ));
            prev = Some((look, hovered));
        }
        tokio::time::sleep(PLACEMENT_POLL_INTERVAL).await;
    }
}

/// UI 스레드 drain 훅 — 루트 컴포넌트(app)에서 1회 호출한다
/// (toast::register_drain 옆, 훅 순서 고정). 부팅 복원 스레드와 P4 명령
/// 경로의 [`crate::overlay_effect::publish`]를 받아 mode 게이트를 적용한다.
pub fn register_drain(desktop: DesktopContext) {
    use_future(move || {
        let desktop = desktop.clone();
        async move {
            loop {
                for effect in crate::overlay_effect::take() {
                    apply_effect(&desktop, effect).await;
                }
                // Phase 7 — Explorer 재시작 복구 폴링(§12.3 — 부착 중만).
                recover_if_stale();
                tokio::time::sleep(WIDGET_POLL_INTERVAL).await;
            }
        }
    });
}

/// mode 게이트 — Widget 생성(멱등)·Disabled 소멸(멱등)·Phase 7 데스크톱
/// 부착(DesktopLocked/DesktopEditing — 창 확보 후 port attach, §13).
async fn apply_effect(desktop: &DesktopContext, effect: application::OverlayEffect) {
    match effect.mode {
        OverlayMode::Widget => {
            if WIDGET_OPEN.load(Ordering::Relaxed) {
                // 멱등 — 이미 열려 있으면 재생성하지 않는다. 단, 데스크톱
                // 부착 잔존이면 해제만 한다(§26 detach → Widget 복귀).
                detach_if_attached();
                return;
            }
            match create(desktop, effect.placement.clone()).await {
                Ok(id) => {
                    WIDGET_OPEN.store(true, Ordering::Relaxed);
                    if let Ok(mut slot) = WIDGET_WINDOW.lock() {
                        *slot = Some(id);
                    }
                    context::log("WIDGET_CREATED frameless skip_taskbar=true");
                }
                Err(e) => context::log(&format!("WIDGET_CREATE_ERR {e}")),
            }
        }
        OverlayMode::Disabled => {
            let was_open = WIDGET_OPEN.swap(false, Ordering::Relaxed);
            if !was_open {
                // 멱등 — 닫을 창이 없으면 아무것도 하지 않는다.
                return;
            }
            detach_if_attached();
            if let Ok(Some(id)) = WIDGET_WINDOW.lock().map(|mut s| s.take()) {
                desktop.close_window(id);
            }
            if let Ok(mut g) = WIDGET_APPLIED.lock() {
                *g = None;
            }
            context::log("WIDGET_CLOSED mode=Disabled");
        }
        OverlayMode::DesktopLocked => {
            desktop_mode_flow(desktop, effect.placement.clone(), false).await
        }
        OverlayMode::DesktopEditing => {
            desktop_mode_flow(desktop, effect.placement.clone(), true).await
        }
    }
}

/// 위젯 창 확보(없으면 생성) — desktop 게이트·재생성 경로 공용.
/// (mac 빌드에선 desktop 흐름이 스킵 로그라 미사용 — cfg_attr로 억제.)
#[cfg_attr(not(windows), allow(dead_code))]
async fn ensure_widget(desktop: &DesktopContext, placement: Option<OverlayPlacement>) -> bool {
    if WIDGET_OPEN.load(Ordering::Relaxed) {
        return true;
    }
    match create(desktop, placement).await {
        Ok(id) => {
            WIDGET_OPEN.store(true, Ordering::Relaxed);
            if let Ok(mut slot) = WIDGET_WINDOW.lock() {
                *slot = Some(id);
            }
            context::log("WIDGET_CREATED frameless skip_taskbar=true");
            true
        }
        Err(e) => {
            context::log(&format!("WIDGET_CREATE_ERR {e}"));
            false
        }
    }
}

/// §26 — attach 실패는 전이가 아니다: Widget 복귀 재전이를 service에
/// 요청한다(효과는 overlay_effect 버스로 되돌려 drain이 소비).
#[cfg_attr(not(windows), allow(dead_code))]
fn fallback_to_widget() {
    use application::{AppCommand, CommandEffect};
    match context::ctx().service.dispatch(AppCommand::SetOverlayMode(OverlayMode::Widget)) {
        Ok(CommandEffect::Overlay(e)) => crate::overlay_effect::publish(e),
        Ok(_) => context::log("OVERLAY_FALLBACK_UNEXPECTED_EFFECT"),
        Err(e) => context::log(&format!("OVERLAY_FALLBACK_ERR {e:?}")),
    }
}

// ── Phase 7 데스크톱 부착 — Windows 실구현 / 비-Windows 로그 스킵 ──

/// 데스크톱 모드 진입(§13.1): 창 확보 → port attach(멱등) → 잠금/편집
/// 상호작용 전환. attach 실패는 §26 fallback(Widget 복귀 재전이).
#[cfg(windows)]
async fn desktop_mode_flow(
    desktop: &DesktopContext,
    placement: Option<OverlayPlacement>,
    interactive: bool,
) {
    use platform::overlay::{DesktopOverlay, WindowsWidgetOverlay};
    if !ensure_widget(desktop, placement).await {
        return;
    }
    let adapter = current_overlay_adapter();
    let Some(adapter) = adapter else {
        context::log("OVERLAY_ATTACH_ERR 어댑터 부재(생성 경로 비-Windows?)");
        return;
    };
    match adapter.configure_as_desktop_layer(WindowsWidgetOverlay::window_handle(&adapter)) {
        Ok(()) => {
            WIDGET_ATTACHED.store(true, Ordering::Relaxed);
            if let Err(e) = adapter.set_interactive(interactive) {
                context::log(&format!("OVERLAY_INTERACTIVE_ERR {e}"));
            }
            context::log(&format!(
                "OVERLAY_ATTACHED interactive={interactive} click_through={}",
                !interactive
            ));
        }
        Err(e) => {
            context::log(&format!("OVERLAY_ATTACH_ERR {e}"));
            // 창 정리 후 Widget 복귀 — attach 실패는 전이가 아니다(§26).
            if let Ok(Some(id)) = WIDGET_WINDOW.lock().map(|mut s| s.take()) {
                WIDGET_OPEN.store(false, Ordering::Relaxed);
                desktop.close_window(id);
            }
            fallback_to_widget();
        }
    }
}

#[cfg(not(windows))]
async fn desktop_mode_flow(
    _desktop: &DesktopContext,
    _placement: Option<OverlayPlacement>,
    _interactive: bool,
) {
    // 비-Windows(맥 개발 빌드) — macOS overlay는 v2 세트(§17.2 M2).
    context::log("WIDGET_SKIP mode=desktop (비-Windows 빌드)");
}

/// 부착 해제 헬퍼 — 부착이 없으면 무작동(멱등).
#[cfg(windows)]
fn detach_if_attached() {
    use platform::overlay::DesktopOverlay;
    if !WIDGET_ATTACHED.swap(false, Ordering::Relaxed) {
        return;
    }
    let adapter = current_overlay_adapter();
    if let Some(a) = adapter {
        match a.detach() {
            Ok(()) => context::log("OVERLAY_DETACHED"),
            Err(e) => context::log(&format!("OVERLAY_DETACH_ERR {e}")),
        }
    }
}

#[cfg(not(windows))]
fn detach_if_attached() {}

/// Explorer 재시작 복구 폴링(§12.3) — 부착 중에만 호스트 재검증.
/// 재부착 실패 시 부착 플래그만 내리고 Widget 복귀 재전이(창은 유지 —
/// 재생성 폭주 방지).
#[cfg(windows)]
fn recover_if_stale() {
    use platform::overlay::DesktopOverlayRecovery;
    if !WIDGET_ATTACHED.load(Ordering::Relaxed) {
        return;
    }
    let adapter = current_overlay_adapter();
    let Some(a) = adapter else { return };
    if let Err(e) = a.recover_after_shell_restart() {
        context::log(&format!("OVERLAY_RECOVERY_ERR {e}"));
        WIDGET_ATTACHED.store(false, Ordering::Relaxed);
        fallback_to_widget();
    }
}

#[cfg(not(windows))]
fn recover_if_stale() {}

/// 부착 어댑터 접근 — 창 재생성마다 [`store_overlay_adapter`]로 교체된다.
#[cfg(windows)]
fn current_overlay_adapter() -> Option<std::sync::Arc<platform::overlay::WindowsWidgetOverlay>> {
    WIDGET_OVERLAY_ADAPTER.lock().ok().and_then(|g| g.clone())
}

/// 창 생성 경로에서 어댑터를 보관한다(apply_initial_state 호출부).
#[cfg(windows)]
fn store_overlay_adapter(adapter: std::sync::Arc<platform::overlay::WindowsWidgetOverlay>) {
    if let Ok(mut slot) = WIDGET_OVERLAY_ADAPTER.lock() {
        *slot = Some(adapter);
    }
}


/// 위젯 머리 줄 + D-day 목록 — 설정(음력·절기·공휴일·ddayEvents)을 직접 읽는다
/// (별도 VirtualDom이라 메인 signal 공유 불가 — ReadSettings 1회).
fn widget_today_and_ddays() -> (String, Vec<(String, String)>) {
    use application::chrono::Duration as CDuration;
    let ctx = context::ctx();
    let tz = ctx.view_tz.clone();
    let today = crate::viewmodel::today(&tz);
    let keys = ["showLunar", "showSolarTerms", "showHolidaysKr", "ddayEvents"].iter().map(|s| s.to_string()).collect();
    let settings = match ctx.service.dispatch(application::AppCommand::ReadSettings(keys)) {
        Ok(application::CommandEffect::SettingsSnapshot(kv)) => crate::viewmodel::settings_from_snapshot(kv),
        _ => crate::state::SettingsValues::default(),
    };
    let annot = crate::viewmodel::day_annotations(&[today], crate::viewmodel::kr_opts(&settings), true)
        .pop()
        .unwrap_or_default();
    let dow = ["월", "화", "수", "목", "금", "토", "일"][today.weekday().num_days_from_monday() as usize];
    let mut line = format!("{}월 {}일 ({dow})", today.month(), today.day());
    let extra = annot.compact();
    if !extra.is_empty() {
        line.push_str(" · ");
        line.push_str(&extra);
    }
    let mut out = Vec::new();
    if !settings.dday_events.is_empty() {
        let window = application::DateRange {
            start: tz.resolve_wall_clock((today - CDuration::days(400)).and_hms_opt(0, 0, 0).expect("자정")),
            end: tz.resolve_wall_clock((today + CDuration::days(400)).and_hms_opt(0, 0, 0).expect("자정")),
        };
        if let Ok(application::CommandEffect::Range(mut r)) = ctx.service.dispatch(application::AppCommand::LoadRange(window)) {
            crate::privacy::apply_items(&mut r.items);
            out = crate::viewmodel::dday_items(&settings.dday_events, &r.items, today, &tz)
                .into_iter()
                .take(4)
                .map(|x| (x.label, x.title))
                .collect();
        }
    }
    (line, out)
}

/// 위젯 섹션 1계획 — 레거시 위젯 창 섹션 원명(mini·cal·todo).
#[derive(Debug, Clone, PartialEq)]
pub struct WidgetSection {
    pub id: String,
    pub title: String,
    pub collapsed: bool,
}

/// widgetOrder 문자열(comma id 목록) + 전체 접힘 → 섹션 계획(순수).
/// 무효 토큰은 무시, 중복은 첫 등장만, 누락 id는 기본 순서(mini·cal·todo)
/// 꼬리 보강 — 일부만 써도 섹션이 소실되지 않는다.
pub fn widget_sections(order: &str, collapsed_all: bool) -> Vec<WidgetSection> {
    /// 레거시 위젯 섹션 원명 — (id, 표기). 신규 체계가 소유(창작 아님:
    /// app.dc.html:2582 widgetOrder ['mini','cal','todo'] 준거).
    const TITLES: [(&str, &str); 3] =
        [("mini", "미니 달력"), ("cal", "일정"), ("todo", "할 일")];
    let mut ids: Vec<String> = Vec::new();
    for tok in order.split(',').map(str::trim) {
        let id = tok.to_ascii_lowercase();
        if TITLES.iter().any(|(i, _)| *i == id) && !ids.contains(&id) {
            ids.push(id);
        }
    }
    for (id, _) in TITLES {
        if !ids.iter().any(|i| i == id) {
            ids.push(id.to_string());
        }
    }
    ids.into_iter()
        .map(|id| {
            let (_, title) = TITLES.iter().find(|(i, _)| *i == id).expect("위에서 검증");
            WidgetSection { title: title.to_string(), id, collapsed: collapsed_all }
        })
        .collect()
}

/// 위젯 창 생성 — 최소 카드 dom + 프레임리스 셸. 창 조작은 P2 port 단일
/// 소유(모듈 문서 경계 규칙): 생성 후 [`WindowsWidgetOverlay`] 어댑터로
/// 저장 placement(번역+클램프 순수함수 경유)와 투명도를 적용한다.
async fn create(
    desktop: &DesktopContext,
    placement: Option<OverlayPlacement>,
) -> Result<WindowId, String> {
    // A6 — props 주입 단일 경로: 위젯 dom은 별도 VirtualDom이라 ui.settings
    // 공유가 불가하므로, placement와 위젯 순서 스냅샷을 생성 시 props로
    // 넣는다(위젯 dom 내 자체 하이드레이트 금지). 순서 스냅샷의 실제 판독
    // (ReadSettings → order 키)은 P4 배치 적용 착지 시 이 자리에서 주입으로
    // 확장한다.
    // 위젯 탭 설정 스냅샷 — A6 props 주입 경로(위젯 dom 내 hydrate 금지).
    // ReadSettings dispatch는 동기라 생성 시점 1회 판독으로 충분하다.
    let (order, collapsed, hidden) = match context::ctx().service.dispatch(
        application::AppCommand::ReadSettings(
            ["widgetOrder", "widgetCollapsed", "widgetHidden"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        ),
    ) {
        Ok(application::CommandEffect::SettingsSnapshot(kv)) => {
            let get = |k: &str| kv.iter().find(|(key, _)| key == k).and_then(|(_, v)| v.clone());
            let order = get("widgetOrder")
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            let collapsed = get("widgetCollapsed").and_then(|v| v.as_bool()).unwrap_or(false);
            let hidden = get("widgetHidden").and_then(|v| v.as_bool()).unwrap_or(false);
            (order, collapsed, hidden)
        }
        _ => (String::new(), false, false),
    };
    let dom = VirtualDom::new_with_props(
        WidgetCard,
        WidgetProps {
            placement: placement.clone(),
            sections: widget_sections(&order, collapsed),
            hide_sections: hidden,
        },
    );
    // T7 — skip_taskbar는 Windows 전용 빌더 확장이다(tao).
    let builder = WindowBuilder::new()
        .with_title("Calendar 위젯")
        .with_decorations(false)
        .with_resizable(true)
        .with_always_on_top(current_look().on_top)
        .with_inner_size(LogicalSize::new(WIDGET_WIDTH, WIDGET_HEIGHT))
        // 저장 배치가 없는 첫 생성 — 기본 위치는 1차 모니터 우하단. OS 기본
        // 캐스케이드 좌표가 메인 창과 겹쳐 그리드를 가리는 실측 결함
        // (2026-09-10 — 위젯 창이 월 그리드 W37 영역을 덮음) 방지.
        // 저장 배치(Windows 복원)는 apply_initial_state가 이후 재적용한다.
        .with_position(default_widget_position(desktop));
    #[cfg(windows)]
    let builder = {
        use dioxus::desktop::tao::platform::windows::WindowBuilderExtWindows;
        builder.with_skip_taskbar(true)
    };
    // macOS — 투명 창(배경만 투명 모드의 전제). body는 투명, 카드만 rgba 배경.
    // Windows는 WebView2 per-pixel 투명 불가(모듈 문서) — 기존 불투명 창 유지.
    #[cfg(target_os = "macos")]
    let (builder, head) = (
        builder.with_transparent(true),
        format!("{WIDGET_HEAD}<style>:root {{ --wbody: transparent; --wradius: 12px; }}</style>{}", crate::theme::aux_window_font_head()),
    );
    #[cfg(not(target_os = "macos"))]
    let head = format!("{WIDGET_HEAD}{}", crate::theme::aux_window_font_head());
    let cfg = Config::new().with_window(builder).with_custom_head(head);
    #[cfg(target_os = "macos")]
    let cfg = cfg.with_background_color((0, 0, 0, 0));
    // dioxus 0.7 — PendingDesktopContext 비동기 해석(drain 루프 문맥).
    let win = desktop.new_window(dom, cfg).await;
    let id = win.window.id();
    apply_initial_state(&win.window, placement);
    Ok(id)
}

/// A3 최소 카드 기본 위젯 순서 — 설정 판독 경로가 P4에 착지하기 전의
/// 주입 기본값(A6: dom은 props만 읽는다).


/// 기본 위젯 위치 — 1차 모니터 우하단(물리 좌표, 24px 여백). 모니터 조회
/// 실패 시 Position 미지정(OS 기본)으로 폴백.
fn default_widget_position(desktop: &DesktopContext) -> dioxus::desktop::tao::dpi::Position {
    use dioxus::desktop::tao::dpi::{PhysicalPosition, Position};
    let Some(mon) = desktop.primary_monitor() else {
        return Position::Logical(dioxus::desktop::tao::dpi::LogicalPosition::new(0.0, 0.0));
    };
    let sf = mon.scale_factor();
    let msize = mon.size();
    let mpos = mon.position();
    let margin = (24.0 * sf) as i32;
    let x = mpos.x + msize.width as i32 - (WIDGET_WIDTH * sf) as i32 - margin;
    let y = mpos.y + msize.height as i32 - (WIDGET_HEIGHT * sf) as i32 - margin;
    Position::Physical(PhysicalPosition::new(x, y))
}

/// 생성 직후 초기 상태 적용 — 알파·배치 모두 P2 port 경로 단일(claim 7).
#[cfg(windows)]
fn apply_initial_state(
    window: &dioxus::desktop::tao::window::Window,
    placement: Option<OverlayPlacement>,
) {
    use platform::overlay::{placement_for_monitor, DesktopOverlay, DisplayId, NativeWindow, PhysicalRect, WindowsWidgetOverlay};

    // tao hwnd 접근은 확장 트레이트 경유 — windows crate 심볼은 없다(R4).
    use dioxus::desktop::tao::platform::windows::WindowExtWindows;

    // HWND 재포장은 platform 어댑터로 — 이 모듈은 isize를 넘길 뿐이다(R4).
    // Phase 7 — 어댑터를 정적 슬롯에 보관한다(데스크톱 부착·복구 경로 재사).
    let overlay = std::sync::Arc::new(WindowsWidgetOverlay::new(NativeWindow(window.hwnd())));
    store_overlay_adapter(overlay.clone());
    let Some(p) = placement else {
        // 저장 배치가 없는 첫 생성 — 기본 투명도만 적용한다.
        if let Err(e) = overlay.set_opacity(DEFAULT_OPACITY) {
            context::log(&format!("WIDGET_OPACITY_ERR {e}"));
        }
        return;
    };
    // §13.4 — 저장 좌표는 모니터 상대 물리좌표. 번역+클램프는 P2 순수함수
    // 경유(bundle P3). tao에는 작업 영역이 없어 모니터 전체를 경계로 쓴다 —
    // 작업 영역 정밀화(SPI_GETWORKAREA)는 P4 배치 적용 착지 시 과제로 남긴다.
    let rect = PhysicalRect::new(
        p.x as i32,
        p.y as i32,
        p.width as i32,
        p.height as i32,
    );
    let (origin, bounds) = monitor_geometry(window, &p.display_id);
    let placed = placement_for_monitor(rect, origin, bounds);
    if let Err(e) = overlay.set_placement(DisplayId::new(p.display_id.clone()), placed) {
        context::log(&format!("WIDGET_PLACEMENT_ERR {e}"));
    }
    if let Err(e) = overlay.set_opacity(p.opacity) {
        context::log(&format!("WIDGET_OPACITY_ERR {e}"));
    }
}

/// 비-Windows 빌드용 상한 — 초기 상태 적용(port set_placement·set_opacity,
/// LWA_ALPHA)은 Windows 전용 경로다(WSL 컴파일 유지용 no-op 상한).
#[cfg(not(windows))]
fn apply_initial_state(
    window: &dioxus::desktop::tao::window::Window,
    _placement: Option<OverlayPlacement>,
) {
    let _ = window;
}

/// 저장 placement의 모니터 기하 — display_id와 이름이 일치하는 tao 모니터의
/// 가상화면 절대 원점과 크기. 일치가 없으면 현재 창 모니터로 폴백한다
/// (모니터 분리·변경 후의 §15 보정은 순수함수 클램프가 흡수한다).
#[cfg(windows)]
fn monitor_geometry(
    window: &dioxus::desktop::tao::window::Window,
    display_id: &str,
) -> ((i32, i32), platform::overlay::PhysicalRect) {
    let fallback = window.current_monitor();
    let monitor = window
        .available_monitors()
        .into_iter()
        .find(|m| m.name().as_deref() == Some(display_id))
        .or(fallback);
    match monitor {
        Some(m) => {
            let pos = m.position();
            let size = m.size();
            (
                (pos.x, pos.y),
                platform::overlay::PhysicalRect::new(
                    pos.x,
                    pos.y,
                    size.width as i32,
                    size.height as i32,
                ),
            )
        }
        // 모니터 열거 실패 — 원점 (0,0), 경계 없음으로 폴백(클램프는 창을
        // 원점 근처로 되돌린다).
        None => ((0, 0), platform::overlay::PhysicalRect::new(0, 0, 0, 0)),
    }
}

#[derive(Props, Clone, PartialEq)]
struct WidgetProps {
    /// 부팅 복원 시의 배치 스냅샷 — 표시용(A6 props 주입).
    placement: Option<OverlayPlacement>,
    /// 섹션 계획 — 순서·접힘 반영(widgetOrder·widgetCollapsed 소비).
    sections: Vec<WidgetSection>,
    /// widgetHidden — 섹션 전체 비표시(타이틀만).
    hide_sections: bool,
}

/// 최소 위젯 카드 — 불투명 배경 위 균일 알파 카드(WIDGET_HEAD). 배치·크기
/// 조작 자체는 창 OS 몫이고, 이 dom은 조작 결과의 영속 트리거 발행(P4
/// 위치 영속 루프)을 한다(경계 규칙 R2).
fn WidgetCard(props: WidgetProps) -> Element {
    crate::theme::use_font_handler();
    let desktop = use_window();
    // 영속 시 기록할 투명도 — LWA_ALPHA 조회 API가 없어 생성 스냅샷값을
    // 유지한다(첫 생성 기본값은 DEFAULT_OPACITY).
    let opacity = props
        .placement
        .as_ref()
        .map(|p| p.opacity)
        .unwrap_or(DEFAULT_OPACITY);
    // P4 위치 영속 루프 — 드래그/리사이즈 종료 → SetOverlayPlacement 저장.
    use_future(move || {
        let desktop = desktop.clone();
        async move { placement_persist_loop(desktop, opacity).await }
    });
    // 오버레이 외관(투명도·hover-reveal·항상 위·클릭 통과) 루프.
    {
        let desktop = use_window();
        use_future(move || {
            let desktop = desktop.clone();
            async move { look_loop(desktop).await }
        });
    }
    // 섹션 콘텐츠 원료 — 생성 시점 1회 적재(props 스냅숏 원칙의 데이터
    // 확장: A6 금지 대상은 settings hydrate이며, 데이터 조회는 전역
    // service dispatch로 dom 자체 적재한다. 위젯 창은 저빈도 갱신 —
    // 다시 켜면 최신).
    let events = use_signal(|| Vec::<(String, String)>::new());
    let tasks = use_signal(|| Vec::<(bool, String)>::new());
    // 오늘 줄("9월 30일 (수) · 음8.19")과 D-day(설정 태그) — 1분마다 갱신.
    let today_line = use_signal(String::new);
    let ddays = use_signal(Vec::<(String, String)>::new);
    {
        let mut ev = events;
        let mut tk = tasks;
        let mut tl = today_line;
        let mut dd = ddays;
        use_future(move || async move { loop {
            let ctx = context::ctx();
            let (line, dlist) = widget_today_and_ddays();
            tl.set(line);
            dd.set(dlist);
            let tz = ctx.view_tz.clone();
            let today = crate::viewmodel::today(&tz);
            let window = application::DateRange {
                start: tz.resolve_wall_clock(today.and_hms_opt(0, 0, 0).expect("자정")),
                end: tz
                    .resolve_wall_clock((today + application::chrono::Duration::days(1)).and_hms_opt(0, 0, 0).expect("자정")),
            };
            if let Ok(application::CommandEffect::Range(mut r)) =
                ctx.service.dispatch(application::AppCommand::LoadRange(window))
            {
                crate::privacy::apply_items(&mut r.items);
                // 표시 캘린더(본체 숨김 존중 · 위젯 전용 선택 `widgetCalendars`).
                let cals = match ctx.service.dispatch(application::AppCommand::ListCalendars) {
                    Ok(application::CommandEffect::Calendars(c)) => crate::components::calendar_list::apply_color_overrides(c),
                    _ => Vec::new(),
                };
                let selected = match ctx.service.dispatch(application::AppCommand::ReadSettings(vec!["widgetCalendars".into()])) {
                    Ok(application::CommandEffect::SettingsSnapshot(kv)) => crate::viewmodel::settings_from_snapshot(kv).widget_calendars,
                    _ => Vec::new(),
                };
                let shown = crate::viewmodel::widget_items(&r.items, &cals, &selected);
                let list: Vec<(String, String)> = shown
                    .iter()
                    .map(|it| {
                        (crate::viewmodel::time_label(it, &tz), it.event.title.clone())
                    })
                    .collect();
                ev.set(list);
            }
            if let Ok(application::CommandEffect::Tasks(list)) =
                ctx.service.dispatch(application::AppCommand::ListTasks)
            {
                let t: Vec<(bool, String)> = list
                    .into_iter()
                    .take(8)
                    .map(|t| (t.status == domain::TaskStatus::Completed, t.title))
                    .collect();
                tk.set(t);
            }
            // 15초 — 위젯 캘린더 선택·일정 변경이 곧 반영되게(로컬 조회라 저렴).
            tokio::time::sleep(Duration::from_secs(15)).await;
        } });
    }
    let scale = props
        .placement
        .as_ref()
        .map(|p| format!("scale {:.1}x", p.scale_factor))
        .unwrap_or_default();
    rsx! {
        div { class: "wcard",
            div { class: "wcard-title", "{today_line}" }
            if !ddays.read().is_empty() {
                div { class: "wsec",
                    for (label, title) in ddays.read().iter() {
                        div { class: "wcard-item",
                            span { class: if label == "D-Day" { "wdd today" } else { "wdd" }, "{label}" }
                            span { " {title}" }
                        }
                    }
                }
            }
            if props.hide_sections {
                div { class: "wcard-item dim", "위젯 숨김(설정)" }
            } else {
                for sec in props.sections.iter() {
                    div { class: "wsec", key: "wsec-{sec.id}",
                        div { class: "wsec-head", "{sec.title}" }
                        if !sec.collapsed {
                            if sec.id == "mini" {
                                MiniMonth {}
                            }
                            if sec.id == "cal" {
                                if events.read().is_empty() {
                                    div { class: "wcard-item dim", "오늘 일정 없음" }
                                }
                                for (when, title) in events.read().iter() {
                                    div { class: "wcard-item",
                                        span { class: "wt", "{when}" }
                                        span { " {title}" }
                                    }
                                }
                            }
                            if sec.id == "todo" {
                                if tasks.read().is_empty() {
                                    div { class: "wcard-item dim", "할 일 없음" }
                                }
                                for (done, title) in tasks.read().iter() {
                                    div { class: "wcard-item",
                                        span { class: "wt", if *done { "☑" } else { "☐" } }
                                        span { " {title}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !scale.is_empty() {
                div { class: "wcard-item dim", "{scale}" }
            }
        }
    }
}

/// 미니 달력 섹션 — 순수 month_grid 재사용(U3 무접촉: 상호작용 없음,
/// 월요일 시작 고정, 오늘 하이라이트).
fn MiniMonth() -> Element {
    let tz = context::ctx().view_tz.clone();
    let today = crate::viewmodel::today(&tz);
    let grid = crate::viewmodel::month_grid(today, &tz, true);
    let holidays = domain::holidays_kr::korean_holidays(today.year());
    rsx! {
        div { class: "wmini",
            for cell in grid.iter() {
                div {
                    key: "wm-{cell.date}",
                    class: if cell.is_today {
                        "wmini-cell today".to_string()
                    } else if cell.in_month && domain::holidays_kr::holiday_label(cell.date, &holidays).is_some() {
                        "wmini-cell hol".to_string()
                    } else if cell.in_month {
                        "wmini-cell".to_string()
                    } else {
                        "wmini-cell out".to_string()
                    },
                    "{cell.date.day()}"
                }
            }
        }
    }
}

/// 위치 영속 루프(P4) — 창 물리 rect 폴링으로 드래그/리사이즈 종료를 감지해
/// rect가 `application::overlay::PLACEMENT_WRITE_COOLDOWN`(§10.4 디바운스
/// 상수) 동안 안정되면 현재 배치를 역번역해 `SetOverlayPlacement` 전용 경로
/// (views::dispatch_overlay — R1)로 저장한다. tao 종료 이벤트 구독은 별도
/// dom·이벤트 핸들러 배선을 필요로 하므로 기존 구조에서 가능한 최소 방식인
/// 폴링을 택했다. 생성 직후 첫 안정분은 저장하지 않는다 — 부팅 복원값의
/// 무의미한 재기록 방지(저장은 변화가 있었을 때만).
async fn placement_persist_loop(desktop: DesktopContext, opacity: f32) {
    let cooldown = Duration::from_millis(
        application::overlay::PLACEMENT_WRITE_COOLDOWN
            .num_milliseconds()
            .max(1) as u64,
    );
    let mut last: Option<((i32, i32), (u32, u32))> = None;
    let mut dirty = false;
    let mut settled_at: Option<tokio::time::Instant> = None;
    loop {
        tokio::time::sleep(PLACEMENT_POLL_INTERVAL).await;
        // DesktopContext는 tao Window로 Deref된다(물리 좌표 직접 — R3).
        let Ok(pos) = desktop.outer_position() else {
            continue;
        };
        let size = desktop.inner_size();
        let cur = ((pos.x, pos.y), (size.width, size.height));
        if last != Some(cur) {
            // 첫 폴링분은 기준값으로만 쓴다(dirty 세팅 없음 — 생성 직후
            // 저장 방지).
            if last.is_some() {
                dirty = true;
            }
            last = Some(cur);
            settled_at = Some(tokio::time::Instant::now());
            continue;
        }
        if !dirty {
            continue;
        }
        let Some(started) = settled_at else { continue };
        if started.elapsed() < cooldown {
            continue;
        }
        dirty = false;
        save_placement(&desktop, cur, opacity);
    }
}

/// 현재 rect → `OverlayPlacement` 역번역 저장. 모니터 원점 차감은 viewmodel
/// 순수함수(WSL 테스트 대상), 발행은 views::dispatch_overlay(SetOverlayPlacement
/// 전용 — version bump·배너 없음, R1) 단일 경로. 검증 실패·모니터 미판별은
/// 저장을 건너뛰고 로그만 남긴다(고빈도 경로라 배너 승격 대상이 아니다).
fn save_placement(desktop: &DesktopContext, rect: ((i32, i32), (u32, u32)), opacity: f32) {
    let Some(monitor) = desktop.current_monitor() else {
        context::log("WIDGET_PLACEMENT_SAVE_SKIP monitor=None");
        return;
    };
    let display_id = monitor.name().unwrap_or_default();
    let origin = monitor.position();
    let placement = crate::viewmodel::placement_from_window_physical(
        &display_id,
        rect.0,
        rect.1,
        (origin.x, origin.y),
        desktop.scale_factor(),
        opacity,
    );
    if let Err(e) = placement.validate() {
        context::log(&format!("WIDGET_PLACEMENT_SAVE_SKIP {e:?}"));
        return;
    }
    context::log(&format!(
        "WIDGET_PLACEMENT_SAVE display={} x={} y={} w={} h={}",
        display_id, placement.x, placement.y, placement.width, placement.height
    ));
    crate::views::dispatch_overlay(placement);
}

#[cfg(test)]
mod look_tests {
    use super::*;

    #[test]
    fn alpha_follows_hover() {
        let l = WidgetLook { opacity: 0.35, hover_opacity: 1.0, on_top: true, click_through: true, bg_only: false };
        assert_eq!(target_alpha(&l, false), 0.35);
        assert_eq!(target_alpha(&l, true), 1.0);
    }

    #[test]
    fn split_alpha_modes() {
        let mut l = WidgetLook { opacity: 0.4, hover_opacity: 1.0, on_top: false, click_through: false, bg_only: false };
        assert_eq!(split_alpha(&l, false), (0.4, 0.9));
        l.bg_only = true;
        if cfg!(target_os = "macos") {
            assert_eq!(split_alpha(&l, false), (1.0, 0.4), "글자 선명 — 창 불투명, 배경만");
            assert_eq!(split_alpha(&l, true), (1.0, 1.0));
        } else {
            assert_eq!(split_alpha(&l, false), (0.4, 0.9), "비-mac은 창 알파 경로");
        }
    }

    #[test]
    fn rect_hit_test() {
        assert!(point_in_rect((10.0, 10.0), (0, 0), (20, 20)));
        assert!(!point_in_rect((20.0, 10.0), (0, 0), (20, 20)));
        assert!(point_in_rect((-5.0, -5.0), (-10, -10), (10, 10)));
        assert!(!point_in_rect((0.0, -11.0), (-10, -10), (10, 10)));
    }

    #[test]
    fn look_from_settings() {
        let mut s = crate::state::SettingsValues::default();
        assert_eq!(WidgetLook::from_settings(&s), WidgetLook::default());
        s.widget_opacity = 0.4;
        s.widget_click_through = true;
        let l = WidgetLook::from_settings(&s);
        assert_eq!((l.opacity, l.click_through), (0.4, true));
    }
}

#[cfg(test)]
mod widget_sections_tests {
    use super::widget_sections;

    #[test]
    fn 섹션_순서는_문자열을_파싱하고_누락을_보강한다() {
        let secs = widget_sections("todo, cal", true);
        assert_eq!(secs.len(), 3, "누락 mini 보강");
        assert_eq!(secs[0].id, "todo", "사용자 순서 우선");
        assert_eq!(secs[1].id, "cal");
        assert_eq!(secs[2].id, "mini", "누락 id 꼬리");
        assert!(secs.iter().all(|s| s.collapsed), "전체 접힘 반영");
    }

    #[test]
    fn 무효와_중복은_정리되고_빈값은_기본_순서다() {
        let secs = widget_sections("junk, cal, cal, mini, x", false);
        assert_eq!(secs.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["cal", "mini", "todo"]);
        let empty = widget_sections("   ", false);
        assert_eq!(empty.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["mini", "cal", "todo"]);
        assert_eq!(empty[1].title, "일정");
    }
}
