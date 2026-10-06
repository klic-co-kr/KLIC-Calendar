//! 메모 워크스페이스·공용 편집기 CSS — 테마 토큰(var(--…))만 사용.

pub const NOTE_CSS: &str = r#"
.ne-host { flex: 1; min-height: 0; overflow: auto; }
/* 표시 토글은 hidden 속성 대신 클래스로 — Dioxus는 bool 속성을 `hidden="false"`로도
   찍어서 속성 존재만 보는 `[hidden]` 셀렉터가 거짓에도 발동한다(실측 2026-10-02:
   메모 모드가 통째로 빈 화면이던 원인). */
.d-none { display: none !important; }
.ne-host .cm-editor { height: 100%; font-family: var(--font-sans); font-size: calc(15px * var(--note-zoom, 1)); line-height: 1.7; color: var(--ink); background: transparent; }
.ne-host .cm-editor.cm-focused { outline: none; }
.ne-host .cm-content { padding: 24px 32px 120px; max-width: 820px; margin: 0 auto;
  word-break: normal; overflow-wrap: anywhere; line-break: strict; }
.ne-host .cm-line { padding: 0; }
.cm-md-h1 { font-size: 1.75em; font-weight: 700; line-height: 1.35; }
.cm-md-h2 { font-size: 1.4em; font-weight: 700; }
.cm-md-h3 { font-size: 1.18em; font-weight: 700; }
.cm-md-h4 { font-weight: 700; }
.cm-md-strong { font-weight: 700; }
.cm-md-em { font-style: italic; }
.cm-md-strike { text-decoration: line-through; color: var(--dim); }
.cm-md-code { font-family: var(--font-mono, ui-monospace, Menlo, monospace); font-size: .9em; background: var(--note-code-bg, #000000); border: 1px solid color-mix(in srgb, #fff 18%, transparent); border-radius: 5px; padding: .06em 5px; color: var(--note-code-fg, #ffffff); }
.cm-md-link { color: var(--accent); text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
.cm-md-wikilink { color: var(--accent); text-decoration: underline dashed; text-underline-offset: 3px; cursor: pointer; }
.cm-md-date { color: var(--accent); text-decoration: underline dotted; text-underline-offset: 3px; cursor: pointer; }
.cm-md-footnote { color: var(--accent); opacity: 0.75; font-size: 0.9em; cursor: pointer; }
.cm-md-callout { --co: var(--accent); border-left: 3px solid var(--co); background: color-mix(in srgb, var(--co) 7%, transparent); padding-left: 10px !important; }
.cm-md-callout-title { font-weight: 600; }
.cm-md-callout-note { --co: #4a8df0; }
.cm-md-callout-tip { --co: #3fae6a; }
.cm-md-callout-warning { --co: #e8a13c; }
.cm-md-callout-important { --co: #9a6bf0; }
.cm-md-callout-caution { --co: #e05555; }
.np-preview blockquote.co { --co: var(--accent); border-left: 3px solid var(--co); background: color-mix(in srgb, var(--co) 7%, transparent); border-radius: 0 6px 6px 0; padding: 6px 12px; margin: 6px 0; }
.np-preview .co-badge { font-size: 11px; font-weight: 600; letter-spacing: 0.03em; text-transform: uppercase; color: var(--co); margin-right: 6px; }
.np-preview .co-note { --co: #4a8df0; }
.np-preview .co-tip { --co: #3fae6a; }
.np-preview .co-warning { --co: #e8a13c; }
.np-preview .co-important { --co: #9a6bf0; }
.np-preview .co-caution { --co: #e05555; }
.ne-links { display: flex; flex-direction: column; gap: 2px; padding: 0 12px 2px; }
.ne-links-row { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; min-width: 0; }
.ne-links-label { font-size: 11px; color: var(--dim); flex: none; }
.ne-link-chip { max-width: 220px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12px; padding: 1px 8px; border-radius: 999px; background: color-mix(in srgb, var(--accent) 10%, transparent); color: var(--accent); }
.cm-md-quote { border-left: 3px solid color-mix(in srgb, var(--ink) 20%, transparent); padding-left: 12px !important; color: var(--dim); }
.cm-md-codeblock, .cm-md-mono { font-family: var(--font-mono, ui-monospace, Menlo, monospace); font-size: 12.5px; line-height: 1.55; tab-size: 4; }
.cm-md-codeblock { background: color-mix(in srgb, var(--ink) 6%, transparent); }
/* 펜스 블록 — 좌측 액센트 줄로 블록임을 보이고 좌우 숨을 준다 */
.ne-host .cm-md-codeblock { padding: 1px 12px; border-left: 2px solid color-mix(in srgb, var(--ink) 16%, transparent); background: var(--note-code-bg, #000000); border-radius: 6px; color: var(--note-code-fg, #ffffff); }
.ne-host .cm-md-copy { margin-left: 4px; vertical-align: middle; }
/* 구문 강조(배치 5 §1) — 주석·키워드는 앱 변수로 테마 적응, 문자열·숫자는 잉크 섞어 명암 보장 */
.cm-tok-com { color: var(--dim); font-style: italic; }
.cm-tok-kw { color: var(--note-tok-kw, var(--accent)); }
.cm-tok-str { color: var(--note-tok-str, color-mix(in srgb, #2f9e5f 70%, var(--ink))); }
.cm-tok-num { color: var(--note-tok-num, color-mix(in srgb, #d97a2b 70%, var(--ink))); }
/* 보기 모드 같은 규칙(배치 5 §2) */
.ne-view .tok-com { color: var(--dim); font-style: italic; }
.ne-view .tok-kw { color: var(--note-tok-kw, var(--accent)); }
.ne-view .tok-str { color: var(--note-tok-str, color-mix(in srgb, #2f9e5f 70%, var(--ink))); }
.ne-view .tok-num { color: var(--note-tok-num, color-mix(in srgb, #d97a2b 70%, var(--ink))); }
.cm-md-hr { color: transparent; border-bottom: 1px solid color-mix(in srgb, var(--ink) 18%, transparent); }
.cm-md-task { margin: 0 6px 0 0; vertical-align: -2px; cursor: pointer; accent-color: var(--accent); }
.cm-md-copy { border: 0; background: none; color: var(--dim); cursor: pointer; font-size: 12px; padding: 0 6px; opacity: 0.45; vertical-align: middle; }
.cm-md-copy:hover { opacity: 1; color: var(--ink); }
.cm-md-copy.ok { opacity: 1; color: var(--accent); }


/* 보기 모드 코드박스 — 우측 상단 헤더(언어+복사), 검정 배경 위 흰 계열. */
.ne-codebox { position: relative; }
.ne-codehead { position: absolute; top: 6px; right: 10px; display: inline-flex; align-items: center; gap: 6px;
               font-size: 11px; color: #ffffffb8; z-index: 2; }
.ne-codelang { letter-spacing: .04em; text-transform: lowercase; }
.ne-copy { border: 0; background: none; color: #ffffffb8; cursor: pointer; font-size: 12px; padding: 0 4px; opacity: .8; }
.ne-copy:hover { color: #fff; opacity: 1; }
.ne-copy.ok { color: #7ee787; }

/* 코드 헤더 — 블록 우측 상단(언어 + 복사). 검정 배경 위 잘 보이게 흰 계열(2026-10-05). */
.ne-host .cm-line { position: relative; }
.cm-md-codehead { position: absolute; top: 1px; right: 10px; display: inline-flex; align-items: center; gap: 6px;
                  font-size: 11px; color: #ffffffb8; pointer-events: auto; z-index: 2; }
.cm-md-codelang { letter-spacing: .04em; text-transform: lowercase; }
.cm-md-codehead .cm-md-copy { color: #ffffffb8; opacity: .8; padding: 0 4px; }
.cm-md-codehead .cm-md-copy:hover { color: #fff; opacity: 1; }
.cm-md-codehead .cm-md-copy.ok { color: #7ee787; }

/* `[[` 자동완성 팝업(배치 4 §1) — fixed 좌표(coordsAtPos), 스크롤 때 치움 */
.cm-complete { position: fixed; z-index: 60; min-width: 200px; max-width: 320px; max-height: 260px; overflow: auto; display: flex; flex-direction: column; gap: 1px; background: var(--surface-solid); border: 1px solid color-mix(in srgb, var(--ink) 14%, transparent); border-radius: 10px; box-shadow: 0 10px 40px color-mix(in srgb, var(--ink) 22%, transparent); padding: 5px; }
.cm-complete button { text-align: left; font: inherit; font-size: 13px; border: 0; background: transparent; border-radius: 6px; padding: 4px 8px; cursor: pointer; color: var(--ink); max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.cm-complete button:hover, .cm-complete button.on { background: color-mix(in srgb, var(--ink) 8%, transparent); }
/* 찾기·바꾸기 패널(@codemirror/search) — 앱 테마에 맞춘다 */
.cm-panel.cm-search { padding: 6px 10px; background: color-mix(in srgb, var(--ink) 4%, transparent); border-bottom: 1px solid var(--line, color-mix(in srgb, var(--ink) 10%, transparent)); font: inherit; }
.cm-panel.cm-search input[type="text"] { font: inherit; color: var(--ink); background: transparent; border: 1px solid var(--line, color-mix(in srgb, var(--ink) 15%, transparent)); border-radius: 6px; padding: 2px 6px; }
.cm-panel.cm-search button { font: inherit; border: 0; background: transparent; color: var(--dim); cursor: pointer; border-radius: 6px; padding: 2px 8px; }
.cm-panel.cm-search button:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); color: var(--ink); }
.cm-panel.cm-search label { color: var(--dim); font-size: 12px; }
.cm-searchMatch { background: color-mix(in srgb, #f6c344 35%, transparent); }
.cm-searchMatch-selected { background: color-mix(in srgb, #f6c344 60%, transparent); }
.cm-md-img { max-width: 100%; height: auto; max-height: 420px; object-fit: contain; border-radius: 6px; display: block; margin: 6px 0; }
.cm-md-img-pending { display: inline-block; margin: 6px 0; padding: 6px 10px; border-radius: 6px; font-size: 12px; color: var(--dim); background: color-mix(in srgb, var(--ink) 6%, transparent); }
.cm-md-img-broken { min-height: 32px; min-width: 120px; outline: 1px dashed var(--line, #8886); background: color-mix(in srgb, var(--ink) 5%, transparent); }
.cm-md-highlight { background: color-mix(in srgb, #f6c344 40%, transparent); border-radius: 3px; padding: 0 1px; }
.ne-view mark { background: color-mix(in srgb, #f6c344 45%, transparent); color: inherit; border-radius: 3px; padding: 0 1px; }
.ne-view { padding: 24px 32px 120px; max-width: 820px; margin: 0 auto; font-size: calc(15px * var(--note-zoom, 1)); }
/* 코드 — 인라인은 알약, 블록은 카드. 테마 불문 color-mix로(적대검토 전 병신 상태 개선) */
.ne-view code { font-family: var(--font-mono, ui-monospace, Menlo, monospace); font-size: .88em; background: var(--note-code-bg, #000000); color: var(--note-code-fg, #ffffff); border: 1px solid color-mix(in srgb, #fff 18%, transparent); border-radius: 5px; padding: .08em 5px; }
.ne-view pre { margin: 10px 0; padding: 12px 14px; background: var(--note-code-bg, #000000); color: var(--note-code-fg, #ffffff); border: 1px solid color-mix(in srgb, var(--ink) 10%, transparent); border-left: 3px solid color-mix(in srgb, var(--ink) 18%, transparent); border-radius: 10px; overflow-x: auto; }
.ne-view pre code { font-size: 12.5px; line-height: 1.55; padding: 0; background: transparent; border: 0; border-radius: 0; tab-size: 4; }
.ne-view:lang(ko) { word-break: keep-all; }
.ne-fallback { width: 100%; height: 100%; border: 0; resize: none; padding: 24px 32px; font: inherit; background: transparent; color: var(--ink); }
.ne-bar { position: relative; display: flex; flex-wrap: wrap; gap: 2px; align-items: center; padding: 6px 12px; border-bottom: 1px solid var(--line, color-mix(in srgb, var(--ink) 10%, transparent)); }
.ne-outline { position: absolute; top: 100%; left: 12px; z-index: 40; min-width: 220px; max-width: 360px; max-height: 50vh; overflow: auto; background: var(--surface-solid); border: 1px solid color-mix(in srgb, var(--ink) 14%, transparent); border-radius: 10px; box-shadow: 0 10px 40px color-mix(in srgb, var(--ink) 22%, transparent); padding: 6px; display: flex; flex-direction: column; gap: 1px; }
.ne-outline-item { text-align: left; font-size: 12px; border: 0; background: transparent; border-radius: 6px; padding: 4px 8px; cursor: pointer; color: var(--ink); max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.ne-outline-item:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); }
.ne-outline-item.lv2 { padding-left: 20px; }
.ne-outline-item.lv3 { padding-left: 32px; }
.ne-outline-item.lv4, .ne-outline-item.lv5, .ne-outline-item.lv6 { padding-left: 44px; color: var(--dim); }
.ne-bar button { min-width: 26px; height: 26px; border: 0; background: transparent; border-radius: 6px; color: var(--dim); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; }
.ne-attach { display: inline-flex; align-items: center; justify-content: center; min-width: 26px; height: 26px; border: 0; border-radius: 6px; background: transparent; cursor: pointer; color: var(--dim); }
.ne-bar .ne-attach:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); color: var(--ink); }
.ne-bar button:hover, .ne-bar button.active { background: color-mix(in srgb, var(--ink) 8%, transparent); color: var(--ink); }
.ne-bar .ne-sp { flex: 1; }
.ne-wrap { display: flex; flex-direction: column; min-height: 0; flex: 1; }
.ne-wrap.dragging { outline: 2px dashed var(--accent); outline-offset: -6px; }
.ne-progress { display: inline-flex; align-items: center; gap: 4px; padding: 0 8px; font-size: 11.5px; color: var(--accent); }
.ne-files { display: flex; flex-wrap: wrap; gap: 6px; padding: 6px 12px 0; flex: none; border-bottom: 1px solid var(--line, color-mix(in srgb, var(--ink) 6%, transparent)); }
.ne-file-chip { display: inline-flex; align-items: center; gap: 5px; max-width: 300px; padding: 3px 8px; border: 1px solid var(--line, color-mix(in srgb, var(--ink) 10%, transparent));
                border-radius: 999px; background: color-mix(in srgb, var(--ink) 4%, transparent); color: var(--ink); font: inherit; font-size: 12px; cursor: pointer; }
.ne-file-chip:hover { border-color: var(--accent); color: var(--accent); }
.ne-file-chip .ne-file-size { color: var(--dim); font-size: 11px; }
.nw { display: flex; flex: 1; min-height: 0; min-width: 0; }
.nw.d-none { display: none; }
.nw-side { width: 220px; flex: none; display: flex; flex-direction: column; gap: 8px; padding: 12px 8px; border-right: 1px solid var(--line, color-mix(in srgb, var(--ink) 10%, transparent)); background: var(--theme-sidebar-bg, transparent); }
.nw-tabs-search { margin-left: auto; align-self: center; padding-left: 8px; }
.nw-tabs-search input { width: 190px; height: 26px; border-radius: 8px; border: 1px solid var(--line, color-mix(in srgb, var(--ink) 12%, transparent)); padding: 0 8px; background: var(--surface); color: var(--ink); }
.nw-list { overflow: auto; flex: 1; }
.nw-sec-head { display: block; width: 100%; text-align: left; border: 0; background: none; color: var(--dim); font-size: 11.5px; padding: 10px 6px 4px; cursor: pointer; }
.nw-item { position: relative; display: flex; align-items: center; border-radius: 6px; }
.nw-item.active, .nw-item:hover { background: color-mix(in srgb, var(--ink) 7%, transparent); }
.nw-item-main { flex: 1; min-width: 0; display: flex; gap: 6px; align-items: baseline; border: 0; background: none; padding: 6px; cursor: pointer; text-align: left; color: var(--ink); }
.nw-item-title { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.nw-item-meta { flex: none; color: var(--dim); font-size: 11px; }
.nw-item-todo { flex: none; color: var(--dim); font-size: 11px; background: color-mix(in srgb, var(--ink) 7%, transparent); border-radius: 8px; padding: 0 6px; line-height: 16px; }
.nw-item-todo:last-of-type { margin-right: 2px; }
/* 이전 버전 대화상자 */
.nw-versions { display: flex; flex-direction: column; gap: 2px; max-height: 260px; overflow: auto; margin: 8px 0; }
.nw-versions-empty { color: var(--dim); font-size: 12px; padding: 8px 4px; }
.nw-version-row { text-align: left; padding: 6px 10px; border: 0; border-radius: 8px; background: transparent; cursor: pointer; font: inherit; color: var(--ink); }
.nw-version-row:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); }
.nw-item-more { border: 0; background: none; color: var(--dim); cursor: pointer; visibility: hidden; display: inline-flex; align-items: center; }
.nw-item:hover .nw-item-more, .nw-item-more:focus { visibility: visible; }
.nw-menu { position: absolute; right: 4px; top: 100%; z-index: 30; display: flex; flex-direction: column; min-width: 160px; padding: 4px; border-radius: 8px; background: var(--surface); box-shadow: var(--shadow-xl, 0 8px 24px rgba(0,0,0,.18)); }
.nw-menu button { border: 0; background: none; text-align: left; padding: 6px 10px; border-radius: 6px; cursor: pointer; color: var(--ink); }
.nw-menu button:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); }
.nw-menu .danger { color: var(--danger, #d33); }
.nw-more { border: 0; background: none; color: var(--accent); padding: 6px; cursor: pointer; }
.nw-main { flex: 1; min-width: 0; display: flex; flex-direction: column; }
.nw-tabs { display: flex; align-items: flex-end; gap: 2px; padding: 6px 8px 0; overflow-x: auto; border-bottom: 1px solid var(--line, color-mix(in srgb, var(--ink) 10%, transparent)); }
.nw-tab { display: flex; align-items: center; gap: 6px; max-width: 220px; padding: 6px 10px; border-radius: 8px 8px 0 0; cursor: pointer; color: var(--dim); }
.nw-tab.active { background: var(--surface); color: var(--ink); font-weight: 600; }
.nw-tab-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.nw-dot { color: var(--accent); font-size: 9px; }
.nw-tab-x { border: 0; background: none; color: var(--dim); cursor: pointer; padding: 0 2px; }
.nw-tab-add { border: 0; background: none; color: var(--dim); cursor: pointer; padding: 6px 10px; }
.nw-body { flex: 1; min-height: 0; display: flex; flex-direction: column; background: var(--surface); }
.nw-doc { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.nw-doc.d-none { display: none; }
.nw-meeting { display: flex; gap: 12px; align-items: center; padding: 6px 16px; color: var(--dim); font-size: 12.5px; }
.nw-empty { margin: auto; color: var(--dim); }
.sb-mode { display: inline-flex; gap: 0; margin-right: 8px; }
.sb-seg { border: 0; background: none; color: var(--dim); padding: 0 8px; height: 22px; cursor: pointer; display: inline-flex; align-items: center; gap: 4px; }
.sb-seg.active { color: var(--ink); background: color-mix(in srgb, var(--ink) 9%, transparent); border-radius: 4px; }
.nw-org { padding: 6px 8px 4px; border-bottom: 1px solid color-mix(in srgb, var(--ink) 8%, transparent); max-height: 32vh; overflow: auto; flex: none; }
.nw-org-head { display: block; width: 100%; text-align: left; border: 0; background: transparent; cursor: pointer; font: inherit; font-size: 11px; font-weight: 600; color: var(--dim); letter-spacing: .04em; padding: 4px 6px; }
/* 폴더 행 ⋯ — 기존 규칙은 .nw-item:hover만 보이게 한다(note_styles.rs:58-59). visibility:hidden은 클릭도 막는다. */
.nw-fold-row:hover .nw-item-more, .nw-fold-row .nw-item-more:focus { visibility: visible; }
.nw-dialog { position: fixed; top: 18%; left: 50%; transform: translateX(-50%); z-index: 50; min-width: 280px; max-width: 420px; max-height: 60vh; overflow: auto; background: var(--surface-solid); border: 1px solid color-mix(in srgb, var(--ink) 14%, transparent); border-radius: 10px; box-shadow: 0 10px 40px color-mix(in srgb, var(--ink) 22%, transparent); padding: 8px 0; }
.nw-dialog-head { font-size: 13px; font-weight: 600; padding: 4px 12px 8px; }
.nw-dialog-actions { display: flex; justify-content: flex-end; gap: 6px; padding: 6px 12px 2px; }
.nw-fold-row { position: relative; display: flex; align-items: center; flex-wrap: wrap; }
.nw-trash-row { display: flex; align-items: center; gap: 6px; padding: 5px 12px; }
.nw-trash-row .nw-fold-name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.nw-trash-row .nw-item-more { visibility: visible; }
.nw-trash-row .danger:hover { color: var(--danger, #d64545); }
/* 폴더 메뉴는 흐름 안에 펼친다 — .nw-org(overflow:auto·32vh) 안의 절대 위치 메뉴는 아래 항목(삭제·확인 문구)이 잘린다(실측). */
.nw-fold-row > .nw-menu { position: static; flex-basis: 100%; box-shadow: none; border: 1px solid color-mix(in srgb, var(--ink) 10%, transparent); margin: 2px 0 4px; }
.nw-fold { flex: 1; display: flex; align-items: center; gap: 6px; min-width: 0; padding: 4px 8px; border: 0; background: transparent; color: var(--ink); border-radius: 6px; cursor: pointer; text-align: left; font: inherit; font-size: 13px; }
.nw-fold:hover { background: color-mix(in srgb, var(--ink) 6%, transparent); }
.nw-fold.active { background: color-mix(in srgb, var(--accent) 16%, transparent); }
.nw-fold-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.nw-fold-dot { flex: none; width: 8px; height: 8px; border-radius: 50%; display: inline-block; }
.nw-badge { flex: none; font-size: 11px; color: var(--dim); }
.nw-org-input { width: 100%; box-sizing: border-box; font: inherit; font-size: 13px; padding: 4px 8px; border: 1px solid color-mix(in srgb, var(--ink) 18%, transparent); border-radius: 6px; background: var(--surface-solid); color: var(--ink); }
.nw-chips { display: flex; flex-wrap: wrap; gap: 4px; padding: 2px 4px; }
.nw-org-empty { font-size: 11px; color: var(--dim); padding: 2px 6px 4px; line-height: 1.5; } /* 태그 빈 상태 안내 */
.nw-chip { font: inherit; font-size: 12px; padding: 1px 8px; border-radius: 999px; border: 1px solid color-mix(in srgb, var(--ink) 14%, transparent); background: transparent; color: var(--ink); cursor: pointer; white-space: nowrap; }
.nw-chip.active { background: color-mix(in srgb, var(--accent) 18%, transparent); border-color: var(--accent); }
.nw-chip.sm { flex: none; font-size: 10px; padding: 0 6px; cursor: default; color: var(--dim); }
.nw-chip-n { color: var(--dim); font-size: 11px; }
.nw-picker { display: flex; flex-direction: column; max-height: 240px; overflow: auto; padding: 4px 0; border-top: 1px solid color-mix(in srgb, var(--ink) 8%, transparent); }
.nw-pick { border: 0; background: transparent; text-align: left; font: inherit; font-size: 13px; color: var(--ink); padding: 4px 8px; cursor: pointer; }
.nw-pick:hover { background: color-mix(in srgb, var(--ink) 6%, transparent); }
.nw-pick.cur { color: var(--accent); font-weight: 600; }
.tag-ed { display: flex; flex-direction: column; gap: 6px; padding: 6px 8px; min-width: 220px; }
.tag-x { border: 0; background: transparent; color: var(--dim); cursor: pointer; padding: 0 0 0 2px; font-size: 10px; }
.tag-err { color: var(--danger); font-size: 12px; }
.tag-ed-actions { display: flex; justify-content: flex-end; gap: 6px; }
.nm-bar { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; padding: 4px 32px; max-width: 820px; margin: 0 auto; width: 100%; box-sizing: border-box; position: relative; }
.nm-pill { font: inherit; font-size: 12px; padding: 1px 10px; border-radius: 999px; border: 1px dashed color-mix(in srgb, var(--ink) 22%, transparent); background: transparent; color: var(--dim); cursor: pointer; display: inline-flex; align-items: center; gap: 6px; }
.nm-pill.set { border-style: solid; color: var(--ink); }
.nm-pop { position: absolute; top: 100%; left: 32px; z-index: 20; background: var(--surface-solid); border: 1px solid color-mix(in srgb, var(--ink) 14%, transparent); border-radius: 8px; box-shadow: 0 6px 24px color-mix(in srgb, var(--ink) 18%, transparent); }
.nhc-tags { display: flex; flex-wrap: wrap; gap: 4px; }
.nw-fold.drop-on { background: color-mix(in srgb, var(--accent) 22%, transparent); box-shadow: inset 0 0 0 1.5px var(--accent); }
.nw.dragging { cursor: grabbing; user-select: none; -webkit-user-select: none; }
.nw-item.lifted { opacity: .45; }
/* ---- 폴더 레일(40px) ---- */
.nw-rail { position: relative; width: 40px; flex: none; display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 10px 0 8px; box-sizing: border-box; background: color-mix(in srgb, var(--ink) 4%, var(--theme-sidebar-bg, transparent)); }
.nw-rail-list { flex: 1; min-height: 0; width: 100%; overflow-y: auto; scrollbar-width: none; display: flex; flex-direction: column; align-items: center; gap: 6px; }
.nw-rail-list::-webkit-scrollbar { display: none; }
.nw-tile { --fh: 210; position: relative; flex: none; width: 32px; height: 32px; padding: 0; border: 0; border-radius: 9px; cursor: pointer; display: inline-flex; align-items: center; justify-content: center; background: color-mix(in srgb, hsl(var(--fh) 70% 55%) 16%, transparent); color: hsl(var(--fh) 55% 38%); }
.nw-tile:hover { background: color-mix(in srgb, hsl(var(--fh) 70% 55%) 28%, transparent); }
.nw-tile.on { background: color-mix(in srgb, hsl(var(--fh) 70% 55%) 38%, transparent); }
.nw-tile.drop-on { background: color-mix(in srgb, hsl(var(--fh) 70% 55%) 52%, transparent); }
.nw-tile.neutral { background: transparent; color: var(--dim); }
.nw-tile.neutral:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); color: var(--ink); }
.nw-tile.neutral.on { background: color-mix(in srgb, var(--accent) 18%, transparent); color: var(--accent); }
.nw-tile .ic { width: 17px; height: 17px; }
.nw-tile-badge { position: absolute; top: -3px; right: -4px; min-width: 15px; height: 15px; padding: 0 4px; box-sizing: border-box; border-radius: 999px;
                  display: inline-flex; align-items: center; justify-content: center; font-size: 9.5px; font-weight: 700; line-height: 1;
                  color: #fff; background: var(--accent); box-shadow: 0 0 0 2px var(--theme-sidebar-bg, var(--surface-solid)); pointer-events: auto; }
.nw-tile-badge.dot { min-width: 8px; width: 8px; height: 8px; padding: 0; top: 1px; right: 1px; }
.nw-trash-head { display: flex; align-items: center; gap: 6px; padding: 2px 2px 6px; font-size: 12px; font-weight: 700; }
.nw-trash-head .ic { width: 14px; height: 14px; }
.nw-rail-pop { position: fixed; left: 46px; bottom: 64px; z-index: 60; width: 200px; padding: 8px; border-radius: 10px; background: var(--surface-solid); box-shadow: 0 8px 28px color-mix(in srgb, var(--ink) 20%, transparent); }
.nw-rail-pop .nw-org-input { width: 100%; box-sizing: border-box; }
/* ---- 네비바 폴더 영역 ---- */
.nw-nav { padding: 2px 0 6px; flex: none; max-height: 40vh; overflow-y: auto; }
.nw-nav > .nw-menu { position: static; box-shadow: none; margin: 2px 0 4px; }
.nw-nav-head { display: flex; align-items: center; gap: 6px; padding: 4px 6px; min-height: 28px; }
.nw-nav-title { flex: 1; min-width: 0; font-weight: 700; font-size: 14px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.nw-nav-more { visibility: visible; }
/* ---- 폴더 아이콘 대화상자 ---- */
.nw-icondlg { position: fixed; left: 52px; top: 120px; z-index: 70; width: 188px; padding: 10px; border-radius: 12px; background: var(--surface-solid); box-shadow: 0 10px 32px color-mix(in srgb, var(--ink) 22%, transparent); }
.nw-icongrid { display: grid; grid-template-columns: repeat(4, 1fr); gap: 6px; margin: 8px 0; }
.nw-iconopt { height: 36px; border: 0; border-radius: 8px; cursor: pointer; display: inline-flex; align-items: center; justify-content: center; background: color-mix(in srgb, var(--ink) 5%, transparent); color: var(--ink); }
.nw-iconopt:hover { background: color-mix(in srgb, var(--accent) 16%, transparent); }
.nw-iconopt.on { background: color-mix(in srgb, var(--accent) 26%, transparent); color: var(--accent); }
.nw-iconopt .ic { width: 18px; height: 18px; }
.nw-fold-caret { border: 0; background: none; color: var(--dim); cursor: pointer; display: inline-flex; align-items: center; padding: 0 2px; margin-right: 2px; }
.nw-fold-caret .ic { width: 12px; height: 12px; transition: transform .15s ease; }
.nw-fold-caret.open .ic { transform: rotate(90deg); }
.nw-list-sort { display: flex; justify-content: flex-end; padding: 2px 6px 0; }
.nw-sort-btn { border: 0; background: none; color: var(--dim); font-size: 11px; cursor: pointer; padding: 2px 6px; border-radius: 6px; }
.nw-sort-btn:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); color: var(--ink); }
.tag-dot { flex: none; width: 6px; height: 6px; border-radius: 50%; display: inline-block; margin-right: 4px; vertical-align: 1px; }
/* 버전 diff(배치 5 §5) — 행 분할 버튼·삭제는 붉게·추가는 푸르게 */
.nw-version-row { display: flex; align-items: center; gap: 4px; }
.nw-version-main { flex: 1; text-align: left; background: none; border: 0; font: inherit; color: inherit; cursor: pointer; padding: 4px 6px; border-radius: 6px; }
.nw-version-main:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); }
.nw-version-diff { border: 0; background: transparent; color: var(--dim); cursor: pointer; font: inherit; font-size: 12px; border-radius: 6px; padding: 3px 8px; }
.nw-version-diff:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); color: var(--ink); }
.nw-diff-dialog { max-width: 640px; }
.nw-diff { max-height: 50vh; overflow: auto; font-family: var(--font-mono, ui-monospace, Menlo, monospace); font-size: 12px; line-height: 1.6; padding: 8px; border-radius: 8px; background: color-mix(in srgb, var(--ink) 4%, transparent); }
.nw-diff-line { white-space: pre-wrap; word-break: break-word; padding: 0 6px; border-radius: 4px; }
.nw-diff-del { background: color-mix(in srgb, #e05252 16%, transparent); text-decoration: line-through; opacity: .8; }
.nw-diff-add { background: color-mix(in srgb, #2f9e5f 16%, transparent); }
.nw-diff-same { opacity: .55; }

/* 탐색 뒤로·앞으로(배치 5 §8) */
.nw-nav-btn { border: 0; background: none; color: var(--dim); cursor: pointer; font-size: 11px; padding: 2px 6px; border-radius: 6px; }
.nw-nav-btn:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); color: var(--ink); }

/* 태그 관리·섹션 보조(적대검토 후 사용자 지적 — 빠졌던 클래스들) */
.nw-dialog-body { padding: 4px 0 10px; color: var(--dim); font-size: 13px; }
/* 사이드바 안에서 열리는 팝업(태그 이름 바꾸기) — 레일용 absolute 대신 흐름 배치 */
.nw-org .nw-rail-pop { position: static; width: 100%; margin: 4px 0; box-shadow: none; }

/* 휴지통 행 — button이 내용에 맞게 쪼그라들지 않게(사용자 지적 CSS 깨짐) */
button.nw-fold-row { width: 100%; border: 0; background: none; font: inherit; color: var(--ink); cursor: pointer; padding: 6px 8px; text-align: left; }
button.nw-fold-row .nw-chip-n { margin-left: auto; }

/* 섹션 칩 넘침 — 접기 버튼과 함께 스크롤로 */
.nw-chips-scroll { max-height: 200px; overflow-y: auto; }

/* 휴지통 — 사이드바 인라인 패널(폴더 트리와 같은 자리, 중앙 모달 대체) */
.nw-trash-panel { margin: 2px 0 6px; padding: 6px; border-radius: 8px; background: color-mix(in srgb, var(--ink) 5%, transparent); }
.nw-trash-empty { color: var(--dim); font-size: 12px; padding: 4px 6px; }
.nw-trash-row { display: flex; align-items: center; gap: 4px; padding: 2px 2px; border-radius: 6px; }
.nw-trash-row:hover { background: color-mix(in srgb, var(--ink) 6%, transparent); }
.nw-trash-row .nw-fold-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 12px; }
.nw-trash-actions { display: flex; gap: 6px; justify-content: flex-end; padding-top: 4px; }
.nw-trash-btn { border: 0; background: none; color: var(--dim); font: inherit; font-size: 12px; cursor: pointer; border-radius: 6px; padding: 2px 8px; }
.nw-trash-btn:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); color: var(--ink); }
.nw-trash-btn.danger:hover { color: #e05252; }

/* 보기 모드 이미지 — 창에 맞게(빠져 있었다) */
.ne-view img { max-width: 100%; height: auto; border-radius: 6px; }
.cm-md-img { cursor: pointer; }
"#;
