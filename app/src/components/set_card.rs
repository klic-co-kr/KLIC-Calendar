//! 설정 카드 공통 조각 — 배지(알약)·제목·설명 머리와 연동 로고. 노트·계정·개인정보 패널이 같이 쓴다.

#![allow(non_snake_case)]

use dioxus::prelude::*;

/// 카드 머리 — 알약 배지 + 큰 제목 + 설명. `.sc` 카드 안 맨 위에 둔다.
pub fn sc_head(badge: &str, title: &str, desc: &str) -> Element {
    rsx! {
        div { class: "sc-head",
            span { class: "sc-badge", "{badge}" }
            div { class: "sc-title", "{title}" }
            if !desc.is_empty() {
                div { class: "sc-desc", "{desc}" }
            }
        }
    }
}

/// 연동 종류별 로고 타일.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Logo {
    Google,
    Naver,
    Ics,
}

#[derive(Props, Clone, PartialEq)]
pub struct ProvLogoProps {
    pub kind: Logo,
}

pub fn ProvLogo(p: ProvLogoProps) -> Element {
    match p.kind {
        Logo::Google => rsx! {
            span { class: "sc-logo g",
                svg { view_box: "0 0 48 48", "aria-hidden": "true",
                    path { fill: "#FFC107", d: "M43.611 20.083H42V20H24v8h11.303c-1.649 4.657-6.08 8-11.303 8-6.627 0-12-5.373-12-12s5.373-12 12-12c3.059 0 5.842 1.154 7.961 3.039l5.657-5.657C34.046 6.053 29.268 4 24 4 12.955 4 4 12.955 4 24s8.955 20 20 20 20-8.955 20-20c0-1.341-.138-2.65-.389-3.917z" }
                    path { fill: "#FF3D00", d: "M6.306 14.691l6.571 4.819C14.655 15.108 18.961 12 24 12c3.059 0 5.842 1.154 7.961 3.039l5.657-5.657C34.046 6.053 29.268 4 24 4 16.318 4 9.656 8.337 6.306 14.691z" }
                    path { fill: "#4CAF50", d: "M24 44c5.166 0 9.86-1.977 13.409-5.192l-6.19-5.238C29.211 35.091 26.715 36 24 36c-5.202 0-9.619-3.317-11.283-7.946l-6.522 5.025C9.505 39.556 16.227 44 24 44z" }
                    path { fill: "#1976D2", d: "M43.611 20.083H42V20H24v8h11.303c-.792 2.237-2.231 4.166-4.087 5.571.001-.001.002-.001.003-.002l6.19 5.238C36.971 39.205 44 34 44 24c0-1.341-.138-2.65-.389-3.917z" }
                }
            }
        },
        Logo::Naver => rsx! { span { class: "sc-logo n", "N" } },
        Logo::Ics => rsx! { span { class: "sc-logo i", crate::icons::IcLink {} } },
    }
}
