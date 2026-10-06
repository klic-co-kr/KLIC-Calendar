//! 커스텀 타이틀바 (U2 — 계획 §2 #1 · §1 Topbar/목업).
//!
//! 무장식 창(main.rs `decorations(false)`)의 창 조작 — 드래그 이동·최소화·
//! 최대화/복원·닫기. 판정 기록: tao 0.30.8은 무장식 Windows 창의
//! WM_NCHITTEST 히트테스트를 내장한다(registry event_loop.rs:2155
//! `hit_test` — 별도 undecorated_resizing 플래그는 존재하지 않고,
//! `decorations(false)` + 기본 resizable이면 모서리 리사이즈가 자동).
//! R3(리사이즈 상실 위험)의 실패 시 복원 경로는 main.rs 장식 플래그
//! 1줄 원복이다.
//!
//! 버튼의 `onmousedown`은 `stop_propagation` — 드래그 스트립으로의
//! 버블링을 끊는다(버튼 클릭이 창 이동을 시작하지 않게).

#![allow(non_snake_case)]

use dioxus::desktop::use_window;
use dioxus::prelude::*;

use crate::components::notification_bell::NotificationBell;
use crate::state::UiState;

pub fn TitleBar() -> Element {
    // DesktopContext는 Rc — 클로저마다 clone(app() 훅 패턴과 동일).
    let desktop_drag = use_window();
    let desktop_dbl = use_window();
    let desktop_min = use_window();
    let desktop_max = use_window();
    let desktop_close = use_window();
    let mut ui = use_context::<UiState>();
    rsx! {
        div { class: "titlebar",
            // 드래그 이동 — desktop.drag()는 fullscreen 여부를 스스로 가린다.
            onmousedown: move |_| {
                desktop_drag.drag();
            },
            // 더블클릭 최대화/복원(Windows 관례 — 수동 확인 7항목 #1).
            ondoubleclick: move |_| {
                desktop_dbl.toggle_maximized();
            },
            div { class: "tbar-name", "Calendar" }
            // 앱 도구(알림·설정) — 창 버튼 왼쪽. 드래그 스트립 안이라 두 가지를
            // 막아야 한다(특히 Windows): ① mousedown이 버블링되면 drag()가
            // 마우스 캡처를 가져가 click이 오지 않는다(tao drag_window —
            // WM_NCLBUTTONDOWN 경로), ② 더블클릭이 최대화로 번진다.
            div { class: "tbar-tools",
                onmousedown: move |e| e.stop_propagation(),
                ondoubleclick: move |e| e.stop_propagation(),
                // AI 비서 토글 — 알림(종) 왼쪽(요청 2026-10-05).
                button { class: "tb-icon tbar-tool", title: "AI 비서 — 우측 패널 열기/닫기",
                    "aria-label": "AI 비서 패널", "data-testid": "ai-toggle",
                    onclick: move |_| { let next = !*ui.ai_open.read(); ui.ai_open.set(next); },
                    crate::icons::IcLightbulb {}
                }
                NotificationBell {}
                button { class: "tb-icon tbar-tool", title: "설정", "aria-label": "설정",
                    onclick: move |_| ui.settings_open.set(true),
                    svg { xmlns: "http://www.w3.org/2000/svg", width: "15", height: "15", view_box: "0 0 16 16", fill: "none",
                        path { d: "M8 10.2a2.2 2.2 0 1 0 0-4.4 2.2 2.2 0 0 0 0 4.4Z", stroke: "currentColor", "stroke-width": "1.4" }
                        path { d: "M13 8a5 5 0 0 0-.08-.9l1.4-1.1-1.3-2.25-1.68.62a5 5 0 0 0-1.56-.9L9.5 1.7h-2.6l-.28 1.77a5 5 0 0 0-1.56.9L3.38 3.75 2.08 6l1.4 1.1a5 5 0 0 0 0 1.8L2.08 10l1.3 2.25 1.68-.62a5 5 0 0 0 1.56.9l.28 1.77h2.6l.28-1.77a5 5 0 0 0 1.56-.9l1.68.62L14.32 10l-1.4-1.1c.05-.3.08-.6.08-.9Z",
                               stroke: "currentColor", "stroke-width": "1.3", "stroke-linejoin": "round" }
                    }
                }
                span { class: "tbar-sep" }
            }
            div { class: "tbar-wbtns",
                button { class: "tbar-btn", title: "최소화",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |_| desktop_min.window.set_minimized(true),
                    "—" }
                button { class: "tbar-btn", title: "최대화/복원",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |_| desktop_max.toggle_maximized(),
                    "□" }
                button { class: "tbar-btn tbar-close", title: "닫기",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |_| desktop_close.close(),
                    "✕" }
            }
        }
    }
}
