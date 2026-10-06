//! platform-macos — macOS 창 제어 최소 어댑터(§17.2 v2 세트의 선행분).
//!
//! 위젯 오버레이 투명도(peekaboo 방식)용: NSWindow `alphaValue`는 tao에 API가
//! 없어 여기서만 Obj-C 메시지로 다룬다. 항상 위·클릭 통과는 tao 공용 API
//! (`set_always_on_top`·`set_ignore_cursor_events`)로 충분해 여기 두지 않는다.

use std::ffi::c_void;

/// 0.0~1.0 클램프(비유한 값은 1.0 — 창을 안 보이게 만드는 입력 방어).
pub fn clamp_alpha(alpha: f64) -> f64 {
    if alpha.is_finite() {
        alpha.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// NSWindow 전체 균일 알파 설정. `ns_window`는 tao `WindowExtMacOS::ns_window()`.
///
/// # Safety
/// `ns_window`는 살아 있는 NSWindow 포인터여야 하고 메인 스레드에서 호출해야 한다.
#[cfg(target_os = "macos")]
pub unsafe fn set_window_alpha(ns_window: *mut c_void, alpha: f64) {
    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};
    if ns_window.is_null() {
        return;
    }
    let w = ns_window as *mut Object;
    let a = clamp_alpha(alpha);
    let _: () = msg_send![w, setAlphaValue: a];
}

/// NSWindow alphaValue 되읽기(검증용).
///
/// # Safety
/// [`set_window_alpha`]와 같다.
#[cfg(target_os = "macos")]
pub unsafe fn window_alpha(ns_window: *mut c_void) -> f64 {
    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};
    if ns_window.is_null() {
        return 1.0;
    }
    msg_send![ns_window as *mut Object, alphaValue]
}

/// NSWindow를 모든 Space에 표시(+전체화면 앱 위 보조) — 위젯 항상 위 보강.
///
/// # Safety
/// [`set_window_alpha`]와 같다.
#[cfg(target_os = "macos")]
pub unsafe fn set_all_spaces(ns_window: *mut c_void, on: bool) {
    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};
    if ns_window.is_null() {
        return;
    }
    // NSWindowCollectionBehaviorCanJoinAllSpaces(1<<0) | FullScreenAuxiliary(1<<8)
    let behavior: u64 = if on { (1 << 0) | (1 << 8) } else { 0 };
    let _: () = msg_send![ns_window as *mut Object, setCollectionBehavior: behavior];
}

#[cfg(not(target_os = "macos"))]
/// # Safety
/// 비-macOS no-op.
pub unsafe fn set_window_alpha(_ns_window: *mut c_void, _alpha: f64) {}

#[cfg(not(target_os = "macos"))]
/// # Safety
/// 비-macOS no-op.
pub unsafe fn window_alpha(_ns_window: *mut c_void) -> f64 {
    1.0
}

#[cfg(not(target_os = "macos"))]
/// # Safety
/// 비-macOS no-op.
pub unsafe fn set_all_spaces(_ns_window: *mut c_void, _on: bool) {}

#[cfg(test)]
mod tests {
    use super::clamp_alpha;

    #[test]
    fn alpha_is_clamped() {
        assert_eq!(clamp_alpha(1.4), 1.0);
        assert_eq!(clamp_alpha(-0.2), 0.0);
        assert_eq!(clamp_alpha(0.35), 0.35);
        assert_eq!(clamp_alpha(f64::NAN), 1.0);
    }
}
