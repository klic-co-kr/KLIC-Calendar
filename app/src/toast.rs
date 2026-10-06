//! 커스텀 토스트 창 — §32.1 발화 창 UI 1차 경로(D-3a, D-3b 완성).
//!
//! D1 확정안(스파이크 실측 근거): 사각형 + 창 균일 반투명. WebView2
//! windowed hosting은 per-pixel 투명이 불가하므로(ITEM1) `with_transparent`
//! 를 쓰지 않고 CSS 균일 알파 0.9 배경 + 창 단위 균일 알파(LWA_ALPHA
//! 230/255 — CSS 0.9와 정합)로 완성한다(D-3b).
//!
//! 스레드 경계(R1): sink(notify::ToastSink — 백그라운드 fire_due 스레드)는
//! 채널 송신만 하고, 창 생성은 UI 스레드 drain([`register_drain`])이 한다.
//!
//! HWND 메모(R4, 스파이크 실측): tao `hwnd()`은 isize — windows crate
//! HWND(isize as *mut c_void) 재포장 후 LWA_ALPHA를 적용한다
//! (spike-report:105 선례). R3 DPI: tao `with_position`은 스케일이
//! 미적용되므로 우하단 배치는 물리좌표(SPI_GETWORKAREA + outer_size)로
//! 계산한다 — 위치 계산은 생성 시 1회.

#![allow(non_snake_case)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use application::NotificationPayload;
use dioxus::desktop::tao::dpi::LogicalSize;
use dioxus::desktop::{use_window, Config, DesktopContext, WindowBuilder};
use dioxus::prelude::*;

use crate::context;

/// 자동 소멸 시간 — 가칭 20초(D1). 수치 확정은 별도 판정 과제.
const TOAST_AUTO_DISMISS: Duration = Duration::from_secs(20);

/// 스누즈 지속 시간(분) — 가칭 5분. 수치 확정 별도 판정 — D1 확정과 함께.
const SNOOZE_DURATION_MINUTES: i64 = 5;

/// drain 폴링 주기 — mpsc `try_recv` 폴링 간격. 블로킹 recv는 UI 스레드를
/// 막으므로(§10.2) 논블로킹 폴링으로만 받는다.
const TOAST_POLL_INTERVAL: Duration = Duration::from_millis(250);

/// 토스트 창 크기 — 스파이크 ITEM4 실측(380×130)을 축소한 가칭.
const TOAST_WIDTH: f64 = 372.0;
const TOAST_HEIGHT: f64 = 88.0;

/// 동시 토스트 창 상한 — 가칭 3. 재시작 후 과거 due 일괄 발화 시 창
/// 적층을 막고, 초과분은 OS 알림으로 폴백한다(D-II 흡수분 3). 수치 확정은
/// 별도 판정 과제.
const MAX_CONCURRENT_TOASTS: u64 = 3;

/// 창 균일 알파 — 230/255 ≈ CSS 0.9와 정합(D1 확정안).
#[cfg(windows)]
const TOAST_WINDOW_ALPHA: u8 = 230;

/// 우하단 여백(물리 px) — 가칭.
#[cfg(windows)]
const TOAST_MARGIN_PX: i32 = 16;

/// 현재 열려 있는 토스트 창 수 — open 성공 시 증가, close 시 감소(auto
/// dismiss 포함. 폴백은 창을 만들지 않으므로 카운터에 더하지 않는다).
static ACTIVE_TOASTS: AtomicU64 = AtomicU64::new(0);

/// 활성 토스트 카운터 감소 — 0 언더플로 방지 감소(D-III 리뷰 LOW F).
/// 감소 경로는 auto_dismiss 훅·스누즈·open 실패 롤백 셋뿐이며, Alt+F4 등
/// 외부 close로 이 훅들이 실행되지 않으면 감소가 누락돼 슬롯이 새어 결국
/// 상한(MAX_CONCURRENT_TOASTS)에 걸려 폴백만 동작할 수 있다. saturating
/// 감소는 이미 과잉 감소된 값을 다시 0으로 되돌리지 않게 할 뿐 이 누수
/// 자체는 막지 못한다 — 완전한 close 훅(창 소멸 콜백 연결)은 Phase 6+
/// 과제로 남긴다.
fn decrement_active_toasts() {
    let _ = ACTIVE_TOASTS.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
}

/// 창 head — 균일 알파 0.9 배경(D1 확정안). 카드는 창을 100% 채운다.
/// U5 토큰 정합 — klicDark 계열(#18181b 카드·#fafafa 잉크). F7 제한:
/// 생성 시 1회 정적 토큰표 — 라이브 테마 미추종(계획 §3 U5). 창 알파
/// 230·placement·폴링 상수 불변(보존 제약 8).
const TOAST_HEAD: &str = r#"<style>
  html, body { margin: 0; width: 100%; height: 100%; }
  * { font-family: 'Pretendard', 'Pretendard Variable', 'Apple SD Gothic Neo', 'Malgun Gothic', 'Segoe UI', sans-serif;
      box-sizing: border-box; }
  /* 창 균일 반투명 — LWA_ALPHA 230/255(D-3b, windows crate)와 정합 */
  body { background: rgba(24, 24, 27, 0.9); }
  .toast { width: 100%; height: 100vh; display: flex; align-items: center;
           gap: 10px; padding: 14px 16px; color: #fafafa; }
  .toast-title { font-size: 13.5px; font-weight: 700; overflow: hidden;
                 text-overflow: ellipsis; white-space: nowrap; }
  .toast-time { font-size: 11.5px; color: rgba(250,250,250,.72); margin-top: 3px; }
  .toast-snooze { margin-left: auto; flex: none; padding: 6px 10px;
                  border: 1px solid rgba(250,250,250,.35); border-radius: 7px;
                  background: rgba(250,250,250,.12); color: #fafafa;
                  font-size: 12px; font-family: inherit; cursor: pointer; }
  .toast-close { flex: none; width: 26px; height: 26px; padding: 0;
                 display: flex; align-items: center; justify-content: center;
                 border: 1px solid rgba(250,250,250,.28); border-radius: 7px;
                 background: rgba(250,250,250,.08); color: #fafafa;
                 font-size: 15px; line-height: 1; font-family: inherit; cursor: pointer; }
  .toast-close:hover { background: rgba(250,250,250,.2); }
</style>"#;

/// UI 스레드 drain 훅 — 루트 컴포넌트(app)에서 1회 호출한다. 백그라운드
/// fire_due 스레드의 [`crate::notify::ToastSink`] 송신을 받아 토스트 창을
/// 만든다. 판정 기록: WindowConfig/Window 컴포넌트는 0.6에 없다 — spike
/// ITEM4 정식 경로 `DesktopContext::new_window(VirtualDom, Config)`를 쓴다
/// (spike-report L138-141).
pub fn register_drain(desktop: DesktopContext) {
    use_future(move || {
        let desktop = desktop.clone();
        async move {
            let Some(rx) = crate::notify::take_toast_receiver() else {
                return;
            };
            loop {
                match rx.try_recv() {
                    Ok(payload) => {
                        // 다중 발화 캡(D-II 흡수분 3) — 초과분은 창 적층 대신
                        // OS 알림으로 표시한다.
                        if ACTIVE_TOASTS.load(Ordering::Relaxed) >= MAX_CONCURRENT_TOASTS {
                            fallback_to_os(
                                &payload,
                                &format!("동시 창 상한 {MAX_CONCURRENT_TOASTS} 초과"),
                            );
                        } else {
                            ACTIVE_TOASTS.fetch_add(1, Ordering::Relaxed);
                            if let Err(e) = open(&desktop, payload.clone()).await {
                                // §32.1:1917 — 창 생성 실패 시 OS 알림 폴백.
                                // mark_fired는 sink(채널 송신) 성공 시점에 이미
                                // 진행되므로 폴백은 표시 수단의 교체일 뿐이다.
                                fallback_to_os(&payload, &e);
                                // 창이 만들어지지 않았으므로 카운터를 되돌린다.
                                decrement_active_toasts();
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        tokio::time::sleep(TOAST_POLL_INTERVAL).await;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => return,
                }
            }
        }
    });
}

/// OS 알림 폴백 — 창 경로 실패·캡 초과분의 표시 수단 교체(§32.1:1917).
/// mark_fired는 sink가 채널 송신에 성공한 시점에 이미 진행되므로, 폴백은
/// 발화 상태를 바꾸지 않고 표시 수단만 바꾼다(로그 마커 NOTIFY_FALLBACK).
fn fallback_to_os(payload: &NotificationPayload, reason: &str) {
    context::log(&format!(
        "NOTIFY_FALLBACK id={} reason={reason} → OS 알림",
        payload.id
    ));
    let body = payload.fire_at.format("%m-%d %H:%M").to_string();
    if let Err(e) = platform::os_notification::show(&crate::privacy::display_title(&payload.title), &body) {
        context::log(&format!("NOTIFY_FALLBACK_OS_ERR id={} {e}", payload.id));
    }
}

/// 토스트 창 1개를 연다 — 창 생성 실패(Weak 소진)는 Err로 반환해 drain의
/// OS 폴백 경로가 이어 받는다(D-II 흡수분 2). 우하단 배치는 물리좌표(R3),
/// 균일 알파는 LWA_ALPHA 230/255(D1 확정안).
pub async fn open(desktop: &DesktopContext, payload: NotificationPayload) -> Result<(), String> {
    let dom = VirtualDom::new_with_props(ToastWindow, ToastProps { payload });
    let cfg = Config::new()
        .with_window(
            WindowBuilder::new()
                .with_title("Calendar 알림")
                .with_decorations(false)
                .with_always_on_top(true)
                .with_resizable(false)
                .with_inner_size(LogicalSize::new(TOAST_WIDTH, TOAST_HEIGHT)),
        )
        .with_custom_head(format!("{TOAST_HEAD}{}", crate::theme::aux_window_font_head()));
    // dioxus 0.7 — new_window가 PendingDesktopContext를 돌려준다(비동기
    // 해석). drain 루프 async 문맥에서 그대로 await한다.
    let win = desktop.new_window(dom, cfg).await;
    let id = win.window.id();
    context::log(&format!("TOAST_CREATED id={id:?}"));
    #[cfg(windows)]
    {
        use dioxus::desktop::tao::platform::windows::WindowExtWindows;
        apply_uniform_alpha(win.window.hwnd());
        position_bottom_right(&win.window);
    }
    #[cfg(target_os = "macos")]
    {
        position_bottom_right_macos(&win.window);
    }
    Ok(())
}

/// 우하단 배치(macOS) — tao 크로스플랫폼 API로 현재 모니터의 가용 영역
/// 기준 우하단에 놓는다. Windows 경로(SPI_GETWORKAREA 물리좌표)와 달리
/// macOS는 tao가 스케일을 처리하므로 monitor의 position·size(물리 px)에서
/// 창 outer_size(물리 px)를 빼 우하단을 계산한다. Dock·메뉴바 higher-fidelity
/// 가용영역 추적은 이후 과제로 두고, 하단 여백을 넉넉히 줘 Dock과 겹침을
/// 줄인다. 모니터 조회 실패 시 위치 미설정(기본 위치 유지)으로 폴백한다.
#[cfg(target_os = "macos")]
fn position_bottom_right_macos(window: &dioxus::desktop::tao::window::Window) {
    use dioxus::desktop::tao::dpi::PhysicalPosition;

    // 하단 여백(물리 px) — Dock과의 겹침을 줄이기 위해 우측보다 크게.
    const MARGIN_RIGHT_PX: i32 = 16;
    const MARGIN_BOTTOM_PX: i32 = 56;

    let Some(monitor) = window.current_monitor() else {
        context::log("TOAST_POSITION_ERR 모니터 조회 실패(macOS) — 기본 위치 유지");
        return;
    };
    let mpos = monitor.position(); // 물리 px — 다중 모니터 원점
    let msize = monitor.size(); // 물리 px
    let wsize = window.outer_size(); // 물리 px
    let x = mpos.x + msize.width as i32 - wsize.width as i32 - MARGIN_RIGHT_PX;
    let y = mpos.y + msize.height as i32 - wsize.height as i32 - MARGIN_BOTTOM_PX;
    window.set_outer_position(PhysicalPosition::new(x, y));
    context::log(&format!("TOAST_POSITION macOS x={x} y={y}"));
}

/// 창 균일 알파(D1 확정안) — tao `hwnd()`(isize)를 windows crate HWND로
/// 재포장(spike-report:105 선례)해 LWA_ALPHA 230/255를 적용한다. CSS
/// 배경 rgba(35,39,46,0.9)는 D1 확정안 그대로 유지 — 창 알파(230/255)가
/// 그 위에 균일 적용되어 카드 전체의 체감 반투명이 완성된다.
/// WS_EX_LAYERED는 LWA_ALPHA의 선행 조건이라 여기서 부여한다. 실패는
/// 로그만 남긴다(창은 유지).
#[cfg(windows)]
fn apply_uniform_alpha(hwnd_isize: isize) {
    use std::ffi::c_void;

    use windows::Win32::Foundation::{
        COLORREF, GetLastError, HWND, SetLastError, WIN32_ERROR,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE, LWA_ALPHA,
        WS_EX_LAYERED,
    };

    let hwnd = HWND(hwnd_isize as *mut c_void);
    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_style = ex_style | WS_EX_LAYERED.0 as isize;
        // SetWindowLongPtrW 반환 확인(D-III 리뷰 LOW D) — 실패 시 0 반환 +
        // last_error. 정상 적용이어도 이전 스타일이 0일 수 있으므로(새 창
        // 무스타일) SetLastError(0)로 이전 오류를 지운 뒤 last_error로
        // 실패를 판별해 원인을 구분해 로그한다. 실패해도 창은 유지한다
        // (기존 패턴 — 로그만 남기고 계속).
        SetLastError(WIN32_ERROR(0));
        let applied = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_style);
        let last_error = GetLastError();
        if applied != new_style && last_error != WIN32_ERROR(0) {
            context::log(&format!(
                "TOAST_ALPHA_ERR SetWindowLongPtrW(WS_EX_LAYERED) 실패 \
                 last_error={last_error:?} prev_ex_style={ex_style:#x} — 창 알파 미적용"
            ));
        }
        if let Err(e) =
            SetLayeredWindowAttributes(hwnd, COLORREF(0), TOAST_WINDOW_ALPHA, LWA_ALPHA)
        {
            context::log(&format!("TOAST_ALPHA_ERR SetLayeredWindowAttributes 실패: {e}"));
        }
    }
}

/// 우하단 배치(R3) — tao `with_position`은 스케일이 미적용되므로 작업 영역
/// SPI_GETWORKAREA(물리 px)와 창 outer_size(물리 px)로 직접 계산해
/// `set_outer_position`(물리좌표)으로 옮긴다. 위치 계산은 생성 시 1회.
/// 기본 모니터 작업 영역 기준이며 per-monitor 작업 영역 추적은 복잡도가
/// 커서 D-4 이후 과제로 남긴다 — 작업 영역 조회 실패 시 위치 미설정(기본
/// 위치 유지)으로 폴백한다.
#[cfg(windows)]
fn position_bottom_right(window: &dioxus::desktop::tao::window::Window) {
    use dioxus::desktop::tao::dpi::PhysicalPosition;

    let Some(area) = work_area() else {
        context::log("TOAST_POSITION_ERR 작업 영역 조회 실패 — 기본 위치 유지");
        return;
    };
    let size = window.outer_size();
    let x = area.right - size.width as i32 - TOAST_MARGIN_PX;
    let y = area.bottom - size.height as i32 - TOAST_MARGIN_PX;
    window.set_outer_position(PhysicalPosition::new(x, y));
}

/// 기본 모니터 작업 영역(작업 표시줄 제외) — SPI_GETWORKAREA(물리 px).
#[cfg(windows)]
fn work_area() -> Option<windows::Win32::Foundation::RECT> {
    use std::ffi::c_void;

    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    let mut area = RECT::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut area as *mut RECT as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    Some(area)
}

#[derive(Props, Clone, PartialEq)]
struct ToastProps {
    payload: NotificationPayload,
}

/// 토스트 창 본문 — 제목·발화 시각 렌더 + 자동 소멸 타이머 + 스누즈 자리.
fn ToastWindow(props: ToastProps) -> Element {
    crate::theme::use_font_handler();
    let desktop = use_window();
    // 자동 소멸 — [`TOAST_AUTO_DISMISS`] 경과 후 스스로 닫는다(스파이크
    // ITEM4에서 실측한 close 경로). tokio time은 dioxus-desktop 기본
    // feature(tokio_runtime) 런타임 위에서 동작한다(spike 선례).
    let auto_desktop = desktop.clone();
    use_future(move || {
        let desktop = auto_desktop.clone();
        async move {
            tokio::time::sleep(TOAST_AUTO_DISMISS).await;
            // 창 id를 로그에 남겨 다중 토스트의 생성/소멸 로그를 대조한다
            // (D-II 흡수분 1). 폴백(OS 알림) 경로는 창이 없으므로 이 로그가
            // 나지 않는다.
            context::log(&format!(
                "TOAST_CLOSED id={:?} auto_dismiss",
                desktop.window.id()
            ));
            desktop.close();
            // 활성 창 감소 — close 경로는 auto_dismiss와 스누즈(D-4) 둘.
            // 폴백은 창을 만들지 않아 카운터에 없다.
            decrement_active_toasts();
        }
    });
    let title = crate::privacy::display_title(&props.payload.title);
    let fire_at = props.payload.fire_at.format("%m-%d %H:%M").to_string();
    let id = props.payload.id.clone();
    // 스누즈 버튼(D-4) — [`crate::context::ctx`] 경유 서비스 유스케이스만
    // 호출한다(§7 app 비즈니스는 서비스 경유, queue port 직접 호출 금지).
    // 스누즈 후 재발화 배선은 불필요 — queue의 fire_at이 until로 미뤄지므로
    // 기존 15초 폴링 fire_due가 다시 sink로 내보낸다(register_drain이 받음).
    // desktop은 자동 소멸 use_future가 소유하므로 스누즈 클로저용 clone.
    let snooze_desktop = desktop.clone();
    let on_snooze = move |_| {
        let until = chrono::Utc::now().fixed_offset()
            + chrono::Duration::minutes(SNOOZE_DURATION_MINUTES);
        match context::ctx()
            .service
            .snooze_notification(&id, until)
        {
            Ok(()) => {
                context::log(&format!("TOAST_SNOOZED id={id} until={until}"));
                // 스누즈도 close와 동일하게 활성 창 카운터를 감소한다
                // (D-III 캡 로직과 정합). close로 창이 닫히며 자동 소멸
                // use_future는 drop되므로 이중 감소는 없다.
                decrement_active_toasts();
                snooze_desktop.close();
            }
            Err(application::AppError::NotFound(msg)) => {
                // R5 이중 클릭·이미 발화(자가치유 15초) — 배너가 없는 창이므로
                // 조용히 무시하고 로그 1행만 남긴다.
                context::log(&format!("TOAST_SNOOZE_IGNORED id={id} {msg}"));
            }
            Err(e) => {
                context::log(&format!("TOAST_SNOOZE_ERR id={id} {e}"));
            }
        }
    };
    // 닫기(X) — 자동 소멸(20초)을 기다리지 않고 즉시 닫는다. 스누즈와 달리
    // queue를 건드리지 않고 창만 닫는다(발화 상태 유지). 활성 창 카운터를
    // 감소해 캡(MAX_CONCURRENT_TOASTS)이 새지 않게 한다.
    let close_desktop = desktop.clone();
    let on_close = move |_| {
        context::log(&format!("TOAST_CLOSED id={:?} user_close", close_desktop.window.id()));
        decrement_active_toasts();
        close_desktop.close();
    };
    rsx! {
        div { class: "toast",
            div {
                div { class: "toast-title", "{title}" }
                div { class: "toast-time", "{fire_at}" }
            }
            button { class: "toast-snooze", onclick: on_snooze, "다시 알림" }
            button { class: "toast-close", title: "닫기", onclick: on_close, "✕" }
        }
    }
}
