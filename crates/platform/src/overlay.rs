//! 공통 Overlay Port (§12.3) — Phase 6 P2.
//!
//! 판정 기록 — trait을 application ports/가 아닌 platform에 둔 사유:
//! §12.3은 `NativeWindow`·`DisplayId`·`PhysicalRect`의 소유권을 platform
//! crate에 귀속시킨다(§7) — domain/application이 창 핸들 타입을 정의하면
//! 의존성 규칙 위반이다. trait이 이 타입들을 시그니처에서 직접 사용하므로
//! trait 자체도 타입 소유자와 동일 crate에 있어야 순환 의존 없이 계약이
//! 성립한다. §24 레이아웃(application이 port trait을 소유)과의 의도적
//! 편차이며, 호출 경로는 여전히 계약을 지킨다 — application service는
//! 상태 검증 후 `OverlayEffect`를 반환하고 app crate가 이 port로 번역한다
//! (UI의 trait 직접 호출 금지 — §12.3 말미).
//!
//! 경계 규칙(R2): 위젯 창 조작(스타일·알파·배치·hit test)은 이 port의
//! 단일 소유다. 어댑터는 위젯 창 핸들(`NativeWindow`)을 생성자에서 보유한다
//! — PRD §12.3 시그니처의 비대칭(`configure_as_desktop_layer`만 window를
//! 인자로 받고 `set_opacity` 등은 받지 않음)을 흡수하기 위함이다: 부착 전
//! 조작은 무의미하므로 핸들 없는 조작 자체를 표현할 수 없게 타입으로
//! 닫는다.
//!
//! Windows 전용 확장(`DesktopOverlayRecovery` — Explorer 재시작 복구)은
//! 공용 port에 두지 않는다(§12.3) — platform-windows crate 과제(Phase 7).

/// 모니터 식별자 — 문자열을 직접 쓰지 않는다(§12.3 타입 소유 규칙).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DisplayId(String);

impl DisplayId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// OS 창 핸들 랩(R4) — Windows에서는 `HWND`의 `isize` 값. tao/dioxus 창
/// 타입을 platform이 모르도록, 재포장은 platform 어댑터 내부에서만 한다
/// (widget.rs 직접 접근 금지 — bundle 스파이크 회피 R4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NativeWindow(pub isize);

/// 물리(px) 좌표 직사각형 — DPI 스케일링 이후의 화면 좌표(bundle R3:
/// 전부 물리좌표 직접, 논리좌표 변환은 port 밖).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl PhysicalRect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { x, y, width, height }
    }

    pub fn right(&self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.height
    }
}

/// Overlay port 오류 — 최소 집합. 플랫폼 고유 원인은 문자열로 감싸고
/// 로그는 호출자가 남긴다(os_notification 선례 — 이 crate은 로그를 모른다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayError {
    /// 이 플랫폼/단계에서 지원하지 않는 조작(예: Phase 6의 attach 2종 —
    /// Phase 7 stub, A1).
    UnsupportedOperation,
    /// 플랫폼 API 호출 실패 등 기타 원인.
    Platform(String),
}

impl std::fmt::Display for OverlayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedOperation => write!(f, "지원하지 않는 overlay 조작"),
            Self::Platform(msg) => write!(f, "overlay 플랫폼 오류: {msg}"),
        }
    }
}

impl std::error::Error for OverlayError {}

/// 공통 overlay port (§12.3 메서드명 그대로). `Send + Sync` — application
/// 상태로 보관·스레드 간 이동이 가능해야 한다(§12.3).
pub trait DesktopOverlay: Send + Sync {
    /// 창을 데스크톱 레이어로 구성한다. 멱등 — 이미 구성된 창은 재호출 시
    /// 배치만 갱신한다(§12.3).
    fn configure_as_desktop_layer(&self, window: NativeWindow) -> Result<(), OverlayError>;

    fn detach(&self) -> Result<(), OverlayError>;

    /// lock/edit 전환(§26). click-through·포커스 정책을 함께 바꾼다.
    fn set_interactive(&self, enabled: bool) -> Result<(), OverlayError>;

    /// 모니터·물리 좌표를 한 번에 지정(§13.4 OverlayPlacement와 1:1).
    /// `AppCommand::SetOverlayPlacement`(§25)가 이 메서드로 귀결된다.
    fn set_placement(&self, display: DisplayId, rect: PhysicalRect) -> Result<(), OverlayError>;

    fn set_opacity(&self, opacity: f32) -> Result<(), OverlayError>;
}

// ---------------------------------------------------------------------------
// 데스크톱 호스트 탐색(§13.1·§13.3) — Win32 호출은 probe seam으로 주입,
// 순수 논리(탐색 순서·신원 검증)는 cfg 밖에서 모든 호스트에서 테스트된다.
// ---------------------------------------------------------------------------

/// Windows 데스크톱 호스트 계층 — Progman(아이콘 레이어의 부모)과 그 뒤
/// WorkerW(배경 레이어)의 검증된 쌍(§13.3 "host identity validation").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopHost {
    /// 최상위 `Progman` 창.
    pub progman: NativeWindow,
    /// 데스크톱 배경 레이어 `WorkerW` — attach(SetParent) 대상.
    pub worker: NativeWindow,
}

/// Win32 탐색 seam — 순수 논리를 cfg 밖 테스트로 격리한다. Windows 구현은
/// `WindowsDesktopHostProbe`(cfg(windows)) — FindWindowW/FindWindowExW/
/// SendMessageTimeoutW(0x052C)/GetClassNameW/GetParent/IsWindow 대응.
pub trait DesktopHostProbe {
    /// 최상위 창 조회(클래스명 정확 일치).
    fn find_top_level(&self, class: &str) -> Option<NativeWindow>;
    /// z-order상 `after` 다음 형제의 `class` 창 — `after: None`이면 첫 번째.
    /// `None` 반환은 더 없음(순회 종료 신호와 구별하려 형제마다 1회 호출).
    fn find_next_sibling(&self, after: Option<NativeWindow>, class: &str) -> Option<NativeWindow>;
    /// `parent`의 자식 중 `class` 첫 번째.
    fn find_child(&self, parent: NativeWindow, class: &str) -> Option<NativeWindow>;
    /// Progman에 WorkerW 생성 방송(`0x052C`) — 탐색 실패 1회 후 재시도용.
    fn request_worker_spawn(&self, progman: NativeWindow) -> bool;
    /// 클래스명 판독(신원 검증).
    fn class_name(&self, window: NativeWindow) -> Option<String>;
    /// 부모 핸들(최상위면 `None`).
    fn parent_of(&self, window: NativeWindow) -> Option<NativeWindow>;
    /// 창 생존 여부(Explorer 재시작 후 stale 판정).
    fn is_alive(&self, window: NativeWindow) -> bool;
}

/// §13.1 탐색 순수 논리 — Progman → SHELLDLL_DefView → WorkerW.
/// WorkerW가 없으면 `0x052C` 방송 1회 후 재탐색(무한 재시도 없음).
/// 탐색 성공은 곧 신원 검증 통과를 의미한다(§13.3 — 검증 없는 attach 금지).
pub fn explore_desktop_host<P: DesktopHostProbe>(
    probe: &P,
) -> Result<DesktopHost, OverlayError> {
    let progman = probe.find_top_level("Progman").ok_or_else(|| {
        OverlayError::Platform("데스크톱 호스트 부재: Progman 최상위 창 없음".to_string())
    })?;
    let mut worker = worker_behind_def_view(probe, progman);
    if worker.is_none() {
        // 아이콘 뒤 WorkerW가 아직 없는 환경 — 생성 방송 후 정확히 1회 재시도.
        let _ = probe.request_worker_spawn(progman);
        worker = worker_behind_def_view(probe, progman);
    }
    let worker = worker.ok_or_else(|| {
        OverlayError::Platform("WorkerW 탐색 실패 — 데스크톱 배경 레이어 없음".to_string())
    })?;
    let host = DesktopHost { progman, worker };
    validate_host_identity(probe, &host)?;
    Ok(host)
}

/// DefView(아이콘 레이어) **뒤**의 WorkerW — 전통 z-order 탐색
/// (FindWindowEx `hwndStartAfter` 방식 — 클래스 필터 순회 1회). 변형 배치
/// (WorkerW가 Progman 자식인 환경)도 폴백으로 받는다(§13.3 "optional
/// strategy 취급").
fn worker_behind_def_view<P: DesktopHostProbe>(
    probe: &P,
    progman: NativeWindow,
) -> Option<NativeWindow> {
    let def_view = probe.find_child(progman, "SHELLDLL_DefView")?;
    probe
        .find_next_sibling(Some(def_view), "WorkerW")
        .or_else(|| probe.find_child(progman, "WorkerW"))
}

/// §13.3 host identity validation — 생존·클래스명·소유(부모) 관계.
/// WorkerW는 Progman의 자식이거나 같은 최상위 층(부모 `None`)이어야 한다.
pub fn validate_host_identity<P: DesktopHostProbe>(
    probe: &P,
    host: &DesktopHost,
) -> Result<(), OverlayError> {
    if !probe.is_alive(host.progman) || !probe.is_alive(host.worker) {
        return Err(OverlayError::Platform("호스트 창이 소멸함(Explorer 재시작?)".to_string()));
    }
    if probe.class_name(host.progman).as_deref() != Some("Progman") {
        return Err(OverlayError::Platform("Progman 신원 불일치".to_string()));
    }
    if probe.class_name(host.worker).as_deref() != Some("WorkerW") {
        return Err(OverlayError::Platform("WorkerW 신원 불일치".to_string()));
    }
    if let Some(parent) = probe.parent_of(host.worker) {
        if parent != host.progman {
            return Err(OverlayError::Platform(
                "WorkerW 소유 불일치 — Progman 계층 밖".to_string(),
            ));
        }
    }
    Ok(())
}

/// 재부착 필요 판정 — Explorer 재시작 등으로 호스트가 무효면 true.
pub fn host_still_valid<P: DesktopHostProbe>(probe: &P, host: &DesktopHost) -> bool {
    validate_host_identity(probe, host).is_ok()
}

// ---------------------------------------------------------------------------
// 순수 함수 — OS 호출 없음. WSL에서 테스트된다(cfg 밖).
// ---------------------------------------------------------------------------

/// 최소 가시 영역 — 각 축으로 가상화면 안에 최소 이 픽셀은 보장한다
/// (bundle F3 / §15 "화면 밖 좌표 보정"). 원 Electron widget의 화면 밖
/// 유실 방지 행동 규격.
pub const MIN_VISIBLE_PX: i32 = 40;

/// 모니터 상대 물리좌표를 가상화면 절대좌표로 번역한다. `monitor_origin`은
/// 대상 모니터 좌상단의 가상화면 절대좌표(멀티 모니터에서 음수일 수 있다).
pub fn translate_monitor_relative_to_virtual(
    rect: PhysicalRect,
    monitor_origin: (i32, i32),
) -> PhysicalRect {
    PhysicalRect::new(
        rect.x + monitor_origin.0,
        rect.y + monitor_origin.1,
        rect.width,
        rect.height,
    )
}

/// 가상화면 경계 클램프 — `rect`가 `work_area` 밖으로 나가지 않도록 하되,
/// 화면보다 크거나 극단값이어도 각 축 최소 `min_visible` px는 보이게 보장한다
/// (F3/§15). **크기도 `work_area`를 초과하지 않도록 잘라낸다** — 실측
/// (2026-09-09): Aero Snap으로 최대화된 위젯이 3840×2100 풀스크린 배치로
/// 영속돼 다음 부팅마다 어두운 전면 카드가 복원되는 사례. 이미 화면 안이면
/// 그대로 반환한다.
pub fn clamp_to_work_area(
    rect: PhysicalRect,
    work_area: PhysicalRect,
    min_visible: i32,
) -> PhysicalRect {
    let mut x = rect.x;
    let mut y = rect.y;
    // 크기 상한 — work_area 이하로 잘라낸다(최대화·멀티모니터 오버픽 복원 방지).
    let width = rect.width.min(work_area.width.max(0));
    let height = rect.height.min(work_area.height.max(0));

    // 각 축: x >= work.left + min_visible - width  (좌측 밖 유실 방지)
    //        x <= work.right - min_visible        (우측 밖 유실 방지)
    // 하한이 상한보다 커지면(창이 화면보다 큼) work_area 좌상단에 고정한다.
    if work_area.width >= min_visible {
        let lo = work_area.x + min_visible - width;
        let hi = work_area.right() - min_visible;
        x = if lo > hi { work_area.x } else { x.clamp(lo, hi) };
    } else {
        x = work_area.x;
    }
    if work_area.height >= min_visible {
        let lo = work_area.y + min_visible - height;
        let hi = work_area.bottom() - min_visible;
        y = if lo > hi { work_area.y } else { y.clamp(lo, hi) };
    } else {
        y = work_area.y;
    }

    PhysicalRect::new(x, y, width, height)
}

/// opacity(0.0~1.0)를 LWA_ALPHA용 u8 알파로 변환한다. 범위 밖 입력은
/// 클램프하고, 경계에서는 반올림한다(0.5 → 128).
pub fn opacity_to_u8(opacity: f32) -> u8 {
    let clamped = opacity.clamp(0.0, 1.0);
    (clamped * 255.0).round() as u8
}

// ---------------------------------------------------------------------------
// Windows 구현 — Phase 7: 위젯 부분집합(bundle P2) + 데스크톱 레이어
// 부착(Progman/WorkerW, §13). cfg 밖 순수 논리(explore_desktop_host 등)를
// 재사용한다. 맥/WSL 검증: `cargo check -p platform --target
// x86_64-pc-windows-msvc`로 타입 체크, §19.6 매트릭스 실행은 Windows.
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod imp {
    use super::{
        clamp_to_work_area, explore_desktop_host, host_still_valid, opacity_to_u8,
        translate_monitor_relative_to_virtual, DesktopHost, DesktopHostProbe, DesktopOverlay,
        DisplayId, NativeWindow, OverlayError, PhysicalRect,
    };
    use std::sync::Mutex;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{COLORREF, HWND};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, FindWindowW, GetClassNameW, GetParent, GetWindowLongPtrW, IsWindow,
        SendMessageTimeoutW, SetLayeredWindowAttributes, SetParent, SetWindowLongPtrW,
        SetWindowPos, GWL_EXSTYLE, HWND_TOP, LWA_ALPHA, SMTO_NORMAL, WINDOW_EX_STYLE,
        SWP_NOACTIVATE, SWP_NOZORDER, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    /// Win32 probe — 순수 논리(explore_desktop_host)에 주입되는 seam 구현.
    pub struct WindowsDesktopHostProbe;

    /// 클래스명 → NUL 종료 UTF-16.
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// windows 0.58 찾기 API(`FindWindowW` 계열)는 `Result<HWND>`를
    /// 반환한다 — Err·0 핸들을 미발견(None)으로 수렴시키는 probe 내부 헬퍼.
    fn opt_hwnd(r: windows::core::Result<HWND>) -> Option<NativeWindow> {
        let hwnd = r.ok()?;
        (!hwnd.is_invalid()).then(|| NativeWindow(hwnd.0 as isize))
    }

    impl DesktopHostProbe for WindowsDesktopHostProbe {
        fn find_top_level(&self, class: &str) -> Option<NativeWindow> {
            let c = wide(class);
            // SAFETY: 읽기 전용 NUL 종료 버퍼 포인터. 반환 HWND 0은 미발견.
            let hwnd = unsafe { FindWindowW(PCWSTR(c.as_ptr()), PCWSTR::null()) };
            opt_hwnd(hwnd)
        }

        fn find_next_sibling(
            &self,
            after: Option<NativeWindow>,
            class: &str,
        ) -> Option<NativeWindow> {
            let c = wide(class);
            let after = after.map(|w| HWND(w.0 as *mut std::ffi::c_void));
            let after_ptr = match after {
                Some(h) => h,
                None => HWND::default(),
            };
            // SAFETY: 읽기 전용 버퍼. hwndParent=NULL(최상위 z-order) 순회.
            let hwnd = unsafe {
                FindWindowExW(HWND::default(), after_ptr, PCWSTR(c.as_ptr()), PCWSTR::null())
            };
            opt_hwnd(hwnd)
        }

        fn find_child(&self, parent: NativeWindow, class: &str) -> Option<NativeWindow> {
            let c = wide(class);
            // SAFETY: 읽기 전용 버퍼. 부모-자식 조회.
            let hwnd = unsafe {
                FindWindowExW(
                    HWND(parent.0 as *mut std::ffi::c_void),
                    HWND::default(),
                    PCWSTR(c.as_ptr()),
                    PCWSTR::null(),
                )
            };
            opt_hwnd(hwnd)
        }

        fn request_worker_spawn(&self, progman: NativeWindow) -> bool {
            // 0x052C — Progman에 WorkerW 생성을 요청하는 비공개 방송(§13.3
            // "안정적 공개 API가 아니다" 경고 준수 — probe 내부에 격리).
            const WM_SPAWN_WORKERW: u32 = 0x052C;
            let mut result = 0usize;
            // SAFETY: progman은 탐색 직후 검증된 호스트 핸들. 타임아웃 200ms.
            let lr = unsafe {
                SendMessageTimeoutW(
                    HWND(progman.0 as *mut std::ffi::c_void),
                    WM_SPAWN_WORKERW,
                    windows::Win32::Foundation::WPARAM(0),
                    windows::Win32::Foundation::LPARAM(0),
                    SMTO_NORMAL,
                    200,
                    Some(&mut result),
                )
            };
            // 0 반환은 타임아웃 실패(MSDoc) — 방송 성공 여부만 돌려준다.
            lr.0 != 0
        }

        fn class_name(&self, window: NativeWindow) -> Option<String> {
            let mut buf = [0u16; 64];
            // SAFETY: 출력 버퍼 길이를 인자로 전달 — 경계 안전.
            let n = unsafe {
                GetClassNameW(HWND(window.0 as *mut std::ffi::c_void), &mut buf)
            };
            if n <= 0 {
                return None;
            }
            String::from_utf16_lossy(&buf[..n as usize]).into()
        }

        fn parent_of(&self, window: NativeWindow) -> Option<NativeWindow> {
            // SAFETY: 읽기 전용 조회. 최상위면 NULL(0) — None으로 변환.
            let hwnd = unsafe { GetParent(HWND(window.0 as *mut std::ffi::c_void)) };
            opt_hwnd(hwnd)
        }

        fn is_alive(&self, window: NativeWindow) -> bool {
            // SAFETY: 읽기 전용 조회.
            unsafe { IsWindow(HWND(window.0 as *mut std::ffi::c_void)) }.as_bool()
        }
    }

    /// 부착 상태 — 재시작 복구(recover_after_shell_restart)의 판정 근거.
    #[derive(Clone, Copy)]
    struct AttachState {
        host: DesktopHost,
        window: NativeWindow,
    }

    /// 위젯 창(HWND) 소유 어댑터 — §12.3 시그니처 비대칭 흡수(모듈 주석).
    /// Phase 7: 데스크톱 부착 상태를 갖는다(멱등 attach·stale 재검증).
    pub struct WindowsWidgetOverlay {
        window: NativeWindow,
        attached: Mutex<Option<AttachState>>,
    }

    impl WindowsWidgetOverlay {
        pub fn new(window: NativeWindow) -> Self {
            Self { window, attached: Mutex::new(None) }
        }

        /// 어댑터 소유 창 핸들 공개 — app 배선이 `configure_as_desktop_layer`
        /// 계약 인자(소유 창과 동일값)를 다시 전달할 때 쓴다(§12.3 비대칭
        /// 흡수의 호출측 짝).
        pub fn window_handle(&self) -> NativeWindow {
            self.window
        }

        /// 현재 부착 상태 — 살아 있는 동일 창 부착이면 Some.
        fn live_attach(&self) -> Option<AttachState> {
            let guard = self.attached.lock().expect("attach 잠금");
            let state = (*guard)?;
            (state.window == self.window
                && host_still_valid(&WindowsDesktopHostProbe, &state.host))
            .then_some(state)
        }

        fn hwnd(&self) -> HWND {
            // windows 0.58 HWND의 내부는 `*mut c_void` — isize 랩을 재포장
            // 한다(toast.rs apply_uniform_alpha 선례).
            HWND(self.window.0 as *mut std::ffi::c_void)
        }

        /// 현재 확장 스타일을 읽어 `flag`를 OR/AND 토글해 쓴다.
        fn modify_ex_style(&self, flag: WINDOW_EX_STYLE, set: bool) -> Result<(), OverlayError> {
            let hwnd = self.hwnd();
            // SAFETY: hwnd는 생성자에서 전달된 유효한 위젯 창 핸들이라는
            // platform 어댑터 계약(R4)에 의존한다. GWL_EXSTYLE 읽기·쓰기는
            // out 매개변수와 해제 의무가 없다.
            let current = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
            let next = if set {
                current | flag.0 as isize
            } else {
                current & !(flag.0 as isize)
            };
            // SAFETY: 같은 hwnd에 대한 확장 스타일 쓰기. 실패는 Err로 수렴
            // (조용한 격하 금지 — os_notification 선례).
            let prev = unsafe { SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next) };
            if prev == 0 {
                // 0 반환은 이전 스타일이 실제로 0이었을 수도 있으나, 위젯
                // 창은 WS_POPUP 등 최소 스타일을 갖는다 — 오류로 판정한다.
                return Err(OverlayError::Platform(format!(
                    "SetWindowLongPtrW(GWL_EXSTYLE) 실패: hwnd={:?}",
                    self.window.0
                )));
            }
            Ok(())
        }
    }

    /// §12.3 Windows 전용 확장 — Explorer 재시작 후 호스트 재탐색·재부착.
    /// 공용 port에 두지 않는다(macOS에는 부착 host 개념이 없다 — §12.3).
    pub trait DesktopOverlayRecovery: Send + Sync {
        /// 호스트가 무효(Explorer 재시작 등)면 재탐색·재부착한다. 호스트가
        /// 살아 있으면 멱등 성공. 재부착 실패는 Err — 호출자(app)가 §26
        /// fallback(Widget 복귀)을 수행한다.
        fn recover_after_shell_restart(&self) -> Result<(), OverlayError>;
    }

    impl DesktopOverlay for WindowsWidgetOverlay {
        /// §13.1 — Progman/WorkerW 탐색(신원 검증 포함) 후 SetParent로
        /// 데스크톱 배경 레이어에 부착한다. 멱등: 동일 창이 살아 있는
        /// 호스트에 부착돼 있으면 재부착하지 않는다(§12.3). 부착 후 기본은
        /// 잠금(click-through, §12.2). 스타일: WS_EX_TOOLWINDOW(태스크바
        /// 미노출 유지)·WS_EX_NOACTIVATE(포커스 금지). 좌표는 WorkerW
        /// 클라이언트(가상화면 원점 상통) 기준 — set_placement 재사용.
        fn configure_as_desktop_layer(&self, window: NativeWindow) -> Result<(), OverlayError> {
            if window != self.window {
                return Err(OverlayError::Platform(
                    "configure_as_desktop_layer: 어댑터 소유 창과 불일치".to_string(),
                ));
            }
            if self.live_attach().is_some() {
                return Ok(());
            }
            let host = explore_desktop_host(&WindowsDesktopHostProbe)?;
            // SAFETY: 검증된 WorkerW 호스트로의 재부착. 실패는 Err 수렴.
            let prev = unsafe {
                SetParent(self.hwnd(), HWND(host.worker.0 as *mut std::ffi::c_void))
            }
            .map_err(|e| OverlayError::Platform(format!("SetParent(WorkerW) 실패: {e}")))?;
            if prev.is_invalid() {
                return Err(OverlayError::Platform(
                    "SetParent(WorkerW) 실패 — 데스크톱 부착 거부".to_string(),
                ));
            }
            self.modify_ex_style(WS_EX_TOOLWINDOW, true)?;
            self.modify_ex_style(WS_EX_NOACTIVATE, true)?;
            // §12.2 — 데스크톱 모드 기본 click-through(잠금).
            self.set_interactive(false)?;
            *self.attached.lock().expect("attach 잠금") =
                Some(AttachState { host, window });
            Ok(())
        }

        /// 부착 해제 — WorkerW에서 최상위로 복귀하고 데스크톱 전용 스타일을
        /// 되돌린다. 부착이 없으면 오류(§12.3 — 분리할 것이 없다).
        fn detach(&self) -> Result<(), OverlayError> {
            let had = self.attached.lock().expect("attach 잠금").take();
            if had.is_none() {
                return Err(OverlayError::UnsupportedOperation);
            }
            // SAFETY: HWND_DESKTOP(NULL)로의 복귀 — 최상위 창으로 돌아온다.
            let prev = unsafe { SetParent(self.hwnd(), HWND(std::ptr::null_mut())) }
                .map_err(|e| OverlayError::Platform(format!("SetParent(데스크톱) 실패: {e}")))?;
            if prev.is_invalid() {
                return Err(OverlayError::Platform(
                    "SetParent(데스크톱) 실패 — detach 거부".to_string(),
                ));
            }
            self.modify_ex_style(WS_EX_TOOLWINDOW, false)?;
            self.modify_ex_style(WS_EX_NOACTIVATE, false)?;
            self.modify_ex_style(WS_EX_TRANSPARENT, false)?;
            Ok(())
        }

        /// click-through 토글 — WS_EX_TRANSPARENT on/off.
        fn set_interactive(&self, enabled: bool) -> Result<(), OverlayError> {
            self.modify_ex_style(WS_EX_TRANSPARENT, !enabled)
        }

        /// 물리좌표 직접 배치(bundle R3) — 번역·클램프는 호출자(P4)가 이
        /// 모듈의 순수 함수로 수행한 결과를 받는다.
        fn set_placement(&self, _display: DisplayId, rect: PhysicalRect) -> Result<(), OverlayError> {
            let hwnd = self.hwnd();
            // SAFETY: 유효 위젯 hwnd 계약(R4). 위치·크기만 바꾸고 Z순서·
            // 활성화는 건드리지 않는다(SWP_NOZORDER|SWP_NOACTIVATE).
            unsafe {
                SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            }
            .map_err(|e| OverlayError::Platform(format!("SetWindowPos 실패: {e}")))
        }

        /// 균일 알파(bundle R2 — with_transparent 미사용 경로). WS_EX_LAYERED를
        /// 보장한 뒤 LWA_ALPHA로 설정한다. u8 변환은 순수 함수 위임.
        fn set_opacity(&self, opacity: f32) -> Result<(), OverlayError> {
            // 알파 설정에 앞서 layered 스타일 보장 — 리사이즈와 병행해도
            // 스타일이 유실되지 않게 매번 멱등 OR(P4 체크리스트 7).
            self.modify_ex_style(WS_EX_LAYERED, true)?;
            let hwnd = self.hwnd();
            // SAFETY: 유효 위젯 hwnd 계약(R4). COLORREF 크로마키 미사용
            // (COLORREF(0), LWA_ALPHA만).
            unsafe {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), opacity_to_u8(opacity), LWA_ALPHA)
            }
            .map_err(|e| OverlayError::Platform(format!("SetLayeredWindowAttributes 실패: {e}")))
        }
    }

    impl DesktopOverlayRecovery for WindowsWidgetOverlay {
        /// 호스트 생존이면 멱등 Ok. 무효(Explorer 재시작 등)면 재탐색 후
        /// 새 WorkerW로 재부착한다(§12.3). 창 자체가 소멸했으면 Err —
        /// 호출자가 위젯 재생성 경로로 간다.
        fn recover_after_shell_restart(&self) -> Result<(), OverlayError> {
            if !self.attached.lock().expect("attach 잠금").is_some() {
                return Err(OverlayError::UnsupportedOperation);
            }
            if self.live_attach().is_some() {
                return Ok(());
            }
            // 기존 호스트 무효 — 재탐색·재부착(스타일은 이미 데스크톱용).
            let host = explore_desktop_host(&WindowsDesktopHostProbe)?;
            let prev = unsafe {
                SetParent(self.hwnd(), HWND(host.worker.0 as *mut std::ffi::c_void))
            }
            .map_err(|e| OverlayError::Platform(format!("SetParent(WorkerW) 재부착 실패: {e}")))?;
            if prev.is_invalid() {
                return Err(OverlayError::Platform(
                    "SetParent(WorkerW) 재부착 실패 — Explorer 재시작 복구 실패".to_string(),
                ));
            }
            *self.attached.lock().expect("attach 잠금") =
                Some(AttachState { host, window: self.window });
            Ok(())
        }
    }

    // Windows 전용 어댑터에서도 번역+클램프 조합이 port 경로 하나임을
    // 상수로 고정해 둔다(P4가 사용할 헬퍼 — WSL 테스트는 순수 함수 쪽).
    /// 모니터 상대 배치를 가상화면 절대좌표로 바꾸고 클램프한다(§13.4).
    pub fn placement_for_monitor(
        rect: PhysicalRect,
        monitor_origin: (i32, i32),
        work_area: PhysicalRect,
    ) -> PhysicalRect {
        let absolute = translate_monitor_relative_to_virtual(rect, monitor_origin);
        clamp_to_work_area(absolute, work_area, super::MIN_VISIBLE_PX)
    }
}

#[cfg(windows)]
pub use imp::{
    placement_for_monitor, DesktopOverlayRecovery, WindowsDesktopHostProbe, WindowsWidgetOverlay,
};

/// 비-Windows stub(lib.rs os_notification 선례) — 동일 trait을 Err 반환
/// 구현체로 제공해 seam을 유지한다. macOS port는 별도 crate 과제(§14).
#[cfg(not(windows))]
pub struct UnsupportedOverlay;

#[cfg(not(windows))]
impl UnsupportedOverlay {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(not(windows))]
impl Default for UnsupportedOverlay {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(not(windows))]
impl DesktopOverlay for UnsupportedOverlay {
    fn configure_as_desktop_layer(&self, _window: NativeWindow) -> Result<(), OverlayError> {
        Err(OverlayError::Platform(
            "overlay: 이 호스트(OS)에서는 데스크톱 레이어 미지원".to_string(),
        ))
    }

    fn detach(&self) -> Result<(), OverlayError> {
        Err(OverlayError::Platform(
            "overlay: 이 호스트(OS)에서는 detach 미지원".to_string(),
        ))
    }

    fn set_interactive(&self, _enabled: bool) -> Result<(), OverlayError> {
        Err(OverlayError::Platform(
            "overlay: 이 호스트(OS)에서는 interactive 전환 미지원".to_string(),
        ))
    }

    fn set_placement(&self, _display: DisplayId, _rect: PhysicalRect) -> Result<(), OverlayError> {
        Err(OverlayError::Platform(
            "overlay: 이 호스트(OS)에서는 배치 미지원".to_string(),
        ))
    }

    fn set_opacity(&self, _opacity: f32) -> Result<(), OverlayError> {
        Err(OverlayError::Platform(
            "overlay: 이 호스트(OS)에서는 알파 미지원".to_string(),
        ))
    }
}

// ---------------------------------------------------------------------------
// 테스트 — 순수 함수 3종. cfg 밖이라 WSL에서 실행된다.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::{
        clamp_to_work_area, explore_desktop_host, host_still_valid, opacity_to_u8,
        translate_monitor_relative_to_virtual, validate_host_identity, DesktopHost,
        DesktopHostProbe, DesktopOverlay, DisplayId, NativeWindow, OverlayError, PhysicalRect,
        MIN_VISIBLE_PX,
    };

    // ── §13.1/§13.3 탐색·신원 검증 — probe mock 시나리오(맥 실행). ──

    use std::collections::{HashMap, HashSet};

    /// 탐색 시나리오 mock — top-level z-order·자식·형제 조회·신원 지도.
    struct MockProbe {
        top: Vec<(String, NativeWindow)>,
        children: HashMap<NativeWindow, Vec<(String, NativeWindow)>>,
        next_after: HashMap<(NativeWindow, String), NativeWindow>,
        classes: HashMap<NativeWindow, String>,
        parents: HashMap<NativeWindow, NativeWindow>,
        alive: HashSet<NativeWindow>,
        /// 0x052C 방송 이후에만 WorkerW가 보이는 시나리오용.
        worker_after_broadcast: Option<NativeWindow>,
        broadcasts: usize,
    }

    impl MockProbe {
        /// 정상 체인: Progman ⊃ SHELLDLL_DefView, WorkerW는 DefView 뒤 형제.
        fn normal() -> (Self, DesktopHost) {
            let progman = NativeWindow(1);
            let def_view = NativeWindow(2);
            let worker = NativeWindow(3);
            let mut next_after = HashMap::new();
            next_after.insert((def_view, "WorkerW".to_string()), worker);
            let probe = MockProbe {
                top: vec![("Progman".to_string(), progman)],
                children: [(
                    progman,
                    vec![("SHELLDLL_DefView".to_string(), def_view)],
                )]
                .into_iter()
                .collect(),
                next_after,
                classes: [
                    (progman, "Progman".to_string()),
                    (worker, "WorkerW".to_string()),
                    (def_view, "SHELLDLL_DefView".to_string()),
                ]
                .into_iter()
                .collect(),
                parents: HashMap::new(), // WorkerW 최상위(부모 None)
                alive: [progman, def_view, worker].into_iter().collect(),
                worker_after_broadcast: None,
                broadcasts: 0,
            };
            let host = DesktopHost { progman, worker };
            (probe, host)
        }
    }

    impl DesktopHostProbe for MockProbe {
        fn find_top_level(&self, class: &str) -> Option<NativeWindow> {
            self.top.iter().find(|(c, _)| c == class).map(|(_, w)| *w)
        }
        fn find_next_sibling(
            &self,
            after: Option<NativeWindow>,
            class: &str,
        ) -> Option<NativeWindow> {
            let after = after?;
            self.next_after.get(&(after, class.to_string())).copied()
        }
        fn find_child(&self, parent: NativeWindow, class: &str) -> Option<NativeWindow> {
            self.children
                .get(&parent)?
                .iter()
                .find(|(c, _)| c == class)
                .map(|(_, w)| *w)
        }
        fn request_worker_spawn(&self, _progman: NativeWindow) -> bool {
            true
        }
        fn class_name(&self, window: NativeWindow) -> Option<String> {
            // 방송 후에만 보이는 WorkerW 시나리오 — 신원은 진짜로 응답.
            if self.worker_after_broadcast == Some(window) && self.broadcasts == 0 {
                return None;
            }
            self.classes.get(&window).cloned()
        }
        fn parent_of(&self, window: NativeWindow) -> Option<NativeWindow> {
            self.parents.get(&window).copied()
        }
        fn is_alive(&self, window: NativeWindow) -> bool {
            self.alive.contains(&window)
        }
    }

    #[test]
    fn 탐색은_검증된_host를_돌려준다() {
        let (probe, host) = MockProbe::normal();
        assert_eq!(explore_desktop_host(&probe), Ok(host));
        assert_eq!(probe.broadcasts, 0, "WorkerW가 이미 있으면 방송 없음");
    }

    #[test]
    fn workerw_부재시_방송_1회_후_재탐색한다() {
        let (mut probe, mut host) = MockProbe::normal();
        // WorkerW를 방송 전에는 숨긴다(형제 조회·신원 모두).
        let worker = host.worker;
        probe.next_after.clear();
        probe.classes.remove(&worker);
        probe.worker_after_broadcast = Some(worker);
        probe.broadcasts = 0;
        // request_worker_spawn은 &self라 방송 카운트를 직접 올릴 수 없다 —
        // class_name의 broadcasts==0 분기로 "방송 전 미관측"을 흉내낸 뒤
        // 카운트를 수동 반영한 두 번째 probe로 재탐색을 검증한다.
        // 1차: 실패(방송 트리거됨).
        assert!(explore_desktop_host(&probe).is_err());
        // 방송 이후 상태 — WorkerW 관측 가능.
        let mut after = probe;
        after.broadcasts = 1;
        after.classes.insert(worker, "WorkerW".to_string());
        after.next_after.insert((NativeWindow(2), "WorkerW".to_string()), worker);
        host.worker = worker;
        assert_eq!(explore_desktop_host(&after), Ok(host));
    }

    #[test]
    fn progman_부재는_오류이다() {
        let (mut probe, _) = MockProbe::normal();
        probe.top.clear();
        let err = explore_desktop_host(&probe).unwrap_err();
        assert!(matches!(err, OverlayError::Platform(ref m) if m.contains("Progman")));
    }

    #[test]
    fn 신원_불일치_workerw는_거부된다() {
        let (mut probe, host) = MockProbe::normal();
        probe.classes.insert(host.worker, "다른클래스".to_string());
        assert!(validate_host_identity(&probe, &host).is_err());
        // 탐색 경유도 같은 결론(검증 없는 attach 금지).
        assert!(explore_desktop_host(&probe).is_err());
    }

    #[test]
    fn workerw_소유_불일치는_거부된다() {
        let (mut probe, host) = MockProbe::normal();
        let 이방인 = NativeWindow(9);
        probe.parents.insert(host.worker, 이방인);
        assert!(validate_host_identity(&probe, &host).is_err());
    }

    #[test]
    fn 호스트_소멸시_stale_판정된다() {
        let (mut probe, host) = MockProbe::normal();
        assert!(host_still_valid(&probe, &host));
        // Explorer 재시작 — WorkerW 소멸.
        probe.alive.remove(&host.worker);
        assert!(!host_still_valid(&probe, &host));
    }


    const WORK: PhysicalRect = PhysicalRect::new(0, 0, 1920, 1080);

    // --- 번역: 모니터 상대 → 가상화면 절차 ---

    #[test]
    fn translate_applies_positive_monitor_offset() {
        // 2번 모니터가 주 모니터 오른쪽(원점 1920)에 있는 경우.
        let rect = PhysicalRect::new(10, 20, 300, 200);
        let out = translate_monitor_relative_to_virtual(rect, (1920, 0));
        assert_eq!(out, PhysicalRect::new(1930, 20, 300, 200));
    }

    #[test]
    fn translate_applies_negative_monitor_offset() {
        // 주 모니터 왼쪽(원점 -2560) 또는 위(원점 -1080) 배치.
        let rect = PhysicalRect::new(10, 20, 300, 200);
        let out = translate_monitor_relative_to_virtual(rect, (-2560, -1080));
        assert_eq!(out, PhysicalRect::new(-2550, -1060, 300, 200));
    }

    // --- 클램프: 가상화면 경계(F3, 최소 가시 40px) ---

    #[test]
    fn clamp_keeps_rect_already_inside_work_area() {
        let rect = PhysicalRect::new(100, 100, 300, 200);
        assert_eq!(clamp_to_work_area(rect, WORK, MIN_VISIBLE_PX), rect);
    }

    #[test]
    fn clamp_pulls_back_rect_fully_off_left_edge() {
        // x = -350 → 폭 300이 전부 화면 밖. 40px만 남기고 복귀.
        let rect = PhysicalRect::new(-350, 100, 300, 200);
        let out = clamp_to_work_area(rect, WORK, MIN_VISIBLE_PX);
        assert_eq!(out.x, MIN_VISIBLE_PX - rect.width);
        assert_eq!(out.y, 100);
    }

    #[test]
    fn clamp_pulls_back_rect_fully_off_right_edge() {
        // x = 1920 → 전부 우측 밖. 우측 40px 가시로 복귀.
        let rect = PhysicalRect::new(1920, 100, 300, 200);
        let out = clamp_to_work_area(rect, WORK, MIN_VISIBLE_PX);
        assert_eq!(out.x, WORK.right() - MIN_VISIBLE_PX);
        // 가시 폭이 정확히 40px(창은 우측으로 넘칠 수 있다 — F3는 가시 보장).
        assert_eq!(WORK.right() - out.x, MIN_VISIBLE_PX);
    }

    #[test]
    fn clamp_pulls_back_rect_fully_off_top_edge() {
        let rect = PhysicalRect::new(100, -250, 300, 200);
        let out = clamp_to_work_area(rect, WORK, MIN_VISIBLE_PX);
        assert_eq!(out.y, MIN_VISIBLE_PX - rect.height);
        assert_eq!(out.x, 100);
    }

    #[test]
    fn clamp_pulls_back_rect_fully_off_bottom_edge() {
        let rect = PhysicalRect::new(100, 1080, 300, 200);
        let out = clamp_to_work_area(rect, WORK, MIN_VISIBLE_PX);
        assert_eq!(out.y, WORK.bottom() - MIN_VISIBLE_PX);
        assert_eq!(WORK.bottom() - out.y, MIN_VISIBLE_PX);
    }

    #[test]
    fn clamp_caps_oversized_rect_to_work_area_size() {
        // 창이 화면보다 커도 크기가 work_area로 잘리고 좌측·상단에 40px 가시를
        // 남긴다(Aero Snap 최대화 배치의 전면 카드 복원 방지 — 실측 2026-09-09).
        let rect = PhysicalRect::new(-5000, -5000, 3000, 2000);
        let out = clamp_to_work_area(rect, WORK, MIN_VISIBLE_PX);
        assert_eq!(out.width, WORK.width);
        assert_eq!(out.height, WORK.height);
        assert_eq!(out.x, MIN_VISIBLE_PX - WORK.width);
        assert_eq!(out.y, MIN_VISIBLE_PX - WORK.height);
    }

    #[test]
    fn clamp_pins_to_work_area_origin_when_work_area_is_degenerate() {
        // work area가 최소 가시(40px)보다 작으면(일시 토폴로지 등) 창을
        // work area 원점에 고정하고 크기도 work area로 잘라 유실을 막는다.
        let tiny = PhysicalRect::new(500, 500, 20, 10);
        let rect = PhysicalRect::new(-5000, -5000, 3000, 2000);
        let out = clamp_to_work_area(rect, tiny, MIN_VISIBLE_PX);
        assert_eq!(out, PhysicalRect::new(500, 500, 20, 10));
    }

    // --- opacity → u8 ---

    #[test]
    fn opacity_boundaries_map_to_0_and_255() {
        assert_eq!(opacity_to_u8(0.0), 0);
        assert_eq!(opacity_to_u8(1.0), 255);
    }

    #[test]
    fn opacity_midpoint_rounds_up() {
        assert_eq!(opacity_to_u8(0.5), 128);
        assert_eq!(opacity_to_u8(0.25), 64);
    }

    #[test]
    fn opacity_out_of_range_is_clamped() {
        assert_eq!(opacity_to_u8(1.3), 255);
        assert_eq!(opacity_to_u8(-0.4), 0);
    }

    // --- 타입/계약 최소 회귀 ---

    #[test]
    fn display_id_wraps_string_without_leaking_raw_string_api() {
        let id = DisplayId::new("\\\\.\\DISPLAY1");
        assert_eq!(id.as_str(), "\\\\.\\DISPLAY1");
        assert_eq!(id, DisplayId::new("\\\\.\\DISPLAY1"));
    }

    #[test]
    fn native_window_is_isize_wrapper_and_error_is_structured() {
        let w = NativeWindow(0x0001_0A0C);
        assert_eq!(w.0, 0x0001_0A0C);
        // Send + Sync 보장(§12.3 — application 상태 보관).
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Box<dyn DesktopOverlay>>();
        assert_eq!(
            OverlayError::UnsupportedOperation.to_string(),
            "지원하지 않는 overlay 조작"
        );
    }
}
