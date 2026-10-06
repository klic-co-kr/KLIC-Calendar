//! platform common abstraction (Phase 1 — D-3b OS 폴백 seam).
//!
//! 판정 기록: port trait은 §12.3 확정 후 도입 예정이라 지금은 자유함수
//! seam만 연다. Windows 조건부 컴파일 구조(cfg)가 본 crate의 seam 기본
//! 형태다 — platform-macos crate는 별도 crate로 미접촉.

#[cfg(windows)]
pub mod os_notification;

/// 공통 Overlay Port(§12.3) — Phase 6 P2. 타입·trait·순수 함수·플랫폼
/// 어댑터. 모듈 문서에 판정 기록(platform 소속 사유)이 있다.
pub mod overlay;

#[cfg(not(windows))]
/// 비-Windows 호스트 stub — seam 유지용. 실패는 Err 문자열로 반환하고
/// 로그는 호출자(sink)가 남긴다.
pub mod os_notification {
    pub fn show(_title: &str, _body: &str) -> Result<(), String> {
        Err("os_notification: 이 호스트(OS)에서는 OS 알림 폴백 미지원".to_string())
    }
}
