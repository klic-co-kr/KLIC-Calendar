//! 인라인 SVG 아이콘(Lucide 24×24 스트로크 계열) — 이모지 폰트 렌더링 대신 앱 자체
//! 렌더링으로 통일한다. 크기·색은 `.ic` CSS(currentColor)로.

#![allow(non_snake_case)]

use dioxus::prelude::*;

/// 공통 SVG 래퍼 — stroke 속성은 여기서만.
fn ic(children: fn() -> Element) -> Element {
    rsx! {
        svg { class: "ic", view_box: "0 0 24 24", fill: "none", stroke: "currentColor",
            stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
            { children() }
        }
    }
}

pub fn IcCalendar() -> Element {
    ic(|| rsx! {
        rect { x: "3", y: "4", width: "18", height: "18", rx: "2" }
        path { d: "M16 2v4M8 2v4M3 10h18" }
    })
}

pub fn IcLock() -> Element {
    ic(|| rsx! {
        rect { x: "3", y: "11", width: "18", height: "11", rx: "2" }
        path { d: "M7 11V7a5 5 0 0 1 10 0v4" }
    })
}

pub fn IcUnlock() -> Element {
    ic(|| rsx! {
        rect { x: "3", y: "11", width: "18", height: "11", rx: "2" }
        path { d: "M7 11V7a5 5 0 0 1 9.9-1" }
    })
}

pub fn IcCheckSquare() -> Element {
    ic(|| rsx! {
        rect { x: "3", y: "3", width: "18", height: "18", rx: "2" }
        path { d: "m9 12 2 2 4-4" }
    })
}

pub fn IcWrapText() -> Element {
    ic(|| rsx! {
        path { d: "M3 6h18" }
        path { d: "M3 12h15a3 3 0 1 1 0 6h-4" }
        path { d: "m16 16-2 2 2 2" }
        path { d: "M3 18h7" }
    })
}

pub fn IcListOrdered() -> Element {
    ic(|| rsx! {
        path { d: "M10 6h11" }
        path { d: "M10 12h11" }
        path { d: "M10 18h11" }
        path { d: "M4 6h1v4" }
        path { d: "M4 10h2" }
        path { d: "M6 18H4c0-1 2-2 2-3s-1-1.5-2-1" }
    })
}

pub fn IcMoveVertical() -> Element {
    ic(|| rsx! {
        path { d: "M12 2v20" }
        path { d: "m8 6 4-4 4 4" }
        path { d: "m8 18 4 4 4-4" }
    })
}

pub fn IcChevronLeft() -> Element {
    ic(|| rsx! { path { d: "m15 18-6-6 6-6" } })
}

pub fn IcCircle() -> Element {
    ic(|| rsx! { circle { cx: "12", cy: "12", r: "9" } })
}

pub fn IcArrowUpDown() -> Element {
    ic(|| rsx! {
        path { d: "m21 16-4 4-4-4" }
        path { d: "M17 20V4" }
        path { d: "m3 8 4-4 4 4" }
        path { d: "M7 4v16" }
    })
}

pub fn IcMemo() -> Element {
    ic(|| rsx! {
        path { d: "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" }
        path { d: "M14 2v4a2 2 0 0 0 2 2h4" }
        path { d: "M10 9H8M16 13H8M16 17H8" }
    })
}

/// 생활(집) — Lucide house 계열(24×24 stroke).
pub fn IcLife() -> Element {
    ic(|| rsx! {
        path { d: "m3 9 9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" }
        path { d: "M9 22V12h6v10" }
    })
}

/// 생활 요약 카드 아이콘 4종(참고 디자인) — 납기 calendar는 기존 IcCalendar,
/// 구독 card · 안부 leaf · 경조사 cake를 여기에 둔다.
pub fn IcCard() -> Element {
    ic(|| rsx! {
        rect { x: "2", y: "5", width: "20", height: "14", rx: "2" }
        path { d: "M2 10h20" }
    })
}

pub fn IcLeaf() -> Element {
    ic(|| rsx! {
        path { d: "M11 20A7 7 0 0 1 9.8 6.1C15.5 5 17 4.48 19 2c1 2 2 4.18 2 8 0 5.5-4.78 10-10 10Z" }
        path { d: "M2 21c0-3 1.85-5.36 5.08-6C9.5 14.52 12 13 13 12" }
    })
}

pub fn IcCake() -> Element {
    ic(|| rsx! {
        path { d: "M4 20h16" }
        path { d: "M5 20v-6a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v6" }
        path { d: "M12 12V9" }
        path { d: "M12 6.5v.01" }
        path { d: "M8.5 6.5v.01" }
        path { d: "M15.5 6.5v.01" }
        path { d: "M9.5 14v.01" }
        path { d: "M14.5 14v.01" }
    })
}

pub fn IcPlus() -> Element {
    ic(|| rsx! { path { d: "M5 12h14M12 5v14" } })
}

pub fn IcPin() -> Element {
    ic(|| rsx! {
        path { d: "M12 17v5" }
        path { d: "M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V6h1a2 2 0 0 0 0-4H8a2 2 0 0 0 0 4h1Z" }
    })
}

pub fn IcDots() -> Element {
    ic(|| rsx! {
        circle { cx: "12", cy: "12", r: "1" }
        circle { cx: "19", cy: "12", r: "1" }
        circle { cx: "5", cy: "12", r: "1" }
    })
}

pub fn IcX() -> Element {
    ic(|| rsx! { path { d: "M18 6 6 18M6 6l12 12" } })
}

pub fn IcTrash() -> Element {
    ic(|| rsx! {
        path { d: "M3 6h18" }
        path { d: "M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" }
        path { d: "M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" }
        path { d: "M10 11v6" }
        path { d: "M14 11v6" }
    })
}

pub fn IcSearch() -> Element {
    ic(|| rsx! {
        circle { cx: "11", cy: "11", r: "8" }
        path { d: "m21 21-4.3-4.3" }
    })
}

pub fn IcPaperclip() -> Element {
    ic(|| rsx! {
        path { d: "m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48" }
    })
}

pub fn IcLink() -> Element {
    ic(|| rsx! {
        path { d: "M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" }
        path { d: "M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" }
    })
}

pub fn IcAlert() -> Element {
    ic(|| rsx! {
        path { d: "m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z" }
        path { d: "M12 9v4" }
        path { d: "M12 17h.01" }
    })
}

pub fn IcImage() -> Element {
    ic(|| rsx! {
        rect { x: "3", y: "3", width: "18", height: "18", rx: "2" }
        circle { cx: "9", cy: "9", r: "2" }
        path { d: "m21 15-3.1-3.1a2 2 0 0 0-2.82 0L6 21" }
    })
}

pub fn IcFile() -> Element {
    ic(|| rsx! {
        path { d: "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" }
        path { d: "M14 2v4a2 2 0 0 0 2 2h4" }
    })
}

pub fn IcExternal() -> Element {
    ic(|| rsx! {
        path { d: "M15 3h6v6" }
        path { d: "M10 14 21 3" }
        path { d: "M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" }
    })
}

pub fn IcTodo() -> Element {
    ic(|| rsx! {
        rect { x: "3", y: "5", width: "6", height: "6", rx: "1" }
        path { d: "m3 17 2 2 4-4" }
        path { d: "M13 6h8M13 12h8M13 18h8" }
    })
}

pub fn IcQuote() -> Element {
    ic(|| rsx! {
        path { d: "M3 21c3 0 7-1 7-8V5c0-1.25-.757-2.017-2-2H4c-1.25 0-2 .75-2 1.972V11c0 1.25.75 2 2 2 1 0 1 0 1 1v1c0 1-1 2-2 2s-1 .008-1 1.031V20c0 1 0 1 1 1z" }
        path { d: "M15 21c3 0 7-1 7-8V5c0-1.25-.757-2.017-2-2h-4c-1.25 0-2 .75-2 1.972V11c0 1.25.75 2 2 2h1c1 0 1 0 1 1v1c0 1-1 2-2 2s-1 .008-1 1.031V20c0 1 0 1 1 1z" }
    })
}

pub fn IcTable() -> Element {
    ic(|| rsx! {
        rect { x: "3", y: "3", width: "18", height: "18", rx: "2" }
        path { d: "M12 3v18M3 9h18M3 15h18" }
    })
}

pub fn IcChevronRight() -> Element {
    ic(|| rsx! { path { d: "m9 18 6-6-6-6" } })
}

pub fn IcMinus() -> Element {
    ic(|| rsx! { path { d: "M5 12h14" } })
}

pub fn IcList() -> Element {
    ic(|| rsx! {
        path { d: "M8 6h13M8 12h13M8 18h13" }
        path { d: "M3 6h.01M3 12h.01M3 18h.01" }
    })
}

pub fn IcRefresh() -> Element {
    ic(|| rsx! {
        path { d: "M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" }
        path { d: "M21 3v5h-5" }
        path { d: "M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" }
        path { d: "M8 16H3v5" }
    })
}

pub fn IcCheck() -> Element {
    ic(|| rsx! { path { d: "M20 6 9 17l-5-5" } })
}

pub fn IcFolder() -> Element {
    ic(|| rsx! {
        path { d: "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" }
    })
}

pub fn IcGrid() -> Element {
    ic(|| rsx! {
        rect { x: "3", y: "3", width: "7", height: "7", rx: "1" }
        rect { x: "14", y: "3", width: "7", height: "7", rx: "1" }
        rect { x: "14", y: "14", width: "7", height: "7", rx: "1" }
        rect { x: "3", y: "14", width: "7", height: "7", rx: "1" }
    })
}

pub fn IcInbox() -> Element {
    ic(|| rsx! {
        polyline { points: "22 12 16 12 14 15 10 15 8 12 2 12" }
        path { d: "M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z" }
    })
}

pub fn IcBriefcase() -> Element {
    ic(|| rsx! {
        path { d: "M16 20V4a2 2 0 0 0-2-2h-4a2 2 0 0 0-2 2v16" }
        rect { x: "2", y: "6", width: "20", height: "14", rx: "2" }
    })
}

pub fn IcHome() -> Element {
    ic(|| rsx! {
        path { d: "M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8" }
        path { d: "M3 10a2 2 0 0 1 .709-1.528l7-5.999a2 2 0 0 1 2.582 0l7 5.999A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" }
    })
}

pub fn IcBook() -> Element {
    ic(|| rsx! {
        path { d: "M4 19.5v-15A2.5 2.5 0 0 1 6.5 2H19a1 1 0 0 1 1 1v18a1 1 0 0 1-1 1H6.5a1 1 0 0 1 0-5H20" }
    })
}

pub fn IcUtensils() -> Element {
    ic(|| rsx! {
        path { d: "M3 2v7c0 1.1.9 2 2 2h4a2 2 0 0 0 2-2V2" }
        path { d: "M7 2v20" }
        path { d: "M21 15V2a5 5 0 0 0-5 5v6c0 1.1.9 2 2 2h3Zm0 0v7" }
    })
}

pub fn IcPlane() -> Element {
    ic(|| rsx! {
        path { d: "M17.8 19.2 16 11l3.5-3.5C21 6 21.5 4 21 3c-1-.5-3 0-4.5 1.5L13 8 4.8 6.2c-.5-.1-.9.1-1.1.5l-.3.5c-.2.5-.1 1 .3 1.3L9 12l-2 3H4l-1 1 3 2 2 3 1-1v-3l3-2 3.5 5.3c.3.4.8.5 1.3.3l.5-.2c.4-.3.6-.7.5-1.2z" }
    })
}

pub fn IcHeart() -> Element {
    ic(|| rsx! {
        path { d: "M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z" }
    })
}

pub fn IcStar() -> Element {
    ic(|| rsx! {
        polygon { points: "12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" }
    })
}

pub fn IcWallet() -> Element {
    ic(|| rsx! {
        path { d: "M19 7V4a1 1 0 0 0-1-1H5a2 2 0 0 0 0 4h15a1 1 0 0 1 1 1v4h-3a2 2 0 0 0 0 4h3a1 1 0 0 0 1-1v-2a1 1 0 0 0-1-1" }
        path { d: "M3 5v14a2 2 0 0 0 2 2h15a1 1 0 0 0 1-1v-4" }
    })
}

pub fn IcCart() -> Element {
    ic(|| rsx! {
        circle { cx: "8", cy: "21", r: "1" }
        circle { cx: "19", cy: "21", r: "1" }
        path { d: "M2.05 2.05h2l2.66 12.42a2 2 0 0 0 2 1.58h9.78a2 2 0 0 0 1.95-1.57l1.65-7.43H5.12" }
    })
}

pub fn IcCamera() -> Element {
    ic(|| rsx! {
        path { d: "M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3l-2.5-3z" }
        circle { cx: "12", cy: "13", r: "3" }
    })
}

pub fn IcMusic() -> Element {
    ic(|| rsx! {
        path { d: "M9 18V5l12-2v13" }
        circle { cx: "6", cy: "18", r: "3" }
        circle { cx: "18", cy: "16", r: "3" }
    })
}

pub fn IcCode() -> Element {
    ic(|| rsx! {
        polyline { points: "16 18 22 12 16 6" }
        polyline { points: "8 6 2 12 8 18" }
    })
}

/// 패널 접기(lucide panel-right) — AI 패널 중앙 토글.
pub fn IcPanelRight() -> Element {
    ic(|| rsx! {
        rect { x: "3", y: "3", width: "18", height: "18", rx: "2" }
        path { d: "M15 3v18" }
    })
}

pub fn IcLightbulb() -> Element {
    ic(|| rsx! {
        path { d: "M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5" }
        path { d: "M9 18h6" }
        path { d: "M10 22h4" }
    })
}

pub fn IcUsers() -> Element {
    ic(|| rsx! {
        path { d: "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" }
        circle { cx: "9", cy: "7", r: "4" }
        path { d: "M22 21v-2a4 4 0 0 0-3-3.87" }
        path { d: "M16 3.13a4 4 0 0 1 0 7.75" }
    })
}

pub fn IcGraduation() -> Element {
    ic(|| rsx! {
        path { d: "M21.42 10.922a1 1 0 0 0-.019-1.838L12.83 5.18a2 2 0 0 0-1.66 0L2.6 9.08a1 1 0 0 0 0 1.832l8.57 3.908a2 2 0 0 0 1.66 0z" }
        path { d: "M22 10v6" }
        path { d: "M6 12.5V16a6 3 0 0 0 12 0v-3.5" }
    })
}

/// 폴더 아이콘 선택지 — 키는 설정 KV(`noteFolderIcons`)에 저장되는 값이므로 바꾸지 않는다.
pub const FOLDER_ICONS: [(&str, fn() -> Element); 16] = [
    ("folder", IcFolder as fn() -> Element),
    ("briefcase", IcBriefcase as fn() -> Element),
    ("home", IcHome as fn() -> Element),
    ("book", IcBook as fn() -> Element),
    ("utensils", IcUtensils as fn() -> Element),
    ("plane", IcPlane as fn() -> Element),
    ("heart", IcHeart as fn() -> Element),
    ("star", IcStar as fn() -> Element),
    ("wallet", IcWallet as fn() -> Element),
    ("cart", IcCart as fn() -> Element),
    ("camera", IcCamera as fn() -> Element),
    ("music", IcMusic as fn() -> Element),
    ("code", IcCode as fn() -> Element),
    ("lightbulb", IcLightbulb as fn() -> Element),
    ("users", IcUsers as fn() -> Element),
    ("graduation", IcGraduation as fn() -> Element),
];

/// 저장된 키 → 유효한 키. 알 수 없거나 빈 값이면 기본 `folder`.
pub fn resolve_icon_key(raw: &str) -> &'static str {
    FOLDER_ICONS.iter().find(|(k, _)| *k == raw).map(|(k, _)| *k).unwrap_or("folder")
}

/// 키에 맞는 아이콘 요소(알 수 없는 키는 폴더).
pub fn folder_icon(key: &str) -> Element {
    let f = FOLDER_ICONS.iter().find(|(k, _)| *k == key).map(|(_, f)| *f).unwrap_or(IcFolder as fn() -> Element);
    f()
}

// ---------------------------------------------------------------------------
// 저축 목표 아이콘(생활 대시보드) — 목표 이름 키워드 → 아이콘 글리프.
// ---------------------------------------------------------------------------

pub fn IcLaptop() -> Element {
    ic(|| rsx! {
        rect { x: "3", y: "4", width: "18", height: "12", rx: "2" }
        path { d: "M2 20h20" }
    })
}

pub fn IcShield() -> Element {
    ic(|| rsx! {
        path { d: "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z" }
    })
}

pub fn IcTarget() -> Element {
    ic(|| rsx! {
        circle { cx: "12", cy: "12", r: "10" }
        circle { cx: "12", cy: "12", r: "6" }
        circle { cx: "12", cy: "12", r: "2" }
    })
}

/// 저축 목표 이름 키워드 → 아이콘 키(참고 디자인). 매칭은 위에서부터 첫 적중.
/// 폴백 `target`(과녁) — 어떤 목표든 글리프를 갖는다.
pub fn saving_goal_key(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if ["여행", "trip", "travel", "vacation"].iter().any(|k| n.contains(k)) {
        "plane"
    } else if ["맥북", "노트북", "laptop", "macbook", "컴퓨터"].iter().any(|k| n.contains(k)) {
        "laptop"
    } else if ["비상", "긴급", "emergency"].iter().any(|k| n.contains(k)) {
        "shield"
    } else {
        "target"
    }
}

/// 목표 이름에 맞는 아이콘 요소 — `.ic` CSS(currentColor)로 색을 받는다.
pub fn saving_goal_icon(name: &str) -> Element {
    match saving_goal_key(name) {
        "plane" => IcPlane(),
        "laptop" => IcLaptop(),
        "shield" => IcShield(),
        _ => IcTarget(),
    }
}

// ---------------------------------------------------------------------------
// 카테고리 아이콘 (계획 2026-10-04) — 키 → 라벨·SVG. currentColor 대신
// color 파라미터로 카테고리 색을 직접 주입한다.
// ---------------------------------------------------------------------------

/// 카테고리 아이콘 세트 — (키, 한국어 라벨). 신규 키는 여기만 추가.
/// 폴백 `tag` 포함 15종. 알 수 없는 키는 렌더 계층이 tag로 그린다.
pub const CATEGORY_ICON_KEYS: &[(&str, &str)] = &[
    ("briefcase", "업무"),
    ("user", "개인"),
    ("home", "가족"),
    ("heart", "건강"),
    ("plane", "여행"),
    ("cart", "쇼핑"),
    ("book", "공부"),
    ("palette", "취미"),
    ("cake", "생일"),
    ("gift", "기념일"),
    ("dumbbell", "운동"),
    ("calendar-check", "약속"),
    ("cross", "병원"),
    ("star", "중요"),
    ("tag", "기타"), // fallback
];

/// 키의 SVG path들. 알 수 없는 키는 tag fallback(`_` arm).
fn category_icon_paths(key: &str) -> &'static [&'static str] {
    match key {
        "briefcase" => &["M8 7V5a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2", "M3 9a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z", "M8 13h8"],
        "user" => &["M20 21a8 8 0 0 0-16 0", "M12 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8z"],
        "home" => &["M3 10.5 12 3l9 7.5", "M5 9.5V21h14V9.5", "M10 21v-7h4v7"],
        "heart" => &["M12 21C6.7 16.3 3 13.2 3 9.3 3 6.4 5.2 4 8 4c1.6 0 3.1.8 4 2 0.9-1.2 2.4-2 4-2 2.8 0 5 2.4 5 5.3 0 3.9-3.7 7-9 11.7z"],
        "plane" => &["M21.5 3.2 2.8 10.4l6.8 2.6 2.6 6.8 9.3-16.6z", "M9.6 13 21.5 3.2"],
        "cart" => &["M3 4h2.4l2.8 12.6h10.9L21 7H6.4", "M9.5 20.5a1.4 1.4 0 1 0 0-2.8 1.4 1.4 0 0 0 0 2.8z", "M17.5 20.5a1.4 1.4 0 1 0 0-2.8 1.4 1.4 0 0 0 0 2.8z"],
        "book" => &["M4 5.5A2.5 2.5 0 0 1 6.5 3H20v15H6.5A2.5 2.5 0 0 0 4 20.5z", "M20 18v3H6.5"],
        "palette" => &["M12 21a9 9 0 1 1 9-9c0 2.5-2 3-3.5 3H15a2 2 0 0 0-1.4 3.4c.9 1-.1 2.6-1.6 2.6z", "M7.5 9.5h.01", "M11 7h.01", "M15 8.5h.01"],
        "cake" => &["M4 20h16", "M5 20v-6a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v6", "M12 12V9", "M12 6.5v.01", "M8.5 6.5v.01", "M15.5 6.5v.01", "M9.5 14v.01", "M14.5 14v.01"],
        "gift" => &["M4 11h16v10H4z", "M3 7h18v4H3z", "M12 7v14", "M12 7c-1.5-4-6-4-6-1.5S10 7 12 7zm0 0c1.5-4 6-4 6-1.5S14 7 12 7z"],
        "dumbbell" => &["M7 8v8", "M17 8v8", "M4 10v4", "M20 10v4", "M7 12h10"],
        "calendar-check" => &["M5 5h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z", "M16 3v4", "M8 3v4", "M3 11h18", "M9.5 15.5l2 2 4-4"],
        "cross" => &["M10 3h4v6h6v4h-6v8h-4v-8H4V9h6z"],
        "star" => &["M12 3l2.7 5.8 6.3.7-4.7 4.3 1.3 6.2L12 17l-5.6 3 1.3-6.2L3 9.5l6.3-.7z"],
        _ => &["M3 12V4h8l10 10-8 8L3 12z", "M7.5 8.5h.01"],
    }
}

/// 카테고리 아이콘 — 키·색·크기. stroke 스타일(lucide 계열)이며 `.ic`
/// CSS(currentColor) 대신 `color`로 카테고리 색을 직접 준다.
pub fn CategoryIcon(key: &str, color: &str, size: u32) -> Element {
    let paths = category_icon_paths(key);
    rsx! {
        svg {
            width: "{size}", height: "{size}", view_box: "0 0 24 24",
            fill: "none", stroke: "{color}",
            stroke_width: "2", stroke_linecap: "round", stroke_linejoin: "round", "aria-hidden": "true",
            for p in paths {
                path { d: "{p}" }
            }
        }
    }
}

#[cfg(test)]
mod folder_icon_tests {
    use super::*;

    #[test]
    fn 아이콘_키는_16개이고_중복이_없으며_folder를_포함한다() {
        let mut ks: Vec<&str> = FOLDER_ICONS.iter().map(|(k, _)| *k).collect();
        assert_eq!(ks.len(), 16);
        ks.sort();
        ks.dedup();
        assert_eq!(ks.len(), 16, "중복 키");
        assert!(FOLDER_ICONS.iter().any(|(k, _)| *k == "folder"));
    }

    #[test]
    fn 알_수_없는_키는_기본_folder() {
        assert_eq!(resolve_icon_key("nope"), "folder");
        assert_eq!(resolve_icon_key(""), "folder");
        for (k, _) in FOLDER_ICONS.iter() {
            assert_eq!(resolve_icon_key(k), *k, "유효 키는 그대로");
        }
    }
}

#[cfg(test)]
mod saving_icon_tests {
    use super::*;

    #[test]
    fn 저축_목표_키워드는_아이콘키를_고르고_나머지는_target() {
        assert_eq!(saving_goal_key("제주 여행"), "plane");
        assert_eq!(saving_goal_key("Europe Trip"), "plane");
        assert_eq!(saving_goal_key("맥북 프로"), "laptop");
        assert_eq!(saving_goal_key("새 노트북"), "laptop");
        assert_eq!(saving_goal_key("Laptop Fund"), "laptop");
        assert_eq!(saving_goal_key("비상금"), "shield");
        assert_eq!(saving_goal_key("긴급 자금"), "shield");
        assert_eq!(saving_goal_key("내집 마련"), "target", "폴백 과녁");
        assert_eq!(saving_goal_key(""), "target");
    }
}

#[cfg(test)]
mod category_icon_tests {
    use super::*;

    #[test]
    fn 카테고리_키는_중복_없고_라벨이_있다() {
        assert_eq!(CATEGORY_ICON_KEYS.len(), 15, "15종(폴백 tag 포함)");
        let keys: Vec<&str> = CATEGORY_ICON_KEYS.iter().map(|(k, _)| *k).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(keys.len(), sorted.len(), "중복 키");
        assert!(CATEGORY_ICON_KEYS.iter().all(|(_, label)| !label.is_empty()), "빈 라벨");
        assert!(keys.contains(&"tag"), "fallback 키 포함");
    }

    #[test]
    fn 모든_키는_path를_가진다() {
        for (k, _) in CATEGORY_ICON_KEYS {
            assert!(!category_icon_paths(k).is_empty(), "키 {k} path 없음");
        }
        // 미지정 키 → tag fallback과 같은 경로.
        assert_eq!(category_icon_paths("존재-안-함"), category_icon_paths("tag"));
        assert_eq!(category_icon_paths(""), category_icon_paths("tag"));
    }
}
