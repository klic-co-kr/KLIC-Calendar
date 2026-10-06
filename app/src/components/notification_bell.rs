//! 알림 벨 + 알림 센터 셸 (U2 — 계획 ui-overhaul §2 #3 "셸만 포함, 배지는 후속").
//!
//! 판정 기록: 미읽 알림 조회 command가 없어(계획 §2 #3) 배지·목록 데이터는
//! 후속이다. 이 셸은 벨 버튼 + 드롭다운 패널(빈 상태)만 제공하고 어떤
//! 저장소·service에도 접근하지 않는다(§11.2 경계 — 데이터 없음).
//! 열림 상태는 컴포넌트 로컬 signal — 전역 UiState·Esc 체인 무접촉.

#![allow(non_snake_case)]

use dioxus::prelude::*;

pub fn NotificationBell() -> Element {
    let mut open = use_signal(|| false);
    let is_open = *open.read();
    rsx! {
        div { class: "bell-wrap",
            button {
                class: if is_open { "tb-icon bell active" } else { "tb-icon bell" },
                title: "알림",
                "aria-label": "알림",
                "aria-expanded": if is_open { "true" } else { "false" },
                onclick: move |_| {
                    let next = !*open.read();
                    open.set(next);
                },
                svg {
                    xmlns: "http://www.w3.org/2000/svg",
                    width: "16", height: "16", view_box: "0 0 16 16", fill: "none",
                    path {
                        d: "M4 6.5a4 4 0 0 1 8 0c0 3 1.25 4.25 1.25 4.25H2.75S4 9.5 4 6.5Z",
                        stroke: "currentColor", "stroke-width": "1.4",
                        "stroke-linejoin": "round",
                    },
                    path {
                        d: "M6.5 13a1.6 1.6 0 0 0 3 0",
                        stroke: "currentColor", "stroke-width": "1.4",
                        "stroke-linecap": "round",
                    },
                }
            }
            if is_open {
                // 바깥 클릭 닫기용 투명 백드롭(패널 아래).
                div { class: "bell-backdrop", onclick: move |_| open.set(false) }
                div { class: "bell-panel", role: "dialog", "aria-label": "알림 센터",
                    div { class: "bell-head", "알림" }
                    div { class: "bell-empty", "새 알림이 없습니다." }
                }
            }
        }
    }
}
