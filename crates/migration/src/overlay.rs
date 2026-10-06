//! widgets.json instances → OverlayPlacement·모드 매핑(Phase 8 3차).
//!
//! 포맷 근거(ref/src/widgets.js 실측):
//! - 인스턴스 = `{id, locked: bool, bounds: {x,y,w,h}|null, theme, accent,
//!   kind, opacity: 0.1..1, bgA}` — createWidgetWindow:55-84.
//! - `locked` = 배경화면 모드(§26 DesktopLocked 상응) — 마우스 통과.
//! - 신규 `OverlayPlacement`(§13.4)는 모니터 상대 물리좌표 + scale_factor.
//!   레거시 bounds는 **가상화면 절대 논리좌표**(Electron DIP)다 — 변환에
//!   모니터 원점·scale이 필요해 이 모듈은 원료(`RawOverlayInstance`)만
//!   돌리고 실제 OverlayPlacement 조립은 app(Windows — 모니터 열거 가능
//!   계층)이 한다. 판정 기록: 스케일 1.0 가정 변환을 storage에 박으면
//!   DPI 재계산 근거(§13.4)가 거짓이 된다.

use serde::Deserialize;

use crate::legacy::{files_named, LegacyInventory};

/// widgets.json instance 원료(필요 최소 — theme/accent/kind는 이관 무시,
/// 신규 설정 체계가 소유).
#[derive(Debug, Clone, Deserialize)]
pub struct RawOverlayInstance {
    pub id: String,
    #[serde(default)]
    pub locked: bool,
    /// 전체 창 투명도(0.1..1 클램프 원본 관측) — None = 1.
    #[serde(default)]
    pub opacity: Option<f64>,
    /// 가상화면 절대 좌표(Electron DIP) — 없으면 신규 기본 배치.
    #[serde(default)]
    pub bounds: Option<RawBounds>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct RawBounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// widgets.json(electron-store `{instances:[...]}`).
#[derive(Debug, Default, Deserialize)]
pub struct WidgetsData {
    #[serde(default)]
    pub instances: Vec<RawOverlayInstance>,
}

/// widgets 인스턴스 수집 — 첫 내용 있는 파일 정본(2루트 복사본 방지).
pub fn collect_overlay_instances(inv: &LegacyInventory) -> Vec<RawOverlayInstance> {
    for f in files_named(inv, "widgets.json") {
        if let Ok(w) = serde_json::from_str::<WidgetsData>(&f.content) {
            if !w.instances.is_empty() {
                return w.instances;
            }
        }
    }
    Vec::new()
}

/// 모드 매핑(§26): locked → DesktopLocked 상당, 아니면 Widget.
/// 이관 실행(app)은 이 판정으로 SetOverlayMode 목표를 정한다.
pub fn overlay_mode_for(inst: &RawOverlayInstance) -> &'static str {
    if inst.locked {
        "DesktopLocked"
    } else {
        "Widget"
    }
}
