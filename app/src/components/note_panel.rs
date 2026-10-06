//! 노트 패널(모달) — 공용 [`crate::components::note_editor::NoteEditor`]의 껍데기.
//!
//! - 문서 상태는 `ui.note_docs` — 모달 문서는 [`crate::notes::open_target`]이 열기 시점에
//!   등록하고 `target.id`로 찾는다(노트 1개 = 편집기 1개, 렌더 중 신호 쓰기 없음 P6).
//! - 저장은 두 단계 — 1초 뒤 초안 자동 저장(`notes::use_note_autosave`), 닫기·전환·
//!   '지금 반영'에서 확정(`notes::finalize_doc` — 할 일 연동·Google 일정 메모 반영 포함).
//! - 닫기는 반드시 `close`를 거친다 — 외부(Esc 체인·모드 전환)는 `ui.note_close`로 요청.

#![allow(non_snake_case)]

use application::NoteKind;
use dioxus::prelude::*;

use crate::notes;
use crate::state::{AfterClose, AppMode, UiState};

#[derive(Props, Clone, PartialEq)]
pub struct NotePanelProps {
    target: notes::NoteTarget,
}

/// 루트에서 `ui.note`가 열려 있으면 key=대상으로 마운트한다(대상 바뀌면 재마운트).
pub fn NotePanel(p: NotePanelProps) -> Element {
    let mut ui = use_context::<UiState>();
    let target = p.target;
    // 모달 문서는 open_target이 열기 시점에 note_docs에 등록하고 target.id에 키를 싣는다(P6·Q8).
    let Some(doc_id) = target.id else { return rsx! {} };
    let cfg = use_hook(notes::read_settings);
    let is_meeting = target.kind == NoteKind::Meeting;
    let is_weekly = target.kind == NoteKind::Weekly;
    let mut reflect = use_signal(move || is_meeting && cfg.reflect);
    let mut status = use_signal(|| None::<Result<String, String>>);
    use_drop(move || {
        // 확정은 close가 이미 했다 — 드롭 시점엔 디스패치하지 않고 등록만 해제.
        // 단, 같은 id로 워크스페이스 문서가 다시 등록된 경우(↗ 메모 화면 — from_note가
        // 노트 id를 그대로 쓴다)엔 건드리지 않는다. 드롭은 ui.note가 None이 된 다음
        // 렌더에서 늦게 돌기 때문이다.
        ui.note_docs.with_mut(|m| {
            if m.get(&doc_id).is_some_and(|d| d.in_modal) {
                m.remove(&doc_id);
            }
        });
    });

    // 닫기 = 확정 → 문서 제거 → 모달 닫기 → 후속.
    let mut close = move |after: AfterClose| {
        if !notes::finalize_doc(&mut ui, doc_id, Some(*reflect.peek()), false) {
            status.set(Some(Err("저장하지 못해 닫지 않았습니다 — 다시 시도하세요".into())));
            return;
        }
        let saved = ui.note_docs.peek().get(&doc_id).and_then(|d| d.note.clone());
        ui.note_docs.with_mut(|m| {
            m.remove(&doc_id);
        });
        ui.note.set(None);
        if let AfterClose::SwitchToNotes(open) = after {
            ui.app_mode.set(AppMode::Notes);
            // 메모 화면에서 열기(↗): 방금 확정한 노트를 탭으로. 빈 노트로 지워졌으면 전환만.
            if let (Some(_), Some(n)) = (open, saved) {
                notes::open_target(&mut ui, notes::NoteTarget::from_note(&n));
            }
        }
    };
    // 외부(모드 전환)의 닫기 요청.
    use_effect(move || {
        // read 보유자가 if-let 본문까지 살아 set과 복차 대출이 되지 않게 값부터 뽑는다.
        let req = *ui.note_close.read();
        if let Some(after) = req {
            ui.note_close.set(None);
            close(after);
        }
    });

    let Some(doc) = ui.note_docs.read().get(&doc_id).cloned() else { return rsx! {} };
    let head = match target.kind {
        NoteKind::Meeting => format!("회의 노트 · {}", target.title),
        NoteKind::Weekly => format!(
            "주간보고 · {} ~ {}",
            target.date.format("%Y-%m-%d"),
            (target.date + application::chrono::Duration::days(6)).format("%m-%d")
        ),
        NoteKind::Daily => format!("업무일지 · {}", target.date.format("%Y-%m-%d (%a)")),
        NoteKind::Memo => format!("메모 · {}", if target.title.is_empty() { "새 메모" } else { &target.title }),
    };
    let sub = if is_meeting { target.when.clone() } else { String::new() };
    let dirty = doc.is_dirty();
    let has_note = doc.note.is_some();
    let body_now = doc.latest.clone();
    let t_regen = target.clone();
    let _t_del = target.clone();
    let mut set_body = move |text: String| {
        ui.note_docs.with_mut(|m| {
            if let Some(x) = m.get_mut(&doc_id) {
                let seq = x.set_doc.as_ref().map_or(1, |(n, _)| n + 1);
                x.set_doc = Some((seq, text.clone()));
                x.latest = text;
                x.last_change = Some(std::time::Instant::now());
                x.unfinalized = true;
            }
        });
    };

    rsx! {
        div { class: "modal-overlay",
            onclick: move |_| close(AfterClose::Nothing),
            div { class: "help notepanel np-wide", role: "dialog", "aria-label": "{head}", "data-testid": "note-panel",
                onclick: move |e| e.stop_propagation(),
                div { class: "settings-head",
                    div { class: "np-headtext",
                        span { class: "settings-title", crate::icons::IcMemo {}, " {head}" }
                        if !sub.is_empty() {
                            span { class: "set-hint", "{sub}" }
                        }
                    }
                    button { class: "btn", title: "메모 화면에서 열기 (⌘⇧M)", "data-testid": "note-open-ws",
                        onclick: move |_| close(AfterClose::SwitchToNotes(Some(doc_id))), crate::icons::IcExternal {}, "메모 화면" }
                    button { class: "settings-close", title: "닫기 (Esc)", "aria-label": "닫기",
                        onclick: move |_| close(AfterClose::Nothing), "✕" }
                }
                crate::components::note_editor::NoteEditor {
                    doc_id,
                    visible: true,
                    start_view: has_note,
                    set_doc: doc.set_doc.clone(),
                    on_change: move |d: String| ui.note_docs.with_mut(|m| {
                        if let Some(x) = m.get_mut(&doc_id) {
                            x.latest = d;
                            x.last_change = Some(std::time::Instant::now());
                            x.unfinalized = true;
                        }
                    }),
                    on_escape: move |_| close(AfterClose::Nothing),
                    on_status: move |s| status.set(Some(s)),
                }
                div { class: "np-foot",
                    crate::components::issue_hub::IssueChips { text: body_now.clone() }
                    if is_meeting {
                        label { class: "np-check",
                            input { r#type: "checkbox", "data-testid": "note-reflect",
                                checked: *reflect.read(),
                                onchange: move |e| reflect.set(e.checked()) }
                            span { "Google 일정 메모에 반영" }
                            span { class: "set-hint", "닫을 때·‘지금 반영’에서만 · 첨부는 이름만 · 참석자에게 보입니다" }
                        }
                    }
                }
                div { class: "np-actions",
                    if is_weekly {
                        button { class: "btn", "data-testid": "weekly-regenerate",
                            title: "이 주의 일정·노트·할 일로 초안을 다시 만듭니다(⌘Z로 되돌릴 수 없음 — 편집기 문서를 교체)",
                            onclick: move |_| {
                                set_body(crate::weekly::generate(t_regen.date, &ui.calendars.peek()));
                                status.set(Some(Ok("초안을 다시 만들었습니다".into())));
                            },
                            "초안 다시 만들기" }
                        button { class: "btn", "data-testid": "weekly-copy", title: "본문을 클립보드로",
                            onclick: move |_| {
                                let text = ui.note_docs.peek().get(&doc_id).map(|d| d.latest.clone()).unwrap_or_default();
                                match crate::external::copy_text(&text) {
                                    Ok(()) => status.set(Some(Ok("클립보드에 복사했습니다".into()))),
                                    Err(e) => status.set(Some(Err(format!("복사 실패: {e}")))),
                                }
                            },
                            "복사" }
                    }
                    if has_note {
                        button { class: "btn danger", "data-testid": "note-delete",
                            onclick: move |_| {
                                let cur = ui.note_docs.peek().get(&doc_id).and_then(|d| d.note.clone());
                                if let Some(n) = cur {
                                    // 휴지통(soft delete) — 워크스페이스 delete_note와 같은 갱신 신호.
                                    // 첨부·버전은 남겨 복원 가능, Google 반영 본문은 건드리지 않는다.
                                    match crate::context::ctx().service.dispatch(application::AppCommand::MoveNoteToTrash(n.id)) {
                                        Ok(application::CommandEffect::Applied(true)) => {
                                            notes::reload_marks(&mut ui);
                                            ui.bump_org_rev();
                                        }
                                        Ok(_) => status.set(Some(Err("이미 휴지통에 있는 메모입니다".into()))),
                                        Err(e) => status.set(Some(Err(format!("삭제 실패: {e}")))),
                                    }
                                    ui.note_docs.with_mut(|m| {
                                        m.remove(&doc_id);
                                    });
                                    ui.note.set(None);
                                    // 목록·워크스페이스 사이드바가 지운 노트를 빼도록 리비전 +1
                                    // (Task 9 리뷰 반영 — 워크스페이스 delete_note와 같은 갱신 신호).
                                    ui.bump_note_rev();
                                }
                            },
                            "삭제" }
                    }
                    match status.read().clone() {
                        Some(Ok(m)) => rsx! { span { class: "acct-status ok", role: "status", "✓ {m}" } },
                        Some(Err(e)) => rsx! { span { class: "acct-status err", role: "alert", crate::icons::IcAlert {}, " {e}" } },
                        None => rsx! { span { class: "set-hint np-hint",
                            if dirty { "● 저장 전 — 1초 뒤 자동 저장" } else { "자동 저장됨 · 마크다운 · 이미지는 끌어 놓거나 붙여넣기" } } },
                    }
                    button { class: "btn primary", "data-testid": "note-save",
                        title: "지금 확정(할 일 연동·Google 반영 포함, 창은 유지)",
                        onclick: move |_| {
                            if notes::finalize_doc(&mut ui, doc_id, Some(*reflect.peek()), true) {
                                status.set(Some(Ok("반영했습니다".into())));
                            }
                        },
                        "지금 반영" }
                }
            }
        }
    }
}

/// 회의 노트 시작 버튼 라벨 — 노트가 있으면 "노트 열기".
pub fn meeting_button_label(has: bool) -> &'static str {
    if has { "노트 열기" } else { "회의 노트" }
}
