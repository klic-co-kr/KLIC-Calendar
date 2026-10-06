//! Overlay 상태머신 (PRD §26) — application service가 전이를 검증한다.
//!
//! ## 전이 표 (§26)
//!
//! ```text
//! Disabled ──enable widget──▶ Widget ──disable──▶ Disabled
//! Widget ──attach desktop──▶ DesktopLocked ──detach──▶ Widget
//!                              │ ▲
//!                          edit │ │ save
//!                              ▼ │
//!                          DesktopEditing
//! ```
//!
//! 규정 (§26 전이 규정 그대로):
//! - Widget → Disabled이 반드시 존재한다(끄는 유일한 경로가 앱 종료여서는
//!   안 된다).
//! - attach 실패는 **전이가 아니다** — DesktopLocked 미진입, Widget 유지.
//!   detach 실패가 DesktopEditing 도중이면 DesktopEditing 유지.
//! - 전이 표 밖 목표(예: Disabled → DesktopLocked)는 현재 상태를 유지한
//!   채 오류를 반환한다. UI 버튼 활성화도 같은 표에서 도출한다.
//! - 전이는 application service를 통해서만 수행된다.
//!
//! ## platform 타입 미의존 판정
//!
//! PRD §12.3은 `NativeWindow`·`DisplayId`·`PhysicalRect`를 platform crate
//! 소유로 규정한다. application은 §7 의존 규칙상 platform을 의존하지
//! 않으므로(뼈대 Cargo.toml 고정) placement 스냅샷을 **이 crate의
//! 중립 타입**([`OverlayPlacement`] — display 식별자는 문자열)으로
//! 정의하고, app이 platform 타입으로 번역해 `DesktopOverlay` port를
//! 호출한다. attach/detach의 실제 실행도 app 몫이다 — service는 전이
//! 검증·영속화만 하고 실패 시 app이 이전 모드로 재전이를 요청한다.

use domain::chrono::Duration;
use serde::{Deserialize, Serialize};

use crate::error::AppError;

/// overlay 모드 (PRD §26 구조 그대로).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OverlayMode {
    /// 오버레이 꺼짐.
    Disabled,
    /// 일반 위젯 창(frameless·interactive).
    Widget,
    /// 데스크톱 부착·잠금(click-through).
    DesktopLocked,
    /// 데스크톱 부착·편집 중(위치·크기 조정).
    DesktopEditing,
}

impl Default for OverlayMode {
    /// 기본은 꺼짐 — 저장 세션이 없는 첫 실행과 부팅 복원 실패의 안전값.
    fn default() -> Self {
        OverlayMode::Disabled
    }
}

impl OverlayMode {
    /// §26 전이 표에서 도달 가능한가.
    #[must_use]
    pub fn can_transition(self, target: OverlayMode) -> bool {
        matches!(
            (self, target),
            (OverlayMode::Disabled, OverlayMode::Widget)
                | (OverlayMode::Widget, OverlayMode::Disabled)
                | (OverlayMode::Widget, OverlayMode::DesktopLocked)
                | (OverlayMode::DesktopLocked, OverlayMode::Widget)
                | (OverlayMode::DesktopLocked, OverlayMode::DesktopEditing)
                | (OverlayMode::DesktopEditing, OverlayMode::DesktopLocked)
        )
    }

    /// 전이를 검증해 목표 모드를 반환한다. 표 밖 목표는
    /// [`AppError::UnsupportedOperation`]으로 거부한다(§26 — 현재 상태
    /// 유지는 호출자 몫: 반환값이 `Err`면 상태를 바꾸지 않는다).
    pub fn transition(self, target: OverlayMode) -> Result<OverlayMode, AppError> {
        if self.can_transition(target) {
            Ok(target)
        } else {
            Err(AppError::UnsupportedOperation)
        }
    }

    /// attach가 실패했을 때 복귀해야 할 모드 — §26 "attach 실패 시
    /// DesktopLocked로 진입하지 않고 Widget으로 복귀한다". 이미 Widget이면
    /// 유지다(전이 아님).
    #[must_use]
    pub fn attach_failure_fallback(self) -> Option<OverlayMode> {
        match self {
            OverlayMode::DesktopLocked | OverlayMode::DesktopEditing => Some(OverlayMode::Widget),
            _ => None,
        }
    }

    /// detach 실패 시 유지해야 하는지 — DesktopEditing은 편집 내용을 잃지
    /// 않게 유지한다(§26). 나머지는 전이 실패라 상태 개념상 변화가 없다.
    #[must_use]
    pub fn keeps_state_on_detach_failure(self) -> bool {
        matches!(self, OverlayMode::DesktopEditing)
    }
}

/// overlay 배치 스냅샷 — §13.4 `OverlayPlacement`의 application 중립
/// 표현(§12.3 판정: platform 타입은 app에서 번역). settings에 직렬화해
/// 영속화한다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayPlacement {
    /// 모니터 식별자 — platform `DisplayId`의 문자열 표현.
    pub display_id: String,
    /// 물리 좌표(모니터 원점 기준) — 논리 좌표만 저장하지 않는다(§13.4).
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// 스냅샷 시점의 scale factor — DPI 재계산의 기준(§13.4).
    pub scale_factor: f64,
    /// 창 투명도 0.0–1.0.
    pub opacity: f32,
}

impl OverlayPlacement {
    /// 배치 유효성 — 크기 양수·투명도 범위를 확인한다.
    pub fn validate(&self) -> Result<(), AppError> {
        if self.width <= 0.0 || self.height <= 0.0 {
            return Err(AppError::InvalidInput("배치 크기는 양수여야 한다".to_string()));
        }
        if !(0.0..=1.0).contains(&self.opacity) {
            return Err(AppError::InvalidInput("투명도는 0.0–1.0이어야 한다".to_string()));
        }
        if self.display_id.trim().is_empty() {
            return Err(AppError::InvalidInput("모니터 식별자가 비어 있다".to_string()));
        }
        Ok(())
    }
}

/// settings에 영속화하는 overlay 세션 키.
pub const OVERLAY_SETTINGS_KEY: &str = "overlay.session";

/// 저장된 overlay 세션 (settings 역직렬화 대상).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct OverlaySessionSnapshot {
    pub mode: OverlayMode,
    pub placement: Option<OverlayPlacement>,
}

/// 부팅 복원 판정 결과 — app이 platform port로 실행할 목표값.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayRestorePlan {
    /// 복원 목표 모드.
    pub mode: OverlayMode,
    /// 복원 배치(저장분).
    pub placement: Option<OverlayPlacement>,
    /// 저장 세션이 있었는지 — 없으면 UI에 "오버레이 꺼짐" 그대로다.
    pub restored_from_saved: bool,
}

/// 부팅 시 저장 세션으로부터 복원 계획을 계산한다 (§15 "앱 시작 시 복원").
///
/// 판정 규칙:
/// - 저장 모드가 [`OverlayMode::DesktopEditing`]이면 [`OverlayMode::
///   DesktopLocked`]로 clamp한다 — §26 전이 표에 Disabled/부팅 →
///   DesktopEditing 경로가 없고, 편집 세션을 걸쳐 복원하는 것은 편집
///   내용 소유자가 없는 상태다.
/// - 저장 없음·Disabled 저장 → Disabled.
pub fn restore_session(saved: Option<&OverlaySessionSnapshot>) -> OverlayRestorePlan {
    let Some(snapshot) = saved else {
        return OverlayRestorePlan {
            mode: OverlayMode::Disabled,
            placement: None,
            restored_from_saved: false,
        };
    };
    let mode = match snapshot.mode {
        OverlayMode::DesktopEditing => OverlayMode::DesktopLocked,
        other => other,
    };
    OverlayRestorePlan {
        mode,
        placement: snapshot.placement.clone(),
        restored_from_saved: true,
    }
}

/// §26 attach 실패 규약을 검증한다 — 전이 실패는 상태를 바꾸지 않는다는
/// 불변식의 헬퍼. `DesktopLocked`/`DesktopEditing`에서 attach 재시도가
/// 필요한 값은 없다(attach는 Widget 상태에서만 시도한다).
pub fn validate_attach_request(current: OverlayMode, target: OverlayMode) -> Result<(), AppError> {
    if current != OverlayMode::Widget {
        // attach는 Widget 상태에서만 시도한다.
        return Err(AppError::UnsupportedOperation);
    }
    if target != OverlayMode::DesktopLocked {
        return Err(AppError::InvalidInput("attach 목표는 DesktopLocked여야 한다".to_string()));
    }
    Ok(())
}

/// 배치 갱신의 최소 유효 기간 — 연속 `SetOverlayPlacement` 폭주 방지용
/// 하한(§10.4 디바운스 철학과 동일). v1은 저장 쓰기 억제에만 쓴다.
pub const PLACEMENT_WRITE_COOLDOWN: Duration = Duration::milliseconds(250);

#[cfg(test)]
mod tests {
    use super::*;

    use OverlayMode as M;

    #[test]
    fn 전이_표_허용_조합만_통과한다() {
        assert!(M::Disabled.can_transition(M::Widget));
        assert!(M::Widget.can_transition(M::Disabled));
        assert!(M::Widget.can_transition(M::DesktopLocked));
        assert!(M::DesktopLocked.can_transition(M::Widget));
        assert!(M::DesktopLocked.can_transition(M::DesktopEditing));
        assert!(M::DesktopEditing.can_transition(M::DesktopLocked));

        // §26 예시: Disabled → DesktopLocked(위젯 없이 데스크톱 직접 진입) 금지.
        assert!(!M::Disabled.can_transition(M::DesktopLocked));
        assert!(!M::Disabled.can_transition(M::DesktopEditing));
        assert!(!M::Widget.can_transition(M::DesktopEditing));
        // 자기 자신 전이도 표에 없다.
        assert!(!M::Widget.can_transition(M::Widget));
    }

    #[test]
    fn 거부는_오류를_반환하고_호출자가_상태를_유지한다() {
        assert_eq!(M::Disabled.transition(M::DesktopLocked), Err(AppError::UnsupportedOperation));
    }

    #[test]
    fn attach_실패_복귀는_widget이다() {
        assert_eq!(M::DesktopLocked.attach_failure_fallback(), Some(M::Widget));
        assert_eq!(M::Widget.attach_failure_fallback(), None, "Widget 유지는 전이가 아니다");
    }

    #[test]
    fn editing_중_detach_실패는_상태를_유지한다() {
        assert!(M::DesktopEditing.keeps_state_on_detach_failure());
        assert!(!M::DesktopLocked.keeps_state_on_detach_failure());
    }

    #[test]
    fn 복원은_editing을_locked로_clamp한다() {
        let plan = restore_session(Some(&OverlaySessionSnapshot {
            mode: M::DesktopEditing,
            placement: Some(OverlayPlacement {
                display_id: "\\\\.\\DISPLAY1".to_string(),
                x: 100.0,
                y: 200.0,
                width: 320.0,
                height: 240.0,
                scale_factor: 1.5,
                opacity: 0.9,
            }),
        }));
        assert_eq!(plan.mode, M::DesktopLocked);
        assert!(plan.restored_from_saved);
        assert!(plan.placement.is_some());
    }

    #[test]
    fn 저장_없는_복원은_disabled다() {
        let plan = restore_session(None);
        assert_eq!(plan.mode, M::Disabled);
        assert!(!plan.restored_from_saved);
    }

    #[test]
    fn placement는_크기와_투명도를_검증한다() {
        let good = OverlayPlacement {
            display_id: "d1".to_string(),
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 240.0,
            scale_factor: 1.0,
            opacity: 0.5,
        };
        assert_eq!(good.validate(), Ok(()));

        let mut bad = good.clone();
        bad.opacity = 1.5;
        assert!(bad.validate().is_err());

        let mut bad = good.clone();
        bad.width = 0.0;
        assert!(bad.validate().is_err());
    }
}
