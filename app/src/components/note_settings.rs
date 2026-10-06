//! 설정 → 계정 탭 하단 — 노트(업무일지·회의 노트) 템플릿·할 일 연동·Google 반영 기본값.

#![allow(non_snake_case)]

use application::{AppCommand, UpdateSettingsInput};
use dioxus::prelude::*;

use crate::components::set_card::sc_head;
use crate::context;
use crate::notes;
use crate::state::UiState;

fn save(key: &str, value: serde_json::Value) -> Result<(), String> {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(UpdateSettingsInput { key: key.into(), value, expected_version: None }))
        .map(|_| ())
        .map_err(|e| format!("{e:?}"))
}

pub fn NoteSettingsPanel() -> Element {
    let ui = use_context::<UiState>();
    let init = use_hook(notes::read_settings);
    let mut reflect = use_signal(|| init.reflect);
    let mut task_sync = use_signal(|| init.task_sync);
    let mut daily = use_signal(|| init.daily_tpl.clone());
    let mut meeting = use_signal(|| init.meeting_tpl.clone());
    let mut status = use_signal(|| None::<Result<String, String>>);
    // 휴지통 보존기간(일) — 0은 자동 비우기 끔(배치 4 §7, 적대검토: 설정 UI 없는 기본 삭제 금지).
    let mut retention = use_signal(notes::read_trash_retention);
    // 코드 색 5종 — (키, 표기). 현재값은 빈 문자열=기본.
    let color_defs: Vec<(&str, &str)> = notes::CODE_COLOR_VARS
        .iter()
        .map(|(k, _)| (*k, match *k {
            "noteCodeColor" => "배경",
            "noteCodeFg" => "글자",
            "noteTokKw" => "키워드",
            "noteTokStr" => "문자열",
            _ => "숫자",
        }))
        .collect();
    let mut code_vals = use_signal(|| notes::CODE_COLOR_VARS.iter().map(|(k, _)| notes::read_hex_setting(k)).collect::<Vec<_>>());
    let mut dirty_note = use_signal(|| false);

    let on_save = move |_| {
        // 기본값과 같으면 빈 값으로 저장 — 나중에 기본 템플릿이 바뀌면 따라간다.
        let tpl = |v: String, d: &str| if v.trim() == d.trim() { String::new() } else { v };
        let r = (|| {
            save(notes::KEY_REFLECT, serde_json::json!(*reflect.read()))?;
            save(notes::KEY_TASK_SYNC, serde_json::json!(*task_sync.read()))?;
            save(notes::KEY_TPL_DAILY, serde_json::json!(tpl(daily.read().clone(), notes::DEFAULT_DAILY_TEMPLATE)))?;
            save(notes::KEY_TPL_MEETING, serde_json::json!(tpl(meeting.read().clone(), notes::DEFAULT_MEETING_TEMPLATE)))?;
            save(notes::KEY_TRASH_RETENTION, serde_json::json!(*retention.read()))?;
            Ok::<_, String>(())
        })();
        status.set(Some(r.map(|_| "저장했습니다 — 새로 만드는 노트부터 적용됩니다".to_string()).map_err(|e| format!("저장 실패: {e}"))));    };

    rsx! {
        div { class: "sc-page", "data-testid": "note-settings",
            div { class: "sc",
                {sc_head("동작", "노트 기본 동작", "업무일지는 날짜 머리의 메모 아이콘 또는 L, 회의 노트는 일정 편집기의 \"회의 노트\"로 엽니다. 노트는 이 기기에 저장됩니다.")}
                div { class: "sc-box",
                    div { class: "sc-line",
                        input { id: "note-reflect-default", class: "set-check", r#type: "checkbox", checked: *reflect.read(),
                            onchange: move |e| reflect.set(e.checked()) }
                        label { class: "sc-line-main", r#for: "note-reflect-default",
                            div { class: "sc-line-title", "Google 메모 반영" }
                            div { class: "sc-line-desc", "회의 노트 저장 시 일정 메모에 요약 블록을 넣는 기본값입니다. 참석자에게 보입니다." }
                        }
                    }
                    div { class: "sc-line",
                        input { id: "note-task-sync", class: "set-check", r#type: "checkbox", checked: *task_sync.read(),
                            onchange: move |e| task_sync.set(e.checked()) }
                        label { class: "sc-line-main", r#for: "note-task-sync",
                            div { class: "sc-line-title", "할 일 연동" }
                            div { class: "sc-line-desc", "노트의 \"- [ ] 항목\"을 할 일로 만들고 완료 상태를 서로 맞춥니다." }
                        }
                    }
                    div { class: "sc-line",
                        label { class: "sc-line-main", r#for: "note-code-color",
                            div { class: "sc-line-title", "코드 색상" }
                            div { class: "sc-line-desc", "배경·글자·구문 강조(키워드·문자열·숫자). 비워두면 테마 기본값." }
                        }
                        div { class: "nsc-colors",
                            for (i, item) in color_defs.iter().enumerate() {
                                { color_cell(item.0, item.1, i, code_vals, dirty_note) }
                            }
                            button { class: "set-link", title: "전부 기본색으로", onclick: move |_| {
                                for (key, _) in notes::CODE_COLOR_VARS {
                                    let _ = notes::write_hex_setting(key, "");
                                }
                                notes::apply_code_color();
                                code_vals.with_mut(|vec| { for x in vec.iter_mut() { *x = String::new(); } });
                                dirty_note.set(true);
                            }, "전부 기본" }
                        }
                    }
                    div { class: "sc-line",
                        label { class: "sc-line-main", r#for: "note-trash-retention",
                            div { class: "sc-line-title", "휴지통 보존기간" }
                            div { class: "sc-line-desc", "기간이 지난 휴지통 메모를 시작할 때 완전 삭제합니다. 되돌릴 수 없습니다." }
                        }
                        select { id: "note-trash-retention", class: "set-input", value: "{retention}",
                            onchange: move |e| retention.set(e.value().parse().unwrap_or(notes::TRASH_RETENTION_DEFAULT).min(notes::TRASH_RETENTION_MAX)),
                            option { value: "0", "자동 비우지 않음" }
                            option { value: "7", "7일" }
                            option { value: "30", "30일" }
                            option { value: "90", "90일" }
                            option { value: "365", "1년" }
                        }
                    }
                }
            }
            div { class: "sc",
                {sc_head("템플릿", "노트 템플릿", "새로 만드는 노트부터 적용됩니다.")}
                div { class: "sc-cols",
                    div { class: "sc-field",
                        label { class: "sc-field-label", r#for: "note-tpl-daily", "업무일지 템플릿" }
                        textarea { id: "note-tpl-daily", class: "set-input np-tpl", rows: "7", value: "{daily}",
                            onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                            oncompositionstart: move |_| ui.set_composing(true),
                            oncompositionend: move |_| ui.set_composing(false),
                            oninput: move |e| daily.set(e.value()) }
                        div { class: "sc-hint sc-hint-bar",
                            span { "{{{{date}}}} 날짜 · {{{{agenda}}}} 그날 일정 목록" }
                            button { class: "set-link", r#type: "button",
                                onclick: move |_| daily.set(notes::DEFAULT_DAILY_TEMPLATE.to_string()), "기본값" }
                        }
                    }
                    div { class: "sc-field",
                        label { class: "sc-field-label", r#for: "note-tpl-meeting", "회의 노트 템플릿" }
                        textarea { id: "note-tpl-meeting", class: "set-input np-tpl", rows: "7", value: "{meeting}",
                            onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                            oncompositionstart: move |_| ui.set_composing(true),
                            oncompositionend: move |_| ui.set_composing(false),
                            oninput: move |e| meeting.set(e.value()) }
                        div { class: "sc-hint sc-hint-bar",
                            span { "{{{{title}}}} 제목 · {{{{when}}}} 일시 · {{{{attendees}}}} 참석 줄 · {{{{links}}}} 메모 속 링크 줄" }
                            button { class: "set-link", r#type: "button",
                                onclick: move |_| meeting.set(notes::DEFAULT_MEETING_TEMPLATE.to_string()), "기본값" }
                        }
                    }
                }
            }
            div { class: "sc has-aside",
                {sc_head("백업", "전체 백업", "모든 노트를 마크다운(.md) 파일로 내보냅니다. 완료되면 폴더를 엽니다.")}
                div { class: "sc-aside",
                    // 전체 백업(배치 5 §4) — 모든 메모를 exports/backup-날짜/에 마크다운으로.
                    button {
                        class: "btn sc-btn",
                        "data-testid": "note-backup",
                        onclick: move |_| {
                            let mut ui2 = ui;
                            let (ok, total, dir) = notes::backup_all(&mut ui2);
                            if total == 0 {
                                return; // 빈 대상 — backup_all이 이미 안내했다
                            }
                            let Some(d) = dir else { return };
                            let _ = crate::external::reveal_in_finder(&d);
                            // 부분 실패도 알린다 — 조용한 스킵은 사고가 된다(적대검토).
                            let msg = if ok == total {
                                format!("백업 {ok}개 — {}", d.display())
                            } else {
                                format!("백업 {ok}/{total} — {}개 실패, {}", total - ok, d.display())
                            };
                            if ok == 0 {
                                ui2.error.set(Some(msg));
                            } else {
                                ui2.notice.set(Some(msg));
                            }
                        },
                        "전체 백업 (.md)"
                    }
                }
            }
            div { class: "sc-foot",
                match status.read().clone() {
                    Some(Ok(m)) => rsx! { div { class: "acct-status ok", role: "status", "✓ {m}" } },
                    Some(Err(e)) => rsx! { div { class: "acct-status err", role: "alert", "⚠ {e}" } },
                    None => rsx! {},
                }
                button { class: "btn primary", "data-testid": "note-settings-save", onclick: on_save, "저장" }
            }
        }
    }
}

/// 색 셀 하나 — 라벨 + color 입력 + 기본(x) 토글. 저장 없으면 회색 플레이스홀더.
fn color_cell(
    key: &'static str,
    label: &str,
    idx: usize,
    vals: Signal<Vec<String>>,
    dirty: Signal<bool>,
) -> Element {
    let cur = vals.read().get(idx).cloned().unwrap_or_default();
    let has_custom = !cur.is_empty();
    let shown = if has_custom { cur } else { "#888888".to_string() };
    let mut vals = vals;
    let mut dirty = dirty;
    let key_static: &'static str = key;
    rsx! {
        label { class: "nsc-color",
            span { class: "nsc-color-label", "{label}" }
            input { class: "set-input color", r#type: "color", value: "{shown}",
                "data-testid": "code-color-{key}",
                onchange: move |e| {
                    let v = e.value();
                    let _ = notes::write_hex_setting(key_static, &v);
                    notes::apply_code_color();
                    vals.with_mut(|vec| { if let Some(x) = vec.get_mut(idx) { *x = v; } });
                    dirty.set(true);
                } }
            if has_custom {
                button { class: "tag-x", title: "이 색 기본으로", onclick: move |_| {
                    let _ = notes::write_hex_setting(key_static, "");
                    notes::apply_code_color();
                    vals.with_mut(|vec| { if let Some(x) = vec.get_mut(idx) { *x = String::new(); } });
                    dirty.set(true);
                }, "×" }
            }
        }
    }
}
