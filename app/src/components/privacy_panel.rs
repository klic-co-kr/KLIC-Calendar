//! 설정 → 계정 탭 하단 — 메모 줄 필터·이름 가리기(표시 전용, [`crate::privacy`]).

#![allow(non_snake_case)]

use application::{AppCommand, UpdateSettingsInput};
use dioxus::prelude::*;

use crate::components::set_card::sc_head;
use crate::context;
use crate::privacy;
use crate::state::UiState;

fn lines_of(s: &str) -> Vec<String> {
    s.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
}

fn save(key: &str, value: serde_json::Value) -> Result<(), String> {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(UpdateSettingsInput { key: key.into(), value, expected_version: None }))
        .map(|_| ())
        .map_err(|e| format!("{e:?}"))
}

pub fn PrivacyPanel() -> Element {
    let mut ui = use_context::<UiState>();
    let init = use_hook(privacy::load);
    let mut mask = use_signal(|| init.mask_names);
    let mut filters = use_signal(|| init.line_filters.join("\n"));
    let mut names = use_signal(|| init.names.join("\n"));
    let mut allow = use_signal(|| init.allow.join("\n"));
    let mut status = use_signal(|| None::<Result<String, String>>);

    let on_save = move |_| {
        let r = (|| {
            save(privacy::KEY_MASK_NAMES, serde_json::json!(*mask.read()))?;
            save(privacy::KEY_LINE_FILTERS, serde_json::json!(lines_of(&filters.read())))?;
            save(privacy::KEY_NAMES, serde_json::json!(lines_of(&names.read())))?;
            save(privacy::KEY_ALLOW, serde_json::json!(lines_of(&allow.read())))?;
            Ok::<_, String>(())
        })();
        match r {
            Ok(()) => {
                // 화면 재로딩 — 새 규칙으로 다시 그린다(원본 데이터는 그대로).
                let v = *ui.version.peek() + 1;
                ui.version.set(v);
                status.set(Some(Ok("저장했습니다 — 화면에 바로 적용됩니다".into())));
            }
            Err(e) => status.set(Some(Err(format!("저장 실패: {e}")))),
        }
    };

    rsx! {
        div { class: "sc", "data-testid": "privacy-panel",
            {sc_head("개인정보", "개인정보 표시 필터", "화면에 보이는 일정과 메모에서 특정 정보를 가릴 수 있습니다. 저장된 원본 데이터는 변경되지 않으며, 일정을 수정해 저장해도 숨긴 줄과 실제 이름이 보존됩니다. 내보내기(CSV·ICS)는 원문입니다.")}
            div { class: "sc-box",
                div { class: "sc-line",
                    input { id: "pii-mask", class: "set-check", r#type: "checkbox", "data-testid": "pii-mask",
                        checked: *mask.read(),
                        onchange: move |e| mask.set(e.checked()) }
                    label { class: "sc-line-main", r#for: "pii-mask",
                        div { class: "sc-line-title", "이름 가리기" }
                        div { class: "sc-line-desc", "일정의 참석자·제목·메모에 나온 이름을 가립니다." }
                    }
                    span { class: "sc-chip", "예: 김민경 → 김O경 · 제목·메모·참석자" }
                }
            }
            div { class: "sc-cols",
                div { class: "sc-field",
                    label { class: "sc-field-label", r#for: "note-filters", "숨길 메모 줄" }
                    textarea { id: "note-filters", class: "set-input", rows: "3", "data-testid": "note-filters",
                        placeholder: "[SyncHash",
                        value: "{filters}",
                        onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                        oncompositionstart: move |_| ui.set_composing(true),
                        oncompositionend: move |_| ui.set_composing(false),
                        oninput: move |e| filters.set(e.value()) }
                    div { class: "sc-hint", "이 문구가 든 줄을 숨깁니다. 한 줄에 하나 · 대소문자·공백 무시" }
                }
                div { class: "sc-field",
                    label { class: "sc-field-label", r#for: "pii-names", "항상 가릴 이름" }
                    textarea { id: "pii-names", class: "set-input", rows: "3", "data-testid": "pii-names",
                        placeholder: "홍길동",
                        value: "{names}",
                        onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                        oncompositionstart: move |_| ui.set_composing(true),
                        oncompositionend: move |_| ui.set_composing(false),
                        oninput: move |e| names.set(e.value()) }
                    div { class: "sc-hint", "자동 탐지가 놓친 이름을 입력하세요. 한 줄에 하나" }
                }
                div { class: "sc-field",
                    label { class: "sc-field-label", r#for: "pii-allow", "가리지 않을 단어" }
                    textarea { id: "pii-allow", class: "set-input", rows: "3", "data-testid": "pii-allow",
                        placeholder: "이름으로 잘못 가려진 단어",
                        value: "{allow}",
                        onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                        oncompositionstart: move |_| ui.set_composing(true),
                        oncompositionend: move |_| ui.set_composing(false),
                        oninput: move |e| allow.set(e.value()) }
                    div { class: "sc-hint", "가면 안 되는 단어를 입력하세요. 한 줄에 하나" }
                }
            }
            div { class: "sc-foot",
                match status.read().clone() {
                    Some(Ok(m)) => rsx! { div { class: "acct-status ok", role: "status", "✓ {m}" } },
                    Some(Err(e)) => rsx! { div { class: "acct-status err", role: "alert", "⚠ {e}" } },
                    None => rsx! {},
                }
                button { class: "btn primary", "data-testid": "privacy-save", onclick: on_save, "저장" }
            }
        }
    }
}
