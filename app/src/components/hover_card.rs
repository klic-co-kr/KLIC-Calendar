//! 호버 카드 — 캘린더 일정 카드(`.hovercard`)와 같은 모양·진입 애니메이션. 메모 행·폴더 레일 공용.
//! 네이티브 `title` 툴팁은 지연이 길고 스타일을 못 바꿔 쓰지 않는다.

#![allow(non_snake_case)]

use dioxus::prelude::*;

#[derive(Clone, PartialEq)]
pub struct HoverInfo {
    /// 카드 재마운트 키 — 대상이 바뀌면 위치 보정 effect가 다시 돈다(호출부가 `key:`로 넘긴다).
    pub key: String,
    pub title: String,
    /// 제목 앞 점의 CSS 색. 빈 값이면 강조색.
    pub color: String,
    /// 제목 아래 보조 줄(이미 개인정보 마스킹된 문자열).
    pub lines: Vec<String>,
    /// 태그 칩(이미 마스킹된 문자열).
    pub tags: Vec<String>,
    /// 맨 아래 안내문. 빈 값이면 줄을 그리지 않는다.
    pub hint: String,
    /// 마우스 client 좌표.
    pub x: f64,
    pub y: f64,
}

#[component]
pub fn HoverCard(h: HoverInfo) -> Element {
    let (x, y) = (h.x, h.y);
    let (left, top) = (x + 14.0, y + 12.0);
    use_effect(move || {
        document::eval(&format!(
            "requestAnimationFrame(() => {{ const el = document.querySelector('.hovercard.nhc'); if (!el) return; \
             const r = el.getBoundingClientRect(); \
             if (r.right > innerWidth - 8) el.style.left = Math.max(8, {x} - r.width - 14) + 'px'; \
             if (r.bottom > innerHeight - 28) el.style.top = Math.max(8, {y} - r.height - 12) + 'px'; \
             el.classList.add('shown'); }})"
        ));
    });
    let color = if h.color.is_empty() { "var(--accent)".to_string() } else { h.color.clone() };
    rsx! {
        div { class: "hovercard nhc", role: "tooltip", style: "left:{left}px;top:{top}px;--ev:{color}",
            div { class: "hc-title",
                span { class: "hc-dot" }
                span { "{h.title}" }
            }
            for l in h.lines.iter() { div { key: "{l}", class: "hc-row dim", "{l}" } }
            if !h.tags.is_empty() {
                div { class: "hc-row nhc-tags",
                    for t in h.tags.iter() { span { key: "{t}", class: "nw-chip sm", "#{t}" } }
                }
            }
            if !h.hint.is_empty() { div { class: "hc-hint", "{h.hint}" } }
        }
    }
}
