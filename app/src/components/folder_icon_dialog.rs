//! 폴더 아이콘 선택 대화상자 — 16칸 격자, 클릭 즉시 선택(입력칸 없음 → IME 무관).
//! 레일/네비의 스크롤 영역에 잘리지 않게 `position: fixed`로 띄운다. 닫기는 부모의 Esc 순번(`esc`)과 "닫기" 버튼.

#![allow(non_snake_case)]

use dioxus::prelude::*;

#[derive(Props, Clone, PartialEq)]
pub struct IconDialogProps {
    /// 현재 선택된 키(유효하지 않으면 `folder`로 표시).
    pub current: String,
    pub on_pick: EventHandler<String>,
    pub on_close: EventHandler<()>,
}

pub fn IconDialog(p: IconDialogProps) -> Element {
    let cur = crate::icons::resolve_icon_key(&p.current);
    let on_pick = p.on_pick;
    let on_close = p.on_close;
    rsx! {
        div { class: "nw-icondlg", role: "dialog", "aria-label": "폴더 아이콘 선택", "data-testid": "icon-dialog",
            div { class: "nw-dialog-head", "폴더 아이콘" }
            div { class: "nw-icongrid",
                for (key, _) in crate::icons::FOLDER_ICONS.iter() {
                    {
                        let k = key.to_string();
                        let on = *key == cur;
                        rsx! {
                            button { key: "{key}", class: if on { "nw-iconopt on" } else { "nw-iconopt" },
                                "data-testid": "icon-opt-{key}", "aria-label": "{key}", "aria-pressed": "{on}",
                                onclick: move |_| on_pick.call(k.clone()),
                                {crate::icons::folder_icon(key)}
                            }
                        }
                    }
                }
            }
            div { class: "nw-dialog-actions",
                button { onclick: move |_| on_close.call(()), "닫기" }
            }
        }
    }
}
