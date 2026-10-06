//! 메모 워크스페이스 — 좌측 검색·목록, 상단 탭, 본문 공용 편집기(스펙 2.3).
//! 상시 마운트(모드는 hidden으로만 전환) — 탭별 편집기 Undo 보존(스펙 2.1).

#![allow(non_snake_case)]

use application::{AppCommand, CommandEffect, Note, NoteId, NoteKind};
use dioxus::prelude::*;

use crate::components::hover_card::{HoverCard, HoverInfo};
use crate::context;
use crate::note_tabs::{display_title, rel_time};
use crate::notes;
use crate::state::{AppMode, UiState};

const ALL: [NoteKind; 4] = [NoteKind::Memo, NoteKind::Daily, NoteKind::Weekly, NoteKind::Meeting];

/// 사이드바 섹션 — 질의가 비면 고정/메모/일지·주간/회의, 아니면 검색 결과.
fn build_sections(q: &str, memo_limit: u32, filter: &application::NoteFilter, sort: notes::NoteSort) -> Vec<(&'static str, Vec<Note>)> {
    if q.is_empty() {
        let pinned: Vec<Note> = notes::apply_sort(recent(&ALL, 200, filter).into_iter().filter(|n| n.pinned).collect::<Vec<_>>(), sort);
        let memos: Vec<Note> = notes::apply_sort(recent(&[NoteKind::Memo], memo_limit, filter).into_iter().filter(|n| !n.pinned).collect::<Vec<_>>(), sort);
        let dated: Vec<Note> = notes::apply_sort(recent(&[NoteKind::Daily, NoteKind::Weekly], 30, filter).into_iter().filter(|n| !n.pinned).collect::<Vec<_>>(), sort);
        let meetings: Vec<Note> = notes::apply_sort(recent(&[NoteKind::Meeting], 30, filter).into_iter().filter(|n| !n.pinned).collect::<Vec<_>>(), sort);
        vec![("고정됨", pinned), ("메모", memos), ("업무일지·주간보고", dated), ("회의 노트", meetings)]
    } else {
        let found = match context::ctx().service.dispatch(AppCommand::SearchNotes { query: q.to_string(), limit: 100, folder: filter.folder, tag: filter.tag.clone() }) {
            Ok(CommandEffect::Notes(n)) => n,
            _ => Vec::new(),
        };
        vec![("검색 결과", found)]
    }
}

/// 탭 1개 표시 요약(본문 제외).
#[derive(Clone, PartialEq)]
struct TabView {
    title: String,
    dirty: bool,
    mounted: bool,
    set_doc: Option<(u64, String)>,
    is_meeting: bool,
    when: String,
}

fn recent(kinds: &[NoteKind], limit: u32, filter: &application::NoteFilter) -> Vec<Note> {
    match context::ctx().service.dispatch(AppCommand::ListRecentNotes { kinds: kinds.to_vec(), limit, offset: 0, folder: filter.folder, tag: filter.tag.clone() }) {
        Ok(CommandEffect::Notes(n)) => n,
        _ => Vec::new(),
    }
}

#[derive(Props, Clone, PartialEq)]
pub struct NoteWorkspaceProps {
    /// 표시 여부(메모 모드). 반드시 부모가 props로 내려보낸다 — 이 컴포넌트는 props 없으면
    /// 부모 재렌더 때 메모이제이션으로 건너뛰고, `app_mode` 신호 구독으로는 재렌더가
    /// 보장되지 않는다(실측 2026-10-02: 메모 모드 전환 시 빈 화면의 원인).
    pub hidden: bool,
}

pub fn NoteWorkspace(p: NoteWorkspaceProps) -> Element {
    let mut ui = use_context::<UiState>();
    let mut query = use_signal(String::new);
    let mut memo_limit = use_signal(|| 50u32);
    let mut menu = use_signal(|| None::<NoteId>);
    let mut confirm_del = use_signal(|| None::<NoteId>);
    // 노트 ⋯ 하위 대화상자 — (노트, 1=폴더 이동 | 2=태그 편집). Escape effect보다 먼저 선언.
    let mut sub = use_signal(|| None::<(NoteId, u8)>);
    // 태그 편집기 초기값 — 여는 클릭에서 1회 DB 조회해 담는다(렌더 중 조회 금지, 검토 fix 1-2).
    let mut sub_tags = use_signal(Vec::<String>::new);
    // 이전 버전 대화상자 — 열 때 한 번 읽어 담아 둔다(렌더마다 조회 금지).
    let mut vers = use_signal(Vec::<notes::NoteVersion>::new);
    // 버전 diff(배치 5 §5) — (라벨, 줄 목록). 행의 "비교"로 연다.
    let mut vdiff = use_signal(|| None::<(String, Vec<(char, String)>)>);
    // Escape 순번 — NoteNav 로컬 메뉴를 닫게 값 props로 내린다(자식 신호 구독 금지).
    let mut esc_seq = use_signal(|| 0u64);
    let mut collapsed = use_signal(std::collections::HashSet::<&'static str>::new);
    let mut last_tabs = use_signal(|| None::<serde_json::Value>);
    let mut last_cmd = use_signal(|| 0u64);
    // 목록 정렬 — 설정 KV에서 1회 읽고, 전환 시 저장(표시 전용, 실패 무시).
    let mut sort_sig = use_signal(notes::read_note_sort);
    // 집중 모드 — 레일·사이드바를 숨기고 본문만(⌘\ 토글). 키 핸들러보다 먼저 선언(클로저 캡처 순서).
    let mut focus_mode = ui.focus_mode; // UiState로 호이스트 — AI 패널도 숨긴다(V14)

    // 부팅 복원 1회 — 렌더 중 신호 쓰기 금지(P6)라 effect + 1회 플래그.
    // 탭 복원 다음에 종료 실패분 복구(탭으로 열림)·빈 memo 정리를 건다 —
    // 순서가 바뀌면 탭에 열린 빈 memo까지 지울 수 있다(스펙 4장 2번·7번).
    let mut restored = use_signal(|| false);
    use_effect(move || {
        if !*restored.peek() {
            restored.set(true);
            notes::restore_tabs(&mut ui);
            crate::note_recovery::restore_on_boot(&mut ui);
            crate::note_recovery::cleanup_empty_memos(&ui);
            notes::apply_font_size();
            notes::apply_code_color();
            // 휴지통 자동 비우기(배치 4 §7) — 보존기간(끔이 기본) 지난 행 완전 삭제.
            let purged = notes::purge_expired_trash(&mut ui);
            if purged > 0 {
                ui.notice.set(Some(format!("휴지통에서 보존기간이 지난 메모 {purged}개를 완전 삭제했습니다")));
            }
        }
    });
    // 탭 변경 → 설정 저장. 복원 전에는 쓰지 않는다 — effect 실행 순서에 기대면 빈 목록이
    // 저장된 탭을 덮을 수 있다(Q1).
    use_effect(move || {
        let _ = ui.note_tabs.read();
        if !*restored.read() {
            return;
        }
        let mut l = last_tabs.write();
        notes::persist_tabs(&ui, &mut l);
    });
    // 메모 → 캘린더 전환의 확정은 set_mode(views·notes)에서 한다 — 이 컴포넌트의
    // app_mode 구독으로는 재렌더·effect 재실행이 보장되지 않는다(실측 2026-10-02).
    // 키 명령.
    use_effect(move || {
        let Some((seq, a)) = *ui.note_cmd.read() else { return };
        if seq == *last_cmd.peek() {
            return;
        }
        last_cmd.set(seq);
        use crate::key_route::NoteAction;
        match a {
            NoteAction::NewMemo => {
                notes::new_memo(&mut ui);
            }
            NoteAction::CloseTab => {
                // peek 임시 대출이 if-let 끝까지 살아 &mut ui와 겹치지 않게 값부터 뽑는다.
                let active = ui.note_tabs.peek().active();
                if let Some(id) = active {
                    notes::close_tab(&mut ui, id);
                }
            }
            NoteAction::FocusSearch => {
                document::eval("document.getElementById('nw-search')?.focus()");
            }
            NoteAction::ToggleFocus => {
                let v = !*focus_mode.peek();
                focus_mode.set(v);
            }
            NoteAction::ReopenTab => {
                crate::notes::reopen_tab(&mut ui);
            }
            NoteAction::NavBack => {
                notes::nav_back(&mut ui);
            }
            NoteAction::NavForward => {
                notes::nav_forward(&mut ui);
            }
            NoteAction::FontBigger => notes::adjust_font(1),
            NoteAction::FontSmaller => notes::adjust_font(-1),
            NoteAction::FontReset => notes::adjust_font(0),
            NoteAction::Escape => {
                menu.set(None);
                confirm_del.set(None);
                sub.set(None);
                let n = *esc_seq.peek() + 1;
                esc_seq.set(n);
            }
            // ToggleMode·GoLife는 notes::note_action이 직접 처리해 여기 오지 않는다.
            NoteAction::ToggleMode | NoteAction::GoLife => {}
        }
    });
    // 활성 탭 지연 마운트 표시.
    use_effect(move || {
        if let Some(id) = ui.note_tabs.read().active() {
            if ui.note_docs.peek().get(&id).is_some_and(|d| !d.mounted) {
                ui.note_docs.with_mut(|m| {
                    if let Some(d) = m.get_mut(&id) {
                        d.mounted = true;
                    }
                });
            }
        }
    });

    // 목록 — use_memo로 목록 리비전·탭·질의·개수 한도가 바뀔 때만 조회(P7·Q9).
    // note_docs·note_badge는 memo 안에서 읽지 않는다 — 키 입력·저장 중 표시마다 DB 조회 금지.
    let sections = use_memo(move || {
        let _ = ui.note_rev.read();
        let q = query.read().trim().to_string();
        let limit = *memo_limit.read();
        let filter = ui.note_filter.read().clone();
        // peek이 아니라 read — 전환 즉시 memo가 다시 계산돼야 목록이 바뀐다.
        let sort = *sort_sig.read();
        build_sections(&q, limit, &filter, sort)
    });
    // 분류 데이터 — 목록 리비전에만 반응(배정·폴더 명령 성공 시 bump_note_rev).
    let org = use_memo(move || {
        let _ = ui.note_rev.read();
        (crate::components::note_org::load_tree(), crate::components::note_org::load_tags())
    });
    let (tree, tag_counts) = org.read().clone();
    // 행 태그 칩 — 보이는 노트 id 일괄 조회(N+1 방지, R4). sections 섀도잉보다 앞(Signal을 읽어야 한다).
    let row_tags = use_memo(move || {
        let _ = ui.note_rev.read(); // 태그 변경은 Note 값을 안 바꿔 sections memo가 알리지 않는다(검토 3)
        let ids: Vec<NoteId> = sections.read().iter().flat_map(|(_, v)| v.iter().map(|n| n.id)).collect();
        match context::ctx().service.dispatch(AppCommand::ListNoteTags { ids }) {
            Ok(CommandEffect::NoteTags(m)) => m,
            _ => Default::default(),
        }
    });
    let sections = sections.read().clone();
    // 활성 필터 — 부모가 구독·재렌더하고 자식에 props로 내린다(자식 신호 구독은 재렌더 보장 안 됨).
    let filter_now = ui.note_filter.read().clone();
    let folder_names: std::collections::HashMap<application::FolderId, String> =
        tree.entries.iter().map(|e| (e.folder.id, e.folder.name.clone())).collect();
    let known_tags: Vec<String> = tag_counts.iter().map(|t| t.name.clone()).collect();
    // 개인정보 표시 필터 — 사이드바·검색 결과·탭 제목 모두 같은 마스킹(Q3).
    let pcfg = crate::privacy::load();
    let label = |n: &Note| crate::privacy::mask_text(&display_title(n), &pcfg);
    let memo_full = sections.iter().find(|s| s.0 == "메모").is_some_and(|s| s.1.len() as u32 >= *memo_limit.read());
    let now = application::chrono::Utc::now();
    let tz = context::ctx().view_tz.clone();
    let tabs = ui.note_tabs.read().clone();
    let active = tabs.active();
    // 탭바·본문에 필요한 요약만 뽑는다 — 본문 전체 복제 금지(Q7).
    let views: std::collections::HashMap<NoteId, TabView> = ui
        .note_docs
        .read()
        .iter()
        .filter(|(id, _)| tabs.contains(**id))
        .map(|(id, d)| {
            let raw = d.note.as_ref().map(display_title).unwrap_or_else(|| {
                if d.target.kind == NoteKind::Memo { notes::memo_title(&d.latest) } else { d.target.title.clone() }
            });
            let raw = if raw.is_empty() { "새 메모".to_string() } else { raw };
            (*id, TabView {
                title: crate::privacy::mask_text(&raw, &pcfg),
                dirty: d.is_dirty(),
                mounted: d.mounted,
                set_doc: d.set_doc.clone(),
                is_meeting: d.target.kind == NoteKind::Meeting,
                when: d.target.when.clone(),
            })
        })
        .collect();
    let hidden = p.hidden;
    let mut nhover = use_signal(|| None::<HoverInfo>);
    let mut drag = use_signal(|| None::<crate::components::note_org::NoteDrag>);
    let mut over = use_signal(|| None::<Option<application::FolderId>>);
    // 아이콘 대화상자 — 레일 타일 더블클릭과 네비 ⋯ 메뉴가 함께 쓴다.
    let mut icon_dlg = use_signal(|| None::<application::FolderId>);
    // 휴지통 패널 — 레일 하단 타일이 열고 사이드바 패널이 보인다(둘이 같이 쓴다).
    let trash_open = use_signal(|| false);
    // 폴더 아이콘 맵 — 마운트 시 1회만 읽는다(렌더마다 KV 조회 금지). 자식에는 값으로 내린다.
    let mut icons = use_signal(notes::read_folder_icons);

    rsx! {
        // 표시 토글은 클래스로(hidden 속성은 false여도 `hidden="false"`로 찍혀 [hidden]이 발동한다).
        div { class: if hidden { "nw d-none" } else if drag.read().is_some() { "nw dragging" } else { "nw" }, "data-testid": "note-workspace",
            onmouseup: move |_| { drag.set(None); over.set(None); },
            onmouseleave: move |_| { drag.set(None); over.set(None); },
            if drag.read().is_none() {
                if let Some(h) = nhover.read().clone() {
                    { let k = h.key.clone(); rsx! { HoverCard { key: "{k}", h } } }
                }
            }
            if !*focus_mode.read() {
                crate::components::note_rail::NoteRail {
                    tree: tree.clone(), filter: filter_now.clone(), icons: icons.read().clone(),
                    esc: *esc_seq.read(), drag, over, icon_dlg, trash_open,
                }
            }
            if let Some(fid) = icon_dlg.read().clone() {
                crate::components::folder_icon_dialog::IconDialog {
                    current: icons.read().get(&fid).cloned().unwrap_or_default(),
                    on_pick: move |key: String| {
                        icons.with_mut(|m| { m.insert(fid, key); });
                        let snapshot = icons.peek().clone();
                        let _ = notes::write_folder_icons(&snapshot);
                        icon_dlg.set(None);
                    },
                    on_close: move |_| icon_dlg.set(None),
                }
            }
            aside { class: if *focus_mode.read() { "nw-side d-none" } else { "nw-side" },
                crate::components::note_org::NoteNav {
                    drag, over, tree: tree.clone(), filter: filter_now.clone(), icons: icons.read().clone(),
                    esc: *esc_seq.read(),
                    on_icon: move |(id, key): (application::FolderId, String)| {
                        icons.with_mut(|m| { m.insert(id, key); });
                        let snapshot = icons.peek().clone();
                        let _ = notes::write_folder_icons(&snapshot);
                    },
                    icon_dlg, trash_open,
                }
                crate::components::note_org::TagSection { tags: tag_counts.clone(), filter: filter_now.clone() }
                crate::components::note_org::TaskSection {}
                crate::components::note_org::OrphanSection {}
                if query.read().trim().is_empty() {
                    div { class: "nw-list-sort",
                        button { class: "nw-sort-btn", "aria-label": "정렬 방식 전환", "data-testid": "sort-toggle",
                            title: "정렬: {sort_sig.read().label()}",
                            onclick: move |_| {
                                let nv = sort_sig.peek().next();
                                sort_sig.set(nv);
                                let _ = notes::write_note_sort(nv);
                            },
                            crate::icons::IcArrowUpDown {} "{sort_sig.read().label()}"
                        }
                    }
                }
                div { class: "nw-list",
                    for (title, items) in sections {
                        if !items.is_empty() || title == "메모" {
                            div { key: "{title}", class: "nw-sec",
                                button { class: "nw-sec-head",
                                    onclick: move |_| collapsed.with_mut(|c| { if !c.remove(title) { c.insert(title); } }),
                                    "{title}"
                                }
                                if !collapsed.read().contains(title) {
                                    for n in items {
                                        {
                                            let n2 = n.clone();
                                            let n3 = n.clone();
                                            let n4 = n.clone();
                                            let n5 = n.clone();
                                            let n6 = n.clone();
                                            let n7 = n.clone();
                                            let n8 = n.clone();
                                            let id = n.id;
                                            let is_active = active == Some(id);
                                            let when = rel_time(n.updated_at, now, &tz);
                                            let lbl = label(&n);
                                            let tree_m = tree.clone();
                                            let known = known_tags.clone();
                                            // 폴더 점 tooltip — 표시 전용 마스킹(2026-10-02 최종 리뷰 판정).
                                            let fold_title = n.folder_id
                                                .and_then(|f| folder_names.get(&f).cloned())
                                                .map(|t| crate::privacy::mask_text(&t, &pcfg))
                                                .unwrap_or_default();
                                            // 체크리스트 진행률 — 본문을 세는 표시 전용 값(마스킹 불필요: 개수만).
                                            let todo = crate::notes::checklist_progress(&n.body);
                                            // 행은 한 줄로 유지하고 상세는 캘린더 일정과 같은 호버 카드로 보인다(네이티브 툴팁은 지연·스타일 불가).
                                            let hv = HoverInfo {
                                                key: format!("note-{id}"),
                                                title: lbl.clone(),
                                                color: n.folder_id.map(|f| format!("hsl({} 55% 55%)", crate::notes::folder_hue(f))).unwrap_or_default(),
                                                lines: {
                                                    let mut v = Vec::new();
                                                    if !fold_title.is_empty() { v.push(format!("폴더 · {fold_title}")); }
                                                    if !when.is_empty() { v.push(format!("수정 · {when}")); }
                                                    if let Some((td, tt)) = todo { v.push(format!("할 일 · {td}/{tt}")); }
                                                    v
                                                },
                                                tags: row_tags.read().get(&id)
                                                    .map(|v| v.iter().map(|t| crate::privacy::mask_text(t, &pcfg)).collect())
                                                    .unwrap_or_default(),
                                                hint: "클릭해서 열기".into(),
                                                x: 0.0,
                                                y: 0.0,
                                            };
                                            let (hv_a, hv_b) = (hv.clone(), hv);
                                            rsx! {
                                                div { key: "{id}", class: if drag.read().map_or(false, |d| d.id == id) { "nw-item lifted" } else if is_active { "nw-item active" } else { "nw-item" },
                                                    button { class: "nw-item-main",
                                                        onmouseenter: move |e| { let p = e.client_coordinates(); nhover.set(Some(HoverInfo { x: p.x, y: p.y, ..hv_a.clone() })); },
                                                        onmousemove: move |e| { let p = e.client_coordinates(); nhover.set(Some(HoverInfo { x: p.x, y: p.y, ..hv_b.clone() })); },
                                                        onmouseleave: move |_| nhover.set(None),
                                                        onmousedown: move |_| { nhover.set(None); drag.set(Some(crate::components::note_org::NoteDrag { id, folder: n2.folder_id })); },
                                                        onclick: move |_| { nhover.set(None); notes::open_target(&mut ui, notes::NoteTarget::from_note(&n2)) },
                                                        span { class: "nw-item-title", "{lbl}" }
                                                        if let Some((td, tt)) = todo {
                                                            span { class: "nw-item-todo", title: "체크리스트 진행", "{td}/{tt}" }
                                                        }
                                                        if let Some(fid) = n2.folder_id {
                                                            span { class: "nw-fold-dot", title: "{fold_title}",
                                                                style: "background: hsl({crate::notes::folder_hue(fid)} 55% 55%)" }
                                                        }
                                                        span { class: "nw-item-meta", if n2.pinned { crate::icons::IcPin {} } "{when}" }
                                                    }
                                                    button { class: "nw-item-more", "aria-label": "메모 메뉴",
                                                        onclick: move |_| { sub.set(None); menu.set(if *menu.peek() == Some(id) { None } else { Some(id) }); },
                                                        crate::icons::IcDots {}
                                                    }
                                                    if *menu.read() == Some(id) {
                                                        div { class: "nw-menu", role: "menu",
                                                            button { role: "menuitem",
                                                                onclick: move |_| {
                                                                    let _ = context::ctx().service.dispatch(AppCommand::SetNotePinned { id, pinned: !n3.pinned });
                                                                    menu.set(None);
                                                                    ui.bump_note_rev();
                                                                },
                                                                if n.pinned { "고정 해제" } else { "고정" }
                                                            }
                                                            button { role: "menuitem", onclick: move |_| sub.set(Some((id, 1))), "폴더 이동…" }
                                                            if n.kind == NoteKind::Memo {
                                                                button { role: "menuitem",
                                                                    onclick: move |_| {
                                                                        menu.set(None);
                                                                        crate::notes::duplicate_note(&mut ui, &n6);
                                                                    },
                                                                    "복제"
                                                                }
                                                            }
                                                            button { role: "menuitem",
                                                                onclick: move |_| {
                                                                    menu.set(None);
                                                                    if let Some(path) = crate::notes::export_note(&mut ui, &n7) {
                                                                        if let Err(e) = crate::external::reveal_in_finder(&path) {
                                                                            ui.notice.set(Some(format!("{} — 저장 위치를 직접 열어주세요", e)));
                                                                        }
                                                                    }
                                                                },
                                                                "내보내기…"
                                                            }
                                                            button { role: "menuitem",
                                                                onclick: move |_| {
                                                                    menu.set(None);
                                                                    crate::notes::print_note(&mut ui, &n8);
                                                                },
                                                                "인쇄…"
                                                            }
                                                            button { role: "menuitem",
                                                                onclick: move |_| {
                                                                    // 대화상자가 열려 있는 동안 렌더마다 SQLite를 치지 않게 열 때 한 번 읽는다(태그 편집과 같은 패턴).
                                                                    vers.set(notes::read_versions(&id));
                                                                    sub.set(Some((id, 3)));
                                                                },
                                                                "이전 버전…"
                                                            }
                                                            if *sub.read() == Some((id, 3)) {
                                                                {
                                                                    let vs = vers.read().clone();
                                                                    rsx! {
                                                                        div { class: "nw-dialog", role: "dialog",
                                                                            div { class: "nw-dialog-head", "이전 버전" }
                                                                            div { class: "nw-versions", role: "listbox",
                                                                                if vs.is_empty() {
                                                                                    div { class: "nw-versions-empty", "아직 이전 버전이 없습니다 — 고친 뒤 자동 저장될 때 쌓입니다" }
                                                                                }
                                                                                for (i, v) in vs.iter().enumerate() {
                                                                                    {
                                                                                        let label = notes::version_label(v.t);
                                                                                        let vi = v.clone();
                                                                                        let vi2 = v.clone();
                                                                                        let lbl2 = label.clone();
                                                                                        rsx! {
                                                                                            div { key: "{v.t}-{i}", class: "nw-version-row",
                                                                                                button { class: "nw-version-main", role: "menuitem",
                                                                                                    onclick: move |_| {
                                                                                                        sub.set(None);
                                                                                                        menu.set(None);
                                                                                                        // onclick은 FnMut — 소유한 사본을 호출마다 복제해 넘긴다.
                                                                                                        let ver = vi.clone();
                                                                                                        notes::restore_version(&mut ui, id, ver);
                                                                                                    },
                                                                                                    "{label}"
                                                                                                }
                                                                                                button { class: "nw-version-diff", title: "현재 본문과 비교",
                                                                                                    onclick: move |_| {
                                                                                                        // 과거(vi2.b) → 현재(저장본) 방향의 diff.
                                                                                                        let now = match context::ctx().service.dispatch(application::AppCommand::GetNote(id)) {
                                                                                                            Ok(CommandEffect::Note(Some(n))) => n.body,
                                                                                                            _ => String::new(),
                                                                                                        };
                                                                                                        // LCS 표는 줄 수 곱 — 상한 넘으면 중단(UI 프리징 방지, 적대검토).
                                                                                                        let cells = (vi2.b.lines().count() as u64).saturating_mul(now.lines().count() as u64);
                                                                                                        if cells > 4_000_000 {
                                                                                                            ui.notice.set(Some("두 본문이 너무 길어 비교할 수 없습니다".into()));
                                                                                                            return;
                                                                                                        }
                                                                                                        let rows = notes::line_diff(&vi2.b, &now);
                                                                                                        vdiff.set(Some((lbl2.clone(), rows)));
                                                                                                    },
                                                                                                    "비교"
                                                                                                }
                                                                                            }
                                                                                        }
                                                                                    }
                                                                                }
                                                                            }
                                                                            div { class: "nw-dialog-actions",
                                                                                button { onclick: move |_| sub.set(None), "닫기" }
                                                                            }
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            if *sub.read() == Some((id, 1)) {
                                                                div { class: "nw-dialog", role: "dialog",
                                                                    div { class: "nw-dialog-head", "폴더 이동" }
                                                                    crate::components::note_org::FolderPicker { tree: tree_m.clone(), current: n.folder_id, exclude: vec![],
                                                                        on_pick: move |to: Option<application::FolderId>| {
                                                                            sub.set(None);
                                                                            menu.set(None);
                                                                            crate::components::note_org::run(ui, AppCommand::SetNoteFolder { id, folder: to });
                                                                        },
                                                                    }
                                                                    div { class: "nw-dialog-actions",
                                                                        button { onclick: move |_| sub.set(None), "취소" }
                                                                    }
                                                                }
                                                            }
                                                            button { role: "menuitem",
                                                                onclick: move |_| match crate::components::note_org::current_tags(id) {
                                                                    Some(t) => { sub_tags.set(t); sub.set(Some((id, 2))); }
                                                                    // 실패를 빈 목록으로 열면 "완료"가 실제 태그를 지운다 — 열지 않고 알린다.
                                                                    None => ui.error.set(Some("태그를 불러오지 못해 편집할 수 없습니다".into())),
                                                                },
                                                                "태그 편집…"
                                                            }
                                                            if *sub.read() == Some((id, 2)) {
                                                                div { class: "nw-dialog", role: "dialog",
                                                                    div { class: "nw-dialog-head", "태그 편집" }
                                                                    crate::components::note_org::TagEditor {
                                                                        initial: sub_tags.read().clone(),
                                                                        known: known.clone(),
                                                                        on_save: move |tags: Vec<String>| {
                                                                            sub.set(None);
                                                                            menu.set(None);
                                                                            crate::components::note_org::run(ui, AppCommand::SetNoteTags { id, tags });
                                                                        },
                                                                        on_cancel: move |_| sub.set(None),
                                                                    }
                                                                }
                                                            }
                                                            if n.kind != NoteKind::Memo {
                                                                button { role: "menuitem",
                                                                    onclick: move |_| {
                                                                        menu.set(None);
                                                                        notes::set_mode(&mut ui, AppMode::Calendar);
                                                                        ui.anchor.set(n4.date);
                                                                    },
                                                                    "캘린더에서 보기"
                                                                }
                                                            }
                                                            if *confirm_del.read() == Some(id) {
                                                                button { role: "menuitem", class: "danger",
                                                                    onclick: move |_| {
                                                                        confirm_del.set(None);
                                                                        menu.set(None);
                                                                        notes::delete_note(&mut ui, &n5);
                                                                    },
                                                                    "휴지통으로 옮길까요? — 휴지통에서 복원할 수 있습니다"
                                                                }
                                                            } else {
                                                                button { role: "menuitem", onclick: move |_| confirm_del.set(Some(id)), "삭제…" }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    if title == "메모" && memo_full {
                                        button { class: "nw-more", onclick: move |_| { let l = *memo_limit.peek(); memo_limit.set(l + 50); }, "더 보기" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            section { class: "nw-main",
                // 오류·알림 — 캘린더 .main의 오류바는 메모 모드에서 그려지지 않으므로 여기서도 표시(Q2).
                // 마크업·클래스는 views.rs의 기존 errorbar와 동일하게 맞춘다.
                // 버전 비교(배치 5 §5) — 과거 → 현재 방향 줄 diff.
                if let Some((label, rows)) = vdiff.read().clone() {
                    div { class: "nw-dialog nw-diff-dialog", role: "dialog", "aria-label": "버전 비교",
                        div { class: "nw-dialog-head", "비교 — {label} → 현재" }
                        div { class: "nw-diff",
                            for (op, text) in rows {
                                {
                                    let cls = match op {
                                        '-' => "nw-diff-del",
                                        '+' => "nw-diff-add",
                                        _ => "nw-diff-same",
                                    };
                                    rsx! { div { class: "nw-diff-line {cls}", "{op} {text}" } }
                                }
                            }
                        }
                        div { class: "nw-dialog-actions",
                            button { onclick: move |_| vdiff.set(None), "닫기" }
                        }
                    }
                }
                if let Some(err) = ui.error.read().clone() {
                    div { class: "errorbar", role: "alert",
                        span { "{err}" }
                        button { class: "errorbar-close", title: "닫기", onclick: move |_| ui.error.set(None), "✕" }
                    }
                }
                if let Some(msg) = ui.notice.read().clone() {
                    div { class: "errorbar notice", role: "status",
                        span { "{msg}" }
                        button { class: "errorbar-close", title: "닫기", onclick: move |_| ui.notice.set(None), "✕" }
                    }
                }
                div { class: "nw-tabs", role: "tablist",
                    // 탐색 뒤로·앞으로(배치 5 §8) — ⌘[ ⌘]와 같은 경로.
                    button { class: "nw-nav-btn", title: "뒤로 (⌘[)", "aria-label": "탐색 뒤로", onclick: move |_| { notes::nav_back(&mut ui); }, crate::icons::IcChevronLeft {} }
                    button { class: "nw-nav-btn", title: "앞으로 (⌘])", "aria-label": "탐색 앞으로", onclick: move |_| { notes::nav_forward(&mut ui); }, crate::icons::IcChevronRight {} }
                    for id in tabs.ids() {
                        {
                            let v = views.get(&id);
                            let t = v.map(|v| v.title.clone()).unwrap_or_else(|| "새 메모".into());
                            let dirty = v.is_some_and(|v| v.dirty);
                            let on = active == Some(id);
                            rsx! {
                                div { key: "{id}", role: "tab", "aria-selected": "{on}", class: if on { "nw-tab active" } else { "nw-tab" },
                                    onclick: move |_| ui.note_tabs.with_mut(|s| { s.activate(id); }),
                                    onauxclick: move |e| { if e.trigger_button() == Some(dioxus::html::input_data::MouseButton::Auxiliary) { notes::close_tab(&mut ui, id); } },
                                    span { class: "nw-tab-title", "{t}" }
                                    if dirty { span { class: "nw-dot", title: "저장 전", "●" } }
                                    button { class: "nw-tab-x", "aria-label": "탭 닫기",
                                        onclick: move |e| { e.stop_propagation(); notes::close_tab(&mut ui, id); },
                                        "✕"
                                    }
                                }
                            }
                        }
                    }
                    button { class: "nw-tab-add", "aria-label": "새 메모", onclick: move |_| { notes::new_memo(&mut ui); }, "+" }
                    div { class: "nw-tabs-search",
                        input { id: "nw-search", r#type: "search", placeholder: "메모 검색  ⌘K", "aria-label": "메모 검색",
                            value: "{query}",
                            oninput: move |e| query.set(e.value()),
                            onfocus: move |_| ui.set_input_focused(true),
                            onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                            oncompositionstart: move |_| ui.set_composing(true),
                            oncompositionend: move |_| ui.set_composing(false),
                        }
                    }
                }
                div { class: "nw-body",
                    if tabs.ids().is_empty() {
                        div { class: "nw-empty", "메모를 고르거나 새로 만드세요 · ⌘N" }
                    }
                    for id in tabs.ids() {
                        if let Some(d) = views.get(&id).filter(|v| v.mounted) {
                            {
                                let is_meeting = d.is_meeting;
                                let when = d.when.clone();
                                let on = active == Some(id);
                                rsx! {
                                    div { key: "b{id}", class: if on { "nw-doc" } else { "nw-doc d-none" },
                                        if is_meeting {
                                            div { class: "nw-meeting",
                                                span { "{when}" }
                                                button { onclick: move |_| { notes::finalize_doc(&mut ui, id, None, true); }, "지금 반영" }
                                            }
                                        }
                                        crate::components::note_editor::NoteEditor {
                                            doc_id: id,
                                            visible: on && !hidden,
                                            start_view: false,
                                            set_doc: d.set_doc.clone(),
                                            on_change: move |s: String| ui.note_docs.with_mut(|m| {
                                                if let Some(x) = m.get_mut(&id) {
                                                    x.latest = s;
                                                    x.last_change = Some(std::time::Instant::now());
                                                    x.unfinalized = true;
                                                }
                                            }),
                                            on_escape: move |_| {},
                                            esc: *esc_seq.read(),
                                            on_status: move |s: Result<String, String>| match s {
                                                Ok(m) => ui.notice.set(Some(m)),
                                                Err(e) => ui.error.set(Some(e)),
                                            },
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
