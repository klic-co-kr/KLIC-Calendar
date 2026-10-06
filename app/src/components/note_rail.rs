//! 폴더 레일(40px) — 전체·최상위 폴더 타일·미분류·＋ (스펙 2026-10-02-note-rail-nav §2).

#![allow(non_snake_case)]

use application::{AppCommand, FolderEntry, FolderFilter, FolderId, FolderTree, NoteFilter};
use dioxus::prelude::*;

use crate::components::hover_card::{HoverCard, HoverInfo};
use crate::components::note_org::{drop_note, run, NameEditor, NoteDrag};
use crate::notes::{self, FolderIcons};
use crate::state::UiState;

#[derive(Props, Clone, PartialEq)]
pub struct NoteRailProps {
    pub tree: FolderTree,
    /// 활성 필터 — 값 props(자식 신호 구독은 재렌더 보장 안 됨).
    pub filter: NoteFilter,
    pub icons: FolderIcons,
    /// 워크스페이스 Escape 순번 — 값이 바뀌면 `＋` 팝오버를 닫는다.
    pub esc: u64,
    pub drag: Signal<Option<NoteDrag>>,
    pub over: Signal<Option<Option<FolderId>>>,
    /// 아이콘 대화상자(워크스페이스 소유) — 폴더 타일 더블클릭으로 연다.
    pub icon_dlg: Signal<Option<FolderId>>,
    /// 휴지통 패널 열림 — 워크스페이스 소유, 하단 휴지통 타일이 토글한다.
    pub trash_open: Signal<bool>,
}

/// 타일 모서리 개수 배지 — 0이면 그리지 않고 100 이상은 99+.
fn badge_count(n: usize, title: &str) -> Element {
    if n == 0 {
        return rsx! {};
    }
    let text = if n > 99 { "99+".to_string() } else { n.to_string() };
    rsx! { span { class: "nw-tile-badge", title: "{title} {n}", "{text}" } }
}

/// 타일 CSS 클래스 — 선택(on)·드롭 대상(drop-on)·중립(전체/미분류).
pub fn tile_class(on: bool, hot: bool, neutral: bool) -> String {
    let mut c = String::from("nw-tile");
    if neutral {
        c.push_str(" neutral");
    }
    if on {
        c.push_str(" on");
    }
    if hot {
        c.push_str(" drop-on");
    }
    c
}

fn info(key: String, title: String, color: String, count: u32) -> HoverInfo {
    HoverInfo { key, title, color, lines: vec![format!("노트 {count}개")], tags: vec![], hint: String::new(), x: 0.0, y: 0.0 }
}

pub fn NoteRail(p: NoteRailProps) -> Element {
    let mut ui = use_context::<UiState>();
    let drag = p.drag;
    let mut over = p.over;
    let mut icon_dlg = p.icon_dlg;
    let esc = p.esc;
    let mut trash_open = p.trash_open;
    // 하단 타일 배지 — 노트·분류가 바뀔 때만 다시 센다.
    let trash_n = use_memo(move || {
        let _ = ui.note_org_rev.read();
        let _ = ui.note_rev.read();
        match crate::context::ctx().service.dispatch(AppCommand::ListTrash { limit: 500, offset: 0 }) {
            Ok(application::CommandEffect::Trash(l)) => l.len(),
            _ => 0,
        }
    });
    let scratch_dot = use_memo(move || {
        let _ = ui.note_rev.read();
        notes::scratch_has_content()
    });
    let daily_dot = use_memo(move || {
        let _ = ui.note_rev.read();
        notes::today_daily_has_content()
    });
    let mut adding = use_signal(|| false);
    let mut hover = use_signal(|| None::<HoverInfo>);
    use_effect(use_reactive!(|(esc,)| {
        let _ = esc;
        if *adding.peek() {
            adding.set(false);
        }
    }));
    let pcfg = crate::privacy::load();
    let cur = p.filter.folder;
    let sel_root = match cur {
        FolderFilter::Folder(id) => notes::root_of(&p.tree, id),
        _ => None,
    };
    let roots: Vec<FolderEntry> = p.tree.entries.iter().filter(|e| e.depth == 0).cloned().collect();
    let mut pick = move |f: FolderFilter| {
        let next = notes::select_folder(&ui.note_filter.peek(), f);
        ui.note_filter.set(next);
    };
    let show = move |h: HoverInfo, x: f64, y: f64| {
        let mut hv = hover;
        hv.set(Some(HoverInfo { x, y, ..h }));
    };
    let all_info = info("rail-all".into(), "전체".into(), String::new(), p.tree.total);
    let un_info = info("rail-unfiled".into(), "미분류".into(), String::new(), p.tree.unfiled);
    let un_hot = drag.read().is_some() && *over.read() == Some(None);
    rsx! {
        nav { class: "nw-rail", "data-testid": "note-rail", "aria-label": "폴더 레일",
            if drag.read().is_none() {
                if let Some(h) = hover.read().clone() {
                    { let k = h.key.clone(); rsx! { HoverCard { key: "{k}", h } } }
                }
            }
            button { class: tile_class(cur == FolderFilter::All, false, true), "data-testid": "rail-all",
                "aria-label": "전체", "aria-pressed": "{cur == FolderFilter::All}",
                onclick: move |_| pick(FolderFilter::All),
                onmouseenter: { let i = all_info.clone(); move |e| { let c = e.client_coordinates(); show(i.clone(), c.x, c.y); } },
                onmouseleave: move |_| hover.set(None),
                crate::icons::IcGrid {}
            }
            div { class: "nw-rail-list",
                for e in roots {
                    {
                        let id = e.folder.id;
                        let on = sel_root == Some(id);
                        let hot = drag.read().is_some() && *over.read() == Some(Some(id));
                        let hue = notes::folder_hue(id);
                        let label = crate::privacy::mask_text(&e.folder.name, &pcfg);
                        let key = crate::icons::resolve_icon_key(p.icons.get(&id).map(String::as_str).unwrap_or(""));
                        let i = info(format!("tile-{id}"), label.clone(), format!("hsl({hue} 55% 55%)"), e.note_count);
                        let i2 = i.clone();
                        rsx! {
                            button { key: "{id}", class: tile_class(on, hot, false), style: "--fh: {hue}",
                                "data-testid": "rail-tile-{id}", "aria-label": "{label}", "aria-pressed": "{on}",
                                onclick: move |_| pick(FolderFilter::Folder(id)),
                                ondblclick: move |_| { hover.set(None); icon_dlg.set(Some(id)); },
                                onmouseenter: move |e| {
                                    let c = e.client_coordinates();
                                    show(i.clone(), c.x, c.y);
                                    if drag.peek().is_some() { over.set(Some(Some(id))); }
                                },
                                onmousemove: move |e| {
                                    let c = e.client_coordinates();
                                    show(i2.clone(), c.x, c.y);
                                    if drag.peek().is_some() && *over.peek() != Some(Some(id)) { over.set(Some(Some(id))); }
                                },
                                onmouseleave: move |_| {
                                    hover.set(None);
                                    if *over.peek() == Some(Some(id)) { over.set(None); }
                                },
                                onmouseup: move |_| drop_note(ui, drag, over, Some(id)),
                                {crate::icons::folder_icon(key)}
                            }
                        }
                    }
                }
            }
            button { class: tile_class(cur == FolderFilter::Unfiled, un_hot, true), "data-testid": "rail-unfiled",
                "aria-label": "미분류", "aria-pressed": "{cur == FolderFilter::Unfiled}",
                onclick: move |_| pick(FolderFilter::Unfiled),
                onmouseenter: { let i = un_info.clone(); move |e| { let c = e.client_coordinates(); show(i.clone(), c.x, c.y); if drag.peek().is_some() { over.set(Some(None)); } } },
                onmousemove: move |_| { if drag.peek().is_some() && *over.peek() != Some(None) { over.set(Some(None)); } },
                onmouseleave: move |_| { hover.set(None); if *over.peek() == Some(None) { over.set(None); } },
                onmouseup: move |_| drop_note(ui, drag, over, None),
                crate::icons::IcInbox {}
                {badge_count(p.tree.unfiled as usize, "미분류 노트 수")}
            }
            button { class: "nw-tile neutral", "data-testid": "rail-daily", "aria-label": "오늘 업무일지",
                onclick: move |_| {
                    let today = crate::viewmodel::today(&crate::context::ctx().view_tz);
                    crate::notes::open_daily(&mut ui, today);
                },
                crate::icons::IcCalendar {}
                if *daily_dot.read() { span { class: "nw-tile-badge dot", title: "오늘 업무일지에 내용이 있습니다" } }
            }
            button { class: "nw-tile neutral", "data-testid": "rail-scratch", "aria-label": "스크래치 임시 메모",
                onclick: move |_| crate::notes::open_scratchpad(&mut ui),
                crate::icons::IcMemo {}
                if *scratch_dot.read() { span { class: "nw-tile-badge dot", title: "스크래치에 내용이 있습니다" } }
            }
            // 마크다운 가져오기(배치 4 §8) — .md 파일들을 메모로.
            button { class: "nw-tile neutral", "data-testid": "rail-import", "aria-label": "마크다운 가져오기", title: "마크다운 가져오기",
                onclick: move |_| {
                    match crate::external::pick_markdown_files() {
                        Ok(Some(paths)) if !paths.is_empty() => {
                            let (ok, failed) = crate::notes::import_markdown(&paths);
                            let msg = if failed.is_empty() {
                                format!("가져온 메모 {ok}개")
                            } else {
                                format!("가져온 메모 {ok}개 — 실패: {}", failed.join(", "))
                            };
                            ui.notice.set(Some(msg));
                        }
                        Ok(_) => {}
                        Err(e) => ui.notice.set(Some(format!("파일 선택 실패: {e}"))),
                    }
                },
                crate::icons::IcFile {}
            }
            button { class: "nw-tile neutral", "data-testid": "rail-add", "aria-label": "폴더 추가",
                onclick: move |_| { let v = !*adding.peek(); adding.set(v); },
                crate::icons::IcPlus {}
            }
            // 휴지통 — 삭제한 노트가 있으면 개수 배지. 눌러 사이드바 휴지통 패널을 연다.
            button { class: tile_class(*trash_open.read(), false, true), "data-testid": "rail-trash",
                "aria-label": "휴지통", "aria-pressed": "{*trash_open.read()}",
                onclick: move |_| { let v = !*trash_open.peek(); trash_open.set(v); },
                crate::icons::IcTrash {}
                {badge_count(*trash_n.read(), "삭제한 노트 수")}
            }
            if *adding.read() {
                div { class: "nw-rail-pop", role: "dialog", "aria-label": "새 폴더",
                    NameEditor { hint: "새 폴더 이름", initial: String::new(),
                        on_commit: move |name: String| {
                            if run(ui, AppCommand::CreateFolder { name, parent: None }) { adding.set(false); }
                        },
                        on_cancel: move |_| adding.set(false),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 타일_클래스_조합() {
        assert_eq!(tile_class(false, false, false), "nw-tile");
        assert_eq!(tile_class(true, false, false), "nw-tile on");
        assert_eq!(tile_class(false, true, false), "nw-tile drop-on");
        assert_eq!(tile_class(true, true, true), "nw-tile neutral on drop-on");
    }
}
