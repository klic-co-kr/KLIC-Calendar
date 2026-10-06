//! 워크스페이스 분류 UI — 폴더 트리·태그 섹션·폴더 선택·태그 편집(스펙 2026-10-02 §3).
//! 데이터는 호출자가 memo로 읽어 props로 내린다(목록 리비전 `note_rev`에만 반응, Q9).

#![allow(non_snake_case)]

use application::{AppCommand, CommandEffect, FolderFilter, FolderId, FolderTree, TagCount};
use dioxus::prelude::*;

use crate::context;
use crate::notes;
use crate::state::UiState;

pub fn load_tree() -> FolderTree {
    match context::ctx().service.dispatch(AppCommand::ListFolders) {
        Ok(CommandEffect::Folders(t)) => t,
        _ => FolderTree::default(),
    }
}

pub fn load_tags() -> Vec<TagCount> {
    match context::ctx().service.dispatch(AppCommand::ListTags) {
        Ok(CommandEffect::Tags(t)) => t,
        _ => Vec::new(),
    }
}

/// 분류 명령 실행 — 성공이면 목록·분류 리비전 +1. 대상 없음(`Applied(false)`)은 조용히(스펙 §4).
pub fn run(mut ui: UiState, cmd: AppCommand) -> bool {
    match context::ctx().service.dispatch(cmd) {
        Ok(CommandEffect::Applied(false)) => false,
        Ok(_) => {
            ui.bump_note_rev(); // 목록·배지
            ui.bump_org_rev(); // 편집기 머리줄
            true
        }
        Err(e) => {
            ui.error.set(Some(e.to_string()));
            false
        }
    }
}

/// 노트의 현재 태그(DB 최신) — 편집기를 열 때 1회 읽는 초기값. 캐시(row_tags)로 초기화하면 다른 곳에서
/// 바뀐 태그를 전량 교체로 지운다(검토 3). 조회 실패·노트 없음은 `None` — 빈 목록으로 위장하면
/// 편집기 "완료"가 실제 태그를 전부 지운다(SetNoteTags는 전량 교체, 검토 fix 1-2).
pub fn current_tags(id: application::NoteId) -> Option<Vec<String>> {
    tags_of(context::ctx().service.dispatch(AppCommand::GetNoteMeta { id }))
}

/// `GetNoteMeta` 결과 → 태그. 성공·노트 있음만 `Some`.
pub fn tags_of(r: Result<CommandEffect, application::AppError>) -> Option<Vec<String>> {
    match r {
        Ok(CommandEffect::NoteMeta(Some(m))) => Some(m.tags),
        _ => None,
    }
}

#[derive(Props, Clone, PartialEq)]
pub struct NameEditorProps {
    pub hint: &'static str,
    /// 처음 한 번만 넣는 초기값(비제어 입력 — 한글 조합 중 value 바인딩이 음절을 지운다).
    pub initial: String,
    pub on_commit: EventHandler<String>,
    pub on_cancel: EventHandler<()>,
}

/// 폴더 이름 입력칸 — 비제어, IME 조합 중 Enter 무시, 언마운트 시 포커스·조합 플래그 해제.
/// 커밋 성공 시 부모가 이 컴포넌트를 내려서(use_drop) 플래그가 풀린다. 실패하면 열린 채 유지된다.
pub fn NameEditor(p: NameEditorProps) -> Element {
    let mut ui = use_context::<UiState>();
    // 여러 입력칸이 동시에 열릴 수 있다(레일 ＋ 팝오버와 네비 편집) — 포커스를 가진 칸 수로 게이트를 센다.
    let focused = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(false)));
    let (f_focus, f_blur, f_drop) = (focused.clone(), focused.clone(), focused.clone());
    // commit용 사본일 뿐 렌더에서 읽지 않는다 — 재렌더·DOM value 덮어쓰기가 없다.
    let mut draft = use_signal(|| p.initial.clone());
    use_drop(move || {
        // 포커스를 쥔 채 내려갈 때만 한 칸 반납 — 다른 칸이 아직 포커스면 게이트를 유지한다.
        if f_drop.replace(false) && release_name_focus() {
            ui.set_input_focused(false);
        }
        ui.set_composing(false);
    });
    let on_commit = p.on_commit;
    let on_cancel = p.on_cancel;
    rsx! {
        input { class: "nw-org-input", placeholder: "{p.hint}", initial_value: "{p.initial}", autofocus: true,
            oninput: move |e| draft.set(e.value()),
            onkeydown: move |e| {
                if e.is_composing() { return; }
                match e.key() {
                    Key::Enter => on_commit.call(draft.peek().clone()),
                    Key::Escape => on_cancel.call(()),
                    _ => {}
                }
            },
            onfocus: move |_| {
                if !f_focus.replace(true) { NAME_FOCUS.fetch_add(1, Ordering::Relaxed); }
                ui.set_input_focused(true);
            },
            onblur: move |_| {
                if f_blur.replace(false) && release_name_focus() { ui.set_input_focused(false); }
                ui.set_composing(false);
            },
            oncompositionstart: move |_| ui.set_composing(true),
            oncompositionend: move |_| ui.set_composing(false),
        }
    }
}

use std::sync::atomic::{AtomicUsize, Ordering};
/// 현재 포커스를 가진 NameEditor 수.
static NAME_FOCUS: AtomicUsize = AtomicUsize::new(0);
/// 한 칸 반납 — 마지막 칸이면 true(전역 게이트를 내려도 된다).
fn release_name_focus() -> bool {
    NAME_FOCUS.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| Some(n.saturating_sub(1))).map_or(true, |prev| prev <= 1)
}

#[derive(Clone, Copy, PartialEq)]
enum Edit {
    New(Option<FolderId>),
    Rename(FolderId),
}

/// 메모 행을 붙잡은 끌기 상태 — 붙잡은 노트와 그 노트의 현재 폴더(같은 폴더 드롭은 무시).
#[derive(Clone, Copy, PartialEq)]
pub struct NoteDrag {
    pub id: application::NoteId,
    pub folder: Option<FolderId>,
}

#[derive(Props, Clone, PartialEq)]
pub struct NoteNavProps {
    pub drag: Signal<Option<NoteDrag>>,
    pub over: Signal<Option<Option<FolderId>>>,
    pub tree: FolderTree,
    /// 활성 필터 — 값 props.
    pub filter: application::NoteFilter,
    pub icons: notes::FolderIcons,
    /// 워크스페이스 Escape 순번 — 값이 바뀌면 메뉴·이동·삭제 확인·이름 입력·아이콘 대화상자를 닫는다.
    #[props(default)]
    pub esc: u64,
    pub on_icon: EventHandler<(FolderId, String)>,
    /// 아이콘 대화상자 상태 — 워크스페스가 소유(레일 타일 더블클릭과 ⋯ 메뉴가 함께 연다).
    pub icon_dlg: Signal<Option<FolderId>>,
    /// 휴지통 패널 열림 — 워크스페이스가 소유(레일 하단 타일이 연다).
    pub trash_open: Signal<bool>,
}

/// 네비바 폴더 영역 — 제목(전체/미분류/선택 폴더의 최상위 조상) + 하위 폴더 트리.
/// 하위 폴더를 골라도 제목·트리는 항상 `root_of(선택)` 기준이다(스펙 §8 B2).
pub fn NoteNav(p: NoteNavProps) -> Element {
    let esc = p.esc;
    let mut drag = p.drag;
    let mut over = p.over;
    let mut ui = use_context::<UiState>();
    let mut menu = use_signal(|| None::<FolderId>);
    let mut moving = use_signal(|| None::<FolderId>);
    let mut confirm = use_signal(|| None::<FolderId>);
    let mut edit = use_signal(|| None::<Edit>);
    let mut trash_open = p.trash_open;
    // 휴지통 정렬 — 0 삭제일(최근 먼저), 1 삭제일(오래된 먼저), 2 제목. 패널을 닫아도 유지.
    let mut trash_sort = use_signal(|| 0u8);
    let mut trash = use_signal(|| Vec::<application::TrashEntry>::new());
    let mut icon_dlg = p.icon_dlg;
    let pcfg = crate::privacy::load();
    use_effect(use_reactive!(|(esc,)| {
        let _ = esc;
        if menu.peek().is_some() { menu.set(None); }
        if moving.peek().is_some() { moving.set(None); }
        if confirm.peek().is_some() { confirm.set(None); }
        if icon_dlg.peek().is_some() { icon_dlg.set(None); }
        if edit.peek().is_some() { edit.set(None); }
        if *trash_open.peek() { trash_open.set(false); }
    }));
    let reload_trash = move |trash: &mut Signal<Vec<application::TrashEntry>>| {
        if let Ok(CommandEffect::Trash(list)) = context::ctx().service.dispatch(AppCommand::ListTrash { limit: 200, offset: 0 }) {
            trash.set(list);
        }
    };
    // 패널이 열릴 때(레일 타일) · 열려 있는 동안 분류 리비전이 바뀔 때 목록을 다시 읽는다.
    use_effect(move || {
        let _ = ui.note_org_rev.read();
        if *trash_open.read() {
            let mut t = trash;
            reload_trash(&mut t);
        }
    });
    let tree = p.tree.clone();
    let cur = p.filter.folder;
    let root = match cur {
        FolderFilter::Folder(id) => notes::root_of(&tree, id),
        _ => None,
    };
    // 표시 루트가 바뀌면 이전 루트의 메뉴·확인·이동·이름 편집·아이콘 대화상자 상태를 버린다(재선택 시 되살아남 방지).
    use_effect(use_reactive!(|(root,)| {
        let _ = root;
        if menu.peek().is_some() { menu.set(None); }
        if moving.peek().is_some() { moving.set(None); }
        if confirm.peek().is_some() { confirm.set(None); }
        if icon_dlg.peek().is_some() { icon_dlg.set(None); }
        if edit.peek().is_some() { edit.set(None); }
    }));
    let root_entry = root.and_then(|r| tree.entries.iter().find(|e| e.folder.id == r).cloned());
    let (title, count): (String, u32) = match (cur, &root_entry) {
        (FolderFilter::Unfiled, _) => ("미분류".to_string(), tree.unfiled),
        (FolderFilter::Folder(_), Some(e)) => (crate::privacy::mask_text(&e.folder.name, &pcfg), e.note_count),
        _ => ("전체".to_string(), tree.total), // 전체, 또는 트리에서 사라진 id(스펙 m12)
    };
    let root_raw = root_entry.as_ref().map(|e| e.folder.name.clone()).unwrap_or_default();
    let mut pick = move |f: FolderFilter| {
        let next = notes::select_folder(&ui.note_filter.peek(), f);
        ui.note_filter.set(next);
    };
    let raw_name = {
        let t = tree.clone();
        move |id: FolderId| t.entries.iter().find(|e| e.folder.id == id).map(|e| e.folder.name.clone()).unwrap_or_default()
    };
    // 폴더 ⋯ 메뉴 — 루트(제목)와 하위 폴더 행이 공유한다. `with_icon`은 루트에서만 true.
    let menu_view = {
        let tree = tree.clone();
        move |id: FolderId, with_icon: bool| -> Element {
            let (kids, direct) = notes::delete_summary(&tree, id);
            let exclude: Vec<FolderId> = notes::subtree_ids(&tree, id).into_iter().collect();
            let parent = tree.entries.iter().find(|e| e.folder.id == id).and_then(|e| e.folder.parent_id);
            let t2 = tree.clone();
            rsx! {
                div { class: "nw-menu", role: "menu",
                    button { role: "menuitem", onclick: move |_| { menu.set(None); edit.set(Some(Edit::New(Some(id)))); }, "하위 폴더 추가" }
                    button { role: "menuitem", onclick: move |_| { menu.set(None); edit.set(Some(Edit::Rename(id))); }, "이름 변경" }
                    if with_icon {
                        button { role: "menuitem", onclick: move |_| { menu.set(None); icon_dlg.set(Some(id)); }, "아이콘 변경…" }
                    }
                    button { role: "menuitem", onclick: move |_| moving.set(Some(id)), "위치 이동…" }
                    if *moving.read() == Some(id) {
                        div { class: "nw-dialog", role: "dialog",
                            div { class: "nw-dialog-head", "위치 이동" }
                            FolderPicker { tree: t2.clone(), current: parent, exclude: exclude.clone(),
                                on_pick: move |to: Option<FolderId>| {
                                    moving.set(None);
                                    menu.set(None);
                                    run(ui, AppCommand::MoveFolder { id, new_parent: to });
                                },
                            }
                            div { class: "nw-dialog-actions",
                                button { onclick: move |_| moving.set(None), "취소" }
                            }
                        }
                    }
                    if *confirm.read() == Some(id) {
                        button { role: "menuitem", class: "danger",
                            onclick: move |_| {
                                confirm.set(None);
                                menu.set(None);
                                if run(ui, AppCommand::DeleteFolder { id }) {
                                    let f = ui.note_filter.peek().clone();
                                    ui.note_filter.set(notes::filter_after_delete(&f, id));
                                }
                            },
                            "삭제 — 하위 {kids}개·노트 {direct}개가 상위로 이동"
                        }
                    } else {
                        button { role: "menuitem", onclick: move |_| confirm.set(Some(id)), "삭제…" }
                    }
                }
            }
        }
    };
    let subs: Vec<application::FolderEntry> = match root {
        Some(r) => {
            let ids = notes::subtree_ids(&tree, r);
            tree.entries.iter().filter(|e| e.folder.id != r && ids.contains(&e.folder.id)).cloned().collect()
        }
        None => Vec::new(),
    };
    // 하위 폴더 접기 — 접힌 폴더의 자손은 목록에서 숨긴다(세션 한정, 저장하지 않음).
    // kid_parents는 필터 "이전" 목록에서 계산한다 — 접은 뒤에도 캐럿이 남아 펼 수 있어야 한다.
    let mut collapsed = use_signal(std::collections::HashSet::<FolderId>::new);
    let kid_parents: std::collections::HashSet<FolderId> = subs.iter().filter_map(|e| e.folder.parent_id).collect();
    let has_kids = |id: FolderId| kid_parents.contains(&id);
    let parent_of: std::collections::HashMap<FolderId, Option<FolderId>> =
        subs.iter().map(|e| (e.folder.id, e.folder.parent_id)).collect();
    let subs: Vec<application::FolderEntry> = subs.into_iter().filter(|e| {
        let mut p = e.folder.parent_id;
        while let Some(a) = p {
            if collapsed.peek().contains(&a) { return false; }
            p = parent_of.get(&a).copied().flatten();
        }
        true
    }).collect();
    let renaming_root = root.is_some() && *edit.read() == root.map(Edit::Rename);
    rsx! {
        div { class: "nw-nav", "data-testid": "folder-tree",
            div { class: "nw-nav-head", "data-testid": "nav-title",
                if renaming_root {
                    NameEditor { hint: "폴더 이름", initial: root_raw.clone(),
                        on_commit: move |name: String| {
                            if let Some(r) = root {
                                if run(ui, AppCommand::RenameFolder { id: r, name }) { edit.set(None); }
                            }
                        },
                        on_cancel: move |_| edit.set(None),
                    }
                } else {
                    span { class: "nw-nav-title", "{title}" }
                    span { class: "nw-badge", "{count}" }
                    if let Some(r) = root {
                        button { class: "nw-item-more nw-nav-more", "aria-label": "폴더 메뉴", "data-testid": "nav-menu",
                            onclick: move |_| { confirm.set(None); moving.set(None); menu.set(if *menu.peek() == Some(r) { None } else { Some(r) }); },
                            crate::icons::IcDots {}
                        }
                    }
                }
            }
            if let Some(r) = root {
                if *menu.read() == Some(r) { {menu_view(r, true)} }
                if *edit.read() == Some(Edit::New(Some(r))) {
                    NameEditor { hint: "하위 폴더 이름", initial: String::new(),
                        on_commit: move |name: String| {
                            if run(ui, AppCommand::CreateFolder { name, parent: Some(r) }) { edit.set(None); }
                        },
                        on_cancel: move |_| edit.set(None),
                    }
                }
            }
            for e in subs {
                {
                    let id = e.folder.id;
                    let on = cur == FolderFilter::Folder(id);
                    let pad = 8 + (e.depth.saturating_sub(1)) * 14;
                    let hue = notes::folder_hue(id);
                    let label = crate::privacy::mask_text(&e.folder.name, &pcfg);
                    let hot = drag.read().is_some() && *over.read() == Some(Some(id));
                    let init = raw_name(id);
                    rsx! {
                        div { key: "{id}", class: "nw-fold-row",
                            if *edit.read() == Some(Edit::Rename(id)) {
                                div { style: "padding-left: {pad}px; flex: 1",
                                    NameEditor { hint: "폴더 이름", initial: init.clone(),
                                        on_commit: move |name: String| { if run(ui, AppCommand::RenameFolder { id, name }) { edit.set(None); } },
                                        on_cancel: move |_| edit.set(None),
                                    }
                                }
                            } else {
                                button { class: fold_class(on, hot), style: "padding-left: {pad}px",
                                    onclick: move |_| pick(FolderFilter::Folder(id)),
                                    onmouseenter: move |_| { if drag.peek().is_some() { over.set(Some(Some(id))); } },
                                    onmousemove: move |_| { if drag.peek().is_some() && *over.peek() != Some(Some(id)) { over.set(Some(Some(id))); } },
                                    onmouseleave: move |_| { if *over.peek() == Some(Some(id)) { over.set(None); } },
                                    onmouseup: move |_| drop_note(ui, drag, over, Some(id)),
                                    if has_kids(id) {
                                        button { class: if collapsed.read().contains(&id) { "nw-fold-caret open" } else { "nw-fold-caret" },
                                            "aria-label": "하위 폴더 접기·펼치기",
                                            onclick: move |e| {
                                                e.stop_propagation();
                                                let mut c = collapsed.peek().clone();
                                                if !c.remove(&id) { c.insert(id); }
                                                collapsed.set(c);
                                            },
                                            crate::icons::IcChevronRight {}
                                        }
                                    }
                                    span { class: "nw-fold-dot", style: "background: hsl({hue} 55% 55%)" }
                                    span { class: "nw-fold-name", "{label}" }
                                    span { class: "nw-badge", "{e.note_count}" }
                                }
                                button { class: "nw-item-more", "aria-label": "폴더 메뉴",
                                    onclick: move |_| { confirm.set(None); moving.set(None); menu.set(if *menu.peek() == Some(id) { None } else { Some(id) }); },
                                    crate::icons::IcDots {}
                                }
                            }
                            if *menu.read() == Some(id) { {menu_view(id, false)} }
                            if *edit.read() == Some(Edit::New(Some(id))) {
                                div { style: "padding-left: {pad + 14}px",
                                    NameEditor { hint: "하위 폴더 이름", initial: String::new(),
                                        on_commit: move |name: String| { if run(ui, AppCommand::CreateFolder { name, parent: Some(id) }) { edit.set(None); } },
                                        on_cancel: move |_| edit.set(None),
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // 휴지통 — 레일 하단 타일이 연다(스펙 배치 3 §4). 복원·완전삭제·비우기.
            if *trash_open.read() {
                // 사이드바 안 패널 — 중앙 모달(.nw-dialog)이 본문을 가리고 280px로 넘쳤다(실측).
                div { class: "nw-trash-panel", role: "dialog", "aria-label": "휴지통", "data-testid": "trash-dialog",
                    div { class: "nw-trash-head",
                        crate::icons::IcTrash {}
                        span { "휴지통" }
                        span { class: "nw-chip-n", "{trash.read().len()}" }
                    }
                    if trash.read().is_empty() {
                        div { class: "nw-trash-empty", "비어 있습니다" }
                    }
                    if !trash.read().is_empty() {
                        button { class: "nw-trash-btn", "data-testid": "trash-sort", title: "정렬 전환",
                            onclick: move |_| { let v = (*trash_sort.peek() + 1) % 3; trash_sort.set(v); },
                            crate::icons::IcArrowUpDown {} {match *trash_sort.read() { 0 => "삭제일 ↓", 1 => "삭제일 ↑", _ => "제목" }}
                        }
                    }
                    for e in sorted_trash(&trash.read(), *trash_sort.read()).iter() {
                        {
                            let id = e.note.id;
                            let label = crate::privacy::mask_text(&crate::note_tabs::display_title(&e.note), &pcfg);
                            let when = e.deleted_at.with_timezone(&context::ctx().view_tz.tz()).format("%m-%d").to_string();
                            rsx! {
                                div { key: "{id}", class: "nw-trash-row",
                                    span { class: "nw-fold-name", title: "{label}", "{label}" }
                                    span { class: "nw-badge", "{when}" }
                                    button { class: "nw-item-more", title: "복원",
                                        onclick: move |_| {
                                            notes::restore_from_trash(&mut ui, id);
                                            reload_trash(&mut trash);
                                        },
                                        "↩"
                                    }
                                    button { class: "nw-item-more danger", title: "완전 삭제(되돌릴 수 없음)",
                                        onclick: move |_| {
                                            if let Some(n) = trash.read().iter().find(|x| x.note.id == id).map(|x| x.note.clone()) {
                                                notes::purge_note(&mut ui, &n);
                                            }
                                            reload_trash(&mut trash);
                                        },
                                        "✕"
                                    }
                                }
                            }
                        }
                    }
                    div { class: "nw-trash-actions",
                        if !trash.read().is_empty() {
                            button { class: "nw-trash-btn danger", onclick: move |_| {
                                notes::empty_trash(&mut ui);
                                reload_trash(&mut trash);
                            }, "비우기" }
                        }
                        button { class: "nw-trash-btn", onclick: move |_| trash_open.set(false), "닫기" }
                    }
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
pub struct TagSectionProps {
    pub tags: Vec<TagCount>,
    pub filter: application::NoteFilter,
}

/// 오늘의 할 일(배치 4 §9) — 전 노트 미체크 체크박스. 클릭하면 그 노트를 열고 그 줄로.
/// 대상은 최근 500건(호버·완성과 같은 근사) — 헤더 개수도 그 범위 안의 센 값이다.
pub fn TaskSection() -> Element {
    let mut ui = use_context::<UiState>();
    // 분류 리비전 + 저장 확정 때 다시 본다 — 키 입력마다 500건 조회가 돌지 않게(NoteLinks 관례).
    let _ = ui.note_org_rev.read();
    let _ = ui.note_rev.read();
    let all = crate::notes::recent_notes_cached();
    let tasks = crate::notes::open_tasks(&all, 3);
    if tasks.is_empty() {
        return rsx! {};
    }
    let pcfg = crate::privacy::load();
    let mut open = use_signal(|| true);
    let arrow = if *open.read() { "▾" } else { "▸" };
    rsx! {
        div { class: "nw-org", "data-testid": "task-section",
            button { class: "nw-org-head", title: "최근 500개 메모의 미체크 항목",
                onclick: move |_| { let v = !*open.peek(); open.set(v); },
                "{arrow} 할 일 {tasks.len()}" }
            if *open.read() {
            div { class: "nw-chips nw-chips-scroll",
                for (id, off, text) in tasks.into_iter().take(12) {
                    {
                        let label = crate::privacy::mask_text(&text, &pcfg);
                        let note = all.iter().find(|n| n.id == id).cloned();
                        let already_open = ui.note_tabs.peek().contains(id);
                        rsx! {
                            button { key: "{id}-{off}", class: "nw-chip", title: "{label} — 노트에서 열기",
                                onclick: move |_| {
                                    if let Some(n) = &note {
                                        // 그 줄로 — 커서 기억 KV를 빌린다. 이미 열린 탭은 ready 복원이
                                        // 없어 소용없으니 원래 커서를 지키고 열기만 한다(적대검토).
                                        if !already_open {
                                            crate::notes::write_note_cursor(&n.id, off as u64);
                                        }
                                        notes::open_target(&mut ui, notes::NoteTarget::from_note(n));
                                    }
                                },
                                crate::icons::IcCheckSquare {}
                            }
                        }
                    }
                }
            }
            } // if open
        }
    }
}

/// 연결 없음 노트(구 "고아"/"미분류", 배치 4 §10) — 위키링크로 이어지지 않은 메모. 레일의 "미분류"(폴더 없는 노트)와 뜻이 다르다. 클릭하면 연결될 기회를 준다(열기).
/// 대상은 최근 500건(호버·완성과 같은 근사).
pub fn OrphanSection() -> Element {
    let mut ui = use_context::<UiState>();
    let _ = ui.note_org_rev.read();
    let _ = ui.note_rev.read();
    let all = crate::notes::recent_notes_cached();
    let orphans: Vec<_> = crate::notes::orphan_notes(&all)
        .into_iter()
        .filter_map(|id| all.iter().find(|n| n.id == id).cloned())
        .collect();
    if orphans.is_empty() {
        return rsx! {};
    }
    let pcfg = crate::privacy::load();
    // 기본 닫음 — 링크 없는 메모가 많으면 소음(실사용 피드백).
    let mut open = use_signal(|| false);
    let arrow = if *open.read() { "▾" } else { "▸" };
    rsx! {
        div { class: "nw-org", "data-testid": "orphan-section",
            button { class: "nw-org-head", title: "위키링크로 이어지지 않은 메모(연결 없음) — 연결하면 검색·백링크가 살아난다",
                onclick: move |_| { let v = !*open.peek(); open.set(v); },
                "{arrow} 연결 없음 {orphans.len()}" }
            if *open.read() {
            div { class: "nw-chips nw-chips-scroll",
                for n in orphans.into_iter().take(12) {
                    {
                        let label = crate::privacy::mask_text(&crate::note_tabs::display_title(&n), &pcfg);
                        rsx! {
                            button { key: "{n.id}", class: "nw-chip", title: "{label} 열기",
                                onclick: move |_| notes::open_target(&mut ui, notes::NoteTarget::from_note(&n)),
                                crate::icons::IcCircle {}" {label}"
                            }
                        }
                    }
                }
            }
            } // if open
        }
    }
}

pub fn TagSection(p: TagSectionProps) -> Element {
    let mut ui = use_context::<UiState>();
    // 표시 전용 이름 마스킹 — 태그 이름도 노트 제목과 같은 정책(2026-10-02 최종 리뷰 판정). key는 원문.
    let pcfg = crate::privacy::load();
    let mut open = use_signal(|| true); // F10
    // 태그 관리(배치 5 §3) — 더블클릭 이름 바꾸기, ✕ 삭제(전 노트 대상).
    let mut renaming = use_signal(|| None::<String>);
    let mut confirming = use_signal(|| None::<String>);
    let cur = p.filter.tag.clone();
    // 활성 필터 태그가 GC로 목록에서 사라져도 칩(개수 0)을 남겨 해제할 수 있게 한다(검토 5).
    let mut shown = p.tags.clone();
    if let Some(c) = cur.as_ref() {
        if !shown.iter().any(|t| t.name.eq_ignore_ascii_case(c)) {
            shown.insert(0, TagCount { name: c.clone(), count: 0 });
        }
    }
    if shown.is_empty() {
        // 빈 상태도 섹션을 보여준다 — 입구가 사라지면 기능이 존재하지 않는 것처럼 보인다(2026-10-06 사용자 보고).
        return rsx! {
            div { class: "nw-org", "data-testid": "tag-section",
                button { class: "nw-org-head", onclick: move |_| { let v = !*open.peek(); open.set(v); }, "태그" }
                if *open.read() {
                    div { class: "nw-org-empty",
                        title: "노트 목록의 ⋯ 메뉴 「태그 편집…」 또는 편집기 메타 「＋ 태그」로 추가",
                        "아직 태그가 없습니다 — 노트 ⋯ 메뉴의 「태그 편집…」으로 추가"
                    }
                }
            }
        };
    }
    rsx! {
        div { class: "nw-org", "data-testid": "tag-section",
            button { class: "nw-org-head", onclick: move |_| { let v = !*open.peek(); open.set(v); }, "태그" }
            if *open.read() {
            if let Some(old) = renaming.read().clone() {
                // 이름 바꾸기 — 전 노트 대상(RenameTag).
                div { class: "nw-rail-pop", role: "dialog", "aria-label": "태그 이름 바꾸기",
                    NameEditor { hint: "새 태그 이름", initial: old.clone(),
                        on_commit: move |name: String| {
                            if run(ui, application::AppCommand::RenameTag { from: old.clone(), to: name.clone() }) {
                                renaming.set(None);
                            } else {
                                ui.notice.set(Some(format!("\"{name}\"(으)로 바꿀 수 없습니다 — 이미 있는 이름이거나 대소문자만 다릅니다")));
                            }
                        },
                        on_cancel: move |_| renaming.set(None),
                    }
                }
            }
            {
                let cur_now = cur.clone();
                if let Some(tag) = confirming.read().clone() {
                    // 삭제 확인 — 모든 메모에서 태그가 떼어진다.
                    return rsx! { div { class: "nw-dialog", role: "alertdialog", "aria-label": "태그 삭제",
                        div { class: "nw-dialog-head", "#{tag} 삭제" }
                        div { class: "nw-dialog-body", "이 태그를 모든 메모에서 떼어냅니다. 메모는 지우지 않습니다." }
                        div { class: "nw-dialog-actions",
                            button { onclick: move |_| {
                                let was_current = cur_now.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(&tag));
                                let _ = run(ui, application::AppCommand::DeleteTag { tag: tag.clone() });
                                confirming.set(None);
                                // 지운 태그로 걸린 필터면 풀어준다.
                                if was_current {
                                    ui.note_filter.set(application::NoteFilter::default());
                                }
                            }, "삭제" }
                            button { onclick: move |_| confirming.set(None), "취소" }
                        }
                    } };
                }
            }
            Fragment {}
            div { class: "nw-chips",
                for t in shown {
                    {
                        let on = cur.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(&t.name));
                        let name = t.name.clone();
                        let label = crate::privacy::mask_text(&name, &pcfg);
                        let del_name = t.name.clone();
                        let del_name2 = t.name.clone();
                        rsx! {
                            button { key: "{t.name}", class: if on { "nw-chip active" } else { "nw-chip" },
                                title: "클릭 — 필터 · 더블클릭 — 이름 바꾸기",
                                onclick: move |_| {
                                    let next = notes::toggle_tag(&ui.note_filter.peek(), &name);
                                    ui.note_filter.set(next);
                                },
                                ondoubleclick: move |_| {
                                    renaming.set(Some(del_name2.clone()));
                                    confirming.set(None);
                                },
                                onauxclick: move |e| {
                                    if e.trigger_button() == Some(dioxus::html::input_data::MouseButton::Auxiliary) {
                                        e.prevent_default();
                                        renaming.set(None);
                                        confirming.set(Some(del_name.clone()));
                                    }
                                },
                                span { class: "tag-dot", style: "background: hsl({notes::text_hue(&t.name)} 60% 55%)" }
                                "#{label} "
                                span { class: "nw-chip-n", "{t.count}" }
                                // 삭제 — 칩 우측 ✕(버튼 중첩 대신 같은 칩 위 mousedown+shift? 단순히 별도 칩).
                            }
                        }
                    }
                }
            }
            } // if open
        }
    }
}



#[derive(Props, Clone, PartialEq)]
pub struct FolderPickerProps {
    pub tree: FolderTree,
    pub current: Option<FolderId>,
    /// 선택 불가(폴더 이동 시 자기·자손).
    pub exclude: Vec<FolderId>,
    pub on_pick: EventHandler<Option<FolderId>>,
}

/// 폴더 선택 목록 — "미분류(루트)" + 트리. 현재 위치는 표시만.
pub fn FolderPicker(p: FolderPickerProps) -> Element {
    // 표시 전용 이름 마스킹 — 폴더 이름도 노트 제목과 같은 정책(2026-10-02 최종 리뷰 판정). key는 원문 id.
    let pcfg = crate::privacy::load();
    let on_pick = p.on_pick;
    rsx! {
        div { class: "nw-picker", role: "listbox",
            button { class: if p.current.is_none() { "nw-pick cur" } else { "nw-pick" },
                onclick: move |_| on_pick.call(None), "미분류(최상위)" }
            for e in p.tree.entries.iter().filter(|e| !p.exclude.contains(&e.folder.id)) {
                {
                    let id = e.folder.id;
                    let pad = 8 + (e.depth + 1) * 12;
                    let label = crate::privacy::mask_text(&e.folder.name, &pcfg);
                    rsx! {
                        button { key: "{id}", class: if p.current == Some(id) { "nw-pick cur" } else { "nw-pick" }, style: "padding-left: {pad}px",
                            onclick: move |_| on_pick.call(Some(id)), "{label}" }
                    }
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
pub struct TagEditorProps {
    pub initial: Vec<String>,
    /// 자동완성 후보(기존 태그).
    pub known: Vec<String>,
    pub on_save: EventHandler<Vec<String>>,
    pub on_cancel: EventHandler<()>,
}

/// 태그 칩 입력 — Enter·쉼표로 추가, 칩 ✕로 제거, 즉시 검증(R12). 자동완성은 datalist.
pub fn TagEditor(p: TagEditorProps) -> Element {
    let ui = use_context::<UiState>();
    let mut tags = use_signal(|| p.initial.clone());
    let mut input = use_signal(String::new);
    // 비제어 입력(폴더 이름 입력칸과 같은 이유: 한글 조합 중 value 바인딩 재렌더가 음절을 지운다).
    // 입력칸을 비워야 할 때는 key를 바꿔 새 요소로 교체한다.
    let mut gen = use_signal(|| 0u32);
    let mut err = use_signal(|| None::<String>);
    let list_id = use_hook(|| format!("tag-known-{}", application::NoteId::generate()));
    // 저장·취소로 부모가 이 편집기를 언마운트할 때 포커스 플래그 해제(검토 7).
    use_drop(move || {
        ui.set_input_focused(false);
        ui.set_composing(false);
    });
    let on_save = p.on_save;
    let on_cancel = p.on_cancel;
    let mut add = move || {
        let raw = input.peek().trim_end_matches(',').to_string();
        if raw.trim().is_empty() {
            return;
        }
        match application::normalize_tag(&raw) {
            Ok(t) => {
                if !tags.peek().iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                    tags.write().push(t);
                }
                input.set(String::new());
                gen += 1;
                err.set(None);
            }
            Err(e) => err.set(Some(e)),
        }
    };
    rsx! {
        div { class: "tag-ed", "data-testid": "tag-editor",
            div { class: "nw-chips",
                for (i, t) in tags.read().clone().into_iter().enumerate() {
                    span { key: "{t}", class: "nw-chip",
                        "#{t} "
                        button { class: "tag-x", "aria-label": "태그 제거", onclick: move |_| { tags.write().remove(i); }, "✕" }
                    }
                }
            }
            input { key: "{gen}", class: "nw-org-input", list: "{list_id}", placeholder: "태그 입력 후 Enter", initial_value: "", autofocus: true,
                oninput: move |e| {
                    let v = e.value();
                    err.set(None);
                    input.set(v.clone());
                    if v.ends_with(',') { add(); }
                },
                onkeydown: move |e| {
                    if e.is_composing() { return; }
                    match e.key() {
                        Key::Enter => add(),
                        Key::Escape => on_cancel.call(()),
                        _ => {}
                    }
                },
                onfocus: move |_| ui.set_input_focused(true),
                onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
            }
            datalist { id: "{list_id}",
                for k in p.known.iter() { option { key: "{k}", value: "{k}" } }
            }
            if let Some(e) = err.read().clone() { div { class: "tag-err", role: "alert", "{e}" } }
            div { class: "tag-ed-actions",
                button { onclick: move |_| on_cancel.call(()), "취소" }
                button { class: "primary", onclick: move |_| { add(); if err.peek().is_none() { on_save.call(tags.peek().clone()); } }, "완료" }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
pub struct NoteMetaBarProps {
    /// 편집기 문서 키(`ui.note_docs` 키). 저장 id는 `note_docs[doc_id].note`에서 읽는다 —
    /// 슬롯 노트는 draft_id ≠ 저장 id일 수 있다.
    pub doc_id: application::NoteId,
    /// 워크스페이스 Escape 순번 — 값이 바뀌면 팝오버를 닫는다(신호 구독이 아니라 값 props, Task 8 선례).
    /// 모달(note_panel)은 0 고정 — 팝오버 안 keydown·취소 버튼으로 닫는다.
    #[props(default)]
    pub esc: u64,
}

/// 편집기 머리줄 — 폴더 필 + 태그 칩. 저장 전 노트는 배정 불가 안내(F9).
pub fn NoteMetaBar(p: NoteMetaBarProps) -> Element {
    let mut ui = use_context::<UiState>();
    let doc_id = p.doc_id;
    let esc = p.esc;
    // 표시 전용 이름 마스킹 — 폴더·태그 이름도 노트 제목과 같은 정책(2026-10-02 최종 리뷰 판정). key는 원문.
    let pcfg = crate::privacy::load();
    let mut open = use_signal(|| 0u8); // 0 닫힘, 1 폴더, 2 태그
    // 태그 편집기 초기값 — 여는 클릭에서 1회 DB 조회해 담는다(렌더 중 조회 금지, 검토 fix 1-2).
    let mut tag_init = use_signal(Vec::<String>::new);
    use_effect(use_reactive!(|(esc,)| {
        let _ = esc;
        if *open.peek() != 0 {
            open.set(0); // TagEditor는 use_drop에서 포커스 플래그를 해제한다.
        }
    }));
    // 저장된 노트 id — 자동 저장이 note_docs[doc].note를 채운다. 값이 같으면 memo가 전파하지 않으므로
    // 키 입력마다(latest 갱신) 아래 조회가 돌지 않는다.
    let saved_id = use_memo(move || ui.note_docs.read().get(&doc_id).and_then(|d| d.note.as_ref().map(|n| n.id)));
    // note_rev가 아니라 분류 리비전만 구독 — 자동 저장마다 탭 수만큼 조회하지 않는다(검토 8).
    // 첫 저장(saved_id None→Some)은 saved_id 구독으로 반영된다.
    let data = use_memo(move || {
        let _ = ui.note_org_rev.read();
        let id = *saved_id.read();
        let meta = id.and_then(|id| match context::ctx().service.dispatch(AppCommand::GetNoteMeta { id }) {
            Ok(CommandEffect::NoteMeta(m)) => m,
            _ => None,
        });
        (id, meta, load_tree(), load_tags())
    });
    let (id, meta, tree, known) = data.read().clone();
    // 저장 id가 있는데 메타 조회가 None이면 저장 전 안내(F9)가 아니라 조회 실패를 알린다(최종 리뷰 3).
    // 렌더 중 신호 쓰기 금지(P6)라 effect로 한 번 알린다.
    let meta_missing = id.is_some() && meta.is_none();
    use_effect(use_reactive!(|(meta_missing,)| {
        if meta_missing {
            ui.notice.set(Some("노트 정보를 불러올 수 없습니다".into()));
        }
    }));
    let Some(id) = id else {
        return rsx! {
            div { class: "nm-bar", "data-testid": "note-meta",
                button { class: "nm-pill", "data-testid": "note-meta-unsaved",
                    onclick: move |_| ui.notice.set(Some("먼저 입력해 저장하세요".into())), "폴더·태그" }
            }
        };
    };
    let Some(meta) = meta else {
        return rsx! {};
    };
    let folder_name = meta.folder_id.and_then(|f| tree.entries.iter().find(|e| e.folder.id == f).map(|e| e.folder.name.clone()));
    let folder_label = folder_name.as_deref().map(|n| crate::privacy::mask_text(n, &pcfg));
    let known: Vec<String> = known.iter().map(|t| t.name.clone()).collect();
    let cur_folder = meta.folder_id;
    // 팝오버 안 Escape — 모달에는 워크스페이스 Escape effect가 없다. 포커스가 팝오버 안에 있을 때만 닿는다.
    let pop_key = move |e: KeyboardEvent| {
        if e.key() == Key::Escape && !e.is_composing() {
            e.stop_propagation();
            open.set(0);
        }
    };
    rsx! {
        div { class: "nm-bar", "data-testid": "note-meta",
            button { class: if folder_name.is_some() { "nm-pill set" } else { "nm-pill" }, "data-testid": "note-meta-folder",
                title: "폴더 이동",
                onclick: move |_| open.set(if *open.peek() == 1 { 0 } else { 1 }),
                if let Some(f) = cur_folder { span { class: "nw-fold-dot", style: "background: hsl({notes::folder_hue(f)} 55% 55%)" } }
                {folder_label.clone().unwrap_or_else(|| "미분류".into())}
            }
            for t in meta.tags.iter() {
                {
                    let hue = notes::text_hue(t);
                    let label = crate::privacy::mask_text(t, &pcfg);
                    rsx! { span { key: "{t}", class: "nw-chip sm", span { class: "tag-dot", style: "background: hsl({hue} 60% 55%)" } "#{label}" } }
                }
            }
            button { class: "nm-pill", "data-testid": "note-meta-tags",
                onclick: move |_| {
                    if *open.peek() == 2 {
                        open.set(0);
                        return;
                    }
                    // 클릭 시점의 DB 최신 태그 — 실패를 빈 목록으로 위장하면 "완료"가 실제 태그를 지운다.
                    match current_tags(id) {
                        Some(t) => {
                            tag_init.set(t);
                            open.set(2);
                        }
                        None => ui.error.set(Some("태그를 불러오지 못해 편집할 수 없습니다".into())),
                    }
                },
                "＋ 태그"
            }
            if *open.read() == 1 {
                div { class: "nm-pop", role: "dialog", "aria-label": "폴더 이동", "data-testid": "note-meta-pop", onkeydown: pop_key,
                    FolderPicker { tree: tree.clone(), current: cur_folder, exclude: vec![],
                        on_pick: move |to: Option<FolderId>| {
                            open.set(0);
                            if to != cur_folder {
                                run(ui, AppCommand::SetNoteFolder { id, folder: to });
                            }
                        },
                    }
                    div { class: "nw-dialog-actions",
                        button { onclick: move |_| open.set(0), "취소" }
                    }
                }
            }
            if *open.read() == 2 {
                div { class: "nm-pop", role: "dialog", "aria-label": "태그 편집", "data-testid": "note-meta-pop", onkeydown: pop_key,
                    TagEditor { initial: tag_init.peek().clone(), known: known.clone(),
                        on_save: move |v: Vec<String>| { open.set(0); run(ui, AppCommand::SetNoteTags { id, tags: v }); },
                        on_cancel: move |_| open.set(0),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::{AppError, NoteMeta};

    #[test]
    fn 태그_조회_실패나_노트없음은_none이다() {
        let ok = Ok(CommandEffect::NoteMeta(Some(NoteMeta { folder_id: None, tags: vec!["a".into()] })));
        assert_eq!(tags_of(ok), Some(vec!["a".to_string()]));
        assert_eq!(tags_of(Ok(CommandEffect::NoteMeta(Some(NoteMeta::default())))), Some(vec![]), "태그 없음은 빈 목록(정상)");
        assert_eq!(tags_of(Ok(CommandEffect::NoteMeta(None))), None, "노트 없음");
        assert_eq!(tags_of(Err(AppError::NotFound("x".into()))), None, "오류를 빈 목록으로 위장하지 않는다");
        assert_eq!(tags_of(Ok(CommandEffect::Applied(true))), None, "예상 밖 효과");
    }
}

fn fold_class(active: bool, hot: bool) -> &'static str {
    match (active, hot) {
        (_, true) => "nw-fold drop-on",
        (true, false) => "nw-fold active",
        (false, false) => "nw-fold",
    }
}

/// 끌고 온 메모를 대상 폴더에 놓는다 — 같은 폴더면 아무것도 하지 않는다. 끌기 상태는 항상 해제.
pub fn drop_note(ui: UiState, mut drag: Signal<Option<NoteDrag>>, mut over: Signal<Option<Option<FolderId>>>, to: Option<FolderId>) {
    let d = *drag.peek();
    drag.set(None);
    over.set(None);
    if let Some(d) = d {
        if d.folder != to {
            run(ui, AppCommand::SetNoteFolder { id: d.id, folder: to });
        }
    }
}


/// 휴지통 행 정렬 — 0 삭제일 최근순, 1 삭제일 오래된순, 2 제목(대소문자 무시). 안정 정렬이라
/// 같은 키는 저장소 순서(삭제일 DESC, id)를 유지한다.
fn sorted_trash(list: &[application::TrashEntry], mode: u8) -> Vec<application::TrashEntry> {
    let mut v = list.to_vec();
    match mode {
        1 => v.sort_by(|a, b| a.deleted_at.cmp(&b.deleted_at)),
        2 => v.sort_by_key(|e| crate::note_tabs::display_title(&e.note).to_lowercase()),
        _ => v.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at)),
    }
    v
}
