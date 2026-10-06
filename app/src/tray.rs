//! Tray (PRD §32.2) — 아이콘 + 기본 메뉴(표시/종료)와 전역 이벤트 훅.
//!
//! 버전 판정 기록: app Cargo.toml에 고정된 직접 의존 `tray-icon 0.19`·
//! `muda 0.15`는 dioxus-desktop 0.6.3이 재수출하는 `tray-icon 0.19.3`·
//! **`muda 0.11.5`**와 타입이 불일치한다(muda가 상이 — Menu를 직접
//! 의존에서 만들면 재수출 init에 전달 불가). §32.2 "재수출 버전을 그대로
//! 쓴다"에 따라 **전부 `dioxus_desktop::trayicon` 재수출 타입으로만**
//! 쓴다. 직접 의존 2종은 이 파일에서 사용처가 없다(고정 지시 존중으로
//! manifest 유지 — 제거는 상위 판정 사항).
//!
//! 스파이크 선례: `spike/dioxus-risk-spike` ITEM5 — `init_tray_icon` +
//! `use_tray_menu_event_handler` 전역 채널 패턴을 그대로 재사용한다.
//!
//! 플랫폼 분리 메모: §32.2는 이 브리징 adapter의 최종 위치를 platform
//! crate로 정한다. Phase 4 shell에서는 dioxus 훅 API가 app 계층에 있어
//! 여기 두고, Phase 6/7 overlay·플랫폼 분리 때 이동한다(판정 기록).

use std::cell::RefCell;

use dioxus::desktop::trayicon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use dioxus::desktop::trayicon::{self, Icon, TrayIconEvent};
use dioxus::desktop::{use_tray_icon_event_handler, use_tray_menu_event_handler, DesktopContext};
use dioxus::prelude::use_hook;

use crate::context;
use application::{AppCommand, CommandEffect};

thread_local! {
    /// 생활 요약 줄 메뉴 항목(v15) — muda MenuItem은 `Rc`라 UI(메인)
    /// 스레드 소유로 보관한다. 생성(init_icon)·갱신(refresh_summary)이
    /// 모두 메인 스레드다(dioxus 이벤트 핸들러·렌더 훅).
    static TRAY_LIFE: RefCell<Option<MenuItem>> = const { RefCell::new(None) };
}

/// 트레이 생활 요약 줄 갱신(v15) — `LoadLife` 재조회 후 순수 함수
/// `viewmodel::tray_summary`로 문장을 만들어 메뉴 항목 제목에 쓴다.
/// 호출 시점: 트레이 조립 직후 1회 + 생활 쓰기 성공 효과(views.rs)마다.
/// 항목이 없으면(맥 게이트·조립 전) 조용히 무시된다.
pub fn refresh_summary() {
    TRAY_LIFE.with(|slot| {
        let Some(item) = slot.borrow().clone() else { return };
        let tz = context::ctx().view_tz.clone();
        let today = crate::viewmodel::today(&tz);
        let text = match context::ctx().service.dispatch(AppCommand::LoadLife) {
            Ok(CommandEffect::Life(life)) => crate::viewmodel::tray_summary(&life, today),
            _ => "생활".to_string(),
        };
        let _ = item.set_text(&text);
    });
}

/// 메뉴 이벤트의 실행 지시 — §32.2 "전역 채널을 AppCommand로 브리징하는
/// adapter"의 얇은 층. 표시·종료는 창/프로세스 제어라 AppCommand 밖이고,
/// [`TrayAction::Command`]는 이후 메뉴 확장(동기화 등)을 위한 seam이다.
/// AppCommand가 큰 값형이라(Boxed) variant 크기 차이를 막는다.
pub enum TrayAction {
    Show,
    Quit,
    Command(Box<AppCommand>),
}

/// 메뉴 id → 지시 매핑.
pub fn map_menu_id(id: &str) -> Option<TrayAction> {
    match id {
        "tray-show" => Some(TrayAction::Show),
        // §25 command 경유 bridge — provider가 없는 Phase 4에서 SyncAll은
        // 공결과(계정 0)로 끝난다. provider 연결 시 동일 경로가 실동작한다.
        "tray-sync" => Some(TrayAction::Command(Box::new(AppCommand::SyncAll))),
        "tray-quit" => Some(TrayAction::Quit),
        _ => None,
    }
}

/// 32×32 단색 원 RGBA — 파일 의존 없는 아이콘(spike `icon_rgba` 선례).
/// 브랜드 초록(#5AB98B — 도메인 기본 캘린더색 패리티).
fn icon_rgba() -> Vec<u8> {
    let mut v = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32u8 {
        for x in 0..32u8 {
            let dx = f32::from(x) - 15.5;
            let dy = f32::from(y) - 15.5;
            if dx * dx + dy * dy <= 15.5 * 15.5 {
                v.extend_from_slice(&[0x5A, 0xB9, 0x8B, 0xFF]);
            } else {
                v.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    v
}

/// 트레이 아이콘·메뉴 생성 — component 최초 렌더에서 1회.
///
/// `init_tray_icon`은 TrayIcon을 dioxus context에 보관하고 값을 반환한다
/// (dioxus-desktop trayicon.rs — `provide_context(builder.build())`).
/// 반환값을 `forget`해 Drop(트레이 아이콘 제거)을 막는다 — 프로세스
/// 수명 단일 트레이 계약.
pub fn init_icon() {
    use_hook(|| {
        let menu = Menu::new();
        // 생활 요약 줄(v15) — disabled 항목이라 선택해도 무동작(map_menu_id도
        // None). 제목 텍스트를 refresh_summary가 갱신한다.
        let life_item = MenuItem::with_id("tray-life", "생활", false, None);
        let _ = menu.append_items(&[
            &life_item,
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("tray-show", "캘린더 표시", true, None),
            &MenuItem::with_id("tray-sync", "지금 동기화", true, None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("tray-quit", "종료", true, None),
        ]);
        let icon = Icon::from_rgba(icon_rgba(), 32, 32).ok();
        let tray = trayicon::init_tray_icon(menu, icon);
        std::mem::forget(tray);
        TRAY_LIFE.with(|slot| *slot.borrow_mut() = Some(life_item));
        refresh_summary();
        context::log("TRAY_CREATED icon=32x32 menu=[life,show,sync,quit]");
    });
}

/// 메뉴 이벤트 훅 — 전역 채널 수신을 component에 등록한다.
pub fn menu_hook(desktop: DesktopContext) {
    use_tray_menu_event_handler(move |event: &MenuEvent| {
        let id = event.id().0.clone();
        context::log(&format!("TRAY_MENU_EVENT id={id}"));
        match map_menu_id(&id) {
            Some(TrayAction::Show) => {
                // 최소화된 창은 set_focus만으로는 복원되지 않는다(Windows) —
                // 최소화 해제 후 포커스(사용자 실측: 작업표시줄로 내린 뒤
                // 트레이 "캘린더 표시"로 복원 불가).
                desktop.window.set_minimized(false);
                desktop.window.set_focus();
            }
            Some(TrayAction::Quit) => {
                context::log("TRAY_QUIT");
                std::process::exit(0);
            }
            Some(TrayAction::Command(command)) => {
                match context::ctx().service.dispatch(*command) {
                    Ok(effect) => context::log(&format!("TRAY_COMMAND_OK {effect:?}")),
                    Err(e) => context::log(&format!("TRAY_COMMAND_ERR {e:?}")),
                }
            }
            None => {}
        }
    });
}

/// 아이콘 이벤트 훅 — 더블클릭 = 표시(레거시 관습 skeleton).
pub fn icon_hook(desktop: DesktopContext) {
    use_tray_icon_event_handler(move |event| {
        if matches!(event, TrayIconEvent::DoubleClick { .. }) {
            context::log("TRAY_ICON_DOUBLE_CLICK → show");
            desktop.window.set_focus();
        }
    });
}
