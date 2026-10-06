//! 공용 노트 편집기 — CodeMirror 라이브 프리뷰(편집) / ammonia 렌더(보기), 툴바·첨부.
//! 모달(note_panel)과 워크스페이스(note_workspace)가 같이 쓴다. 저장은 하지 않는다 —
//! 변경은 `on_change`로 올리고, 저장 시점은 호출자(TabDoc·자동 저장)가 정한다.

#![allow(non_snake_case)]

use application::NoteId;
use application::CommandEffect;
use dioxus::html::HasFileData;
use dioxus::prelude::*;

use crate::editor_bridge::{self as eb, EditorCmd, EditorMsg};
use crate::note_render as nr;
use crate::state::UiState;

#[derive(Props, Clone, PartialEq)]
pub struct NoteEditorProps {
    /// 편집기 키 = 첨부 폴더 id = `ui.note_docs` 키. 마운트 시 본문은 `note_docs[doc_id].latest`에서
    /// 읽는다(본문을 props로 매 렌더 복제하지 않음, Q7). 이후 변경은 `set_doc`로만.
    pub doc_id: NoteId,
    /// 숨김 탭은 false — 파괴하지 않고 감춘다(Undo 유지).
    pub visible: bool,
    /// 처음에 보기 모드로.
    pub start_view: bool,
    /// 문서 교체 요청(일련번호, 본문).
    pub set_doc: Option<(u64, String)>,
    pub on_change: EventHandler<String>,
    pub on_escape: EventHandler<()>,
    pub on_status: EventHandler<Result<String, String>>,
    /// 워크스페이스 Escape 순번 — 머리줄 팝오버 닫기(값 props). 모달은 기본값 0.
    #[props(default)]
    pub esc: u64,
}

pub fn NoteEditor(p: NoteEditorProps) -> Element {
    let mut ui = use_context::<UiState>();
    let key = p.doc_id.to_string();
    let mut view_mode = use_signal(|| p.start_view);
    // 마운트 본문 — 호출자가 note_docs에 먼저 등록한다(open_target·open_in_workspace).
    let initial: String = use_hook(|| ui.note_docs.peek().get(&p.doc_id).map(|d| d.latest.clone()).unwrap_or_default());
    let mut text = use_signal({
        let i = initial.clone();
        move || i
    }); // 보기 모드 렌더·폴백 입력의 현재 본문
    let mut fallback = use_signal(|| false);
    let mut ready = use_signal(|| false);
    // 중복 error 억제(Task 7 재검토) — JS가 편집 트랜잭션마다 error를 쏟는 병리 케이스에서
    // 같은 문구의 폴백 전환·상태 배너를 한 번만 보여준다.
    let mut last_error = use_signal(|| None::<String>);
    let mut files = use_signal({
        let k = key.clone();
        move || nr::list(&k)
    });
    let mut dragging = use_signal(|| false);
    let mut chan = use_signal(|| None::<document::Eval>);
    let mut last_set = use_signal(|| 0u64);
    // 개요 팝오버 — 현재 본문의 제목 목록(배치 3 §7). 키 입력마다 다시 스캔한다.
    let mut outline_open = use_signal(|| false);
    // [[링크]] 호버 프리뷰 카드(배치 3 §10) — HoverLink 메시지가 값을 정리한다.
    let mut wiki_hover = use_signal(|| None::<crate::components::hover_card::HoverInfo>);
    // 타이프라이터 스크롤(배치 4 §5) — 토글은 툴바, 값은 KV.
    let mut typewriter = use_signal(crate::notes::read_typewriter);
    // 워드랩(배치 5 §6) — 기본 켬.
    let mut wrap = use_signal(crate::notes::read_word_wrap);
    // 줄 번호(배치 5 §10) — 기본 끔.
    let mut gutter = use_signal(crate::notes::read_line_numbers);
    // 노트 잠금(배치 4 §6) — 이 메모만 읽기 전용.
    let mut locked = use_signal(|| crate::notes::read_note_locked(&p.doc_id));
    let outline_items = crate::notes::outline(text.peek().as_str());

    let send = move |cmd: EditorCmd| {
        if let Some(ev) = chan.peek().as_ref() {
            let _ = ev.send(cmd.to_json());
        }
    };
    // 폴백 진입(공용) — textarea를 깔기 전에 마운트 실패가 남긴 .cm-editor 잔해를
    // 비운다(형제 관계라 입력을 가로챌 수는 없지만 잔여 DOM이 남지 않게, Task 7 재검토).
    let clear_host = {
        let k = key.clone();
        move || {
            document::eval(&format!("document.getElementById('ne-{k}').replaceChildren()"));
        }
    };
    let on_change = p.on_change;
    let on_escape = p.on_escape;
    let on_status = p.on_status;
    let enter_fallback = move |msg: String| {
        if last_error.peek().as_deref() == Some(msg.as_str()) {
            return;
        }
        last_error.set(Some(msg.clone()));
        fallback.set(true);
        clear_host();
        on_status.call(Err(msg));
    };
    // use_future의 클로저는 FnMut — 원본을 안으로 move할 수 없으니 복제본만 넣는다.
    let cb_timeout = enter_fallback.clone();
    let cb_loop = enter_fallback;
    // 마운트 때 읽은 노트별 커서 — ready 직후 복원(배치 3 §6).
    let saved_cursor: Option<u64> = use_hook(|| crate::notes::read_note_cursor(&p.doc_id));
    let cb_cursor = p.doc_id.clone();
    // 노트 잠금(배치 4 §6) — 마운트 때 읽어 ready 직후 반영.
    let cb_lock = p.doc_id.clone();

    // 마운트·수신 루프.
    let mount_key = key.clone();
    use_future(move || {
        let (k, doc) = (mount_key.clone(), initial.clone());
        // FnMut 클로저 안에서는 캡처를 move할 수 없다 — clone으로 새 바인딩을 만들어 async로 보낸다.
        let mut timeout_fallback = cb_timeout.clone();
        let mut loop_fallback = cb_loop.clone();
        async move {
            let mut ev = document::eval(&eb::mount_script(&k, &doc));
            chan.set(Some(ev.clone()));
            // 3초 안에 ready가 없으면 textarea 폴백(스펙 4장 4번) — app tokio는 "time"만 있어
            // select!/pin! 매크로를 쓸 수 없다(P3). 별도 태스크로 감시.
            spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                if !*ready.peek() {
                    timeout_fallback("편집기를 불러오지 못해 기본 입력창으로 엽니다".into());
                }
            });
            loop {
                let Ok(v) = ev.recv::<serde_json::Value>().await else { break };
                match eb::parse_msg(&v) {
                    Some(EditorMsg::Ready) => {
                        ready.set(true);
                        // `[[` 제목·`#` 태그 자동완성 후보(배치 4 §1·2) — ready 직후 1회 내린다.
                        let _ = ev.send(EditorCmd::SetLists {
                            titles: crate::notes::note_titles(),
                            tags: crate::notes::all_tag_names(),
                        }.to_json());
                        let _ = ev.send(EditorCmd::Typewriter(crate::notes::read_typewriter()).to_json());
                        let _ = ev.send(EditorCmd::SetReadonly(crate::notes::read_note_locked(&cb_lock)).to_json());
                        let _ = ev.send(EditorCmd::WordWrap(crate::notes::read_word_wrap()).to_json());
                        let _ = ev.send(EditorCmd::LineNumbers(crate::notes::read_line_numbers()).to_json());
                        if let Some(pos) = saved_cursor {
                            let _ = ev.send(EditorCmd::SetCursor(pos).to_json());
                        }
                    }
                    Some(EditorMsg::Selection(pos)) => {
                        crate::notes::write_note_cursor(&cb_cursor.clone(), pos);
                    }
                    Some(EditorMsg::HoverLink { title, x, y }) => {
                        // [[링크]] 호버 프리뷰 — 제목을 찾으면 발췌 카드, 빈 제목이면 치운다.
                        if title.trim().is_empty() {
                            wiki_hover.set(None);
                        } else {
                            let mut ui2 = ui;
                            wiki_hover.set(match crate::notes::wiki_hover_preview(&title) {
                                Some((display, body)) => Some(crate::components::hover_card::HoverInfo {
                                    key: format!("wl:{title}"),
                                    title: display,
                                    color: String::new(),
                                    lines: if body.is_empty() { vec!["(빈 메모)".to_string()] } else { vec![body] },
                                    tags: Vec::new(),
                                    hint: "⌘클릭 — 열기".to_string(),
                                    x,
                                    y,
                                }),
                                None => None,
                            });
                        }
                    }
                    Some(EditorMsg::Change(d)) => {
                        text.set(d.clone());
                        on_change.call(d);
                    }
                    Some(EditorMsg::Focus(f)) => {
                        ui.set_input_focused(f);
                        ui.rich_focused.set(f);
                        if !f {
                            ui.set_composing(false);
                        }
                    }
                    Some(EditorMsg::Compose(a)) => ui.set_composing(a),
                    Some(EditorMsg::Escape) => on_escape.call(()),
                    Some(EditorMsg::OpenLink(href)) => {
                        // [[위키링크]] — wiki: 스킴은 브라우저 대신 같은 앱 탭으로 연다.
                        if let Some(title) = href.strip_prefix("wiki:") {
                            let mut ui = ui; // UiState는 Copy — 로컬 가변 복제
                            crate::notes::open_wiki(&mut ui, title);
                            continue;
                        }
                        // 맨 날짜 — date: 스킴은 그날 일일 노트 탭으로.
                        if let Some(iso) = href.strip_prefix("date:") {
                            if let Some(d) = crate::notes::date_from_link(iso) {
                                let mut ui = ui;
                                crate::notes::open_daily(&mut ui, d);
                                continue;
                            }
                        }
                        let r = match nr::parse_url(&href) {
                            Some((nid, name)) => nr::path_of(&nid, &name)
                                .ok_or_else(|| "첨부 파일이 없습니다".to_string())
                                .and_then(|path| crate::external::open_path(&path)),
                            None => crate::external::open_url(&href),
                        };
                        if let Err(e) = r {
                            on_status.call(Err(format!("열기 실패: {e}")));
                        }
                    }
                    Some(EditorMsg::PasteImage { mime, bytes }) => {
                        match nr::save_bytes(&k, &paste_name(&mime), &bytes) {
                            Ok(name) => {
                                let _ = ev.send(EditorCmd::Insert(image_md(&k, &name)).to_json());
                                files.set(nr::list(&k));
                                on_status.call(Ok("이미지를 붙여넣었습니다".into()));
                            }
                            Err(e) => on_status.call(Err(format!("붙여넣기 실패: {e}"))),
                        }
                    }
                    Some(EditorMsg::ImportImage(url)) => {
                        // 외부 이미지 → 첨부로 내려받기(링크는 원본이 사라지면 깨지고 열 때마다 외부 요청이 나간다).
                        let (nk, nev, mut nfiles, nstatus) = (k.clone(), ev.clone(), files, on_status.clone());
                        spawn(async move {
                            let (bk, bu) = (nk.clone(), url.clone());
                            let r = match tokio::task::spawn_blocking(move || crate::image_import::import(&bk, &bu)).await {
                                Ok(r) => r,
                                Err(e) => Err(e.to_string()),
                            };
                            match r {
                                Ok(name) => {
                                    let path = format!("{}{nk}/{}", nr::URL_PREFIX, nr::encode(&name));
                                    let _ = nev.send(EditorCmd::ImageImported { url, path }.to_json());
                                    nfiles.set(nr::list(&nk));
                                    nstatus.call(Ok("외부 이미지를 첨부로 저장했습니다".into()));
                                }
                                Err(e) => {
                                    let _ = nev.send(EditorCmd::ImageImportFailed { url }.to_json());
                                    nstatus.call(Err(format!("이미지 가져오기 실패: {e}")));
                                }
                            }
                        });
                    }
                    Some(EditorMsg::Error(m)) => {
                        loop_fallback(format!("편집기 오류 — 기본 입력창으로 전환: {m}"));
                    }
                    None => {}
                }
            }
        }
    });
    use_drop(move || {
        if let Some(ev) = chan.peek().as_ref() {
            let _ = ev.send(EditorCmd::Destroy.to_json());
        }
        ui.set_input_focused(false);
        ui.rich_focused.set(false);
        ui.set_composing(false);
    });

    // 문서 교체 요청(보드 상태 병합 결과 등) — 렌더 중 신호 쓰기 금지(P6), effect에서 일련번호가 바뀔 때만.
    let set_doc = p.set_doc.clone();
    use_effect(use_reactive!(|set_doc| {
        if let Some((seq, d)) = set_doc {
            if seq != *last_set.peek() {
                last_set.set(seq);
                text.set(d.clone());
                send(EditorCmd::SetDoc(d));
            }
        }
    }));

    // ── 첨부 — 본문 삽입은 이미지·영상만, 나머지는 첨부 칩 목록으로 ──
    //
    // 본문에 파일명 텍스트를 남기지 않는다(요청 2026-10-02): 이미지는 `![](…)` 빈 alt로
    // 화면에 그림만 나오게, 영상은 플레이어만, 그 외 파일은 본문 삽입 없이 툴바 바로
    // 아래 첨부 칩 목록(클릭하면 열림)으로. 복사는 동기(구판과 동일 — 큰 파일은 잠깐
    // 멈춤)이고 완료는 칩 목록 갱신 + 통지로 확인된다.
    let attach_key = key.clone();
    let mut attach = move |paths: Vec<std::path::PathBuf>| {
        let (mut names, mut errs) = (Vec::new(), Vec::new());
        for path in paths {
            match nr::copy(&attach_key, &path) {
                Ok(name) => names.push(name),
                Err(e) => errs.push(e),
            }
        }
        if names.is_empty() && errs.is_empty() {
            return;
        }
        let mds: Vec<String> = names.iter().filter(|n| nr::is_image(n) || nr::is_video(n)).map(|n| image_md(&attach_key, n)).collect();
        if !mds.is_empty() {
            if *fallback.peek() {
                let mut b = text.peek().trim_end().to_string();
                b.push_str("\n\n");
                b.push_str(&mds.join("\n"));
                b.push('\n');
                text.set(b.clone());
                on_change.call(b);
            } else {
                send(EditorCmd::Insert(mds.join("\n")));
            }
        }
        files.set(nr::list(&attach_key));
        let n = names.len();
        on_status.call(if errs.is_empty() { Ok(format!("첨부 {n}개 추가{}", if mds.is_empty() { " — 아래 첨부 목록에 있음" } else { "" })) } else { Err(format!("첨부 실패: {}", errs.join(", "))) });
    };
    let mut attach_pick = attach.clone();

    let is_view = *view_mode.read();
    let host_hidden = !p.visible || is_view || *fallback.read();
    let html = if is_view { nr::render(&text.read()) } else { String::new() };
    let file_rows: Vec<(String, String)> = files.read().iter().map(|(n, sz)| (n.clone(), nr::size_label(*sz))).collect();

    rsx! {
        div {
            // 표시 토글은 클래스로(hidden 속성은 false여도 `hidden="false"`로 찍혀 [hidden]이 발동한다).
            class: if !p.visible { "ne-wrap d-none" } else if *dragging.read() { "ne-wrap dragging" } else { "ne-wrap" },
            ondragover: move |e| { e.prevent_default(); dragging.set(true); },
            ondragleave: move |_| dragging.set(false),
            ondrop: move |e| {
                e.prevent_default();
                dragging.set(false);
                let paths: Vec<std::path::PathBuf> = e.files().iter().map(|f| f.path()).filter(|path| !path.as_os_str().is_empty()).collect();
                if !paths.is_empty() {
                    attach(paths);
                }
            },
            if let Some(h) = wiki_hover.read().clone() {
                { let k = h.key.clone(); rsx! { crate::components::hover_card::HoverCard { key: "{k}", h } } }
            }
            div { class: "ne-bar", role: "toolbar", "aria-label": "서식",
                if !is_view {
                    // 잠금 노트 — 서식·첨부 버튼은 못 쓰게(편집 경로 전부 차단, 적대검토).
                    for (i, (label, title, tool)) in eb::TOOLS.iter().enumerate() {
                        button { key: "t{i}", title: "{title}", "aria-label": "{title}",
                            disabled: *locked.read(),
                            onmousedown: move |e| e.prevent_default(), // 편집기 포커스 유지
                            onclick: move |_| send(EditorCmd::Tool(*tool)),
                            // 도구 모양 라벨은 SVG로, 글자 라벨(H1·B·I·`·1.)은 텍스트로.
                            {
                                match *label {
                                    "🔗" => rsx! { crate::icons::IcLink {} },
                                    "☐" => rsx! { crate::icons::IcTodo {} },
                                    "❝" => rsx! { crate::icons::IcQuote {} },
                                    "▦" => rsx! { crate::icons::IcTable {} },
                                    "▸" => rsx! { crate::icons::IcChevronRight {} },
                                    "—" => rsx! { crate::icons::IcMinus {} },
                                    "•" => rsx! { crate::icons::IcList {} },
                                    _ => rsx! { "{label}" },
                                }
                            }
                        }
                    }
                    // 개요 — 제목 목록 팝오버(배치 3 §7). 클릭하면 커서 복원 경로로 굴린다.
                if !outline_items.is_empty() {
                    button { class: if *outline_open.read() { "active" } else { "" }, title: "개요", "aria-label": "개요",
                        onmousedown: move |e| e.prevent_default(),
                        onclick: move |_| { let v = !*outline_open.peek(); outline_open.set(v); },
                        crate::icons::IcList {}
                    }
                }
                // 파일 선택은 자체 다이얼로그(external::pick_files) — dioxus의 input[type=file]는
                    // accept 없으면 확장자 `*` 필터로 macOS 패널 전체가 비활성화된다(실측 2026-10-02).
                    button { class: "ne-attach", title: "이미지·파일 첨부 (끌어 놓기·붙여넣기도 됨)", "data-testid": "note-attach",
                        disabled: *locked.read(),
                        onmousedown: move |e| e.prevent_default(),
                        onclick: move |_| {
                            match crate::external::pick_files() {
                                Ok(Some(paths)) if !paths.is_empty() => attach_pick(paths),
                                Ok(_) => {}
                                Err(e) => on_status.call(Err(format!("파일 선택 실패: {e}"))),
                            }
                        },
                        crate::icons::IcPaperclip {}
                    }
                    // 타이프라이터 — 커서 줄을 화면 한가운데(배치 4 §5). 값은 KV에 저장.
                    button {
                        class: if *typewriter.read() { "active" } else { "" },
                        title: "타이프라이터 — 커서 줄을 가운데 유지", "aria-label": "타이프라이터",
                        onmousedown: move |e| e.prevent_default(),
                        onclick: move |_| {
                            let next = !*typewriter.peek();
                            typewriter.set(next);
                            let _ = crate::notes::write_typewriter(next);
                            send(EditorCmd::Typewriter(next));
                        },
                        crate::icons::IcMoveVertical {}
                    }
                    // 워드랩 — 긴 줄 접기(배치 5 §6). 값은 KV에 저장.
                    button {
                        class: if *wrap.read() { "active" } else { "" },
                        title: "줄바꿈 — 긴 줄 접기", "aria-label": "줄바꿈",
                        onmousedown: move |e| e.prevent_default(),
                        onclick: move |_| {
                            let next = !*wrap.peek();
                            wrap.set(next);
                            let _ = crate::notes::write_word_wrap(next);
                            send(EditorCmd::WordWrap(next));
                        },
                        crate::icons::IcWrapText {}
                    }
                    // 줄 번호(배치 5 §10). 값은 KV에 저장.
                    button {
                        class: if *gutter.read() { "active" } else { "" },
                        title: "줄 번호", "aria-label": "줄 번호",
                        onmousedown: move |e| e.prevent_default(),
                        onclick: move |_| {
                            let next = !*gutter.peek();
                            gutter.set(next);
                            let _ = crate::notes::write_line_numbers(next);
                            send(EditorCmd::LineNumbers(next));
                        },
                        crate::icons::IcListOrdered {}
                    }
                    // 체크박스 일괄(배치 5 §7) — 미완료→전부 완료, 없으면 전부 해제.
                    button {
                        title: "체크박스 일괄 — 미완료를 모두 완료로, 다시 누르면 모두 해제", "aria-label": "체크박스 일괄 토글",
                        disabled: *locked.read(),
                        onmousedown: move |e| e.prevent_default(),
                        onclick: move |_| send(EditorCmd::CheckAll),
                        crate::icons::IcCheckSquare {}
                    }
                    // 노트 잠금 — 이 메모만 읽기 전용(배치 4 §6). 값은 KV에 저장.
                    {
                        let lock_key_id = p.doc_id.clone();
                        rsx! {
                            button {
                                class: if *locked.read() { "active" } else { "" },
                                title: "메모 잠금 — 읽기 전용으로 바꾸기", "aria-label": "메모 잠금", "data-testid": "note-lock",
                                onmousedown: move |e| e.prevent_default(),
                                onclick: move |_| {
                                    let next = !*locked.peek();
                                    locked.set(next);
                                    let _ = crate::notes::write_note_locked(&lock_key_id, next);
                                    send(EditorCmd::SetReadonly(next));
                                },
                                if *locked.read() { crate::icons::IcLock {} } else { crate::icons::IcUnlock {} }
                            }
                        }
                    }
                }
                span { class: "ne-sp" }
                button { class: if !is_view { "active" } else { "" }, onclick: move |_| view_mode.set(false), "편집" }
                button { class: if is_view { "active" } else { "" }, onclick: move |_| view_mode.set(true), "보기" }
                // 개요 팝오버 — 툴바 바로 아래(배치 3 §7).
                if *outline_open.read() && !outline_items.is_empty() {
                    div { class: "ne-outline", role: "menu", "aria-label": "개요", "data-testid": "note-outline",
                        for (lv, t, pos) in &outline_items {
                            {
                                let cls = format!("ne-outline-item lv{lv}");
                                let t2 = t.clone();
                                let pos = *pos;
                                rsx! {
                                    button { key: "{pos}", class: "{cls}", title: "{t2}",
                                        onclick: move |_| {
                                            outline_open.set(false);
                                            send(EditorCmd::SetCursor(pos as u64));
                                        },
                                        "{t}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            // 머리줄 — 폴더 필·태그 칩(스펙 §3). 툴바와 첨부 목록 사이.
            crate::components::note_org::NoteMetaBar { doc_id: p.doc_id, esc: p.esc }
            // 링크 — 나가는 링크·백링크(배치 3 §5). 메타바 바로 아래.
            NoteLinks { doc_id: p.doc_id }
            // 첨부 목록 — 툴바 바로 아래(추가됐는지 바로 보이게). 클릭하면 파일을 연다.
            if !file_rows.is_empty() {
                div { class: "ne-files", "data-testid": "note-files",
                    for (n, sz) in &file_rows {
                        {
                            let (nid, nm) = (key.clone(), n.clone());
                            rsx! {
                                button { key: "{n}", class: "ne-file-chip", title: "{n} 열기",
                                    onclick: move |_| {
                                        if let Some(p) = nr::path_of(&nid, &nm) {
                                            if let Err(e) = crate::external::open_path(&p) {
                                                on_status.call(Err(format!("열기 실패: {e}")));
                                            }
                                        }
                                    },
                                    if nr::is_image(n) { crate::icons::IcImage {} } else { crate::icons::IcFile {} }
                                    " {n}"
                                    span { class: "ne-file-size", "{sz}" }
                                }
                            }
                        }
                    }
                }
            }
            div { id: "ne-{key}", class: if host_hidden { "ne-host d-none" } else { "ne-host" } }
            if *fallback.read() && !is_view {
                // 잠금 노트 — 폴백 입력창도 읽기 전용(적대검토: JS 경로만 막으면 폴백이 뚫린다).
                textarea { class: "ne-fallback", "aria-label": "노트 내용(마크다운)",
                    readonly: *locked.read(),
                    value: "{text}",
                    oninput: move |e| {
                        if *locked.read() { return; }
                        let v = e.value(); text.set(v.clone()); on_change.call(v);
                    },
                    onfocus: move |_| ui.set_input_focused(true),
                    onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                }
            }
            if is_view {
                div { class: "ne-view np-preview", dangerous_inner_html: "{html}" }
            }
        }
    }
}

/// 나가는 링크·백링크(배치 3 §5) — 메타바 아래 한두 줄. 나가는 링크는 본문에서
/// 즉석(키 입력마다), 백링크는 저장된 제목 기준으로 분류 리비전 때만 다시 본다.
#[derive(Props, Clone, PartialEq)]
struct NoteLinksProps {
    doc_id: NoteId,
}

fn NoteLinks(p: NoteLinksProps) -> Element {
    let ui = use_context::<UiState>();
    let doc_id = p.doc_id;
    let body = ui.note_docs.read().get(&doc_id).map(|d| d.latest.clone()).unwrap_or_default();
    let outgoing = crate::notes::wiki_links_in(&body);
    let saved_id = use_memo(move || ui.note_docs.read().get(&doc_id).and_then(|d| d.note.as_ref().map(|n| n.id)));
    // 태그 편집기와 같은 관례 — saved_id 값이 같으면 키 입력마다 조회가 돌지 않는다.
    // note_rev가 아니라 분류 리비전만 구독 — 자동 저장(~1초)마다 500건 조회가 돌지 않게(검토 8).
    let back = use_memo(move || {
        let _ = ui.note_org_rev.read();
        let Some(id) = *saved_id.read() else { return Vec::new() };
        let Ok(CommandEffect::Note(Some(me))) = crate::context::ctx().service.dispatch(application::AppCommand::GetNote(id)) else {
            return Vec::new();
        };
        let title = crate::note_tabs::display_title(&me);
        let all = match crate::context::ctx().service.dispatch(application::AppCommand::ListRecentNotes {
            kinds: vec![
                application::NoteKind::Memo,
                application::NoteKind::Daily,
                application::NoteKind::Weekly,
                application::NoteKind::Meeting,
            ],
            limit: 500,
            offset: 0,
            folder: application::FolderFilter::default(),
            tag: None,
        }) {
            Ok(CommandEffect::Notes(n)) => n,
            _ => Vec::new(),
        };
        crate::notes::backlinks(&title, &all)
            .iter()
            .filter_map(|bid| all.iter().find(|x| x.id == *bid).cloned())
            .collect::<Vec<application::Note>>()
    });
    let back = back.read().clone();
    if outgoing.is_empty() && back.is_empty() {
        return rsx! {};
    }
    let pcfg = crate::privacy::load();
    rsx! {
        div { class: "ne-links", "data-testid": "note-links",
            if !outgoing.is_empty() {
                div { class: "ne-links-row",
                    span { class: "ne-links-label", "링크" }
                    for t in &outgoing {
                        {
                            let t = t.clone();
                            rsx! {
                                button { class: "ne-link-chip", title: "{t} 열기(없으면 만들기)",
                                    onclick: move |_| {
                                        let mut ui = ui;
                                        crate::notes::open_wiki(&mut ui, &t);
                                    },
                                    "{t}"
                                }
                            }
                        }
                    }
                }
            }
            if !back.is_empty() {
                div { class: "ne-links-row",
                    span { class: "ne-links-label", "백링크" }
                    for n in &back {
                        {
                            let label = crate::privacy::mask_text(&crate::note_tabs::display_title(n), &pcfg);
                            let tgt = n.clone();
                            rsx! {
                                button { class: "ne-link-chip", title: "{label} 열기",
                                    onclick: move |_| {
                                        let mut ui = ui;
                                        crate::notes::open_target(&mut ui, crate::notes::NoteTarget::from_note(&tgt));
                                    },
                                    "{label}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// 본문 삽입용 마크다운 — 이미지는 빈 alt(화면에 그림만, 파일명 텍스트 없음),
/// 영상은 플레이어. 그 외 파일은 호출자가 삽입하지 않는다(첨부 칩 목록으로).
fn image_md(note_id: &str, name: &str) -> String {
    let url = format!("{}{note_id}/{}", nr::URL_PREFIX, nr::encode(name));
    if nr::is_video(name) {
        format!("<video src=\"{url}\" controls width=\"100%\"></video>")
    } else {
        format!("![]({url})")
    }
}

fn paste_name(mime: &str) -> String {
    let ext = match mime {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    };
    format!("붙여넣기-{}.{ext}", application::chrono::Local::now().format("%Y%m%d-%H%M%S"))
}
