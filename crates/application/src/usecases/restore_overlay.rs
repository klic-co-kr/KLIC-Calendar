//! RestoreOverlay 유스케이스 (PRD §26 전이 검증, §15 "앱 시작 시 복원",
//! §24 usecases/restore_overlay.rs).
//!
//! service가 수행하는 것은 **전이 검증·영속화**뿐이다 — `configure_as_
//! desktop_layer`·`detach`·`set_interactive`의 실행은 platform port를
//! 호출해야 하고 그 port(`NativeWindow` 등)는 platform crate 소유라
//! application이 알 수 없다(§12.3, §7 의존 규칙). 그래서:
//!
//! - command 결과로 app이 실행할 목표값([`OverlayEffect`], `command`
//!   모듈)을 돌려주고,
//! - platform 실행이 실패하면 app이 attach 실패 규약(§26 — Widget 복귀,
//!   전이 아님)에 따라 재전이를 요청한다.
//!
//! 배치·모드의 영속화는 settings 경유다 — §10.3 `overlay_instances`
//! 테이블의 repository가 아직 storage에 없어(스키마만 존재) v1은
//! versioned settings 키([`crate::overlay::OVERLAY_SETTINGS_KEY`])로
//! 둔다. 판정 기록: overlay_instances repository는 storage 확장 과제.

use serde_json::json;

use crate::error::{AppError, AppResult};
use crate::overlay::{
    restore_session, OverlayMode, OverlayPlacement, OverlayRestorePlan,
    OverlaySessionSnapshot, OVERLAY_SETTINGS_KEY,
};
use crate::usecases::Usecases;

/// 저장 세션에서 복원 계획을 계산한다 — 상태는 바꾸지 않는다(순수 판정).
/// 실제 전이 적용은 service dispatch가 [`OverlayMode::transition`]으로
/// 검증 후 수행한다.
#[must_use]
pub fn plan_restore(saved: Option<&OverlaySessionSnapshot>) -> OverlayRestorePlan {
    restore_session(saved)
}

/// 저장 세션을 settings에서 읽는다 — 없으면 `None`(첫 실행).
pub fn load_saved_session(uc: &Usecases<'_>) -> AppResult<Option<OverlaySessionSnapshot>> {
    match uc.settings.get(OVERLAY_SETTINGS_KEY)? {
        None => Ok(None),
        Some(value) => serde_json::from_value(value)
            .map(Some)
            .map_err(|_| AppError::StorageFailure),
    }
}

/// 세션(모드+배치)을 settings에 영속화한다.
pub fn save_session(
    uc: &Usecases<'_>,
    mode: OverlayMode,
    placement: Option<&OverlayPlacement>,
) -> AppResult<()> {
    if let Some(p) = placement {
        p.validate()?;
    }
    let value = json!({
        "mode": mode,
        "placement": placement,
    });
    uc.settings.set(OVERLAY_SETTINGS_KEY, &value)?;
    Ok(())
}

/// 배치만 갱신한다 — `AppCommand::SetOverlayPlacement`의 영속 반쪽.
/// 검증 실패(크기·투명도·display id)는 [`AppError::InvalidInput`]이다.
pub fn save_placement(uc: &Usecases<'_>, placement: &OverlayPlacement) -> AppResult<()> {
    placement.validate()?;
    let Some(current) = load_saved_session(uc)? else {
        // 세션이 없는 상태의 배치 저장은 모드 없는 좌표다 — Widget 기본으로
        // 기록한다(§12.1: 배치는 위젯·데스크톱 모드의 공통 속성).
        return save_session(uc, OverlayMode::Widget, Some(placement));
    };
    save_session(uc, current.mode, Some(placement))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 저장_없는_복원은_disabled다() {
        let plan = plan_restore(None);
        assert_eq!(plan.mode, OverlayMode::Disabled);
        assert!(!plan.restored_from_saved);
    }

    #[test]
    fn editing_저장분은_locked로_clamp된다() {
        let plan = plan_restore(Some(&OverlaySessionSnapshot {
            mode: OverlayMode::DesktopEditing,
            placement: None,
        }));
        assert_eq!(plan.mode, OverlayMode::DesktopLocked);
    }
}
