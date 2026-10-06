//! 셸 뼈대 CSS — views.rs `const CSS`에서 이동(U0-2: 49e0f59에서 바이트
//! 동일 순수 이동, 이후 적대검토 #3·#8 반영 — 구 기본 accent(#5AB98B)
//! 파생 녹색 리터럴 9곳을 var(--accent) color-mix 산식으로 교체하고
//! fallback :root를 기본 테마 klic 산출값으로 갱신했다). 주입은 app()
//! 렌더 `style { "{CSS}" }` 1곳이고, 테마 토큰은 [`crate::theme::root_css`]
//! 블록이 뒤따라 덮어쓴다(보존 제약 4 — 다크 변수 정의처는 theme.rs 단일
//! 출처. 본문 `:root` 리터럴은 사전 주입 fallback 형태로 유지).

// ---------------------------------------------------------------------------
// 스타일 — shell 뼈대 (light 기본; 테마 설정은 Phase 5)
// ---------------------------------------------------------------------------

pub(crate) const CSS: &str = r#"
/* 사전 주입 fallback(보존 제약 4 — 형태 유지) — app()은 이 블록 직후에
   theme::root_css 토큰 블록을 항상 주입해 전 변수를 덮어쓴다. 아래 값은
   기본 테마(klic light, accent #2E6BFF)의 root_css 산출과 같은 값이다
   (블렌드 t=0.10/0.20: #EBF0FA/#D6E0F5 — 진실원은 theme.rs). accent 파생
   색은 전부 var(--accent)의 color-mix 산식으로만 쓴다(구 녹색 리터럴
   잔존 금지 — U0 적대검토 #3). */
:root { --accent: #2E6BFF; --accent-tint: rgba(46,107,255,.05); --block-bg: #EBF0FA;
        --block-hover: #D6E0F5; --bg: #F4F6FA; --line: #ECEEF3; --ink: #1A1D29; --dim: #8B92A3;
        --on-accent: #FFFFFF; --font-sans: 'Pretendard GOV', 'Pretendard', -apple-system, 'Apple SD Gothic Neo', 'Hiragino Sans', 'PingFang SC', 'PingFang TC', 'Malgun Gothic', 'Yu Gothic UI', 'Microsoft YaHei UI', 'Microsoft JhengHei UI', 'Noto Sans CJK KR', sans-serif; }
* { box-sizing: border-box; }
/* 인라인 SVG 아이콘(icons.rs) — 색은 currentColor, 크기는 쓰는 곳에서 덮기. */
.ic { width: 14px; height: 14px; flex: none; vertical-align: -2px; }
button .ic, .sb-item .ic { vertical-align: -2px; }
html, body { margin: 0; height: 100%; }
body { font-family: var(--font-sans);
       color: var(--ink); background: var(--bg); font-size: 13px;
       -webkit-font-smoothing: antialiased; text-rendering: optimizeLegibility; }
/* 입력 컨트롤도 테마 글꼴(브라우저 기본은 시스템 글꼴). */
button, input, select, textarea { font-family: inherit; }
::selection { background: var(--selection-bg, rgba(46,107,255,.2)); }
/* 정본 Platform: Scrollbar — 얇은 트랙 없는 스크롤바, 테마 thumb 색. */
* { scrollbar-width: thin; scrollbar-color: var(--scrollbar-thumb) transparent; }
*::-webkit-scrollbar { width: 8px; height: 8px; }
*::-webkit-scrollbar-track { background: transparent; }
*::-webkit-scrollbar-thumb { background: var(--scrollbar-thumb); border-radius: 4px; border: 2px solid transparent; background-clip: padding-box; }
*::-webkit-scrollbar-thumb:hover { background: var(--scrollbar-thumb-hover); background-clip: padding-box; }
/* 키보드 포커스 링 — 모든 테마에서 보이게(DESIGN.md §4 Inputs). */
button:focus-visible, [role=button]:focus-visible, select:focus-visible, a:focus-visible {
  outline: 2px solid var(--focus-ring, var(--accent)); outline-offset: 2px; }
/* 컴포넌트 프리셋 모션(정본 keyframes verbatim). */
@keyframes theme-modal-fade { from { opacity: 0; transform: scale(0.99); } to { opacity: 1; transform: scale(1); } }
@keyframes theme-modal-bottom-up { from { opacity: 0; transform: translateY(32px) scale(0.985); } to { opacity: 1; transform: translateY(0) scale(1); } }
@keyframes theme-modal-quiet-fade { from { opacity: 0; } to { opacity: 1; } }
@keyframes theme-modal-secure-rise { from { opacity: 0; transform: translateY(16px); } to { opacity: 1; transform: translateY(0); } }
@keyframes theme-popover-pop { from { opacity: 0; transform: translateY(6px) scale(0.98); } to { opacity: 1; transform: translateY(0) scale(1); } }
/* 버튼류 전환 — 테마 모션 길이·곡선(Toss 빠른 리프트, Notion 조용함). */
.btn, .tab, .tb-icon, .settings-tab, .mode-card, .design-card, .ct-card, .font-card, .accent-swatch, .set-input, .acct-btn {
  transition: background-color var(--theme-motion-duration, 150ms) var(--theme-motion-ease, ease),
              border-color var(--theme-motion-duration, 150ms) var(--theme-motion-ease, ease),
              color var(--theme-motion-duration, 150ms) var(--theme-motion-ease, ease),
              box-shadow var(--theme-motion-duration, 150ms) var(--theme-motion-ease, ease),
              transform var(--theme-motion-duration, 150ms) var(--theme-motion-ease, ease); }
.btn:not(:disabled):hover, .design-card:hover, .acct-btn:hover { transform: translateY(var(--theme-interaction-y, 0)); }
/* U2 — 앱 래퍼: 커스텀 타이틀바(전폭) + 기존 .app(사이드바·메인) 열. 배경은 프리셋. */
.appwrap { display: flex; flex-direction: column; height: 100vh; overflow: hidden; background: var(--theme-app-bg, var(--bg)); }
.app { display: flex; flex: 1; min-height: 0; overflow: hidden; }
/* U2 커스텀 타이틀바 — 드래그 스트립 + 창 버튼(최소/최대/닫기). */
.titlebar { flex: none; display: flex; align-items: center; height: 34px;
            padding: 0 6px 0 14px; background: var(--theme-topbar-bg, var(--surface));
            border-bottom: 1px solid var(--theme-topbar-border, var(--line)); user-select: none; -webkit-user-select: none; }
.tbar-name { font-size: 12.5px; font-weight: 700; color: var(--dim); }
.tbar-tools { margin-left: auto; display: flex; align-items: center; gap: 2px; }
.tbar-tools .tb-icon { width: 30px; height: 26px; font-size: 13px; display: inline-flex; align-items: center;
                       justify-content: center; border-radius: var(--radius-sm, 6px); padding: 0; }
.tbar-sep { width: 1px; height: 16px; background: var(--line); margin: 0 6px 0 4px; }
/* 벨 드롭다운 — 타이틀바 아래로, 본문 위(z) */
.tbar-tools .bell-wrap { position: relative; }
.tbar-tools .bell-panel { top: calc(100% + 6px); right: -4px; z-index: 80; }
.tbar-wbtns { display: flex; }
.tbar-btn { border: 0; background: transparent; width: 42px; height: 28px; cursor: pointer;
            font-size: 12px; color: var(--dim); border-radius: var(--radius-sm, 6px); line-height: 1; }
.tbar-btn:hover { background: var(--surface-3, #eee); color: var(--ink); }
.tbar-close:hover { background: var(--danger); color: var(--on-danger, #fff); }

.sidebar { width: 232px; flex: none; background: var(--surface, #fff); border-right: 1px solid var(--line);
           padding: 14px 12px; display: flex; flex-direction: column; gap: 8px;
           overflow-y: auto; min-height: 0; }
/* 사이드바 — 스크롤은 유지, 스크롤바는 숨김(서랍 모드 포함). */
.sidebar { scrollbar-width: none; }
.sidebar::-webkit-scrollbar { width: 0; height: 0; display: none; }
.brand { display: flex; align-items: center; gap: 7px; }
.brand-icon { font-size: 17px; line-height: 1; }
.brand-name { font-weight: 700; font-size: 15px; }
.side-title { margin-top: 12px; font-size: 11px; color: var(--dim); letter-spacing: .04em; }
.side-note { font-size: 11.5px; color: var(--dim); line-height: 1.55;
             background: var(--surface-2, #f6f7f9); border: 1px dashed var(--line); border-radius: var(--radius-sm, 7px); padding: 8px 10px; }
/* 캘린더 목록 — 표시 체크(캘린더 색)·색 swatch(로컬 변경)·이름·개수. */
.side-title-row { display: flex; align-items: center; justify-content: space-between; }
.side-add { border: 0; background: transparent; color: var(--dim); cursor: pointer; font-size: 15px;
            line-height: 1; width: 22px; height: 22px; border-radius: var(--radius-sm, 6px); font-family: inherit; }
.side-add.text { width: auto; font-size: 11px; padding: 0 6px; }
.side-add:hover { background: var(--surface-3, #f0f2f4); color: var(--ink); }
.side-cal { display: flex; gap: 8px; align-items: center; padding: 4px 6px 4px 8px; font-size: 12.5px;
            border-radius: var(--radius-sm, 7px); min-width: 0; }
.side-cal:hover { background: color-mix(in srgb, var(--ink) 7%, transparent); }
.side-cal.hidden .side-cal-name { color: var(--dim); text-decoration: line-through; }
.side-cal-check { -webkit-appearance: none; appearance: none; margin: 0; flex: none; cursor: pointer;
                  width: 15px; height: 15px; border-radius: 4px; border: 2px solid var(--cal, var(--accent));
                  display: inline-flex; align-items: center; justify-content: center; }
.side-cal-check:checked { background: var(--cal, var(--accent)); }
.side-cal-check:checked::after { content: ""; width: 4px; height: 8px; border: solid #fff;
                                 border-width: 0 2px 2px 0; transform: translateY(-1px) rotate(45deg); }
.side-cal-check:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.side-cal-swatch { width: 12px; height: 12px; border-radius: 50%; border: 0; padding: 0; flex: none;
                   cursor: pointer; box-shadow: 0 0 0 1px rgba(0,0,0,.08); }
.side-cal-swatch:disabled { cursor: default; }
.side-cal-swatch:not(:disabled):hover { transform: scale(1.2); }
.side-cal-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
/* 캘린더 삭제 — 행 호버·포커스 때만 보인다. */
.side-cal-del { display: none; flex: none; width: 18px; height: 18px; padding: 0; border: 0; border-radius: 50%; background: transparent;
                color: var(--dim); font-size: 10px; line-height: 1; cursor: pointer; align-items: center; justify-content: center; }
.side-cal:hover .side-cal-del, .side-cal-del:focus-visible { display: inline-flex; }
.side-cal-del:hover { color: var(--danger); background: color-mix(in srgb, var(--danger) 12%, transparent); }
.side-cal-edit:hover { color: var(--accent); background: var(--accent-soft); }
.side-cal-rename { flex: 1; min-width: 0; height: 22px; padding: 0 6px; font: inherit; font-size: 12.5px; color: var(--ink);
                   border: 1px solid var(--accent); border-radius: 5px; background: var(--surface-solid, var(--surface));
                   outline: none; box-shadow: 0 0 0 2px var(--accent-soft); }
.cal-del-confirm { margin: 2px 0 6px; padding: 8px 10px; border: 1px solid color-mix(in srgb, var(--danger) 35%, var(--line));
                   border-radius: var(--radius-sm, 8px); background: color-mix(in srgb, var(--danger) 6%, transparent);
                   font-size: 12px; display: flex; flex-direction: column; gap: 6px; }
.cal-del-text { line-height: 1.45; word-break: keep-all; }
.cal-del-actions { display: flex; justify-content: flex-end; gap: 6px; }
.cal-del-actions .btn { padding: 4px 10px; font-size: 12px; }
/* 이것만 보기 — 행 호버·포커스 때만 드러난다(평소엔 개수만). */
.side-cal-solo { display: none; flex: none; border: 0; background: transparent; color: var(--accent); font: inherit;
                 font-size: 10.5px; font-weight: 700; padding: 1px 6px; border-radius: var(--radius-xs, 5px); cursor: pointer; }
.side-cal:hover .side-cal-solo, .side-cal-solo:focus-visible { display: inline-flex; }
.side-cal:hover .side-cal-count { display: none; }
.side-cal-solo:hover { background: var(--accent-soft); }
/* 출처 칩 — 계정 패널 로고 색(Google 파랑·네이버 초록), 그 외 중립. */
.side-cal-provider { flex: none; min-width: 15px; height: 15px; padding: 0 3px; border-radius: 4px;
                     display: inline-flex; align-items: center; justify-content: center;
                     font-size: 9px; font-weight: 800; line-height: 1; color: #fff; background: var(--dim); }
.side-cal-provider.g { background: #4285F4; }
.side-cal-provider.n { background: #03C75A; }
.side-cal-provider.i { background: #7986CB; }
.side-cal-provider.ms { background: #0078D4; }
.side-cal-provider.x { background: transparent; color: var(--dim); box-shadow: inset 0 0 0 1px var(--line); }
.side-cal-count { font-size: 10.5px; color: var(--dim); background: var(--surface-2, #f0f2f4);
                  border-radius: 999px; padding: 0 6px; flex: none; min-width: 18px; text-align: center; }
.cal-add { display: flex; flex-direction: column; gap: 8px; padding: 8px; margin: 2px 0 6px;
           border: 1px solid var(--line); border-radius: var(--radius-md, 10px); background: var(--surface-2, #fafbfc); }
.cal-add-input { width: 100%; height: 30px; padding: 0 9px; border: 1px solid var(--theme-form-border, var(--line)); border-radius: var(--radius-sm, 7px);
                 font-size: 12.5px; font-family: inherit; background: var(--theme-form-bg, var(--surface)); color: var(--ink); }
.cal-add-input:focus { outline: none; border-color: var(--theme-form-focus, var(--accent));
                       box-shadow: 0 0 0 3px color-mix(in srgb, var(--theme-form-focus, var(--accent)) 16%, transparent); }
.cal-add-actions { display: flex; justify-content: flex-end; gap: 6px; }
.cal-add-actions .btn { height: 28px; padding: 0 12px; font-size: 12px; }
.cal-palette { display: grid; grid-template-columns: repeat(5, 1fr); gap: 6px; justify-items: center; }
.cal-palette.inline { padding: 4px 8px 8px 30px; }
.cal-color { width: 20px; height: 20px; border-radius: 50%; border: 0; padding: 0; cursor: pointer;
             box-shadow: 0 0 0 1px rgba(0,0,0,.08); }
.editor-colors { gap: 5px; flex-wrap: wrap; }
.editor-colors .cal-color { width: 16px; height: 16px; }
.cal-color-auto { background: var(--surface-2, #f1f3f5); color: var(--dim); font-size: 10px; line-height: 16px; }
.cal-color:hover { transform: scale(1.12); }
.cal-color.active { box-shadow: 0 0 0 2px var(--surface, #fff), 0 0 0 4px var(--ink); }
/* 카테고리 섹션 (v9 — 색상 필터 대체, 계획 2026-10-04) — 사이드바 행 + 편집 모달. */
.cat-list { display: flex; flex-direction: column; gap: 2px; margin: 4px 0 8px; }
.cat-row { display: flex; align-items: center; gap: 8px; padding: 4px 8px;
           border-radius: 8px; cursor: pointer; font-size: 12.5px; }
/* 사이드바 행 상태색 통일 — 노트 사이드바(note_styles .nw-item)와 같은
   color-mix(ink) 오버레이 레시피. surface-3 불투명 토큰과 시각적으로 갈라져
   테마가 같아도 따로 보이던 불일치 해소(2026-10-04). */
.cat-row:hover { background: color-mix(in srgb, var(--ink) 7%, transparent); }
.cat-row.active { background: color-mix(in srgb, var(--accent) 12%, transparent);
                  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 40%, transparent); }
.cat-ic { display: inline-flex; width: 16px; height: 16px; align-items: center; justify-content: center; flex: none; }
.cat-name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.cat-edit, .cat-del { border: 0; background: none; cursor: pointer; opacity: 0; padding: 2px 4px;
            font-size: 12px; color: var(--ink); transition: opacity .08s; }
.cat-row:hover .cat-edit, .cat-row:hover .cat-del,
.cat-edit:focus-visible, .cat-del:focus-visible { opacity: 1; }
.cat-del:hover { color: var(--danger); }
.task-edit-input { flex: 1; min-width: 0; font: inherit; font-size: 13px; color: var(--ink);
            background: var(--surface, #fff); border: 1px solid var(--accent);
            border-radius: var(--radius-xs, 6px); padding: 1px 6px; }
.cat-empty { padding: 6px 8px; opacity: .55; font-size: 12px; }
.cat-modal-backdrop { position: fixed; inset: 0; background: rgba(0,0,0,.35);
                      display: flex; align-items: center; justify-content: center; z-index: 60; }
.cat-modal { background: var(--surface, #fff); border: 1px solid var(--line);
             border-radius: var(--radius-md, 12px); padding: 16px;
             width: min(320px, 92vw); display: flex; flex-direction: column; gap: 10px; }
.cat-icon-grid { display: grid; grid-template-columns: repeat(6, 1fr); gap: 4px; }
.cat-icon-cell { display: flex; align-items: center; justify-content: center;
                 padding: 6px 0; border-radius: 8px; border: 1px solid transparent; cursor: pointer;
                 background: none; color: var(--dim); }
.cat-icon-cell.sel { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 12%, transparent);
                     color: var(--ink); }
.cat-swatch { grid-template-columns: repeat(5, 1fr); }
.cat-del { border: 0; background: none; cursor: pointer; color: var(--danger, #d33);
           font-size: 12px; padding: 2px 0 0; align-self: flex-start; }
.cat-del-confirm { border-top: 1px solid var(--line); padding-top: 8px; font-size: 12px;
                   display: flex; flex-direction: column; gap: 8px; }
/* U3 미니 월력 — 무간섭(별도 앵커)·밀도 점. */
.mini { padding: 6px 8px 2px; }
.mini-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 4px; }
.mini-title { font-size: 12px; font-weight: 700; }
.mini-nav { border: 0; background: transparent; cursor: pointer; color: var(--dim);
            font-size: 13px; padding: 2px 8px; border-radius: var(--radius-sm, 6px); }
.mini-nav:hover { background: var(--surface-3, #eee); color: var(--ink); }
.mini-grid { display: grid; grid-template-columns: repeat(7, 1fr); gap: 1px 0; }
.mini-cell { display: flex; flex-direction: column; align-items: center; justify-content: center;
             padding: 2px 0 1px; border-radius: var(--radius-xs, 6px); cursor: pointer; min-height: 24px; }
.mini-cell:hover { background: radial-gradient(circle, var(--surface-3, #eee) 58%, transparent 60%); }
.mini-cell.out .mini-num { color: var(--disabled, #c3c8cf); }
/* 본 화면 범위(RSI 16) — 주 단위 연속 띠. */
.mini-cell.inview { background: var(--accent-soft); } /* 해당 주 음영 밴드 — 끝칸만 둥근 모서리 */
.mini-cell.inview-s { border-top-left-radius: var(--radius-sm, 6px); border-bottom-left-radius: var(--radius-sm, 6px); }
.mini-cell.inview-e { border-top-right-radius: var(--radius-sm, 6px); border-bottom-right-radius: var(--radius-sm, 6px); }
.mini-dow { text-align: center; font-size: 9.5px; color: var(--dim); padding-bottom: 2px; }
.mini-dow.red, .mini-cell.red .mini-num { color: var(--danger); }
.mini-dow.sat, .mini-cell.sat .mini-num { color: var(--info); }
.mini-cell.out.red .mini-num { color: color-mix(in srgb, var(--danger) 40%, var(--disabled, #c3c8cf)); }
.mini-cell.out.sat .mini-num { color: color-mix(in srgb, var(--info) 40%, var(--disabled, #c3c8cf)); }
.mini-cell.today .mini-num { display: inline-flex; align-items: center; justify-content: center;
                             width: 19px; height: 19px; border-radius: 50%; background: var(--accent);
                             color: var(--on-accent); font-weight: 700; }
.mini-num { font-size: 10.5px; color: var(--dim); line-height: 1.2; }
.mini-dot { width: 4px; height: 4px; border-radius: 50%; background: color-mix(in srgb, var(--ink) 35%, transparent); margin-top: 1px; }

.main { flex: 1; display: flex; flex-direction: column; min-width: 0; }
.topbar { flex: none; display: flex; align-items: center; gap: 12px; padding: 10px 16px;
          background: var(--theme-topbar-bg, var(--surface)); border-bottom: 1px solid var(--theme-topbar-border, var(--line));
          min-width: 0; white-space: nowrap; }
/* 툴바 항목은 줄바꿈하지 않는다(좁은 창에서 "오/늘"·"2026/년" 세로 깨짐 방지).
   공간이 모자라면 제목·상태 텍스트만 말줄임으로 줄어든다. */
.topbar > * { flex: none; }
.topbar .tb-title { flex: 0 1 auto; min-width: 0; position: relative; }
.tb-title-btn { display: inline-flex; align-items: center; gap: 4px; border: 0; background: none; font: inherit; color: inherit; cursor: pointer; border-radius: 8px; padding: 2px 8px; }
.topbar .tb-title-btn { font-size: 20px; font-weight: 700; }
.mini-title .tb-title-btn { font-size: 12px; font-weight: 700; padding: 1px 4px; }
.mini-title { position: relative; display: inline-flex; }
.mini-title .ym-pop { left: 50%; transform: translateX(-50%); }
.tb-title-btn:hover { background: color-mix(in srgb, var(--ink) 7%, transparent); }
.ym-pop { position: absolute; top: calc(100% + 6px); left: 0; z-index: 70; width: 232px; padding: 8px; border-radius: 12px; background: var(--surface-solid, var(--surface)); border: 1px solid color-mix(in srgb, var(--ink) 12%, transparent); box-shadow: 0 10px 40px color-mix(in srgb, var(--ink) 20%, transparent); }
.ym-head { display: flex; align-items: center; justify-content: space-between; padding: 0 4px 6px; }
.ym-year { font-weight: 700; }
.ym-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 2px; }
.ym-m { border: 0; background: none; font: inherit; font-size: 12px; padding: 6px 0; border-radius: 8px; cursor: pointer; color: var(--ink); }
.ym-m:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); }
.ym-m.cur { background: var(--accent, #4a8df0); color: #fff; font-weight: 600; }
.ym-today { width: 100%; margin-top: 6px; border: 0; background: none; font: inherit; font-size: 12px; color: var(--dim); padding: 5px 0; border-radius: 8px; cursor: pointer; }
.ym-today:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); color: var(--ink); }
.topbar .tb-title-btn > span:first-child { overflow: hidden; text-overflow: ellipsis; min-width: 0; }
.topbar .tb-title-btn { min-width: 0; max-width: 40vw; }
.topbar .tb-spacer { flex: 1 1 0; min-width: 0; }
.btn, .tab { white-space: nowrap; color: var(--ink); font-family: inherit; }
/* 좁은 창 — 간격 축소, 사이드바는 서랍. */
.appwrap.narrow .topbar { gap: 8px; padding: 8px 10px; }
.appwrap.narrow .content { padding: 8px; }
.appwrap.narrow .life-sections { grid-template-columns: 1fr; /* 좁은 창 1열 — 구독 우선 */
  grid-template-areas: "sub" "bill" "person" "occ" "saving" "trend"; }
/* 하단 상태바 — 22px, 11px 글자. 왼쪽 전역 상태 · 가운데 다음 일정 · 오른쪽 문맥. */
.statusbar { flex: none; height: 22px; display: grid; grid-template-columns: 1fr auto 1fr;
             align-items: center; gap: 12px; padding: 0 10px; font-size: 11px; line-height: 1;
             color: var(--dim); background: var(--surface, #fff); border-top: 1px solid var(--line);
             white-space: nowrap; user-select: none; -webkit-user-select: none; min-width: 0; }
.sb-quick-wrap { position: relative; flex: none; }
.sb-quick { height: 18px; padding: 0 8px; border: 0; border-radius: var(--radius-xs, 5px); font: inherit; font-size: 11px; font-weight: 700;
            cursor: pointer; color: var(--accent); background: color-mix(in srgb, var(--accent) 12%, transparent);
            display: inline-flex; align-items: center; gap: 4px; }
.sb-quick .ic { width: 11px; height: 11px; }
.sb-quick:hover { background: color-mix(in srgb, var(--accent) 22%, transparent); }
.sb-quick-menu { position: fixed; bottom: 28px; left: 8px; z-index: 70; width: 230px; max-height: 60vh; overflow-y: auto;
                 padding: 5px; border-radius: var(--radius-md, 10px); border: 1px solid var(--theme-modal-border, var(--line));
                 background: var(--theme-modal-bg, var(--surface-solid));
                 box-shadow: var(--theme-popover-shadow, var(--shadow-md)); display: flex; flex-direction: column; gap: 1px;
                 animation: var(--theme-popover-animation, none); }
.sbq-item { display: flex; align-items: center; gap: 8px; padding: 6px 8px; border: 0; border-radius: var(--radius-sm, 7px); background: transparent;
            cursor: pointer; font: inherit; font-size: 12.5px; color: var(--ink); text-align: left; }
.sbq-item:hover { background: var(--theme-table-row-hover, var(--surface-3)); }
.sbq-dot { width: 8px; height: 8px; border-radius: 50%; flex: none; }
.sbq-title { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sbq-meta { flex: none; font-size: 11px; color: var(--dim); }
.tpl-del { margin-left: 4px; opacity: .45; font-size: 11px; }
.tpl-del:hover { opacity: 1; color: var(--danger); }
/* 집중 타이머 칩 — 원형 진행(conic) + 라벨 + 남은 시간. */
.sb-focus { display: inline-flex; align-items: center; gap: 6px; height: 18px; padding: 0 8px 0 5px; border: 0;
            border-radius: 999px; font: inherit; font-size: 11px; cursor: pointer; flex: none;
            color: var(--ink); background: color-mix(in srgb, var(--success) 14%, transparent); }
.sb-focus:hover { background: color-mix(in srgb, var(--danger) 14%, transparent); }
.sb-focus-ring { width: 12px; height: 12px; border-radius: 50%; flex: none;
                 background: conic-gradient(var(--success) var(--prog, 0%), color-mix(in srgb, var(--ink) 16%, transparent) 0); }
.sb-focus-label { max-width: 120px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
.sb-focus-time { font-variant-numeric: tabular-nums; font-weight: 700; }
.goto-hit { color: var(--ink); }
.sb-left, .sb-right { display: flex; align-items: center; gap: 12px; min-width: 0; overflow: hidden; }
.sb-left { overflow: visible; }
.sb-right { justify-content: flex-end; }
.sb-center { display: flex; justify-content: center; min-width: 0; max-width: 46vw; }
.sb-item { flex: none; display: inline-flex; align-items: center; gap: 4px; }
.sb-item.ok { color: var(--success, #15803d); }
.sb-item.warn { color: var(--danger); font-weight: 600; }
.sb-clock { color: var(--ink); font-variant-numeric: tabular-nums; font-weight: 600; }
.sb-next { display: inline-flex; align-items: center; gap: 6px; height: 18px; padding: 0 8px; min-width: 0;
           border: 0; border-radius: 999px; background: transparent; color: var(--ink); cursor: pointer;
           font: inherit; font-size: 11px; }
.sb-next:hover { background: var(--surface-3, #f0f2f4); }
.sb-next.soon .sb-when { color: var(--warning, #b45309); font-weight: 700; }
.sb-next.ongoing { background: color-mix(in srgb, var(--accent) 12%, transparent); }
.sb-next.ongoing .sb-when { color: var(--accent); font-weight: 700; }
.sb-dot { width: 7px; height: 7px; border-radius: 50%; flex: none; }
.sb-when { flex: none; font-variant-numeric: tabular-nums; }
.sb-title { min-width: 0; overflow: hidden; text-overflow: ellipsis; font-weight: 600; }
.appwrap.narrow .sb-dim { display: none; }
.sb-zoom { display: inline-flex; align-items: center; flex: none; border: 1px solid var(--line);
           border-radius: 999px; height: 16px; overflow: hidden; }
.sb-zbtn, .sb-zval { border: 0; background: transparent; color: var(--dim); font: inherit; font-size: 10.5px;
                     height: 16px; padding: 0 5px; cursor: pointer; line-height: 16px; }
.sb-zval { font-variant-numeric: tabular-nums; min-width: 34px; border-left: 1px solid var(--line);
           border-right: 1px solid var(--line); }
.sb-zbtn:hover, .sb-zval:hover { background: var(--surface-3, #f0f2f4); color: var(--ink); }
.sb-help { flex: none; width: 16px; height: 16px; border-radius: 50%; border: 1px solid var(--line);
           background: transparent; color: var(--dim); font: inherit; font-size: 10px; font-weight: 700;
           line-height: 14px; padding: 0; cursor: pointer; }
.sb-help:hover { color: var(--ink); border-color: var(--dim); }
.help { width: 480px; max-width: calc(100vw - 48px); background: var(--theme-modal-bg, var(--surface-solid)); color: var(--ink);
        border: 1px solid var(--theme-modal-border, var(--line)); border-radius: var(--radius-xl, 14px);
        box-shadow: var(--theme-modal-shadow, var(--shadow-xl)); overflow: hidden; animation: var(--theme-modal-animation, none); }
.help-search { padding: 0 18px 4px; }
.help-search .set-input { width: 100%; height: 34px; }
.help-body { max-height: min(60vh, 520px); overflow-y: auto; padding: 4px 18px 16px; display: flex; flex-direction: column; gap: 12px; }
.help-group-title { font-size: 11px; color: var(--dim); margin: 8px 0 4px; letter-spacing: .04em; }
.help-row { display: flex; align-items: center; justify-content: space-between; gap: 12px;
            padding: 5px 0; border-bottom: 1px solid var(--line); font-size: 12.5px; }
.help-row:last-child { border-bottom: 0; }
.help .about-kbd { font-size: 11px; padding: 1px 6px; }
.drawer-backdrop { position: fixed; inset: 34px 0 22px 0; background: var(--overlay, rgba(10,12,16,.35)); z-index: 30; }
.drawer { position: fixed; top: 34px; bottom: 22px; left: 0; z-index: 31; display: flex;
          box-shadow: var(--shadow-lg, 0 18px 50px rgba(0,0,0,.22)); }
.drawer .sidebar { overflow-y: auto; }
/* U2 Topbar — 타이틀 20px w700 + 쉐브론 장식(§1). */
.tb-title { font-size: 20px; font-weight: 700; display: flex; align-items: center; gap: 3px; }
.tb-chev { font-size: 12px; color: var(--dim); }
.tb-spacer { flex: 1; }
.tb-icon { border: 0; background: transparent; cursor: pointer; font-size: 15px;
           color: var(--dim); padding: 5px 8px; border-radius: var(--radius-sm, 6px); line-height: 1; }
.tb-icon:hover { background: var(--surface-3, #eee); color: var(--ink); }
/* 알림 벨 셸(U2 §2 #3) — 배지 없음(미읽 command 후속). */
.bell-wrap { position: relative; display: inline-flex; }
.tb-icon.bell { display: inline-flex; align-items: center; justify-content: center; }
.tb-icon.bell.active { background: var(--surface-3, #eee); color: var(--ink); }
.bell-backdrop { position: fixed; inset: 0; z-index: 44; }
.bell-panel { position: absolute; top: calc(100% + 6px); right: 0; width: 280px; z-index: 45;
              background: var(--theme-modal-bg, var(--surface-solid)); color: var(--ink); border: 1px solid var(--theme-modal-border, var(--line));
              border-radius: var(--radius, 12px); box-shadow: var(--theme-popover-shadow, var(--shadow-md));
              overflow: hidden; animation: var(--theme-popover-animation, none); }
.bell-head { padding: 10px 14px; font-size: 13px; font-weight: 700; border-bottom: 1px solid var(--line); }
.bell-empty { padding: 28px 14px; text-align: center; font-size: 12px; color: var(--dim); }
.tb-nav { display: flex; gap: 6px; }
.btn { padding: 6px 11px; border: 1px solid var(--line); background: var(--surface, #fff); border-radius: var(--radius-sm, 7px);
       cursor: pointer; font-size: 12.5px; }
.btn:hover { border-color: var(--accent); color: color-mix(in srgb, var(--accent) 72%, var(--ink)); }
.btn:disabled { opacity: .5; cursor: default; }
/* U2 — segmented 뷰 필 컨테이너 pill(활성 .tab.active accent 物 pill은 기존). */
.tb-tabs { display: flex; gap: 2px; background: var(--surface-2, #f6f7f9);
           border-radius: var(--radius-md, 9px); padding: 3px; }
.tab { padding: 6px 13px; border: 0; background: transparent; border-radius: var(--radius-sm, 7px); cursor: pointer; color: color-mix(in srgb, var(--ink) 82%, transparent); font-weight: 600; }
.tab:hover:not(.active) { color: var(--ink); background: color-mix(in srgb, var(--ink) 6%, transparent); }
.tab.active { background: var(--theme-tab-active-bg, var(--surface)); color: var(--theme-tab-active-text, var(--ink)); font-weight: 700;
              box-shadow: var(--shadow-xs, 0 1px 2px rgba(15,23,42,.12)), 0 0 0 1px var(--line); }
/* U2 검색 오버레이 — 중앙 상단 박스(Ctrl+K). */
.search-overlay { position: fixed; inset: 0; background: var(--overlay, rgba(0,0,0,.25)); z-index: 80;
                  display: flex; justify-content: center; align-items: flex-start;
                  padding-top: 76px; }
.search-box { width: 560px; max-width: calc(100vw - 48px); max-height: 72vh;
              background: var(--theme-modal-bg, var(--surface-solid)); border-radius: var(--radius, 12px); overflow: hidden;
              border: 1px solid var(--theme-modal-border, var(--line)); color: var(--ink);
              display: flex; flex-direction: column; box-shadow: var(--theme-modal-shadow, var(--shadow-lg));
              animation: var(--theme-popover-animation, none); }
.search-input { border: 0; border-bottom: 1px solid var(--line); padding: 12px 14px;
                font-size: 14px; outline: none; background: transparent; color: var(--ink); }
.search-results { overflow: auto; display: flex; flex-direction: column; }
/* 팔레트 명령 섹션(계획 command-palette) — 이벤트 결과와 구분되는 아이콘 열. */
.search-commands { display: flex; flex-direction: column; padding: 4px 0 6px; flex: none;
                   border-bottom: 1px solid var(--line); }
.cmd-hit { display: flex; gap: 8px; align-items: center; padding: 8px 16px; border-radius: 0;
           cursor: pointer; font-size: 12.5px; font-weight: 600; }
/* 키보드 선택 행 — hover와 같은 면 + 왼쪽 accent 선, 오른쪽 Enter 힌트. */
.cmd-hit.sel, .search-hit.sel { background: var(--accent-soft); box-shadow: var(--vol); }
.cmd-hit.sel::after, .search-hit.sel::after { content: "Enter"; margin-left: auto; font-size: 10.5px; font-weight: 600;
  color: var(--dim); border: 1px solid var(--line); border-radius: 4px; padding: 0 5px; font-family: var(--font-mono, monospace); }
.cmd-hit.sel .cmd-key { margin-left: 8px; }
.cmd-group { padding: 10px 16px 4px; font-size: 11px; font-weight: 700; color: var(--dim); letter-spacing: .02em; }
.cmd-group:first-child { padding-top: 6px; }
.cmd-hit:hover { background: var(--theme-table-row-hover, var(--accent-tint)); }
.cmd-icon { display: inline-flex; color: var(--accent); flex: none; }
.natural-hit { font-weight: 600; background: color-mix(in srgb, var(--accent) 7%, transparent);
               border-bottom: 1px solid var(--line); padding: 10px 16px; }
.search-results { flex: 1; min-height: 0; }
.nat-cal { margin-left: auto; display: inline-flex; align-items: center; gap: 5px; font-size: 11px;
           font-weight: 600; color: var(--ink); border: 1px solid var(--line); border-radius: var(--theme-badge-radius, 999px); padding: 1px 8px; }
.nat-cal-dot { width: 7px; height: 7px; border-radius: 50%; background: var(--ev, var(--accent)); }
.cmd-key { margin-left: auto; font-size: 11px; color: var(--dim); font-weight: 500; }
.search-hit { display: flex; flex-wrap: wrap; gap: 2px 10px; align-items: baseline; padding: 8px 14px;
              cursor: pointer; font-size: 12.5px; }
.search-hit:hover { background: var(--theme-table-row-hover, var(--accent-tint)); }
.search-snip { flex-basis: 100%; font-size: 11px; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding-left: 2px; }
.search-date { color: var(--dim); flex: none; font-size: 11.5px; }
.search-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.search-empty { padding: 14px; color: var(--dim); font-size: 12.5px; }

.content { flex: 1; overflow-x: hidden; overflow-y: auto; padding: 10px 12px; }
/* 월 뷰는 lane 수가 창 높이에 맞춰져 항상 들어맞는다(최소 창 크기 계약 —
   main.rs). 배율 적용 시 서브픽셀 반올림(scrollHeight 올림·clientHeight
   내림)으로 생기는 1px 가짜 스크롤을 막는다. */
.content:has(> .monthview) { overflow: hidden; }
.loading, .empty { margin: 10px 2px; padding: 10px 14px; background: var(--theme-card-bg, var(--surface)); color: var(--dim);
                   border: 1px solid var(--theme-card-border, var(--line)); border-radius: var(--radius-md, 8px); }
.errorbar { margin: 10px 12px 0; padding: 8px 12px; background: var(--danger-soft, #fdecea);
            color: color-mix(in srgb, var(--danger) 78%, var(--ink));
            border: 1px solid color-mix(in srgb, var(--danger) 35%, transparent); border-radius: var(--radius-md, 8px); font-size: 12px;
            display: flex; align-items: center; gap: 8px; }
.errorbar-close { margin-left: auto; border: 0; background: transparent; color: inherit;
                  cursor: pointer; font-size: 12px; padding: 0 2px; }
.noticebar { margin: 10px 12px 0; padding: 8px 12px; border-radius: var(--radius-md, 8px); display: flex; align-items: center;
             gap: 8px; font-size: 12.5px; background: var(--accent-soft, #eef3ff);
             color: color-mix(in srgb, var(--accent) 70%, var(--ink));
             border: 1px solid color-mix(in srgb, var(--accent) 22%, transparent); }
.noticebar .errorbar-close { color: inherit; }
.hc-meet { color: color-mix(in srgb, var(--accent) 75%, var(--ink)); }
.sb-join { margin-left: 6px; border: 0; border-radius: var(--radius-xs, 5px); padding: 0 8px; height: 16px; font-size: 11px;
           font-weight: 700; background: var(--accent); color: var(--on-accent); cursor: pointer; }
.sb-join:hover { background: var(--accent-hover); }
.btn.join { background: var(--accent); color: var(--on-accent); border-color: var(--accent); }
.errorbar-close:hover { color: var(--danger); }

.monthview { background: var(--theme-card-bg, var(--surface)); border: 1px solid var(--theme-card-border, var(--line));
             border-radius: var(--radius, 10px); box-shadow: var(--vol-card), var(--theme-card-shadow, 0 0 #0000);
             overflow: hidden; display: flex; flex-direction: column;
             height: 100%; }
.dowrow { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); border-bottom: 1px solid var(--line);
          flex: none; background: var(--theme-table-head-bg, transparent); }
/* 요일 머리 — 표 머리 배경 위에서도 3:1 이상 되게 dim을 잉크 쪽으로 25%. */
.dow { text-align: center; font-size: 11.5px; font-weight: 600; color: color-mix(in srgb, var(--dim) 75%, var(--ink)); padding: 7px 0; }
/* U1 — 일요일=danger·토요일=info(테마 토큰. 헤더와 주말 daynum이 같은 계열) */
.dow.sun { color: var(--danger); }
.dow.sat { color: var(--info); }
/* 주번호 열(ISO 주) — 회전·주말 숨김과 무관하게 첫 열. */
.weeknum { font-size: 10px; color: var(--dim); text-align: center; padding-top: 8px;
           user-select: none; border-right: 1px solid var(--line); border-bottom: 1px solid var(--line); }
/* 월 그리드 — 6개 주 행이 남은 높이를 균등 분할(최소 높이 = daynum 28 +
   lane N×20 + 여백 4 = --mrow-min, N은 창 높이로 산출 — viewmodel::month_lanes_for). 행 높이는
   내용과 무관 — 항목은 절대 배치 레이어(.mlayer)라 셀을 밀지 않는다. */
.mgrid { flex: 1; display: grid; grid-template-rows: repeat(6, minmax(var(--mrow-min, 112px), 1fr)); }
.mrow { position: relative; display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); min-height: 0; }
.mrow:last-child .mcell, .mrow:last-child .weeknum { border-bottom: 0; }
.mcell { min-width: 0; min-height: 0; overflow: hidden; border-right: 1px solid var(--line);
         border-bottom: 1px solid var(--line); padding: 4px 6px; }
.mcell:last-child { border-right: 0; }
.mcell.out { background: var(--surface-2, #fafbfc); }
.mcell.out .daynum { color: var(--disabled, #c3c8cf); }
/* U1 주말 daynum — 일 danger·토 info. out 셀 회색이 우선한다. */
.wk-sun .daynum { color: var(--danger); }
.wk-sat .daynum { color: var(--info); }
.mcell.today { background: var(--theme-calendar-today-bg, color-mix(in srgb, var(--accent) 4%, transparent)); }
.mcell.drag-target { background: var(--accent-tint); }
/* 저장한 날 강조(timeless "clicked-day") — 한 번 빛나고 사라진다. */
@keyframes cell-flash { 0% { box-shadow: inset 0 0 0 2px var(--accent); background-color: var(--accent-soft); }
                        100% { box-shadow: inset 0 0 0 2px transparent; } }
.mcell.flash { animation: cell-flash 1.1s var(--motion-ease-out, ease-out) 1; }
/* daynum은 모든 셀에서 22px 고정 — 오늘 배지 유무로 레이어 기준선이
   달라지지 않게 한다(레이어 top 28 = padding 4 + 22 + 2). */
.daynum { height: 22px; line-height: 22px; font-size: 11.5px; color: var(--dim); text-align: right;
          user-select: none; }
/* 보조 시간대 거터 — 왼쪽 보조(흐림)·오른쪽 기본. */
.whour { display: flex; justify-content: flex-end; gap: 6px; }
.whour-sec { color: var(--dim); opacity: .65; margin-right: auto; padding-left: 4px; white-space: nowrap; }
.wthead .wgutter-head { display: flex; align-items: center; justify-content: space-between; padding: 0 6px 0 4px;
                font-size: 9.5px; font-weight: 700; color: var(--dim); }
.gh-tz { opacity: .65; } .gh-tz.main { opacity: 1; }
/* 위젯 불투명도 슬라이더(스타일은 설정 섹션 input[type=range].set-range). */
.set-range { width: 160px; }
/* 한국 달력 주석 — 좌측 작은 라벨, 우측 daynum. 공휴일은 일요일 색. */
.agroup-annot { margin-left: 8px; font-size: 11px; font-weight: 500; color: var(--dim); }
.agroup-head.holiday, .agroup-head.holiday .agroup-annot { color: var(--danger); }
.dayline { display: flex; align-items: center; gap: 4px; height: 22px; }
.dayline .daynum { margin-left: auto; }
/* 업무일지 버튼 — 평소 숨김, 칸·머리 호버 시 흐리게, 노트가 있으면 항상 표시. */
.daynote { flex: none; border: 0; background: transparent; padding: 0 2px; margin: 0; cursor: pointer;
           font-size: 11px; line-height: 1; opacity: 0; filter: grayscale(1); transition: opacity .12s; }
.daynote:focus-visible { opacity: 1; outline: 2px solid var(--accent); outline-offset: 1px; border-radius: 4px; }
.mcell:hover .daynote, .wday:hover .daynote { opacity: .5; }
.daynote:hover { opacity: 1 !important; filter: none; }
.daynote.has { opacity: 1; filter: none; }
.dayline .daynote { margin-left: auto; }
.dayline .daynote + .daynum { margin-left: 0; }
.wday .daynote { margin-left: auto; align-self: center; }
/* 노트 패널 — help 모달 골격 재사용, 본문은 넓은 편집 영역. */
.notepanel { width: min(720px, calc(100vw - 48px)); display: flex; flex-direction: column; max-height: calc(100vh - 64px); }
.np-headtext { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.np-headtext .settings-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.np-body { padding: 0 24px; display: flex; flex-direction: column; gap: 10px; min-height: 0; flex: 1; }
textarea.np-text { width: 100%; height: 100%; min-height: 0; font-family: var(--font-mono, ui-monospace, Menlo, monospace);
                   font-size: 13px; line-height: 1.65; resize: none; padding: 12px 14px; tab-size: 4; }
/* 넓은 에디터/뷰어 — 화면 대부분, 편집·미리보기 영역이 남은 높이를 채운다. */
.notepanel.np-wide { width: min(1180px, calc(100vw - 40px)); height: calc(100vh - 56px); max-height: none; }
.notepanel.np-wide.dragover { box-shadow: 0 0 0 3px var(--accent), var(--theme-modal-shadow, var(--shadow-xl)); }
.np-wide .settings-head { gap: 12px; }
.np-modes { display: inline-flex; margin-left: auto; border: 1px solid var(--line); border-radius: var(--radius-sm, 8px); overflow: hidden; flex: none; }
.np-mode { border: 0; background: transparent; color: var(--dim); padding: 5px 12px; font-size: 12.5px; font-family: inherit; cursor: pointer; }
.np-mode + .np-mode { border-left: 1px solid var(--line); }
.np-mode.active { background: var(--accent-soft); color: var(--accent); font-weight: 700; }
.np-wide .settings-close { margin-left: 0; }
.np-toolbar { display: flex; flex-wrap: wrap; align-items: center; gap: 2px; padding: 0 24px 8px; flex: none; }
.np-tool { min-width: 30px; height: 28px; padding: 0 7px; border: 1px solid transparent; border-radius: 6px; background: transparent;
           color: var(--ink); font-size: 12.5px; font-weight: 600; font-family: inherit; cursor: pointer;
           display: inline-flex; align-items: center; justify-content: center; }
.np-tool:hover { background: var(--theme-table-row-hover, var(--surface-3)); border-color: var(--line); }
.np-tool:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
.np-tool-sep { width: 1px; height: 18px; background: var(--line); margin: 0 6px; }
.np-attach { position: relative; gap: 4px; }
.np-attach .np-file { position: absolute; inset: 0; opacity: 0; cursor: pointer; width: 100%; }
.np-work { flex: 1; min-height: 0; padding: 0 24px; display: grid; gap: 14px; }
.np-work.edit, .np-work.view { grid-template-columns: minmax(0, 1fr); }
.np-work.split { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
.np-preview { min-height: 0; overflow-y: auto; border: 1px solid var(--line); border-radius: var(--radius-sm, 8px);
              background: var(--surface-solid, var(--surface)); padding: 20px 26px; }
.np-work.view .np-preview { border-color: transparent; padding: 8px max(26px, calc((100% - 760px) / 2)) 28px; }
.np-empty { color: var(--dim); }
.np-foot { display: flex; align-items: center; flex-wrap: wrap; gap: 8px 16px; padding: 8px 24px 0; flex: none; }
.np-files { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 8px 24px 0; flex: none; }
.np-file-chip { display: inline-flex; align-items: center; gap: 4px; max-width: 280px; padding: 2px 4px 2px 8px;
                border: 1px solid var(--line); border-radius: 999px; font-size: 12px; background: var(--surface-2, var(--surface)); }
.np-file-name { border: 0; background: transparent; color: var(--ink); font: inherit; cursor: pointer; padding: 0;
                overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
.np-file-name:hover { color: var(--accent); text-decoration: underline; }
.np-file-size { color: var(--dim); font-variant-numeric: tabular-nums; flex: none; }
.np-file-act { border: 0; background: transparent; color: var(--dim); cursor: pointer; width: 20px; height: 20px; border-radius: 50%; flex: none; }
.np-file-act:hover { background: var(--theme-table-row-hover, var(--surface-3)); color: var(--ink); }
.np-file-act.danger:hover { color: var(--danger); }
/* 블로그형 본문 타이포그래피 — 미리보기·보기 공용. */
.md { color: var(--ink); font-size: 15px; line-height: 1.75; word-break: keep-all; overflow-wrap: anywhere; }
.md > div > :first-child { margin-top: 0; }
.md h1, .md h2, .md h3, .md h4 { line-height: 1.35; font-weight: 800; margin: 1.6em 0 .6em; }
.md h1 { font-size: 1.85em; letter-spacing: -.01em; }
.md h2 { font-size: 1.4em; padding-bottom: .3em; border-bottom: 1px solid var(--line); }
.md h3 { font-size: 1.15em; }
.md p, .md ul, .md ol, .md blockquote, .md pre, .md table, .md details, .md figure { margin: 0 0 1em; }
.md ul, .md ol { padding-left: 1.5em; }
.md li { margin: .2em 0; }
.md li > input[type="checkbox"] { margin: 0 .45em 0 -1.3em; vertical-align: -1px; accent-color: var(--accent); }
.md ul:has(> li > input[type="checkbox"]) { list-style: none; }
.md a { color: var(--accent); text-decoration: underline; text-underline-offset: 2px; cursor: pointer; }
.md strong { font-weight: 800; }
.md del { color: var(--dim); }
.md img, .md video { display: block; max-width: 100%; height: auto; margin: 1em auto; border-radius: 10px;
                     box-shadow: 0 1px 3px rgba(15,23,42,.12), 0 8px 24px -12px rgba(15,23,42,.25); }
.md blockquote { padding: .6em 1.1em; color: var(--dim); border: 1px solid var(--line); border-radius: 10px;
                 background: color-mix(in srgb, var(--ink) 3%, transparent); font-style: italic; }
.md code { font-family: var(--font-mono, ui-monospace, Menlo, monospace); font-size: .88em; padding: .15em .4em; border-radius: 5px;
           background: color-mix(in srgb, var(--ink) 7%, transparent); }
.md pre { padding: 14px 16px; border-radius: 10px; overflow-x: auto; background: color-mix(in srgb, var(--ink) 6%, var(--surface-solid, #fff));
          border: 1px solid var(--line); line-height: 1.55; }
.md pre code { padding: 0; background: transparent; font-size: 13px; }
.md table { border-collapse: collapse; width: 100%; display: block; overflow-x: auto; font-size: .92em; }
.md th, .md td { border: 1px solid var(--line); padding: 7px 11px; text-align: left; }
.md th { background: color-mix(in srgb, var(--ink) 5%, transparent); font-weight: 700; }
.md tr:nth-child(even) td { background: color-mix(in srgb, var(--ink) 2.5%, transparent); }
.md hr { border: 0; border-top: 1px solid var(--line); margin: 2em 0; }
.md details { border: 1px solid var(--line); border-radius: 8px; padding: .5em 1em; }
.md summary { cursor: pointer; font-weight: 700; }
.md details[open] summary { margin-bottom: .5em; }
.md .footnote-definition { font-size: .88em; color: var(--dim); }
.np-check { display: flex; align-items: center; gap: 8px; font-size: 13px; cursor: pointer; flex-wrap: wrap; }
.np-check input { width: 16px; height: 16px; margin: 0; accent-color: var(--accent); }
.np-actions { display: flex; align-items: center; gap: 10px; padding: 14px 24px 18px; }
.np-actions .btn.primary { margin-left: auto; }
.np-actions .acct-status, .np-hint { margin: 0; min-width: 0; }
/* 이슈 칩 — 메모·노트 안 이슈 번호 → 허브. */
.issue-chips { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
.issue-chip { border: 1px solid color-mix(in srgb, var(--accent) 40%, var(--line)); background: var(--accent-soft);
              color: var(--accent); border-radius: 999px; padding: 2px 9px; font-size: 11.5px; font-weight: 600;
              font-family: inherit; cursor: pointer; }
.issue-chip:hover { background: var(--accent); color: var(--on-accent); }
/* 이슈 허브 — 타임라인 목록. */
.ih-body { padding: 0 24px 18px; overflow-y: auto; min-height: 0; flex: 1; display: flex; flex-direction: column; gap: 2px; }
.ih-section { font-size: 11px; font-weight: 700; color: var(--dim); letter-spacing: .04em; margin: 10px 0 4px; }
.ih-row { display: flex; align-items: center; gap: 8px; padding: 6px 8px; border-radius: var(--radius-sm, 7px);
          font-size: 13px; min-width: 0; }
.ih-row.clickable { cursor: pointer; }
.ih-row.clickable:hover { background: var(--theme-table-row-hover, var(--surface-3)); }
.ih-row.done .ih-title { color: var(--dim); text-decoration: line-through; }
.ih-date { flex: none; width: 42px; color: var(--dim); font-variant-numeric: tabular-nums; font-size: 12px; }
.ih-dot { flex: none; width: 8px; height: 8px; border-radius: 50%; background: var(--ev, var(--accent)); }
.ih-icon { flex: none; width: 16px; text-align: center; }
.ih-title { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
.ih-meta { flex: none; color: var(--dim); font-size: 12px; font-variant-numeric: tabular-nums; }
.ih-line { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.dannot { font-size: 10px; color: var(--dim); opacity: .85; white-space: nowrap; overflow: hidden;
          text-overflow: ellipsis; min-width: 0; user-select: none; }
.mcell.holiday .daynum, .mcell.holiday .dannot { color: var(--danger); }
.mcell.holiday.out .daynum, .mcell.holiday.out .dannot { color: color-mix(in srgb, var(--danger) 40%, var(--disabled, #c3c8cf)); }
.wannot { display: block; font-size: 10px; font-weight: 400; color: var(--dim); white-space: nowrap;
          overflow: hidden; text-overflow: ellipsis; }
.wday.holiday, .wday.holiday .wannot, .dayhead.holiday { color: var(--danger); }
.wday.red, .dayhead.red { color: var(--danger); }
.wday.sat, .dayhead.sat { color: var(--info); }
.mcell.today .daynum { display: flex; align-items: center; justify-content: center;
                       width: 22px; margin-left: auto; border-radius: 50%;
                       background: var(--accent); color: var(--on-accent); font-weight: 700; }
/* lane 레이어 — 행 위 절대 배치. 레이어는 클릭 통과, 슬롯만 받는다. */
.mlayer { position: absolute; left: 0; right: 0; top: 28px; bottom: 0; display: grid;
          grid-template-columns: repeat(7, minmax(0, 1fr)); grid-auto-rows: 20px;
          pointer-events: none; }
.mlayer > * { min-width: 0; pointer-events: auto; }
/* R8 — 월 생활 칩 행(.lslot): lane 행들 뒤 추가 행에 놓인다(views.rs MonthView).
   셀 플로우 배치는 lane 0 바에 가려졌다. 래퍼는 통과(셀 클릭·드래그 유지),
   칩만 이벤트를 받는다. */
.mlayer > .lslot { pointer-events: none; display: flex; flex-direction: column;
                   align-items: flex-start; padding: 0 4px 3px; align-self: end; } /* 셀 맨 아래 고정 */
.mlayer > .lslot .lchip { pointer-events: auto; max-width: 100%; }
/* 드래그 중에는 슬롯도 통과 — 셀 mouseenter가 드롭 후보를 따라가게. */
.mgrid.dragging .mlayer > * { pointer-events: none; }
.mgrid.dragging .mlayer .lslot .lchip { pointer-events: none; }
.mslot { padding: 0 4px; }
.mslot .chip { height: 18px; padding: 0 6px; }
.mbar.cap-start { border-top-left-radius: var(--radius-xs, 5px); border-bottom-left-radius: var(--radius-xs, 5px); }
.mbar:not(.cap-start) { margin-left: 0; }
.mbar.cap-end { border-top-right-radius: var(--radius-xs, 5px); border-bottom-right-radius: var(--radius-xs, 5px); }
.mbar:not(.cap-end) { margin-right: 0; }
/* 종일 밴드 칩의 줄높이를 고정한다 — week_band_row_h의 칩 19px 산출 근거
   (11.5px × 1.2)가 폰트 메트릭 의존 normal이 아니라 명시값이 되게 한다
   (C-1 재리뷰 MEDIUM — 미고정 시 Malgun Gothic 등에서 under-estimate 클리핑). */
.wband .chip { line-height: 1.2; }
/* ── 일정 시각 체계(색 = 캘린더 --ev 하나) ──
   종일·다일 = 캘린더색 단색 바(흰 글자). 시간 일정 = 색 점 + 글자(면 없음) —
   월 셀이 파스텔 알약으로 뒤덮이지 않게 한다(Fantastical/Notion Calendar 관례). */
.mbar { height: 18px; line-height: 18px; align-self: center; margin: 0 4px; padding: 0 7px;
        font-size: 11px; font-weight: 600; overflow: hidden; white-space: nowrap; text-overflow: ellipsis;
        cursor: pointer; border-radius: 0; color: var(--ev-ink, #fff);
        background: color-mix(in srgb, var(--ev, var(--accent)) 88%, #000);
        box-shadow: inset -14px -8px 14px -12px rgba(0,0,0,.3);
        transition: transform .3s cubic-bezier(.34,1.56,.64,1), box-shadow .2s ease, filter .15s ease; }
.mbar:hover { transform: translateY(-1px); filter: brightness(1.06);
              box-shadow: inset -14px -8px 14px -12px rgba(0,0,0,.3), 0 6px 12px -5px rgba(15,23,42,.38); }
.chip { display: flex; gap: 6px; align-items: center; padding: 1px 6px; border-radius: var(--radius-xs, 6px);
        cursor: pointer; overflow: hidden; white-space: nowrap; min-width: 0; color: var(--ink);
        transition: background .15s ease, transform .3s cubic-bezier(.34,1.56,.64,1); }
.chip:hover { background: color-mix(in srgb, var(--ev, var(--accent)) 12%, transparent); transform: translateX(1px); }
.chip-dot { width: 7px; height: 7px; border-radius: 50%; flex: none; background: var(--ev, var(--accent)); }
.chip-time { font-size: 10.5px; color: var(--dim); flex: none; font-variant-numeric: tabular-nums; }
.chip-title { font-size: 11.5px; font-weight: 600; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
/* 종일 칩(주·일 종일 밴드·아젠다의 1일 종일) — 바와 같은 단색. */
.dayband .chip, .band .chip { color: var(--ev-ink, #fff); background: color-mix(in srgb, var(--ev, var(--accent)) 88%, #000); }
.dayband .chip .chip-dot, .band .chip .chip-dot { display: none; }
.dayband .chip .chip-time, .band .chip .chip-time { color: inherit; opacity: .8; }
.more { cursor: pointer; font-size: 10.5px; font-weight: 600; color: var(--dim); padding: 0 10px;
        line-height: 20px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.more:hover { color: var(--accent); }
/* 생활 캘린더 합성 칩(Task 12 — 스펙 §7) — 셀·종일 밴드에 얹는 작은 알약.
   이벤트 칩(.chip)과 클래스·계층을 섞지 않는다. 색은 var(--life-*)
   (theme.rs LIFE_CSS)만 참조한다 — 하드코딩 금지. */
.lchip { display: inline-block; max-width: 100%; height: 15px; line-height: 15px;
         margin-top: 2px; padding: 0 5px; border-radius: var(--radius-xs, 6px); font-size: 10px; font-weight: 600;
         overflow: hidden; white-space: nowrap; text-overflow: ellipsis; cursor: pointer;
         user-select: none; transition: filter .15s ease, transform .2s ease; }
.lchip:hover { filter: brightness(1.08); transform: translateX(1px); }
.lchip.bill { color: var(--life-bill); background: color-mix(in srgb, var(--life-bill) 14%, transparent); }
.lchip.sub  { color: var(--life-sub);  background: color-mix(in srgb, var(--life-sub) 14%, transparent); }
.lchip.bday { color: var(--life-person); background: color-mix(in srgb, var(--life-person) 14%, transparent); }
/* 일 뷰 종일 밴드 안에선 이벤트 칩과 같은 줄 높이·간격. */
.dayband .lchip, .band .lchip { margin: 0; height: 18px; line-height: 18px; }
/* 일일 상세 하단 생활 그룹 — 종일 밴드·시간 그리드의 캘린더 일정 전부 아래.
   일정 블록과의 분리는 간격만(8px — 헤어라인 없음, 상세 리듬 유지)이고
   좌우 여백은 밴드(.dayband 14px)와 맞춘다. */
.day-life { display: flex; flex-direction: column; align-items: flex-start; gap: 3px;
            margin-top: 8px; padding: 0 14px 12px; }
.day-life .lchip { margin-top: 0; }
/* 생활 아이콘 사각 박스(boxed 칩 전용) — 생활 행임을 읽게 하는 접두 표식.
   박스 16px·테두리 var(--line)·배경 var(--surface-2) — 다크 모드는 토큰 몫.
   아이콘은 currentColor라 종류 색(--life-*)을 그대로 이어받는다. */
.lchip.boxed { display: inline-flex; align-items: center; gap: 4px; height: 20px; line-height: normal; }
.lchip-ic { display: inline-flex; align-items: center; justify-content: center;
            width: 16px; height: 16px; flex: none;
            border: 1px solid var(--line); border-radius: var(--radius-xs, 5px);
            background: var(--surface-2, #f6f7f9); }
.lchip-ic .ic { width: 10px; height: 10px; }

.weekview, .dayview, .agendaview { background: var(--theme-card-bg, var(--surface)); border: 1px solid var(--theme-card-border, var(--line));
                                   border-radius: var(--radius, 10px); box-shadow: var(--vol-card), var(--theme-card-shadow, 0 0 #0000); overflow: hidden; }
.wrow { display: grid; grid-template-columns: repeat(7, 1fr); }
.whead { border-bottom: 1px solid var(--line); }
/* 주 헤더(RSI 22) — 요일 작게 + 날짜 크게, 오늘은 accent 원 배지. 주석은 아래 줄. */
.wday { padding: 6px 9px 7px; font-size: 12px; color: var(--dim); display: flex; flex-wrap: wrap; align-items: baseline;
        column-gap: 6px; row-gap: 1px; min-width: 0; }
.wday-dow { font-size: 11.5px; font-weight: 600; }
.wday-num { font-size: 17px; font-weight: 700; color: var(--ink); font-variant-numeric: tabular-nums; line-height: 1.2; }
.wday.today .wday-num { display: inline-flex; align-items: center; justify-content: center; min-width: 26px; height: 26px;
                        padding: 0 6px; border-radius: 999px; background: var(--accent); color: var(--on-accent); }
.wday.today .wday-dow { color: color-mix(in srgb, var(--accent) 72%, var(--ink)); }
.wday.red .wday-num, .wday.holiday .wday-num { color: var(--danger); }
.wday.sat .wday-num { color: var(--info); }
.wday.today.red .wday-num, .wday.today.sat .wday-num, .wday.today.holiday .wday-num { color: var(--on-accent); }
.wday .wannot { flex-basis: 100%; }
.wcol { min-height: 420px; border-right: 1px solid var(--line); padding: 6px;
        display: flex; flex-direction: column; gap: 4px; }
.wcol:nth-child(7n) { border-right: 0; }
.band { display: flex; flex-direction: column; gap: 3px; padding-bottom: 4px;
        border-bottom: 1px dashed var(--line); }
/* 일 헤더(RSI 23) — 큰 날짜 + 월·요일, 오늘은 accent 배지. */
.dayhead-num { font-size: 20px; font-weight: 800; color: var(--ink); font-variant-numeric: tabular-nums; margin-right: 8px; }
.dayhead-meta { font-size: 13px; font-weight: 600; color: var(--dim); }
.dayhead.red .dayhead-num { color: var(--danger); }
.dayhead.sat .dayhead-num { color: var(--info); }
.dayhead.today .dayhead-num { display: inline-flex; align-items: center; justify-content: center; min-width: 30px; height: 30px;
                              padding: 0 7px; border-radius: 999px; background: var(--accent); color: var(--on-accent); }
.dayhead { display: flex; align-items: center; flex-wrap: wrap; row-gap: 4px; }
.dayhead { padding: 10px 14px; font-size: 14px; font-weight: 700; border-bottom: 1px solid var(--line);
           position: sticky; top: -10px; z-index: 5; background: var(--surface, #fff); }
.tag { margin-left: 8px; font-size: 10.5px; color: var(--dim); font-weight: 400;
       background: var(--surface-2, #f1f3f5); border: 1px solid var(--theme-badge-border, transparent);
       border-radius: var(--theme-badge-radius, 6px); padding: 2px 7px; }
.daylist { display: flex; flex-direction: column; gap: 5px; padding: 12px 14px; }
.agroup { border-bottom: 0; }
.agroup:last-child { border-bottom: 0; }
/* U4 — 날짜 헤더 accent 마커(::before 점) + 행 카드(.arow). */
.agroup-head { padding: 14px 16px 6px; font-size: 12px; font-weight: 700; color: var(--ink);
               border-bottom: 1px solid var(--line); letter-spacing: .01em; }
.agroup-head.today { color: var(--accent); }
.agroup-head::before { content: none; width: 7px; height: 7px; border-radius: 3px;
                       background: var(--accent); flex: none; }
.arow { display: flex; align-items: center; gap: 12px; margin: 0; padding: 9px 16px;
        border-bottom: 1px solid var(--line); cursor: pointer; transition: background .12s ease; }
.agroup .arow:last-child { border-bottom: 0; }
.arow:hover { background: var(--theme-table-row-hover, color-mix(in srgb, var(--ink) 4%, transparent)); }
.arow-time { flex: none; font-size: 12px; color: var(--dim); width: 96px; font-variant-numeric: tabular-nums; white-space: nowrap; }
/* 지난 일정(RSI 12) — 투명도 대신 잉크를 표면 쪽으로 섞는다: 가라앉되 글자 대비는 4.5:1 이상. */
.arow.past .arow-title, .arow.past .arow-time { color: color-mix(in srgb, var(--ink) 68%, var(--surface-solid)); }
.arow.past .arow-dot { opacity: .5; }
.arow.ongoing { background: color-mix(in srgb, var(--accent) 7%, transparent); box-shadow: var(--vol); }
.arow.ongoing .arow-time { color: var(--accent); font-weight: 700; }
.agroup-today { margin-left: 8px; font-size: 10.5px; font-weight: 700; color: var(--on-accent); background: var(--accent);
                border-radius: var(--theme-badge-radius, 999px); padding: 1px 7px; vertical-align: 1px; }
.arow-title { flex: 1; min-width: 0; font-size: 12.5px; font-weight: 600;
              overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.arow-dot { flex: none; width: 8px; height: 8px; border-radius: 50%; order: -1; }
.agroup .chip { margin: 4px 14px; }
/* 카테고리 배정 일정(계획 2026-10-04) — 색 점(.chip-dot·.arow-dot)을 카테고리
   아이콘으로 치환. 점의 고정 폭(7·8px)·배경을 벗겨 아이콘 크기를 그대로 먹게
   한다(.cat-chip이 두 정의보다 뒤라 동일 특이자 승리). 종일 밴드의 점 숨김
   (.dayband .chip .chip-dot — 더 구체적 선택자)은 그대로 이긴다. */
.cat-chip { width: auto; height: auto; border-radius: 0; background: none;
            display: inline-flex; align-items: center; }
/* 시간 블록(주·일) — 제목 텍스트 옆 인라인 아이콘. 베이스라인 정렬을
   x-height 중앙으로 올리고 간격 2px(칩 점 치환과 같은 10px 크기). */
.wblock .cat-chip { vertical-align: middle; margin-right: 2px; }
/* 상세(호버 카드·팝오버) 제목 옆 카테고리 배지 — 아이콘 + 이름. */
.cat-badge { display: inline-flex; align-items: center; gap: 4px; font-size: 11px;
             font-weight: 500; opacity: .9; white-space: nowrap; }
.detail-title { display: inline-flex; align-items: center; gap: 6px; min-width: 0; }

.detail { position: fixed; top: 64px; right: 20px; width: 300px; background: var(--theme-modal-bg, var(--surface-solid));
          border: 1px solid var(--theme-modal-border, var(--line)); border-radius: var(--radius-md, 10px); padding: 12px 14px;
          box-shadow: var(--theme-popover-shadow, var(--shadow-md)); z-index: 40; animation: var(--theme-popover-animation, none); }
.detail-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.detail-head strong { font-size: 14px; }
.detail-close { border: 0; background: transparent; color: var(--dim); cursor: pointer; font-size: 13px; }
.detail-close:hover { color: var(--ink); }
.detail-row { margin-top: 7px; font-size: 12.5px; }
.detail-row.dim { color: var(--dim); font-size: 11.5px; }

/* ── B-II 쓰기 UI (팝오버·할 일 패널) ── */
.mcell { cursor: pointer; }
.detail-actions { margin-top: 10px; display: flex; gap: 6px; justify-content: flex-end; }
.btn.danger:hover { border-color: var(--danger); color: var(--danger); }
.btn.primary { background: var(--accent); border-color: var(--accent); color: var(--on-accent); font-weight: 700; }
.btn.primary:hover { color: var(--on-accent); background: var(--accent-hover); border-color: var(--accent-hover); }

.editor { position: fixed; top: 64px; right: 20px; width: 320px; background: var(--theme-modal-bg, var(--surface-solid));
          border: 1px solid var(--theme-modal-border, var(--line)); border-radius: var(--radius-md, 10px); padding: 12px 14px;
          box-shadow: var(--theme-popover-shadow, var(--shadow-md)); z-index: 50; color: var(--ink);
          display: flex; flex-direction: column; gap: 9px; }
.editor-conflict { display: flex; flex-direction: column; gap: 2px; padding: 6px 9px; border-radius: var(--radius-sm, 8px);
                   font-size: 11.5px; color: color-mix(in srgb, var(--warning) 60%, var(--ink));
                   background: var(--warning-soft, color-mix(in srgb, #f59e0b 12%, transparent)); }
.editor-conflict .ec-head { font-weight: 700; }
.editor-conflict .ec-item { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; opacity: .9; }
.editor select.editor-input { -webkit-appearance: none; appearance: none; padding-right: 28px; cursor: pointer;
                             background-image: linear-gradient(45deg, transparent 50%, var(--dim) 50%),
                                               linear-gradient(135deg, var(--dim) 50%, transparent 50%);
                             background-position: calc(100% - 15px) 50%, calc(100% - 10px) 50%;
                             background-size: 5px 5px, 5px 5px; background-repeat: no-repeat; }
.editor-colors .editor-dim { margin-right: 4px; }
.editor-templates { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; }
.tpl-chip { border: 1px solid var(--line); background: var(--surface-2, #f1f3f5); color: var(--ink); border-radius: var(--theme-badge-radius, 999px);
            padding: 2px 9px; font-size: 11.5px; cursor: pointer; font-family: inherit; }
.tpl-chip:hover { border-color: var(--accent); color: var(--accent); }
.editor-memo { resize: vertical; min-height: 54px; max-height: 220px; font-family: inherit;
               line-height: 1.45; }
.editor.anchored { animation: editor-pop .12s ease-out; }
@keyframes editor-pop { from { opacity: 0; transform: scale(.97); } to { opacity: 1; transform: none; } }
.hc-memo { white-space: pre-line; color: var(--ink, #18181b); opacity: .85; }
.editor-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.editor-head strong { font-size: 14px; }
.editor-row { display: flex; align-items: center; gap: 6px; }
.editor-input { flex: 1; min-width: 0; padding: 6px 8px; border: 1px solid var(--theme-form-border, var(--line));
                border-radius: var(--radius-sm, 7px); font-size: 12.5px; font-family: inherit;
                background: var(--theme-form-bg, var(--surface-2)); color: var(--ink); }
/* 폼 포커스 — 정본 프리셋 form-focus 3px 링. */
.editor-input:focus { outline: none; border-color: var(--theme-form-focus, var(--accent));
                      box-shadow: 0 0 0 3px color-mix(in srgb, var(--theme-form-focus, var(--accent)) 16%, transparent); }
.editor-check { display: flex; align-items: center; gap: 4px; font-size: 12px;
                color: var(--ink); flex: none; white-space: nowrap; }
.editor-dash { color: var(--dim); }
.editor-dim { font-size: 11.5px; color: var(--dim); }
.editor-series-note { padding: 6px 9px; border-radius: var(--radius-sm, 8px); color: var(--ink-2, var(--ink));
                      background: var(--accent-soft); line-height: 1.45; }
.cal-opt { padding: 5px 10px; border: 1px solid var(--line); background: var(--surface-solid, var(--surface));
           color: var(--ink); border-radius: var(--radius-sm, 7px); cursor: pointer; font-size: 12px; font-family: inherit; }
.cal-opt { display: inline-flex; align-items: center; gap: 6px; }
.cal-opt-dot { width: 9px; height: 9px; border-radius: 50%; flex: none; }
.editor-row:has(.cal-opt) { flex-wrap: wrap; }
.cal-opt.active { border-color: var(--accent);
                  background: color-mix(in srgb, var(--accent) 12%, transparent);
                  color: var(--accent); font-weight: 700; }
/* RSI 18 — 동작이 많아도 팝오버 밖으로 넘치지 않게 줄바꿈. 삭제류는 왼쪽, 저장은 오른쪽 끝. */
.editor-actions { display: flex; flex-wrap: wrap; gap: 6px; justify-content: flex-end; }
.editor-actions .btn { flex: none; }
.editor-actions .btn.primary { order: 10; }
.editor-actions .btn.danger { order: 0; }
.editor-actions .btn:not(.primary):not(.danger) { order: 5; }

.taskpanel { display: flex; flex-direction: column; gap: 6px; margin-top: 12px; }
.task-add { width: 100%; padding: 6px 9px; border: 1px solid var(--theme-form-border, var(--line)); border-radius: var(--radius-sm, 7px);
            font-size: 12.5px; font-family: inherit;
            background: var(--theme-form-bg, var(--surface-2)); color: var(--ink); }
.task-add::placeholder { color: var(--dim); opacity: .7; }
.task-add:focus { outline: none; border-color: var(--theme-form-focus, var(--accent));
                  box-shadow: 0 0 0 3px color-mix(in srgb, var(--theme-form-focus, var(--accent)) 16%, transparent); }
.task-empty { font-size: 11.5px; color: var(--dim); padding: 2px 2px 0; }
.task-row { display: flex; align-items: center; gap: 6px; padding: 3px 4px; border-radius: var(--radius-xs, 6px);
            user-select: none; transition: background .12s ease, transform .3s cubic-bezier(.34,1.56,.64,1), box-shadow .2s ease; }
.task-row:hover { background: color-mix(in srgb, var(--ink) 7%, transparent); }
.task-row.sub { padding-left: 24px; }
.task-row.sub .task-title { font-size: 12px; color: color-mix(in srgb, var(--ink) 82%, var(--surface-solid)); }
/* 타임블로킹 — 붙잡을 수 있는 행·붙잡은 행(들림)·드롭 자리. */
.task-row.grab { cursor: grab; }
.task-row.dragging { background: var(--accent-soft); transform: scale(1.02); box-shadow: var(--vol), 0 6px 14px -8px rgba(15,23,42,.35); }
.taskdrag-on, .taskdrag-on * { cursor: grabbing !important; }
.taskdrag-on .wblock, .taskdrag-on .nowline, .taskdrag-on .wghost, .taskdrag-on .offhours { pointer-events: none; }
.taskdrag-on .wdaycol:hover { background: var(--accent-tint); }
.taskdrag-on .mcell:hover { background: var(--accent-tint); box-shadow: inset 0 0 0 1.5px var(--accent); }
.taskghost { background: color-mix(in srgb, var(--accent) 22%, var(--surface-solid)) !important;
             color: var(--ink) !important; border: 1.5px dashed var(--accent) !important;
             box-shadow: var(--vol), 0 8px 18px -8px rgba(15,23,42,.35) !important;
             animation: pop-in .26s cubic-bezier(.34,1.56,.64,1) both; }
/* 진행 중 — 좁은 사이드바에서 제목을 밀어내지 않게 점 하나(툴팁·스크린리더 라벨). */
.task-doing { flex: none; width: 7px; height: 7px; border-radius: 50%; background: var(--accent);
              box-shadow: 0 0 0 3px var(--accent-soft); margin: 0 3px; }
.task-subbtn { flex: none; border: 0; background: transparent; color: var(--dim); cursor: pointer; font-size: 13px;
               width: 18px; height: 18px; border-radius: var(--radius-xs, 5px); opacity: 0; transition: opacity .12s ease, background .12s ease; }
.task-row:hover .task-subbtn, .task-subbtn:focus-visible { opacity: 1; }
.task-subbtn:hover { background: var(--accent-soft); color: var(--accent); }
.task-sub-add { margin: 0 0 4px 24px; width: calc(100% - 24px); font-size: 12px; padding: 5px 8px; }
.task-row input[type="checkbox"] { flex: none; cursor: pointer; }
.task-title { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis;
              white-space: nowrap; font-size: 12.5px; }
.task-title.done { color: var(--dim); text-decoration: line-through; }
.task-due { flex: none; font-size: 10.5px; color: var(--dim); }
.ddaypanel { display: flex; flex-direction: column; gap: 2px; margin-bottom: 10px; }
.dday-row { display: flex; align-items: center; gap: 8px; border: 0; background: transparent; padding: 4px 2px;
            border-radius: var(--radius-xs, 6px); cursor: pointer; font-family: inherit; color: var(--ink); text-align: left; }
.dday-row:hover { background: var(--surface-3, #f0f2f4); }
.dday-badge { flex: none; min-width: 48px; text-align: center; font-size: 11px; font-weight: 800; padding: 2px 6px;
              border-radius: var(--radius-xs, 6px); color: var(--accent); background: color-mix(in srgb, var(--accent) 12%, transparent); }
.dday-badge.today { color: var(--on-danger, #fff); background: var(--danger); }
.dday-badge.past { color: var(--dim); background: var(--surface-2, #f1f3f5); }
.dday-title { flex: 1; min-width: 0; font-size: 12.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.dday-date { flex: none; font-size: 10.5px; color: var(--dim); }
.editor-dday { font-size: 12px; }
.task-due.overdue { color: var(--danger); font-weight: 600; }
.task-rollover { display: flex; align-items: center; gap: 6px; margin: 2px 0 6px; padding: 5px 8px;
                 border-radius: var(--radius-sm, 7px); font-size: 11.5px; color: var(--danger);
                 background: color-mix(in srgb, var(--danger) 8%, transparent); }
.task-rollover-btn { margin-left: auto; border: 0; background: transparent; color: inherit; font-weight: 700;
                     font-size: 11.5px; cursor: pointer; padding: 0; }
.task-rollover-btn:hover { text-decoration: underline; }
.mtask { flex: none; font-size: 10px; padding: 0 5px; border-radius: var(--radius-xs, 8px); line-height: 16px; cursor: pointer;
         color: color-mix(in srgb, var(--accent) 80%, var(--ink, #18181b));
         background: color-mix(in srgb, var(--accent) 12%, transparent); user-select: none; }
.mtask:hover { background: color-mix(in srgb, var(--accent) 22%, transparent); }
.task-del { border: 0; background: transparent; color: var(--dim); cursor: pointer;
            font-size: 11px; padding: 0 2px; flex: none; opacity: 0; transition: opacity .08s; }
.task-row:hover .task-del, .task-del:focus-visible { opacity: 1; }
.task-del:hover { color: var(--danger); }

/* ── 생활 대시보드 (스펙 2026-10-04 §6 — Task 9 납기 섹션) ──
   색은 var(--life-*)(theme.rs LIFE_CSS)만 참조한다 — 하드코딩 금지.
   반경 규약: 테마 토큰만 — 카드·섹션·팝오버·아바타 --radius / 행·버튼·배지·칩·
   입력·막대(트랙·필·추이·스파크) --radius-sm / 점·노브·작은 아이콘 타일 --radius-xs.
   하드코딩 반경 금지 — 테마 radius 설정을 생활 화면도 따라가게. */
.life-main { overflow-y: auto; }
.life-dashboard { display: flex; align-items: flex-start; gap: 18px; height: 100%; padding: 18px 20px; }
.life-rail { order: -1; flex: none; width: 232px; max-width: 50vw; } /* 좌측 레일 — .sidebar와 동일 폭 */
/* 레일 캘린더 동기화 토글 — D-day 패널 아래 작은 카드(life-sec와 같은 껍데기 언어). */
.life-rail-sync { display: flex; flex-direction: column; gap: 2px; padding: 10px;
                  border: 1px solid var(--line); border-radius: var(--radius, 12px);
                  background: var(--surface-solid); }
.life-rail-head { font-size: 11px; font-weight: 700; color: var(--dim); letter-spacing: .02em;
                  margin-bottom: 4px; }
.life-sync-row { display: flex; align-items: center; gap: 7px; padding: 4px 2px;
                 border-radius: var(--radius-sm, 6px); cursor: pointer; font-size: 12px; }
.life-sync-row:hover { background: color-mix(in srgb, var(--ink) 4%, transparent); }
.life-sync-row input[type="checkbox"] { flex: none; cursor: pointer; margin: 0; }
.life-sync-dot { flex: none; width: 10px; height: 10px; border-radius: var(--radius-xs, 6px); background: var(--life-bill); }
.life-sync-dot.sub { background: var(--life-sub); }
.life-sync-dot.person { background: var(--life-person); }
.life-sync-label { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.life-rail .ddaypanel { margin-bottom: 12px; }
/* 데이터 블록 버튼(v15) — CSV/JSON 내보내기·가져오기. 레일 폭 전장 줄버튼. */
.life-io-btn { display: block; width: 100%; margin-top: 5px; padding: 4px 8px;
               border: 1px solid var(--line); border-radius: var(--radius-sm, 6px); background: transparent;
               color: var(--ink); font: inherit; font-size: 11px; font-weight: 600;
               cursor: pointer;
               transition: background .15s ease-out, border-color .15s ease-out; }
.life-io-btn:hover { background: color-mix(in srgb, var(--ink) 5%, transparent);
                     border-color: color-mix(in srgb, var(--ink) 18%, var(--line)); }
.life-io-btn:active { transform: scale(.97); }
/* 레일 정보 블록(7일 타임라인·월 비용 차트, v14) — 동기화 카드와 같은 껍데기 언어. */
.life-rail-block { display: flex; flex-direction: column; gap: 2px; padding: 10px;
                   margin-bottom: 12px; border: 1px solid var(--line); border-radius: var(--radius, 12px);
                   background: var(--surface-solid); }
.life-rail-head.row { display: flex; align-items: baseline; gap: 6px; }
.life-cost-total { margin-left: auto; font-size: 10.5px; font-weight: 700; color: var(--ink);
                   font-variant-numeric: tabular-nums; }
.life-up-row { display: flex; align-items: center; gap: 5px; padding: 3px 2px; border-radius: var(--radius-sm, 6px);
               min-width: 0; }
.life-up-row:hover { background: color-mix(in srgb, var(--ink) 4%, transparent); }
.life-up-date { flex: none; font-size: 10px; color: var(--dim); font-variant-numeric: tabular-nums; }
.life-up-dot { flex: none; width: 6px; height: 6px; border-radius: var(--radius-xs, 6px); background: var(--life-bill); }
.life-up-dot.sub { background: var(--life-sub); }
.life-up-label { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis;
                 white-space: nowrap; font-size: 11px; color: var(--ink); }
.life-up-amt { flex: none; font-size: 10px; color: var(--dim); font-variant-numeric: tabular-nums; }
/* 레일 미니 달력(상단) — mini_calendar의 그리드 언어(.mini-grid·.mini-cell·
   .mini-num·오늘 강조)를 재사용한 생활 날짜 도트판. 도트 색은 --life-* 토큰만
   (생활 색 규약), 껍데기는 .life-rail-block, 셀 반경은 .mini-cell의
   var(--radius-xs) 토큰 몫. 머리줄 내비는 경조사 연도 내비(life-year-btn) 재사용. */
.life-minical-head { display: flex; align-items: center; justify-content: space-between; margin-bottom: 4px; }
.life-minical-title { font-size: 12px; font-weight: 700; color: var(--ink); font-variant-numeric: tabular-nums; }
.life-mcal-dots { display: flex; gap: 2px; align-items: center; height: 4px; margin-top: 1px; }
.life-mcal-dot { flex: none; width: 4px; height: 4px; border-radius: 50%; }
.life-mcal-dot.bill { background: var(--life-bill); }
.life-mcal-dot.sub { background: var(--life-sub); }
.life-mcal-dot.bday { background: var(--life-person); }
/* 기념일 도트(3차 3b) — 생일 옆 네 번째 점. 생활 3색(--life-*) 외 유일한
   네 번째 종류라 경고 토큰(--warning — price·trial-warn과 같은 폴백 표기)으로
   구분한다. 새 색 토큰 없이 기존 토큰만. */
.life-mcal-dot.anniv { background: var(--warning, #b45309); }
/* 월 비용 차트 — 순수 CSS 수평 막대(div 폭 %). 납기=--life-bill, 구독=--life-sub. */
.life-cost-item { display: flex; flex-direction: column; gap: 3px; padding: 4px 2px 5px; }
.life-cost-line { display: flex; align-items: baseline; gap: 6px; min-width: 0; }
.life-cost-label { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis;
                   white-space: nowrap; font-size: 10.5px; color: var(--dim); }
.life-cost-amt { flex: none; font-size: 10.5px; color: var(--ink); font-weight: 600;
                 font-variant-numeric: tabular-nums; }
.life-cost-track { height: 4px; border-radius: var(--radius-sm, 6px); overflow: hidden;
                   background: color-mix(in srgb, var(--ink) 7%, transparent); }
.life-cost-fill { height: 100%; border-radius: var(--radius-sm, 6px);
                  background: var(--life-bill); transition: width .2s ease-out; }
.life-cost-fill.sub { background: var(--life-sub); }
/* 6개월 추이 하단 와이드 카드(v15 → 레일에서 하단으로 이동) — 플롯 56px,
   y축 최댓값 라벨 + 보조선 3줄(옅은 --line), 이번 달 막대만 --accent 강조 +
   값 라벨. 나머지 막대는 강조색 옅은 단계, 높이 %는 inline style·₩은 title. */
.life-trend-body { position: relative; padding-top: 15px; } /* ymax 라벨 자리 */
.life-trend-ymax { position: absolute; top: 0; left: 0; font-size: 9.5px; color: var(--dim);
                   font-variant-numeric: tabular-nums; }
.life-trend-plot { position: relative; height: 56px; }
.life-trend-hint { position: absolute; left: 0; right: 0; height: 1px; pointer-events: none;
                   background: color-mix(in srgb, var(--line) 70%, transparent); }
.life-trend { position: absolute; inset: 0; display: flex; align-items: flex-end; gap: 10px; }
.life-trend-track { flex: 1; min-width: 0; position: relative; display: flex;
                    align-items: flex-end; justify-content: center; }
.life-trend-bar { position: relative; width: 100%; max-width: 34px; border-radius: var(--radius-sm, 6px);
                  background: color-mix(in srgb, var(--accent) 30%, transparent); }
.life-trend-bar.cur { background: var(--accent); }
.life-trend-val { position: absolute; left: 50%; bottom: calc(100% + 3px); transform: translateX(-50%);
                  white-space: nowrap; font-size: 9.5px; font-weight: 700; color: var(--ink);
                  font-variant-numeric: tabular-nums; }
.life-trend-mons { display: flex; gap: 10px; margin-top: 4px; }
.life-trend-mon { flex: 1; min-width: 0; text-align: center; font-size: 9.5px; color: var(--dim);
                  font-variant-numeric: tabular-nums; }
/* 연간 전망 한 줄(v16) — 추이 카드 하단. 총액·월평균 스탯 + 카테고리별 연간
   분포 미니 수평 막대(요약 카드의 lc-gstack·lc-seg 언어·톤 재사용 — 새 색 없음). */
.life-annual-row { display: flex; align-items: center; gap: 8px; margin-top: 10px;
                   padding-top: 8px; border-top: 1px solid var(--line); }
.life-annual-title { flex: none; font-size: 11px; font-weight: 700; color: var(--ink);
                     font-variant-numeric: tabular-nums; }
.life-annual-sub { flex: none; font-size: 10.5px; color: var(--dim);
                   font-variant-numeric: tabular-nums; }
.life-annual-bar { flex: 1; min-width: 60px; }
/* 월 리포트 한 줄 — 증감은 부호 색(오름 = --danger, 내림 = --life-person 녹색). */
.life-month-report { padding: 3px 2px 0; font-size: 10.5px; color: var(--dim);
                     font-variant-numeric: tabular-nums; }
.life-month-report .life-mr-delta { font-weight: 700; margin-left: 3px; }
.life-month-report .life-mr-delta.up { color: var(--danger); }
.life-month-report .life-mr-delta.down { color: var(--life-person); }
/* 추이 카드 머리줄 안 월 리포트 — 오른쪽 끝으로 민다(life-add-btn 자리 대신). */
.life-sec-head .life-month-report { margin-left: auto; padding: 0; }
/* 지평선 세그먼트 토글(7일 | 이번 달)·폼 방향 세그(보냄 | 받음) 공용 부품. */
.life-seg { display: inline-flex; gap: 2px; }
.life-seg-btn { border: 0; background: transparent; color: var(--dim); cursor: pointer;
                font-size: 10.5px; font-weight: 600; padding: 2px 9px; border-radius: var(--radius-sm, 6px);
                font-family: inherit;
                transition: background .15s ease-out, color .15s ease-out; }
.life-seg-btn:hover { color: var(--ink); background: color-mix(in srgb, var(--ink) 6%, transparent); }
.life-seg-btn:active { transform: scale(.95); }
.life-seg-btn.on { color: var(--ink); font-weight: 700;
                   background: color-mix(in srgb, var(--ink) 8%, transparent); }
.life-content { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 14px; }
.life-summary { display: grid; grid-template-columns: repeat(4, 1fr); gap: 10px; } /* 요약 1×4 한 줄 복원 — 그래프 슬롯 72px로 줄여 4열 유지 */
/* 섹션 진행 그리드(참고 디자인) — 6열 기준: 1행 3열(납기·구독·안부, span 2씩)
   → 2행 2열(경조사·저축, span 3씩) → 하단 와이드(6개월 추이, 전 폭).
   DOM 순서 납기→구독→안부→경조사→저축→추이 그대로 자동 배치된다. */
.life-sections { display: grid; grid-template-columns: 1.15fr 1fr; align-items: start; gap: 14px;
  grid-template-areas: "sub bill" "sub person" "occ saving" "trend trend"; }
/* 좌측 구독 확장열 + 우측 납기·안부의 온도 수적 스택 → 경조사·저축 → 추이 와이드. */
.life-sec.sec-sub { grid-area: sub; }
.life-sec.sec-bill { grid-area: bill; }
.life-sec.sec-person { grid-area: person; }
.life-sec.sec-occ { grid-area: occ; }
.life-sec.sec-saving { grid-area: saving; }
.life-sec.sec-trend { grid-area: trend; }
.life-card { padding: 8px 11px; border: 1px solid var(--line); border-radius: var(--radius, 12px);
             background: var(--surface-solid); display: flex; align-items: center; gap: 10px;
             transition: transform .16s ease-out, box-shadow .16s ease-out, border-color .16s ease-out; }
.life-card .lc-info { flex: 1 1 0; min-width: 0; }
.life-card .lc-line { display: flex; align-items: baseline; gap: 7px; min-width: 0; flex-wrap: wrap; }
.life-card .lc-label { display: inline-flex; align-items: center; gap: 5px; font-size: 10.5px;
                       color: var(--dim); letter-spacing: .02em; white-space: nowrap; }
/* 요약 카드 앞자리 아이콘(참고 디자인) — 카드 톤 토큰을 그대로 색으로 쓴다. */
.life-card .lc-ico { flex: none; width: 16px; height: 16px; display: inline-flex;
                     align-items: center; justify-content: center; color: var(--life-bill); }
.life-card .lc-ico .ic { width: 16px; height: 16px; }
.life-card.sub .lc-ico { color: var(--life-sub); }
.life-card.person .lc-ico { color: var(--life-person); }
.life-card.occ .lc-ico { color: color-mix(in srgb, var(--ink) 45%, var(--dim)); } /* 중립 잉크 — 새 --life-* 금지 */
.life-card .lc-value { font-size: 15px; font-weight: 600; color: var(--ink);
                       letter-spacing: -.01em; }
.life-card .lc-sub { margin-top: 2px; font-size: 10.5px; color: var(--dim); }
.life-card .lc-sub.saved { color: color-mix(in srgb, var(--success) 62%, var(--dim)); } /* 해지 절약 — 흐린 긍정 톤 */
/* 요약 미니 그래프 — 정보 열 오른쪽 슬롯(약 72px — 1×4 한 줄에서 96px면
   정보 열이 눌린다). 막대가 색을 나르고 글자는 텍스트 토큰(--dim)만 쓴다.
   정적(새 전환·애니메이션 없음 — reduced-motion 무관). */
.life-card .lc-graph { flex: 0 2 72px; min-width: 0; display: flex; flex-direction: column;
                       gap: 3px; justify-content: center; }
/* 납기 스파크라인(참고 디자인) — 완납액 6개월 세로 틱. 색 --life-bill,
   높이 %는 inline(칸 최댓값 대비), ₩은 title 힌트. */
.lc-spark { display: flex; align-items: flex-end; gap: 2px; height: 13px; }
.lc-spark-t { flex: 1; min-width: 2px; max-width: 6px; border-radius: var(--radius-sm, 6px);
              background: var(--life-bill); }
.lc-gcap { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
           font-size: 9.5px; color: var(--dim); font-variant-numeric: tabular-nums; }
/* 납기 완납 게이지 — 트랙은 같은 램프의 옅은 단계(블루 온 블루). */
.lc-gtrack { height: 5px; border-radius: var(--radius-sm, 6px); overflow: hidden;
             background: color-mix(in srgb, var(--life-bill) 16%, transparent); }
.lc-gtrack .lc-gfill { height: 100%; border-radius: var(--radius-sm, 6px); background: var(--life-bill); }
/* 구독 카테고리 스택 바 — 조각색은 --life-sub color-mix 단계(순위 고정),
   조각 사이 2px 간격, 폭 비율=금액(flex grow). 미분류·없음 → 빈 중립 트랙. */
.lc-gstack { height: 8px; display: flex; gap: 2px; border-radius: var(--radius-sm, 6px);
             background: color-mix(in srgb, var(--ink) 7%, transparent); }
.lc-seg { border-radius: var(--radius-xs, 6px); min-width: 3px; }
.lc-seg.s0 { background: var(--life-sub); }
.lc-seg.s1 { background: color-mix(in srgb, var(--life-sub) 72%, var(--surface-solid)); }
.lc-seg.s2 { background: color-mix(in srgb, var(--life-sub) 48%, var(--surface-solid)); }
.lc-seg.s3 { background: color-mix(in srgb, var(--life-sub) 35%, var(--dim)); } /* 기타 묶음 — 흐린 톤 */
/* 안부 온도 바 — 채움 폭=최근 연락 비율, 색은 연체 비율만큼 --danger 혼합(inline). */
.lc-gtemp { height: 6px; border-radius: var(--radius-sm, 6px); overflow: hidden;
            background: color-mix(in srgb, var(--life-person) 15%, transparent); }
.lc-gtemp .lc-gfill { height: 100%; border-radius: var(--radius-sm, 6px); background: var(--life-person); }
/* 경조사 수수 듀오 바 — 보냄(중립 잉크) vs 받음(--accent), 라벨이 신원을 나란다. */
.lc-gduo { display: flex; align-items: flex-end; justify-content: center; gap: 12px;
           min-width: 0; padding: 0 4px; }
.lc-duo-col { flex: none; display: flex; flex-direction: column; align-items: center; gap: 2px; }
.lc-duo-bar { width: 14px; border-radius: var(--radius-sm, 6px) var(--radius-sm, 6px) var(--radius-xs, 6px) var(--radius-xs, 6px); }
.lc-duo-bar.sent { background: color-mix(in srgb, var(--ink) 40%, var(--dim)); }
.lc-duo-bar.recv { background: var(--accent); }
.lc-duo-lab { font-size: 9px; color: var(--dim); }
.life-card.bill { background: var(--life-bill-bg); border-color: color-mix(in srgb, var(--life-bill) 32%, var(--line)); }
.life-card.sub { background: var(--life-sub-bg); border-color: color-mix(in srgb, var(--life-sub) 32%, var(--line)); }
.life-card.person { background: var(--life-person-bg); border-color: color-mix(in srgb, var(--life-person) 32%, var(--line)); }
/* 호버 리프트 — 그림자는 도메인 색으로 얼룩진(tint) 것만. 순수 검정 금지. */
.life-card:hover { transform: translateY(-1px); }
.life-card.bill:hover { box-shadow: 0 8px 22px -10px color-mix(in srgb, var(--life-bill) 55%, transparent); }
.life-card.sub:hover { box-shadow: 0 8px 22px -10px color-mix(in srgb, var(--life-sub) 55%, transparent); }
.life-card.person:hover { box-shadow: 0 8px 22px -10px color-mix(in srgb, var(--life-person) 55%, transparent); }
.life-card.occ:hover { box-shadow: 0 8px 22px -10px color-mix(in srgb, var(--ink) 20%, transparent); }
.life-sec { padding: 12px 14px; border: 1px solid var(--line); border-radius: var(--radius, 12px);
            background: var(--surface-solid);
            min-width: 0; } /* 섹션 그리드 트랙 폭 고정 — 목록 최소폭이 카드를 넓혀 옆 카드를 밀어내지 않게(넘치면 .life-grid 안에서 스크롤) */
.life-sec-head { display: flex; align-items: center; gap: 8px; padding-bottom: 8px;
                 border-bottom: 1px solid var(--line); margin-bottom: 10px; } /* 헤어라인 — 섹션 머리줄과 행 구분 */
.life-sec-dot { flex: none; width: 8px; height: 8px; border-radius: var(--radius-xs, 6px); background: var(--life-bill); }
.life-sec-dot.sub { background: var(--life-sub); }
.life-sec-dot.person { background: var(--life-person); }
.life-sec-title { font-size: 13px; font-weight: 700; }
.life-count { flex: none; font-size: 10.5px; font-weight: 600; color: var(--dim); padding: 1px 7px;
              border-radius: var(--radius-sm, 6px); background: color-mix(in srgb, var(--ink) 6%, transparent);
              font-variant-numeric: tabular-nums; }
.life-add-btn { margin-left: auto; width: 20px; height: 20px; border: 0; border-radius: var(--radius-sm, 6px);
                background: transparent; color: var(--dim); cursor: pointer; font-size: 14px; line-height: 1;
                transition: background .15s ease-out, color .15s ease-out, transform .1s ease-out; }
.life-add-btn:hover { background: color-mix(in srgb, var(--ink) 7%, transparent); color: var(--ink); }
.life-add-btn:active { transform: scale(.92); }
.life-empty { padding: 16px 8px; font-size: 11.5px; color: var(--dim); text-align: center; }
.life-row { display: flex; align-items: center; gap: 10px; padding: 6px 8px; min-height: 30px;
            border-radius: var(--radius-sm, 6px); transition: background .13s ease-out, transform .1s ease-out; }
.life-row:hover { background: color-mix(in srgb, var(--ink) 4%, transparent); }
.life-row:active { transform: scale(.995); } /* 촉감 눌림 */
.life-row input[type="checkbox"], .life-check { flex: none; cursor: pointer; }
.life-name { flex: 0 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
             font-size: 12.5px; cursor: pointer; } /* 늘어나지 않고 축소만 — 뒤 요소(금액·배지)가 이름 바로 뒤로 붙어 좁은 레일에서 밀리지 않게 */
.life-rename { flex: 1; min-width: 0; height: 22px; padding: 0 6px; font: inherit; font-size: 12.5px; color: var(--ink);
               background: var(--theme-form-bg, var(--surface-2)); border: 1px solid var(--theme-form-border, var(--line));
               border-radius: var(--radius-sm, 6px); }
.life-rename:focus { outline: none; border-color: var(--theme-form-focus, var(--accent)); }
.life-amount { flex: none; font-size: 11px; color: var(--dim); font-variant-numeric: tabular-nums; }
.life-badge { flex: none; min-width: 40px; text-align: center; font-size: 11px; font-weight: 700; padding: 2px 5px;
              line-height: 1.2; border-radius: var(--radius-sm, 6px); color: var(--life-bill);
              background: color-mix(in srgb, var(--life-bill) 14%, transparent);
              font-variant-numeric: tabular-nums; }
.life-badge.overdue { color: var(--on-danger, #fff); background: var(--danger); } /* 미납 경과 = 빨강(스펙 §6) */
.life-badge.missed { color: color-mix(in srgb, var(--life-bill) 75%, var(--ink));
                     background: color-mix(in srgb, var(--life-bill) 14%, transparent); font-weight: 600; }
/* 생활 목록 열 계약 — 카드(섹션)마다 .life-grid가 열 트랙을 한 곳에서 정의하고,
   각 행(.life-row)은 subgrid로 그 트랙을 그대로 공유한다. 행마다 독립 계산되는
   flex 나열이 아니라서 앞 칸의 내용 길이·유무가 뒤 칸의 x좌표를 바꾸지 못한다.
   모든 행은 같은 개수·순서의 칸(.lg-cell)을 항상 렌더하고, 값이 없으면 칸만
   비운다(칸 자체를 빼지 않는다 — 고스트 배지·가짜 텍스트 없음). auto 트랙은
   카드 안 모든 행의 최대 내용 폭으로 정해져 행끼리 경계가 같다. 이름 열만
   남는 공간(fr)을 받고 min 0으로 줄어들며 말줄임(title로 전체 확인)된다.
   카드보다 좁아지면 카드 안에서만 가로 스크롤(모든 행 동일 — 줄바꿈 없음). */
/* --lg-name-min: 이름 열이 더 줄면 읽을 수 없는 하한 — 그보다 좁은 카드는
   이름을 더 깎지 않고 카드 안 가로 스크롤로 넘긴다(모든 행 동일). */
.life-grid { --lg-name-min: 88px; display: grid; column-gap: 6px; align-items: center; min-width: 0;
             overflow-x: auto; overflow-y: hidden; }
.life-grid > .life-item { display: contents; } /* 행 + 그 행의 확인·이력 블록 묶음 — 그리드 배치에는 투명 */
.life-grid > .life-item > * { grid-column: 1 / -1; } /* 확인·기여 이력 등 행 아래 블록은 전 폭 */
.life-grid > .life-item > .life-row { display: grid; grid-template-columns: subgrid;
                                      column-gap: normal; align-items: center; }
/* 칸 최소폭 = 내용 폭(줄바꿈 없음) — 금액·배지·버튼 칸은 줄어들지 않아 서로
   겹치지 않는다. 줄어드는 칸은 이름·메모·진행바뿐(min 0 + 말줄임). */
.lg-cell { display: flex; align-items: center; gap: 4px; white-space: nowrap; }
.lg-cell.lg-name, .lg-cell.lg-memo, .lg-cell.lg-bar { min-width: 0; }
.lg-cell.end { justify-content: flex-end; } /* 금액·진행률 — 같은 열에서 오른쪽 정렬 */
.lg-cell.center { justify-content: center; }
.lg-name > .life-name { flex: 0 1 auto; min-width: 0; }
.lg-name > .life-rename { flex: 1 1 auto; width: 100%; }
.lg-cell .life-amount { text-align: right; }
/* 카드별 열 정의(유일 출처) — 열 의미 순서는 각 행 컴포넌트 주석과 1:1. */
/* 구독: 아이콘 · 이름·요금제 · 금액·주기 · 결제상태·날짜 · 체험 · 가격변동 ·
   결제 · 이력 · 상태변경(일시중지/재개/복귀) · 활성토글 · 해지(✕).
   사용자 지정 정렬(.manual)은 카드 단위로 ↑↓ 열을 맨 앞에 더한다 — 모든 행 동일. */
.life-grid.sub { grid-template-columns: auto minmax(var(--lg-name-min), 1fr) repeat(10, auto); }
.life-grid.sub.manual { grid-template-columns: 38px auto minmax(var(--lg-name-min), 1fr) repeat(10, auto); }
.lg-move { display: grid; grid-template-columns: 18px 18px; gap: 2px; }
.lg-move .life-move-btn.up { grid-column: 1; }
.lg-move .life-move-btn.down { grid-column: 2; }
/* 생활납기: 완납체크 · 항목명 · 금액 · 납기·상태 · 누적 · 삭제(✕). */
.life-grid.bill { grid-template-columns: auto minmax(var(--lg-name-min), 1fr) repeat(4, auto); }
/* 안부의 온도: 아바타 · 즐겨찾기 · 이름 · 관계 · 생일 D-day · 안부 경과 ·
   연락주기 · 안부확인 · 취소 · 기록 · 상세 · 사진 · 삭제(✕). */
.life-grid.person { grid-template-columns: auto auto minmax(var(--lg-name-min), 1fr) repeat(10, auto); }
/* 경조사: 날짜 · 유형 · 보냄/받음 · 사전알림 · 대상 · 금액 · 메모 · 수정 · 삭제(✕). */
.life-grid.occ { grid-template-columns: repeat(4, auto) minmax(var(--lg-name-min), 1fr) auto minmax(48px, 1fr) auto auto; }
.lg-cell > .life-memo { max-width: none; min-width: 0; }
/* 저축: 아이콘 · 목표명 · 진행바 · 현재/목표 · 예상완료 · 달성률 · 납입 · + · − · 삭제(✕).
   목표명 열은 카드 공통 max-content(행마다 다르지 않다) → 진행바 시작·끝 일치. */
.life-grid.saving { grid-template-columns: auto minmax(64px, max-content) minmax(60px, 1fr) repeat(7, auto); }
.lg-cell > .life-save-bar { flex: 1 1 auto; width: 100%; }
.life-del { border: 0; background: transparent; color: var(--dim); cursor: pointer;
            font-size: 11px; padding: 0 2px; flex: none; opacity: 0; transition: opacity .12s ease; }
.life-row:hover .life-del, .life-del:focus-visible { opacity: 1; }
.life-del:hover { color: var(--danger); }
.life-del-confirm { margin: 2px 0 6px; padding: 8px 10px; border: 1px solid color-mix(in srgb, var(--danger) 35%, var(--line));
                    border-radius: var(--radius, 12px); background: color-mix(in srgb, var(--danger) 8%, transparent);
                    font-size: 12px; }
.life-del-text { line-height: 1.45; word-break: keep-all; }
.life-del-actions { display: flex; justify-content: flex-end; gap: 6px; margin-top: 6px; }
.life-del-actions .btn { padding: 4px 10px; font-size: 12px; }
.life-add-form { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 6px; }
.life-input { flex: 1; min-width: 90px; padding: 5px 8px; border: 1px solid var(--theme-form-border, var(--line));
              border-radius: var(--radius-sm, 6px); font-size: 12px; font-family: inherit;
              background: var(--theme-form-bg, var(--surface-2)); color: var(--ink); }
.life-input.narrow { flex: none; width: 58px; }
.life-input::placeholder { color: var(--dim); opacity: .7; }
.life-input:focus { outline: none; border-color: var(--theme-form-focus, var(--accent));
                    box-shadow: 0 0 0 3px color-mix(in srgb, var(--theme-form-focus, var(--accent)) 16%, transparent); }
/* 추가·편집 앵커 팝오버 — editor(.editor)·drag-confirm와 같은 고정 카드 관례.
   바깥 닫기(app 루트 mousedown)·Esc 체인·제출 성공이 닫는다(Rust 쪽 계약). */
.life-pop { position: fixed; top: 64px; right: 20px; width: 350px; max-width: calc(100vw - 24px);
            background: var(--theme-modal-bg, var(--surface-solid)); color: var(--ink);
            border: 1px solid var(--theme-modal-border, var(--line)); border-radius: var(--radius, 12px);
            box-shadow: var(--theme-popover-shadow, var(--shadow-md)); z-index: 55;
            padding: 12px 14px 14px; display: flex; flex-direction: column; gap: 14px;
            animation: var(--theme-popover-animation, editor-pop .13s ease-out); }
.life-pop.wide { width: 470px; } /* 구독 프리셋 플로우 — 기업 그리드 5열 확보 */
.life-pop-head { display: flex; align-items: center; gap: 8px; }
.life-pop-title { flex: 1; min-width: 0; font-size: 13px; font-weight: 700; }
.life-pop-close { flex: none; width: 20px; height: 20px; border: 0; border-radius: var(--radius-sm, 6px);
                  background: transparent; color: var(--dim); cursor: pointer; font-size: 12px; line-height: 1;
                  transition: background .15s ease-out, color .15s ease-out; }
.life-pop-close:hover { color: var(--ink); background: color-mix(in srgb, var(--ink) 7%, transparent); }
.life-pop-scroll { min-width: 0; max-height: 60vh; overflow: auto; overscroll-behavior: contain; }
.life-pop-foot { display: flex; justify-content: flex-end; gap: 8px; }
.life-add-form .life-pop-foot { flex: 1 1 100%; margin-top: 2px; } /* 폼 안 footer — 한 줄 전체 폭 */
.life-pop .btn { border-radius: var(--radius-sm, 6px); }
.life-pop .btn:active:not(:disabled) { transform: translateY(1px); } /* 눌림 — 위로 뜨는 호버와 반대 */
.life-add-form.pop { margin-top: 0; gap: 10px; } /* 팝오버 안 폼 — 머리줄·footer가 세로 리듬을 준다 */
/* 구독 섹션 — 결제일 배지는 납기(.life-badge)와 같은 중립·빨강(overdue)을
   그린다(4종 납기 통일 — 구독 전용 톤 .life-badge.sub는 배지 병기 폭·톤
   분리를 이유로 삭제). var(--life-sub)는 섹션 도트·정렬 토글 등에 그대로
   쓰인다(theme.rs LIFE_CSS). */
.life-st { flex: none; font-size: 10.5px; font-weight: 600; padding: 1px 7px; line-height: 1.2;
           border-radius: var(--radius-sm, 6px); color: var(--dim);
           background: color-mix(in srgb, var(--ink) 6%, transparent); }
.life-st.paused { color: color-mix(in srgb, var(--ink) 72%, var(--dim));
                  background: color-mix(in srgb, var(--ink) 10%, transparent); }
.life-st.cancelled { color: var(--dim); background: transparent; }
.life-row.cancelled { opacity: .55; } /* 해지 행 — 최하단·회색(스펙 §6) */
.life-amount.clickable { cursor: pointer; }
.life-amount.clickable:hover { color: var(--ink); }
.life-sub-btn { flex: none; border: 0; background: transparent; color: var(--dim); cursor: pointer;
                font-size: 11px; font-weight: 600; padding: 1px 5px; line-height: 1.2;
                border-radius: var(--radius-sm, 6px);
                transition: background .15s ease-out, color .15s ease-out; }
.life-sub-btn:hover { color: var(--ink); background: color-mix(in srgb, var(--ink) 7%, transparent); }
.life-sub-btn:active { transform: scale(.95); } /* 눌림 — life-act와 같은 행동 반경 */
/* 구독 토글 스위치(참고 디자인) — on=활성(accent 채움, knob 오른쪽) ·
   off=일시정지(중립 트랙). 일시정지/재개 버튼을 이 하나로 대체한다.
   반경은 테마 토큰(트랙 --radius-sm · 노브 --radius-xs). */
.life-switch { flex: none; position: relative; width: 28px; height: 16px; padding: 0;
               border: 1px solid var(--line); border-radius: var(--radius-sm, 6px); cursor: pointer; font: inherit;
               background: color-mix(in srgb, var(--ink) 8%, transparent);
               transition: background .15s ease-out, border-color .15s ease-out; }
.life-switch:hover { border-color: color-mix(in srgb, var(--ink) 25%, var(--line)); }
.life-switch .life-switch-knob { position: absolute; top: 1px; left: 1px; width: 12px;
                                 height: 12px; border-radius: var(--radius-xs, 6px); background: var(--dim);
                                 transition: left .15s ease-out, background .15s ease-out; }
.life-switch:active .life-switch-knob { transform: scale(.9); } /* 눌림 — 행동 반경 */
.life-switch.on { border-color: color-mix(in srgb, var(--accent) 55%, transparent);
                  background: var(--accent); }
.life-switch.on .life-switch-knob { left: calc(100% - 13px); background: #fff; }
/* 가격 변동 배지 — 마지막 실납부액 ≠ 정기금액(경고 톤, overdue의 danger와 같은
   시맨틱 토큰 재사용 — 새 --life-* 없음). */
.life-badge.price { color: var(--warning, #b45309);
                    background: color-mix(in srgb, var(--warning) 14%, transparent); }
/* 체험 배지 트리오(v15) — trial_badge 톤(warn/info/muted)을 시맨틱 토큰으로.
   warn은 price와 같은 --warning, info는 중립 잉크(paused와 같은 배합),
   muted는 흐린 잉크(cancelled와 같은 처리). */
.life-badge.trial-warn { color: var(--warning, #b45309);
                         background: color-mix(in srgb, var(--warning) 14%, transparent); }
.life-badge.trial-info { color: color-mix(in srgb, var(--ink) 72%, var(--dim));
                         background: color-mix(in srgb, var(--ink) 8%, transparent); }
.life-badge.trial-muted { color: var(--dim); background: transparent; font-weight: 600; }
/* 폼 카테고리 select — "스트리밍" 4글자가 들어가는 폭. */
.life-cat { width: 96px; }
/* 정렬·필터 도구 행(v16) — 구독 섹션 머리줄 아래 한 줄. 정렬 토글은
   life-year-btn·life-tab의 중립→강조 언어(--life-sub 톤), 필터 칩은
   life-cat-chip을 버튼화한 것(같은 모양, 눌림·선택 상태만 추가). */
.life-sub-tools { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 10px;
                  padding: 0 2px 8px; }
.life-sort-row { display: inline-flex; gap: 2px; }
.life-sort-btn { border: 0; background: transparent; color: var(--dim); cursor: pointer;
                 font-size: 10.5px; font-weight: 600; padding: 2px 8px; font-family: inherit;
                 border-radius: var(--radius-sm, 6px);
                 transition: background .15s ease-out, color .15s ease-out; }
.life-sort-btn:hover { color: var(--ink); background: color-mix(in srgb, var(--ink) 6%, transparent); }
.life-sort-btn:active { transform: scale(.95); }
.life-sort-btn.on { color: var(--life-sub); font-weight: 700;
                    background: color-mix(in srgb, var(--life-sub) 12%, transparent); }
.life-sort-hint { font-size: 10.5px; color: var(--dim); }
.life-cat-filter { display: inline-flex; flex-wrap: wrap; gap: 4px; }
button.life-cat-chip { border: 0; cursor: pointer; font-family: inherit;
                       transition: background .15s ease-out, color .15s ease-out; }
button.life-cat-chip:hover { color: var(--ink);
                             background: color-mix(in srgb, var(--ink) 10%, transparent); }
button.life-cat-chip:active { transform: scale(.95); }
button.life-cat-chip.on { color: var(--life-sub); font-weight: 700;
                          background: color-mix(in srgb, var(--life-sub) 14%, transparent); }
/* 사용자 지정 이동 그립(v16) — 행 선두의 작은 ↑↓ 버튼. */
.life-move-btn { flex: none; width: 18px; height: 18px; padding: 0; border: 0;
                 border-radius: var(--radius-xs, 6px); background: transparent; color: var(--dim);
                 cursor: pointer; font-size: 10px; line-height: 1; font-family: inherit;
                 transition: background .15s ease-out, color .15s ease-out; }
.life-move-btn:hover { color: var(--ink); background: color-mix(in srgb, var(--ink) 7%, transparent); }
.life-move-btn:active { transform: scale(.92); }
/* 카테고리 합계 칩(v15) — 구독 섹션 하단 정보 칩(버튼 아님). 중립 잉크 +
   tabular 숫자(kind-chip와 같은 언어), 합계 칩만 잉크 강조. */
.life-cat-row { padding: 7px 2px 0; }
.life-cat-chip { flex: none; font-size: 10.5px; font-weight: 600; padding: 1px 8px;
                 border-radius: var(--radius-sm, 6px); color: var(--dim);
                 background: color-mix(in srgb, var(--ink) 6%, transparent);
                 font-variant-numeric: tabular-nums; }
.life-cat-chip.total { color: var(--ink); font-weight: 700; }
/* 결제 기록 폼의 결제일 고정 표시 — 입력 옆 한 줄. */
.life-pay-date { flex: 1; min-width: 0; font-size: 11px; color: var(--dim);
                 white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
/* 결제 이력 목록(팝오버 안, 최신순) — 읽기 전용 행. */
.life-hist { display: flex; flex-direction: column; gap: 2px; }
.life-hist-row { display: flex; align-items: center; gap: 10px; padding: 4px 2px;
                 border-bottom: 1px solid color-mix(in srgb, var(--ink) 5%, transparent); }
.life-hist-row:last-of-type { border-bottom: 0; }
.life-hist-amt { flex: 1; text-align: right; font-size: 11.5px; color: var(--ink);
                 font-variant-numeric: tabular-nums; }
.life-hist-foot { padding-top: 6px; font-size: 10.5px; color: var(--dim); }
/* 체크인 히스토리(v15) — 같은 이력 형태 + 스크롤 상한(긴 로그도 팝오버 안에). */
.life-hist.log { max-height: 240px; overflow-y: auto; overscroll-behavior: contain; }
.life-hist-memo { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis;
                  white-space: nowrap; font-size: 11.5px; color: var(--ink); }
.life-cycle { flex: none; width: 76px; }
.life-date { flex: none; width: 128px; }
/* 구독 프리셋(기업→요금제 2단 추가) — UI 색은 var(--life-sub) 계열만 쓰고,
   브랜드 고유색은 SVG·레터 배경에만 허용한다(아이콘 자체가 브랜드 식별자). */
.life-add-tabs { display: flex; gap: 4px; margin-top: 2px; }
.life-tab { border: 0; background: transparent; color: var(--dim); cursor: pointer;
            font-size: 11.5px; font-weight: 600; padding: 3px 9px; font-family: inherit;
            border-radius: var(--radius-sm, 6px); transition: background .15s ease-out, color .15s ease-out; }
.life-tab:hover { color: var(--ink); background: color-mix(in srgb, var(--ink) 6%, transparent); }
.life-tab.on { color: var(--life-sub); font-weight: 700;
               background: color-mix(in srgb, var(--life-sub) 12%, transparent); }
.life-add-pane { min-width: 0; }
.life-preset-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(76px, 1fr)); gap: 8px;
                    margin-top: 8px; } /* 4~5열 타일 — 팝오버 폭에 맞춰 자동 */
.life-preset-tile { display: flex; flex-direction: column; align-items: center;
                    gap: 5px; padding: 10px 4px 8px; border: 1px solid var(--line);
                    border-radius: var(--radius-sm, 6px); background: transparent;
                    cursor: pointer; font-family: inherit;
                    transition: border-color .15s ease-out, background .15s ease-out, transform .1s ease-out; }
.life-preset-tile:hover { border-color: color-mix(in srgb, var(--life-sub) 45%, var(--line));
                          background: color-mix(in srgb, var(--life-sub) 6%, transparent); }
.life-preset-tile:active { transform: scale(.97); }
.life-preset-tile .lp-label { max-width: 100%; overflow: hidden; text-overflow: ellipsis;
                              white-space: nowrap; font-size: 10px; color: var(--dim); }
.life-preset-tile:hover .lp-label { color: var(--ink); }
.life-plan-list { display: flex; flex-direction: column; gap: 4px; margin-top: 8px; }
.life-plan-head { display: flex; align-items: center; gap: 7px; padding: 2px 2px 4px; }
.life-plan-title { flex: 1; min-width: 0; font-size: 12px; font-weight: 700;
                   overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.life-plan-back { flex: none; border: 0; background: transparent; color: var(--dim);
                  cursor: pointer; font-size: 11px; font-weight: 600; font-family: inherit;
                  padding: 2px 6px; border-radius: var(--radius-sm, 6px); transition: background .15s ease-out, color .15s ease-out; }
.life-plan-back:hover { color: var(--ink); background: color-mix(in srgb, var(--ink) 6%, transparent); }
.life-plan-row { display: flex; align-items: center; gap: 8px; padding: 6px 9px; text-align: left;
                 border: 1px solid var(--line); border-radius: var(--radius-sm, 6px);
                 background: transparent; cursor: pointer; font-family: inherit; color: var(--ink);
                 transition: background .15s ease-out, border-color .15s ease-out; }
.life-plan-row:hover { background: color-mix(in srgb, var(--ink) 4%, transparent); }
.life-plan-row.on { border-color: color-mix(in srgb, var(--life-sub) 45%, var(--line));
                    background: color-mix(in srgb, var(--life-sub) 10%, transparent); }
.life-plan-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis;
                  white-space: nowrap; font-size: 12px; font-weight: 600; }
.life-plan-amount { flex: none; font-size: 11px; color: var(--dim); font-variant-numeric: tabular-nums; }
/* 근사 환율 행 — USD 플랜 기업의 요금제 단에만 나온다(저장 정본은 KRW). */
.life-rate-row { display: flex; align-items: center; gap: 6px; padding: 2px 2px 4px; }
.life-rate { width: 76px; }
.life-rate-unit { flex: 1; min-width: 0; font-size: 10.5px; color: var(--dim); }
/* 프리셋 프리필 폼의 고정 이름 — 편집 불가 표시(점선 테두리). */
.life-name-fixed { flex: 1 1 100%; min-width: 0; display: flex; align-items: center; gap: 7px;
                   padding: 5px 8px; border: 1px dashed var(--line);
                   border-radius: var(--radius-sm, 6px); font-size: 12.5px; }
.life-name-fixed-text { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis;
                        white-space: nowrap; color: var(--ink); }
/* 브랜드 아이콘 박스 — 행·타일 공용 18px, SVG는 박스 안에 꽉 찬다.
   .wide는 워드마크형 로고(쿠팡·티빙·멜론·디즈니+) — 가로로 길어 넓힌 박스.
   life-ico-letter는 직접 입력 구독의 첫 글자 타일. */
.life-ico { flex: none; width: 18px; height: 18px; display: inline-flex;
            align-items: center; justify-content: center; }
.life-ico.wide { width: 34px; }
.life-ico .life-ico-svg { width: 100%; height: 100%; display: block; }
.life-ico .life-ico-img { width: 100%; height: 100%; display: block; object-fit: contain;
                          border-radius: var(--radius-xs, 6px); } /* 앱 아이콘형 비트맵 — 모서리 라운딩 */
/* notion은 흰 페이지 면을 표면색으로 치환해 밝은·어두운 테마에 적응시킨다. */
.life-ico .notion-face { fill: var(--surface-solid, #fff); }
.life-ico-letter { width: 100%; height: 100%; display: flex; align-items: center;
                   justify-content: center; border-radius: var(--radius-xs, 6px); color: #fff;
                   font-size: 9px; font-weight: 800; line-height: 1; letter-spacing: -.02em; }
.life-ico-letter.generic { background: color-mix(in srgb, var(--life-sub) 20%, transparent);
                           color: var(--life-sub); }
/* 인간관계 섹션 (Task 11) — 색은 var(--life-person)만(theme.rs LIFE_CSS). */
.life-badge.person { color: var(--life-person);
                     background: color-mix(in srgb, var(--life-person) 14%, transparent); }
/* 즐겨찾기 별(3차 3b) — 켜면 목록 맨 위(정렬은 person_cards favorite DESC).
   꺼진 별은 연한 잉크, 호버에서 진해진다. 켜진 별은 경고 토큰(별 금빛 규약). */
.life-fav { flex: none; border: 0; background: transparent; cursor: pointer;
            font-size: 13px; line-height: 1; padding: 0 2px; color: var(--dim);
            opacity: .45; transition: opacity .12s ease, color .12s ease; }
.life-fav:hover { opacity: 1; color: var(--ink); }
.life-fav.on { color: var(--warning, #b45309); opacity: 1; }
/* 연락 주기 임박 배지(3차 3b) — 주기 3일 진입(「D-n 임박」). 경고 토큰 —
   지연은 기존 .life-badge.overdue(빨강)를 그대로 쓴다. */
.life-badge.due { color: var(--warning, #b45309);
                  background: color-mix(in srgb, var(--warning) 14%, transparent); }
/* 인물 메모 보기(3차 3b) — note_render 살균 HTML용 소형 타이포(노트 보기
   .ne-view의 축소판 — 토큰만, 팝오버 폭에 맞게). */
.life-memo-view { font-size: 12px; line-height: 1.55; color: var(--ink);
                  overflow-wrap: anywhere; min-width: 0; }
.life-memo-view p { margin: 0 0 4px; }
.life-memo-view p:last-child { margin-bottom: 0; }
.life-memo-view ul, .life-memo-view ol { margin: 0 0 4px; padding-left: 18px; }
.life-memo-view li { margin: 1px 0; }
.life-memo-view h1, .life-memo-view h2, .life-memo-view h3 { margin: 6px 0 3px; font-size: 12.5px; }
.life-memo-view strong { font-weight: 700; }
.life-memo-view em { font-style: italic; }
.life-memo-view del { color: var(--dim); }
.life-memo-view a { color: var(--accent); }
.life-memo-view code { font-family: var(--font-mono, ui-monospace, Menlo, monospace); font-size: .9em;
                       background: color-mix(in srgb, var(--ink) 8%, transparent);
                       border-radius: 4px; padding: 0 4px; }
/* 인용은 왼쪽 색 띠 대신 들여쓰기+잉크 흐림만(no_left_accent_stripes 가드 —
   색 있는 border-left 금지). */
.life-memo-view blockquote { margin: 4px 0; padding-left: 8px; color: var(--dim); }
.life-memo-view hr { border: 0; border-top: 1px solid color-mix(in srgb, var(--ink) 15%, transparent); }
/* 메모 편집(원문 textarea) — .life-input 껍데기에 세로 여유. */
.life-memo-edit { flex: 1 1 100%; min-height: 88px; padding: 6px 8px; resize: vertical;
                  border: 1px solid var(--theme-form-border, var(--line));
                  border-radius: var(--radius-sm, 6px); font: inherit; font-size: 12px;
                  line-height: 1.5; background: var(--theme-form-bg, var(--surface-2)); color: var(--ink); }
.life-memo-edit:focus { outline: none; border-color: var(--theme-form-focus, var(--accent)); }
.life-rel { flex: none; font-size: 10.5px; font-weight: 600; padding: 1px 7px; line-height: 1.2;
            border-radius: var(--radius-sm, 6px); color: var(--dim);
            background: color-mix(in srgb, var(--ink) 6%, transparent); }
.life-act { flex: none; border: 0; background: transparent; color: var(--dim); cursor: pointer;
            font-size: 11px; font-weight: 600; padding: 1px 5px; line-height: 1.2;
            border-radius: var(--radius-sm, 6px);
            transition: background .15s ease-out, color .15s ease-out; }
.life-act:hover { color: var(--ink); background: color-mix(in srgb, var(--ink) 7%, transparent); }
.life-act:active { transform: scale(.95); }
.life-act.checkin { color: var(--life-person); font-weight: 700; }
/* 생일 D-day 배지(v14) — person 톤 그대로, 클릭 편집 가능 표시. */
.life-badge.bday.clickable { cursor: pointer; }
.life-badge.bday.clickable:hover { filter: brightness(1.08); }
/* 관계 필터 칩(v14) — 세션 한정, 개수 배지를 인라인 텍스트로. */
.life-filter-row { display: flex; flex-wrap: wrap; gap: 4px; padding-bottom: 8px; }
.life-filter-chip { border: 1px solid var(--line); background: transparent; color: var(--dim);
                    cursor: pointer; font-size: 10.5px; font-weight: 600; padding: 1px 8px;
                    border-radius: var(--radius-sm, 6px); font-family: inherit;
                    transition: border-color .15s ease-out, background .15s ease-out, color .15s ease-out; }
.life-filter-chip:hover { color: var(--ink); background: color-mix(in srgb, var(--ink) 6%, transparent); }
.life-filter-chip:active { transform: scale(.95); } /* 토글 칩 눌림 — year-btn과 같은 관례 */
.life-filter-chip.on { color: var(--life-person); font-weight: 700;
                       border-color: color-mix(in srgb, var(--life-person) 45%, var(--line));
                       background: color-mix(in srgb, var(--life-person) 12%, transparent); }
/* 체크인 메모 팝오버 — 프리셋 한 줄 + 안내문. */
.life-preset-row { display: flex; gap: 4px; flex: 1 1 100%; }
.life-pop-note { flex: 1 1 100%; min-width: 0; font-size: 11px; color: var(--dim);
                 white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.life-preset { flex: none; border: 1px solid var(--line); background: transparent; color: var(--dim);
               cursor: pointer; font-size: 11px; font-weight: 600; padding: 3px 8px;
               border-radius: var(--radius-sm, 6px); font-family: inherit;
               transition: border-color .15s ease-out, background .15s ease-out, color .15s ease-out; }
.life-preset:hover { color: var(--ink); background: color-mix(in srgb, var(--ink) 6%, transparent); }
.life-preset:active { transform: scale(.95); } /* 원탭 프리셋 눌림 — 행동 pill과 같은 관례 */
.life-preset.on { color: var(--life-person); font-weight: 700;
                  border-color: color-mix(in srgb, var(--life-person) 45%, var(--line));
                  background: color-mix(in srgb, var(--life-person) 12%, transparent); }
.life-relation { flex: none; width: 104px; }
/* 인물 아바타(v16) — 30px 정사각. 사진은 object-fit cover, 없으면 첫글자
   타일(person 톤). "사진" 버튼은 행 호버 시에만(life-del과 같은 관례). */
.life-avatar { flex: none; width: 30px; height: 30px; border-radius: var(--radius, 12px); object-fit: cover;
               display: block; }
.life-avatar.letter { display: flex; align-items: center; justify-content: center;
                      background: color-mix(in srgb, var(--life-person) 16%, transparent);
                      color: var(--life-person); font-size: 13px; font-weight: 800;
                      line-height: 1; user-select: none; }
.life-avatar-btn { opacity: 0; transition: opacity .12s ease; }
.life-row:hover .life-avatar-btn, .life-avatar-btn:focus-visible { opacity: 1; }
/* 행 편집 팝오버의 사진 삭제 — footer 왼쪽 끝(취소·저장과 분리). */
.life-photo-del { margin-right: auto; }

/* 경조사 섹션 (v13, 생활 대시보드 증분) — 중립 잉크만(새 --life-* 금지 —
   종류 배지는 .life-st 재사용, 카드·섹션 껍데기는 기존 life-card/ life-sec).
   4번째 요약 카드는 tint 없는 기본 .life-card다(클래스 추가 없음). */
.life-sec-dot.occ { background: color-mix(in srgb, var(--ink) 35%, var(--dim)); }
.life-name.static { cursor: default; } /* 경조사 상대 — 클릭 편집 없음(수정 버튼 경유) */
/* 경조사 상대 이름(참고 디자인) — 강조색 + 호버 밑줄(링크 느낌, 이동 없음). */
.life-name.linklike { color: var(--accent); }
.life-name.linklike:hover { text-decoration: underline; }
.life-date-txt { flex: none; font-size: 11px; color: var(--dim); font-variant-numeric: tabular-nums; }
.life-memo { flex: 0 1 auto; min-width: 40px; max-width: 200px; overflow: hidden;
             text-overflow: ellipsis; white-space: nowrap; font-size: 11px; color: var(--dim); }
.life-kind { flex: none; width: 72px; }
/* 경조사 연도 필터(v14) — ◀ 연도 ▶ 내비게이션 + 종류 합계 칩. */
.life-occ-tools { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px;
                  padding-bottom: 8px; }
/* 종류 칩 줄은 연도 내비와 같은 행 — 바깥 8px와 이중으로 쌓이지 않게. */
.life-occ-tools .life-filter-row { padding-bottom: 0; }
.life-year-nav { display: flex; align-items: center; gap: 2px; }
.life-year-btn { border: 0; background: transparent; color: var(--dim); cursor: pointer;
                 font-size: 10px; padding: 2px 5px; border-radius: var(--radius-sm, 6px); font-family: inherit;
                 transition: background .15s ease-out, color .15s ease-out; }
.life-year-btn:hover { color: var(--ink); background: color-mix(in srgb, var(--ink) 7%, transparent); }
.life-year-btn:active { transform: scale(.92); }
.life-year-label { min-width: 34px; text-align: center; font-size: 12px; font-weight: 700;
                   font-variant-numeric: tabular-nums; }
.life-kind-chip { flex: none; font-size: 10.5px; font-weight: 600; padding: 1px 8px;
                  border-radius: var(--radius-sm, 6px); color: var(--dim);
                  background: color-mix(in srgb, var(--ink) 6%, transparent);
                  font-variant-numeric: tabular-nums; }
/* 수수(v15 → v16 상태 칩 쌍) — 받음은 --info 톤, 보냄은 중립 잉크.
   둘 다 항상 표시해 행의 수수 방향이 칩만으로 보인다. */
.life-badge.dir-received { color: var(--info, #1d4ed8);
                           background: color-mix(in srgb, var(--info) 14%, transparent); }
.life-badge.dir-sent { color: var(--dim);
                       background: color-mix(in srgb, var(--ink) 6%, transparent); }
/* 사전 알림 칩(v16) — remind_days 설정 행만(「알림 D-n」). 중립 잉크에
   info 톤 살짝(설정됨 = 알림이 온다는 신호, 받음 칩과 같은 토큰). */
.life-st.rem { color: var(--info, #1d4ed8);
               background: color-mix(in srgb, var(--info) 10%, transparent); }
/* 사전 알림 폼 셀렉트 — "없음(기본)" 6글자가 들어가는 폭. */
.life-remind { width: 104px; }
/* 조사 관계 폼 셀렉트(v17) — 사전 알림과 같은 폭("없음(기본)" 6글자).
   .life-rel은 인물 행 관계 배지가 쓰는 클래스라 셀렉트는 이 이름을 쓴다. */
.life-relation { width: 104px; }
/* 인물 상세 팝오버(3차 3b) — 추가 기념일·선물 기록 두 블록. wide 카드 안
   세로 스크롤(life-pop-scroll 규약), 블록 소제목은 머리줄의 축소판. */
.life-detail { display: flex; flex-direction: column; gap: 6px; max-height: 60vh;
               overflow-y: auto; overscroll-behavior: contain; }
.life-pop-sub { font-size: 11px; font-weight: 700; color: var(--dim); padding-top: 4px; }
.life-detail-form { display: flex; flex-wrap: wrap; align-items: center; gap: 6px;
                    padding-top: 4px;
                    border-top: 1px dashed color-mix(in srgb, var(--ink) 10%, transparent); }
/* 상세 목록 행의 ✕ — .life-del은 행 hover에서만 보이는 행 규약이라 팝오버
   목록에선 .on으로 항상 보인다(연한 잉크, 호버에서 진해진다). */
.life-del.on { opacity: .55; }
.life-del.on:hover { opacity: 1; }
/* 선물 아이디어 배지 — 실현 전 계획 표기. 경고 톤(price·trial-warn과 같은
   --warning 토큰)으로 준·받은 칩과 구분해 읽는다. */
.life-st.idea { color: var(--warning, #b45309);
                background: color-mix(in srgb, var(--warning) 12%, transparent); }
/* 선물 폼의 아이디어 체크 — 레일 동기화 행과 같은 라벨 어휘. */
.life-form-check { display: flex; align-items: center; gap: 4px; font-size: 11px;
                   color: var(--dim); cursor: pointer; white-space: nowrap; }
/* 수수 순수 한 줄(v15) — 연도 내비 아래 중립 잉크. 순수 값만 부호 톤. */
.life-occ-net { flex: 1 1 100%; font-size: 10.5px; color: var(--dim);
                font-variant-numeric: tabular-nums; }
.life-occ-net .life-net-v { font-weight: 700; }
.life-occ-net .life-net-v.pos { color: var(--life-person); }
.life-occ-net .life-net-v.neg { color: var(--danger); }
/* 저축 섹션(v14) — 진행 막대는 강조색 채움(새 --life-* 없음), 나머지는 중립 잉크. */
/* 목표 아이콘(v16) — 이름 키워드 유도 글리프, 중립 --dim 톤(막대가 accent). */
.life-save-ico { flex: none; width: 14px; height: 14px; display: inline-flex;
                 align-items: center; justify-content: center; color: var(--dim); }
.life-save-ico .ic { width: 14px; height: 14px; }
.life-save-bar { flex: 1 1 60px; min-width: 40px; height: 5px; border-radius: var(--radius-sm, 6px);
                 overflow: hidden; background: color-mix(in srgb, var(--ink) 7%, transparent); }
.life-save-fill { height: 100%; border-radius: var(--radius-sm, 6px); background: var(--accent);
                  transition: width .2s ease-out; }
/* 예상 완료일(v16) — 진행률 옆 흐린 보조 표기(saving_eta None은 아예 없다). */
.life-save-eta { flex: none; font-size: 10.5px; color: var(--dim); white-space: nowrap;
                 font-variant-numeric: tabular-nums; }
/* 기여 이력(v16) — 행 아래 최근 5건 + 전체 개수. 입금 +·녹색(--life-person),
   출금 −·빨강(--danger) — 수수 순수(life-net-v)와 같은 부호 색 규약. */
.life-contrib-hist { margin: 2px 0 6px; padding: 2px 8px 4px;
                     border: 1px solid color-mix(in srgb, var(--line) 80%, transparent);
                     border-radius: var(--radius-sm, 6px);
                     display: flex; flex-direction: column; gap: 1px; }
.life-contrib-row { display: flex; align-items: center; gap: 10px; padding: 2px 0; }
.life-contrib-amt { flex: 1; text-align: right; font-size: 11px; font-weight: 600;
                    font-variant-numeric: tabular-nums; }
.life-contrib-amt.pos { color: var(--life-person); }
.life-contrib-amt.neg { color: var(--danger); }
/* 생활 모션 절제 — 호버·눌림 변환만 쓰므로 reduced-motion에서는 전부 끈다. */
@media (prefers-reduced-motion: reduce) {
  .life-card, .life-row, .life-add-btn, .life-act, .life-sub-btn, .life-tab,
  .life-preset, .life-preset-tile, .life-plan-row, .life-plan-back, .life-pop-close, .life-pop .btn,
  .life-up-row, .life-cost-fill, .life-save-fill, .life-year-btn, .life-filter-chip,
  .life-sort-btn, .life-move-btn, button.life-cat-chip,
  .life-seg-btn, .life-io-btn, .life-avatar-btn, .life-switch, .life-switch-knob { transition: none !important; }
  .life-card:hover, .life-row:active, .life-add-btn:active, .life-act:active,
  .life-sub-btn:active, .life-preset:active, .life-preset-tile:active, .life-pop .btn:active,
  .life-year-btn:active, .life-filter-chip:active, .life-seg-btn:active,
  .life-sort-btn:active, .life-move-btn:active, button.life-cat-chip:active,
  .life-io-btn:active { transform: none; }
}

/* ── B5 월 그리드 드래그 ── */
.mgrid { user-select: none; }
/* 네이티브 요소 드래그 차단 — 칩·블록·행은 앱 자체 드래그 상태머신이
   소유한다. 웹뷰 기본 드래그가 칩을 통째로 고스트로 끌어(여러 칩 선택 시
   전부 끌림) 커스텀 인터랙션과 충돌하던 결함(2026-10-04). */
.mgrid *, .wtimegrid *, .task-row, .cat-row, .side-cal {
    -webkit-user-drag: none; user-drag: none; }
.mcell.drag-target { background: color-mix(in srgb, var(--accent) 16%, transparent);
                     box-shadow: inset 0 0 0 1px var(--accent); }
.drag-confirm { position: fixed; top: 64px; right: 20px; width: 300px; background: var(--theme-modal-bg, var(--surface-solid));
                color: var(--ink);
                border: 1px solid var(--accent); border-radius: var(--radius-md, 10px); padding: 12px 14px;
                box-shadow: var(--theme-popover-shadow, var(--shadow-md)); z-index: 60; animation: var(--theme-popover-animation, none);
                display: flex; flex-direction: column; gap: 9px; }
.drag-confirm-msg { font-size: 12.5px; line-height: 1.5; }

/* ── C-1 Week 시간 그리드 ──
   wtimebody는 2행 구조(④ 리뷰 HIGH 반려분 수정): 종일 밴드 행(.wbandrow,
   고정 높이 — 주 전체 모든 열 공통) + 그리드 행(.wgridrow, gutter+daycol).
   밴드를 열 안 플로우로 두던 기존 구조는 .wgutter가 top 0 고정이라 종일
   존재 시 블록 top%가 어긋났다. */
.weekview, .dayview { overflow: clip; }
/* 헤더는 스크롤 중에도 고정(.content 패딩 10px만큼 위로). overflow: clip이라
   sticky가 조상 overflow에 갇히지 않는다. */
.wthead { display: grid; grid-template-columns: var(--gutter-w, 48px) repeat(var(--wcols, 7), minmax(0, 1fr)); border-bottom: 1px solid var(--line);
          background: var(--theme-table-head-bg, var(--surface)); }
.wsticky { position: sticky; top: -10px; z-index: 5; background: var(--surface, #fff); }
.wgutter-head { border-right: 1px solid var(--line); }
.wtimebody { display: flex; flex-direction: column; }
/* 종일 밴드 — 눈금 열 + 7열 그리드. 배경 셀(.wband)이 전체 lane을 덮고
   바(.mbar)는 같은 그리드 위에 lane·열 범위로 얹힌다. */
.wbandrow { display: grid; grid-template-columns: var(--gutter-w, 48px) repeat(var(--wcols, 7), minmax(0, 1fr)); padding: 2px 0;
            border-bottom: 1px solid var(--line); align-items: center; }
.wbandrow .wgutter { grid-column: 1; align-self: stretch; }
.wbandrow .mbar, .wbandrow .more { position: relative; z-index: 1; }
.wband { min-width: 0; border-right: 1px solid var(--line); align-self: stretch; margin: -2px 0; }
.wband:last-child { border-right: 0; }
.wband.today { background: color-mix(in srgb, var(--accent) 3%, transparent); }
.wgridrow { display: flex; }
.wgutter { width: var(--gutter-w, 48px); flex: none; border-right: 1px solid var(--line); }
/* 눈금 라벨은 시각선 위에 걸친다(첫 00시는 잘리지 않게 제자리). */
.whour { height: var(--hour-h, 42px); padding: 0 6px 0 0; font-size: 10px; line-height: 1; color: var(--dim);
         text-align: right; transform: translateY(-5px); }
.whour:first-child { transform: none; padding-top: 2px; }
.wdaycol { flex: 1; min-width: 0; border-right: 1px solid var(--line); display: flex;
           flex-direction: column; }
.wdaycol:last-child { border-right: 0; }
.wdaycol.today { background: color-mix(in srgb, var(--accent) 3%, transparent); }
/* 시간 칸 높이 = 설정 hourHeight(--hour-h, theme 토큰). 블록은 top·height %라 그대로 따른다. */
.wtimegrid { position: relative; height: calc(var(--hour-h, 42px) * 24);
             background-image: repeating-linear-gradient(to bottom, var(--line) 0 1px, transparent 1px var(--hour-h, 42px)),
                               repeating-linear-gradient(to bottom, transparent 0 calc(var(--hour-h, 42px) / 2),
                                 var(--half-line, transparent) calc(var(--hour-h, 42px) / 2) calc(var(--hour-h, 42px) / 2 + 1px),
                                 transparent calc(var(--hour-h, 42px) / 2 + 1px) var(--hour-h, 42px)); }
.offhours { position: absolute; left: 0; right: 0; pointer-events: none; z-index: 0;
            background: repeating-linear-gradient(135deg, color-mix(in srgb, var(--ink) 4%, transparent) 0 6px, transparent 6px 12px),
                        color-mix(in srgb, var(--ink) 3%, transparent); }
.wblock { position: absolute; overflow: hidden;
          background: color-mix(in srgb, var(--ev, var(--accent)) 18%, var(--surface, #fff));
          color: color-mix(in srgb, var(--ev, var(--accent)) 55%, var(--ink));
          border-radius: var(--radius-xs, 7px); padding: 3px 7px;
          font-size: 10.5px; cursor: pointer; display: flex; flex-direction: column; gap: 0;
          line-height: 1.25;
          /* 볼륨 — 오른쪽으로 갈수록 살짝 깊어지는 안쪽 음영 + 바닥 그림자.
             색 스트라이프(좌측 보더) 없이 면 자체로 입체감. 흰 1px 링은 겹침 구분. */
          box-shadow: var(--vol), 0 1px 2px rgba(15,23,42,.08), 0 0 0 1px var(--surface, #fff);
          /* min-height 14px — 최소 블록(15분) 라벨·클릭 타깃 보정. */
          min-height: 14px;
          transform-origin: 30% 50%; will-change: transform;
          /* Framer Motion spring 근사(stiffness≈400·damping≈25) — 살짝 오버슈트. */
          transition: transform .32s cubic-bezier(.34,1.56,.64,1), box-shadow .22s ease, filter .18s ease; }
/* 겹침 상한 초과 "+N" — 점선 테두리 중립 블록, 클릭하면 그 날 일 보기. */
.wblock.wmore { align-items: center; justify-content: flex-start; padding-top: 4px;
                background: color-mix(in srgb, var(--ink) 5%, var(--surface, #fff)); color: var(--ink);
                border: 1px dashed color-mix(in srgb, var(--ink) 30%, var(--line)); box-shadow: none; }
.wblock.wmore:hover { background: var(--accent-soft); border-color: var(--accent); color: var(--accent); }
.wmore-label { font-size: 11.5px; font-weight: 700; }
.hovercard { position: fixed; z-index: 70; width: 264px; pointer-events: none;
             background: var(--theme-modal-bg, var(--surface-solid)); color: var(--ink); border: 1px solid var(--theme-modal-border, var(--line));
             border-radius: var(--radius-md, 12px); padding: 11px 13px; font-size: 12px;
             display: flex; flex-direction: column; gap: 4px;
             /* 볼륨 — 오른쪽 안쪽 음영 + 떠 있는 층 그림자(색 스트라이프 없음). */
             box-shadow: var(--vol), 0 1px 2px rgba(15,23,42,.06), 0 12px 32px -8px rgba(15,23,42,.24);
             /* Framer Motion 진입 — scale .94·y+6 → 1 (spring 오버슈트). */
             opacity: 0; transform: translateY(6px) scale(.94); transform-origin: 0 0;
             transition: opacity .14s ease-out, transform .34s cubic-bezier(.34,1.56,.64,1); }
.hovercard.shown { opacity: 1; transform: none; }
.hc-title { display: flex; align-items: flex-start; gap: 7px; font-size: 13px; font-weight: 700;
            line-height: 1.35; word-break: break-word; }
.hc-dot { width: 9px; height: 9px; border-radius: 50%; background: var(--ev); flex: none; margin-top: 4px; }
.hc-row { line-height: 1.45; word-break: break-word; }
.hc-row.dim { color: var(--dim); }
.hc-desc { color: var(--dim); line-height: 1.5; border-top: 1px solid var(--line); padding-top: 6px; margin-top: 2px;
           white-space: pre-wrap; word-break: break-word; }
.hc-hint { color: var(--dim); font-size: 10.5px; margin-top: 2px; }
.nowline { position: absolute; left: 0; right: 0; height: 0; border-top: 2px solid var(--danger);
           z-index: 3; pointer-events: none; }
.nowline-dot { position: absolute; left: -5px; top: -6px; width: 10px; height: 10px; border-radius: 50%;
               background: var(--danger); }
.daygrid .wdaycol { border-right: 0; }
/* 넓은 일 뷰 열 — 겹침은 계단식 대신 나란히(lane 폭 그대로). */
.daygrid .wblock { width: var(--lane-w) !important; }
.daygrid .wtimegrid { cursor: cell; }
.wblock.short { flex-direction: row; align-items: center; gap: 4px; padding-top: 0; padding-bottom: 0; }
.wblock.short .wblock-time { flex: none; }
.wblock:hover { transform: translateY(-1px) scale(1.015); z-index: 4; filter: saturate(1.08);
                box-shadow: var(--vol-strong), 0 8px 18px -6px rgba(15,23,42,.26), 0 0 0 1px var(--surface, #fff); }
.wblock:active { transform: translateY(0) scale(.985); transition-duration: .12s; }
/* 시간 그리드 드래그(oss-insights #1·#2) — 이동 가능 블록 커서·하단 손잡이·
   미리보기. 드래그 중(.gdrag)엔 블록이 포인터를 통과시켜 그리드 좌표가 유지된다. */
.wblock.movable { cursor: grab; }
/* 연 뷰(oss-insights #5) — 4열×3행 미니 달, 일정 수 4단계 음영. */
.yearview { display: grid; grid-template-columns: repeat(auto-fill, minmax(210px, 1fr)); gap: 12px 16px;
            padding: 14px 16px 20px; align-content: start; }
.ymonth { background: var(--theme-card-bg, var(--surface)); border: 1px solid var(--theme-card-border, var(--line)); border-radius: var(--radius, 12px);
          box-shadow: var(--vol-card), var(--theme-card-shadow, 0 0 #0000); padding: 8px 10px 10px; }
.ymonth.current { border-color: color-mix(in srgb, var(--accent) 45%, var(--line)); }
.ymonth-title { border: 0; background: transparent; padding: 0 2px 6px; font-size: 13px; font-weight: 700;
                color: var(--ink); cursor: pointer; }
.ymonth.current .ymonth-title { color: var(--accent); }
.ymonth-title:hover { color: var(--accent); }
.ygrid { display: grid; grid-template-columns: repeat(7, 1fr); gap: 2px; }
.ydow { text-align: center; font-size: 9.5px; color: var(--dim); padding-bottom: 2px; }
/* RSI 13 — 세 달이 화면 높이를 채운다(빈 하단 제거). 칸은 최소 60px, 남는 높이는 행에 나눈다. */
.quarterview { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 12px; min-height: 100%; }
.quarterview .qmonth { display: flex; flex-direction: column; }
.quarterview .qmonth-title { align-self: flex-start; }
.quarterview .qgrid { flex: 1; grid-template-rows: auto; grid-auto-rows: minmax(60px, 1fr); }
.qmonth { background: var(--theme-card-bg, var(--surface)); border: 1px solid var(--theme-card-border, var(--line)); border-radius: var(--radius, 10px);
          box-shadow: var(--vol-card), var(--theme-card-shadow, 0 0 #0000); padding: 8px; min-width: 0; }
.qmonth-title { border: 0; background: transparent; font-weight: 700; font-size: 14px; color: var(--ink); cursor: pointer;
                padding: 2px 4px 6px; font-family: inherit; }
.qmonth-title:hover { color: var(--accent); }
.qgrid { display: grid; grid-template-columns: repeat(7, minmax(0, 1fr)); gap: 2px; }
.qdow { text-align: center; font-size: 10px; color: var(--dim); padding-bottom: 2px; }
.qcell { min-height: 60px; border-radius: var(--radius-xs, 6px); padding: 2px 3px; cursor: pointer; min-width: 0; overflow: hidden;
         display: flex; flex-direction: column; gap: 1px; }
.qcell:hover { background: var(--surface-3, #f0f2f4); }
.qcell.out { visibility: hidden; }
.qcell.today { box-shadow: inset 0 0 0 1.5px var(--accent); background: var(--theme-calendar-today-bg, transparent); }
.qhead { display: flex; align-items: baseline; gap: 3px; min-width: 0; }
.qnum { font-size: 11px; font-weight: 600; color: var(--ink); }
.qcell.red .qnum, .qcell.red .qannot { color: var(--danger); }
.qcell.sat .qnum { color: var(--info); }
.qannot { font-size: 9px; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
.qev { height: 5px; border-radius: 3px; background: var(--ev, var(--accent)); opacity: .8; }
.qmore { font-size: 9px; color: var(--dim); padding-left: 3px; }
.ycell { height: 21px; display: flex; align-items: center; justify-content: center; font-size: 10.5px;
         border-radius: var(--radius-xs, 5px); cursor: pointer; color: var(--ink); font-variant-numeric: tabular-nums;
         transition: transform .12s ease; }
.ycell:hover { transform: scale(1.12); box-shadow: 0 0 0 1px var(--accent); }
.ycell.out { visibility: hidden; }
.ycell.sun { color: var(--danger); }
.ycell.sat { color: var(--info); }
.ycell.hol { color: var(--danger); font-weight: 700; }
.ycell.h1 { background: color-mix(in srgb, var(--accent) 14%, transparent); }
.ycell.h2 { background: color-mix(in srgb, var(--accent) 30%, transparent); }
.ycell.h3 { background: color-mix(in srgb, var(--accent) 52%, transparent); color: var(--on-accent); }
.ycell.h4 { background: color-mix(in srgb, var(--accent) 78%, transparent); color: var(--on-accent); font-weight: 700; }
.ycell.today { box-shadow: 0 0 0 2px var(--accent); font-weight: 700; }
.wblock-time { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.wblock-resize { position: absolute; left: 0; right: 0; bottom: 0; height: 6px; cursor: ns-resize; }
.wblock-resize::after { content: ""; position: absolute; left: 50%; bottom: 2px; width: 18px; height: 2px;
                        margin-left: -9px; border-radius: 2px; background: currentColor; opacity: 0;
                        transition: opacity .12s ease; }
.wblock:hover .wblock-resize::after { opacity: .45; }
.wblock.lifted { opacity: .35; }
/* 시점 상태(oss-insights #4) — 지난 일정은 가라앉히고, 진행 중은 경과분을 짙게 채운다. */
.wblock.past { background: color-mix(in srgb, var(--ev, var(--accent)) 8%, var(--surface-solid));
               color: color-mix(in srgb, var(--ink) 68%, var(--surface-solid));
               box-shadow: var(--vol), 0 0 0 1px var(--surface-solid); }
.chip.past .chip-title, .chip.past .chip-time { color: color-mix(in srgb, var(--ink) 68%, var(--surface-solid)); }
.chip.past .chip-dot { opacity: .5; }
.mbar.past { opacity: .62; filter: saturate(.7); }
/* 진행 중 다일 바 — 경과 구간을 어둡게(rust-calendar 진행 표시). */
.mbar.inprog { background-image: linear-gradient(90deg, rgba(0,0,0,.22) var(--prog, 0%), transparent var(--prog, 0%)); }
.mbar.past:hover { opacity: .85; }
.wblock.past:hover { background: color-mix(in srgb, var(--ev, var(--accent)) 16%, var(--surface-solid)); }
/* 진행 중 — 색 띠 대신 경과 채움(.wblock-progress) + 더 깊은 볼륨 + 떠오른 그림자. */
.wblock.ongoing { box-shadow: var(--vol-strong), 0 6px 16px -6px color-mix(in srgb, var(--ev, var(--accent)) 55%, transparent),
                              0 0 0 1px var(--surface-solid); }
.wblock-progress { position: absolute; left: 0; right: 0; top: 0; pointer-events: none; z-index: -1;
                   background: color-mix(in srgb, var(--ev, var(--accent)) 16%, transparent); }
.wblock { isolation: isolate; }
.gdrag, .gdrag * { cursor: grabbing !important; user-select: none; }
.gdrag .wblock, .gdrag .nowline { pointer-events: none; }
.wtimegrid { user-select: none; }
.wghost { position: absolute; left: 2px; right: 2px; z-index: 6; pointer-events: none;
          border-radius: var(--radius-xs, 7px); padding: 3px 7px; display: flex; flex-direction: column;
          font-size: 10.5px; line-height: 1.25; overflow: hidden;
          background: color-mix(in srgb, var(--gh, var(--accent)) 18%, var(--surface, #fff));
          border: 1.5px solid var(--gh, var(--accent)); color: color-mix(in srgb, var(--gh, var(--accent)) 60%, var(--ink));
          box-shadow: 0 8px 20px -6px rgba(15,23,42,.35); }
.wghost-time { font-weight: 700; font-variant-numeric: tabular-nums; }
.wghost-title { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.wblock-time { color: inherit; opacity: .78; flex: none; font-size: 9.5px; font-variant-numeric: tabular-nums; }
.wblock-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; min-width: 0; }
.wblock-time { white-space: nowrap; overflow: hidden; }

/* ── C-2 Day side-by-side (U4 카드화 — 열 분리 카드) ── */
.dayband { display: flex; flex-direction: column; gap: 5px; padding: 10px 14px;
           border-bottom: 1px dashed var(--line); }
.daycols { display: grid; min-height: 420px; gap: 8px; }
.daycol { border: 1px solid var(--theme-card-border, var(--line)); border-radius: var(--radius-md, 10px);
          background: var(--theme-card-bg, var(--surface)); padding: 6px 8px; min-width: 0;
          display: flex; flex-direction: column; gap: 4px;
          box-shadow: var(--vol-card), var(--theme-card-shadow, var(--shadow-xs)); }
.daycol:last-child { border-right: 1px solid var(--line); }
.daycol-head { display: flex; align-items: center; gap: 6px; padding: 2px 2px 6px;
               border-bottom: 1px solid var(--line); margin-bottom: 2px; }
.daycol-swatch { width: 10px; height: 10px; border-radius: 4px; flex: none; }
.daycol-title { font-size: 12px; font-weight: 700; overflow: hidden;
                text-overflow: ellipsis; white-space: nowrap; }
/* U4 — provider pill(§1 DayView "provider pill"). */
.daycol-provider { font-size: 10px; color: var(--dim); flex: none;
                   border: 1px solid var(--line); border-radius: var(--theme-badge-radius, 999px); padding: 1px 7px; }
.colmove { border: 1px solid var(--line); background: var(--surface, #fff); border-radius: var(--radius-xs, 5px);
           cursor: pointer; font-size: 10px; line-height: 16px; padding: 0 5px;
           color: var(--dim); flex: none; }
.colmove:first-of-type { margin-left: auto; }
.colmove:hover:not(:disabled) { border-color: var(--accent);
                                 color: color-mix(in srgb, var(--accent) 72%, var(--ink)); }
.colmove:disabled { opacity: .35; cursor: default; }
.daycol-empty { font-size: 11px; color: var(--dim); padding: 6px 2px; }

/* ── C-3 설정 패널(말미 추가 — 기존 블록 미접촉) ──
   패널 표면은 var 기반(④ 리뷰 HIGH — dark에서 #fff 잔존 제거). light 기본값은
   fallback 리터럴로 시각 동일을 유지하고, dark는 settings_css가 --surface·
   --surface-2·--surface-3를 어두운 쌍으로 재정의한다. */
.modal-overlay { position: fixed; inset: 0; background: var(--overlay, rgba(10,12,16,.5));
                 -webkit-backdrop-filter: blur(2px); backdrop-filter: blur(2px);
                 display: flex; align-items: center; justify-content: center; z-index: 60; }
.settings { width: min(1040px, calc(100vw - 48px));
            /* 고정 높이 — 탭마다 내용 길이가 달라 모달이 위아래로 튀던 것 방지.
               창이 작으면 창에 맞춰 줄고, 크면 820px까지 커진다. */
            height: min(820px, calc(100vh - 56px));
            background: var(--theme-modal-bg, var(--surface-solid)); color: var(--ink); border: 1px solid var(--theme-modal-border, var(--line));
            border-radius: var(--radius-xl, 14px); display: flex; flex-direction: column;
            box-shadow: var(--theme-modal-shadow, var(--shadow-xl)); overflow: hidden;
            animation: var(--theme-modal-animation, none); }
.settings-head { display: flex; align-items: center; padding: 16px 24px 10px; flex: none; }
.settings-title { font-size: 16px; font-weight: 700; }
.settings-close { margin-left: auto; border: 0; background: transparent; cursor: pointer;
                  color: var(--dim); font-size: 13px; width: 28px; height: 28px; border-radius: var(--radius-sm, 8px);
                  display: inline-flex; align-items: center; justify-content: center; }
.settings-close:hover { background: var(--surface-3, #f0f2f4); color: var(--ink); }
.settings-tabs { display: flex; gap: 4px; padding: 0 20px; border-bottom: 1px solid var(--line); flex: none; }
.settings-tab { padding: 10px 14px; border: 0; background: transparent; cursor: pointer;
                font-size: 13px; color: var(--dim); font-family: inherit; white-space: nowrap;
                box-shadow: inset 0 -2px 0 transparent; }
.settings-tab:hover { color: var(--ink); }
.settings-tab.active { color: var(--accent); font-weight: 700; box-shadow: inset 0 -2px 0 var(--accent); }
.settings-body { flex: 1; min-height: 0; padding: 10px 24px 20px; overflow-y: auto;
                 display: flex; flex-direction: column; gap: 0; }
/* 행 — 라벨 고정 열 + 컨트롤. 모든 행 같은 최소 높이·구분선으로 정렬. */
.set-row { display: flex; align-items: center; gap: 12px; min-height: 46px; padding: 7px 0;
           border-bottom: 1px solid var(--line); }
.set-row:last-child { border-bottom: 0; }
/* 고정 높이 본문 안에서 행이 눌려 겹치지 않게 — 넘치면 본문이 스크롤한다. */
.settings-body > * { flex: none; }
.settings-body > .set-actions { margin-top: auto; }
.set-label { width: 150px; flex: none; font-size: 13px; font-weight: 500; color: var(--ink);
             white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
/* ── 테마 탭(KLIC-Todak 설정 > 외관·글꼴 포트) ── */
.set-group-head { display: flex; align-items: baseline; gap: 10px; margin: 0 0 7px; }
.set-group-head .set-group-title { margin: 0; }
.set-hint { font-size: 11px; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
.set-link { margin-left: auto; border: 0; background: transparent; color: var(--accent); font-size: 11.5px;
            font-weight: 600; cursor: pointer; padding: 0; }
.set-link:hover { text-decoration: underline; }
/* 모드 — 아이콘 카드 3개(선택: 테두리+배경+굵은 글자 — 색 외 표시 병행). */
.mode-cards { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px; }
.mode-card { display: flex; flex-direction: column; align-items: center; gap: 3px; padding: 11px 8px 9px;
             border: 1px solid var(--line); border-radius: var(--radius-md, 10px); background: var(--surface-solid);
             color: var(--ink); cursor: pointer; }
.mode-card:hover { border-color: color-mix(in srgb, var(--accent) 50%, var(--line)); background: var(--theme-table-row-hover, var(--surface-3)); }
.mode-card.active { border-color: var(--accent); background: var(--accent-soft); box-shadow: inset 0 0 0 1px var(--accent); }
.mode-icon { display: inline-flex; color: var(--dim); }
.mode-card.active .mode-icon { color: var(--accent); }
.mode-label { font-size: 12.5px; font-weight: 600; }
.mode-card.active .mode-label { font-weight: 800; }
.mode-desc { font-size: 10.5px; color: var(--dim); }
/* 디자인 테마 — 미니 앱 히어로 프리뷰(정본 §5: 같은 예시 화면, 테마 처리만 다름). */
.design-cards { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 10px; }
.design-card { display: flex; flex-direction: column; min-width: 0; padding: 0; overflow: hidden; text-align: left;
               border: 1px solid var(--line); border-radius: var(--radius-lg, 14px); background: var(--surface-solid);
               color: var(--ink); cursor: pointer; }
.design-card:hover { border-color: color-mix(in srgb, var(--accent) 50%, var(--line)); box-shadow: var(--shadow-sm); }
.design-card.active { border-color: var(--accent); box-shadow: 0 0 0 1px var(--accent), var(--shadow-base, var(--shadow-sm)); }
.dt-preview { padding: 8px; border-bottom: 1px solid var(--line); font-size: 9px; line-height: 1.25; }
.dt-top { display: flex; align-items: center; justify-content: space-between; margin-bottom: 6px; }
.dt-dots { display: inline-flex; gap: 4px; }
.dt-dots span { width: 7px; height: 7px; border-radius: 50%; }
.dt-badge, .dt-pill { border-radius: 999px; padding: 1px 6px; font-size: 8.5px; font-weight: 700; white-space: nowrap; }
.dt-card { border: 1px solid; padding: 6px; display: flex; flex-direction: column; gap: 4px; }
.dt-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 4px; }
.dt-title { font-size: 10px; font-weight: 800; }
.dt-sub { font-size: 8.5px; margin-top: 1px; }
.dt-metrics { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 3px; }
.dt-metrics > div { display: flex; flex-direction: column; padding: 3px 4px; min-width: 0; }
.dt-metrics span { font-size: 8px; }
.dt-metrics b { font-size: 12px; font-weight: 800; line-height: 1.1; }
.dt-row { display: flex; justify-content: space-between; gap: 4px; padding: 3px 5px; border-radius: 4px; font-size: 8.5px;
          font-weight: 600; white-space: nowrap; overflow: hidden; }
.dt-progress { height: 4px; border-radius: 999px; overflow: hidden; }
.dt-progress span { display: block; width: 66%; height: 100%; border-radius: 999px; }
.dt-meta { padding: 8px 10px 10px; display: flex; flex-direction: column; gap: 2px; min-width: 0; }
.dt-name-row { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
.dt-name { font-size: 13px; font-weight: 700; }
.dt-selected { border-radius: 999px; padding: 1px 7px; font-size: 10px; font-weight: 700;
               background: var(--accent); color: var(--on-accent); white-space: nowrap; }
.dt-desc { font-size: 11px; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.dt-font { font-size: 11px; font-weight: 600; color: var(--accent); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
/* 모서리 — 샘플 상자(왼쪽 위 모서리만 그 반경으로) + 라벨. */
.radius-cards { display: grid; grid-template-columns: repeat(8, minmax(0, 1fr)); gap: 6px; }
.radius-card { display: flex; flex-direction: column; align-items: center; gap: 5px; min-width: 0; padding: 8px 4px 7px;
               border: 1px solid var(--line); border-radius: var(--radius-sm, 8px); background: var(--surface-solid);
               color: var(--ink); cursor: pointer; }
.radius-card:hover { border-color: color-mix(in srgb, var(--accent) 50%, var(--line)); background: var(--theme-table-row-hover, var(--surface-3)); }
.radius-card.active { border-color: var(--accent); background: var(--accent-soft); box-shadow: inset 0 0 0 1px var(--accent); }
.radius-sample { width: 26px; height: 20px; border-top: 2px solid var(--dim); border-left: 2px solid var(--dim); }
.radius-card.active .radius-sample { border-color: var(--accent); }
.radius-label { font-size: 10.5px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 100%; }
/* 강조색 — 원형 스와치(선택: 잉크 테두리+확대+체크). */
.accent-swatches { display: flex; flex-wrap: wrap; align-items: center; gap: 9px; }
.accent-swatch { position: relative; width: 30px; height: 30px; flex: none; border-radius: 50%; padding: 0; cursor: pointer;
                 border: 2px solid transparent; box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--ink) 14%, transparent); }
.accent-swatch:hover { transform: scale(1.06); }
.accent-swatch.active { border-color: var(--ink); transform: scale(1.1); box-shadow: 0 0 0 2px var(--surface-solid) inset; }
.accent-check { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center;
                color: #fff; font-size: 13px; font-weight: 800; text-shadow: 0 1px 2px rgba(0,0,0,.45); }
.accent-custom { display: inline-flex; align-items: center; gap: 7px; margin-left: 4px; }
.accent-custom .accent-swatch { width: 24px; height: 24px; cursor: default; transform: none; }
.accent-custom .set-input.color { width: 110px; height: 30px; }
/* 컬러 테마 — 3색 스와치 + 이름, 명암 묶음 2개. */
.ct-sub { font-size: 10.5px; font-weight: 700; color: var(--dim); margin: 6px 0 4px; }
.ct-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(176px, 1fr)); gap: 6px; }
.ct-card { display: flex; align-items: center; gap: 8px; min-width: 0; padding: 6px 8px; text-align: left;
           border: 1px solid var(--line); border-radius: var(--radius-sm, 8px); background: var(--surface-solid);
           color: var(--ink-2, var(--ink)); cursor: pointer; font-size: 12px; }
.ct-card:hover { border-color: var(--line-strong); }
.ct-card.active { border-color: var(--accent); background: var(--accent-soft); color: var(--ink); font-weight: 700; }
.ct-sw { display: inline-flex; gap: 2px; flex: none; }
.ct-sw span { width: 12px; height: 12px; border-radius: 3px; box-shadow: inset 0 0 0 1px rgba(127,127,127,.3); }
.ct-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
/* 글꼴 — 3열 카드(이름은 그 글꼴로). */
.font-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 6px; }
.font-card { display: flex; flex-direction: column; align-items: flex-start; gap: 2px; min-width: 0; padding: 8px 10px;
             text-align: left; border: 1px solid var(--line); border-radius: var(--radius-sm, 8px);
             background: var(--surface-solid); color: var(--ink); cursor: pointer; }
.font-card:hover { border-color: color-mix(in srgb, var(--accent) 50%, var(--line)); background: var(--theme-table-row-hover, var(--surface-3)); }
.font-card.active { border-color: var(--accent); background: var(--accent-soft); box-shadow: inset 0 0 0 1px var(--accent); }
.font-name { font-size: 14px; font-weight: 600; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.font-desc { font-size: 10.5px; color: var(--dim); max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.font-size-row { margin-top: 10px; align-items: end; }
.font-sample { grid-column: span 2; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; align-self: end; padding: 8px 10px; border-radius: var(--radius-sm, 8px); background: var(--surface-2);
               color: var(--ink); font-size: 13px; border: 1px dashed var(--line); }
/* 입력 컨트롤 — 텍스트·시간·select 동일 32px, 다크에서도 표면 변수만 쓴다. */
.set-input { flex: 1; min-width: 0; height: 32px; padding: 0 10px; border: 1px solid var(--theme-form-border, var(--line));
             border-radius: var(--radius-sm, 8px); font-size: 13px; font-family: inherit; line-height: 30px;
             background: var(--theme-form-bg, var(--surface-2)); color: var(--ink); }
.set-input:hover { border-color: var(--line-strong, color-mix(in srgb, var(--ink) 25%, var(--line))); }
.set-input:focus { outline: none; border-color: var(--theme-form-focus, var(--accent));
                   box-shadow: 0 0 0 3px color-mix(in srgb, var(--theme-form-focus, var(--accent)) 16%, transparent); }
select.set-input option, select.editor-input option { background: var(--surface-solid); color: var(--ink); }
.set-input::placeholder { color: var(--dim); opacity: .7; }
select.set-input { -webkit-appearance: none; appearance: none; padding-right: 30px; cursor: pointer;
                   max-width: 220px;
                   background-image: linear-gradient(45deg, transparent 50%, var(--dim) 50%),
                                     linear-gradient(135deg, var(--dim) 50%, transparent 50%);
                   background-position: calc(100% - 16px) 14px, calc(100% - 11px) 14px;
                   background-size: 5px 5px, 5px 5px; background-repeat: no-repeat; }
input[type="time"].set-input { max-width: none; }
/* 표시 필터·개인정보 패널 — set-row 라벨 열(150px) 정렬 재사용, 여러 줄 입력은 상단 정렬. */
.set-row.top { align-items: flex-start; }
.set-row.top > .set-label { padding-top: 8px; }
.pp-col { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
textarea.set-input { width: 100%; height: auto; min-height: 58px; padding: 7px 10px; line-height: 1.5;
                     resize: vertical; }
.pp-col .set-hint { white-space: normal; }
.pp-check { display: flex; align-items: center; gap: 10px; }
.pp-check input { width: 16px; height: 16px; margin: 0; accent-color: var(--accent); cursor: pointer; }
.pp-actions { display: flex; align-items: center; justify-content: flex-end; gap: 10px; padding-top: 12px; }
.pp-actions .acct-status { margin: 0; }
textarea.np-tpl { font-family: var(--font-mono, ui-monospace, Menlo, monospace); font-size: 12px; min-height: 120px; }
.pp-tplbar { display: flex; align-items: center; gap: 10px; }
.pp-tplbar .set-link { margin-left: auto; flex: none; }
.set-input.color { max-width: 120px; flex: none; font-family: var(--font-mono, ui-monospace, Menlo, monospace);
                   text-transform: uppercase; letter-spacing: .02em; }
.set-swatch { width: 22px; height: 22px; border-radius: var(--radius-xs, 6px); flex: none; border: 1px solid var(--line); }
/* 토글 스위치 — 켜짐은 accent 트랙, 꺼짐은 테두리 있는 중립 트랙(다크에서도 보이게).
   상태는 스위치 하나로만 전달한다(타일 색을 같이 바꾸면 켜진 항목이 전부 소리친다). */
.set-check { -webkit-appearance: none; appearance: none; margin: 0; flex: none; cursor: pointer;
             width: 34px; height: 20px; border-radius: 999px; position: relative;
             background: color-mix(in srgb, var(--ink) 14%, var(--surface-solid));
             box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--ink) 10%, transparent);
             transition: background var(--theme-motion-duration, 150ms) var(--theme-motion-ease, ease); }
.set-check::after { content: ""; position: absolute; top: 2px; left: 2px; width: 16px; height: 16px;
                    border-radius: 50%; background: #fff;
                    box-shadow: 0 1px 2px rgba(15,23,42,.28), 0 0 0 .5px rgba(15,23,42,.08);
                    transition: transform var(--theme-motion-duration, 150ms) var(--theme-motion-ease, ease); }
.set-check:checked { background: var(--accent); box-shadow: none; }
.set-check:checked::after { transform: translateX(14px); }
.set-check:active::after { width: 19px; }
.set-check:checked:active::after { transform: translateX(11px); }
.set-check:focus-visible { outline: 2px solid var(--focus-ring, var(--accent)); outline-offset: 2px; }
.set-check:disabled { opacity: .4; cursor: default; }

/* 전역 툴팁(assets/tooltip.js) */
.app-tip { position: fixed; z-index: 9999; max-width: 320px; padding: 6px 10px; border-radius: 8px; pointer-events: none;
           font-size: 12px; line-height: 1.45; font-weight: 500; color: #fff; background: rgba(24,28,36,.94);
           box-shadow: 0 4px 14px rgba(0,0,0,.22); white-space: normal; word-break: keep-all; animation: app-tip-in .12s ease-out; }
@keyframes app-tip-in { from { opacity: 0; transform: translateY(2px); } to { opacity: 1; transform: none; } }


/* ── 우측 AI 패널 (2-2) ── */

/* ── 우측 AI 패널 (2-2 · 2026-10-05 통합 재구성) ──
   도킹: 사이드바·본문과 같은 행의 한 열(본문이 폭을 내준다). 입체감: 여백·라운드·이중 그림자.
   컴팩트(48px 레일)↔전체(400px) 전환은 경계 원형 버튼. */
.aip { position: relative; flex: none; width: 400px; margin: 12px 12px 12px 0;
       display: flex; flex-direction: column; min-height: 0;
       background: var(--theme-modal-bg, var(--surface-solid)); color: var(--ink);
       border: 1px solid var(--theme-modal-border, var(--line));
       border-radius: var(--radius-xl, 14px); overflow: hidden;
       box-shadow: var(--theme-modal-shadow, 0 18px 48px color-mix(in srgb, var(--ink) 22%, transparent)),
                   0 2px 8px color-mix(in srgb, var(--ink) 10%, transparent);
       animation: aip-in .16s ease-out; }
@keyframes aip-in { from { transform: scale(.98); opacity: 0; } to { transform: none; opacity: 1; } }
.aip-head { display: flex; align-items: center; gap: 8px; padding: 14px 16px 10px; border-bottom: 1px solid var(--line); flex: none; }
.aip-head .ic { width: 16px; height: 16px; color: var(--accent); }
.aip-title { font-size: 14px; font-weight: 800; }
.aip-head .settings-close { margin-left: auto; }
.aip-scroll { flex: 1; min-height: 0; overflow-y: auto; padding: 14px 16px; display: flex; flex-direction: column; gap: 8px; }
.aip-bubble { max-width: 92%; padding: 8px 12px; border-radius: 12px; font-size: 13px; line-height: 1.55; word-break: keep-all; }
.aip-bubble.user { align-self: flex-end; background: color-mix(in srgb, var(--accent) 16%, transparent); }
.aip-bubble.model { align-self: flex-start; background: color-mix(in srgb, var(--ink) 6%, transparent); }
.aip-bubble.sys { align-self: center; color: var(--dim); font-size: 12px; }
.aip-bubble.err { align-self: flex-start; color: var(--danger, #dc2626); background: color-mix(in srgb, var(--danger, #dc2626) 8%, transparent); }
.aip-card { align-self: stretch; border: 1px solid color-mix(in srgb, var(--accent) 45%, var(--line)); border-radius: 12px; padding: 10px 12px;
            background: color-mix(in srgb, var(--accent) 5%, var(--surface-solid)); }
.aip-card-head { display: flex; align-items: center; gap: 8px; }
.aip-card-sum { flex: 1; min-width: 0; font-size: 12.5px; font-weight: 600; }
.aip-ttl { flex: none; font-size: 11px; color: var(--dim); font-variant-numeric: tabular-nums; }
.aip-state { flex: none; font-size: 11px; color: var(--dim); }
.aip-state.ok { color: var(--success, #16a34a); }
.aip-card-args { margin: 8px 0 0; padding: 8px 10px; border-radius: 8px; background: color-mix(in srgb, var(--ink) 5%, transparent);
                 font-family: var(--font-mono, ui-monospace, Menlo, monospace); font-size: 11px; max-height: 200px; overflow: auto; white-space: pre-wrap; }
.aip-card .btn { height: 30px; padding: 0 12px; margin: 6px 6px 0 0; border-radius: 8px; font-size: 12px; }
.aip-card .set-link { margin: 6px 12px 0 0; font-size: 11.5px; }
.aip-input { flex: none; display: flex; gap: 8px; padding: 12px 16px; border-top: 1px solid var(--line); }
.aip-input .set-input { flex: 1; }
.aip-setup { padding: 16px; overflow-y: auto; }
.aip-fields { display: flex; flex-direction: column; gap: 8px; margin-top: 14px; }
.aip-agree { display: flex; gap: 8px; align-items: flex-start; margin-top: 12px; font-size: 12px; line-height: 1.5; color: var(--ink); }
.aip-agree input { margin-top: 2px; }
.aip-setup .btn.primary { margin-top: 12px; }
.aip-setup .set-link { margin-top: 8px; }
.aip-setup .set-hint { display: block; margin-top: 8px; }
.aip-empty { display: flex; flex-direction: column; align-items: center; gap: 8px; padding: 40px 20px; text-align: center; font-size: 13px; }
.aip-empty .ic { width: 22px; height: 22px; color: var(--accent); }
.aip-empty .btn { margin-top: 6px; }
/* 경계 원형 토글 — 패널/본문 경계 수직 중앙. 호버 링+확대, 누르면 축소. */
.aip-boundary { position: absolute; left: -15px; top: 50%; transform: translateY(-50%); z-index: 1;
                width: 30px; height: 30px; border-radius: 50%; cursor: pointer;
                border: 1px solid var(--line); background: var(--surface-solid); color: var(--dim);
                display: flex; align-items: center; justify-content: center;
                box-shadow: 0 2px 8px color-mix(in srgb, var(--ink) 14%, transparent);
                transition: transform .12s ease, box-shadow .12s ease, border-color .12s ease, color .12s ease; }
.aip-boundary:hover { color: var(--accent); border-color: var(--accent);
                      transform: translateY(-50%) scale(1.12);
                      box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 25%, transparent),
                                  0 0 0 5px color-mix(in srgb, var(--accent) 60%, transparent),
                                  0 3px 10px color-mix(in srgb, var(--ink) 18%, transparent); }
.aip-boundary:active { transform: translateY(-50%) scale(.94); }
.aip-boundary .ic { width: 14px; height: 14px; }


/* 닫힘 상태 가장자리 손잡이 — 오른쪽 중앙, 호버할 때만 원형 버튼이 뜬다(같은 스타일). */
.aip-edge { position: fixed; right: 0; top: 50%; transform: translateY(-50%); z-index: 39; padding: 8px 0 8px 14px; }
.aip-edge .aip-boundary { position: static; transform: none; opacity: 0; transition: opacity .12s ease, transform .12s ease, box-shadow .12s ease, border-color .12s ease, color .12s ease; }
.aip-edge:hover .aip-boundary, .aip-edge .aip-boundary:focus-visible { opacity: 1; }
.aip-edge .aip-boundary:hover { transform: scale(1.12); }
.aip-edge .aip-boundary:active { transform: scale(.94); }


.nsc-colors { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
.nsc-color { display: inline-flex; align-items: center; gap: 4px; font-size: 12px; color: var(--dim); }
.nsc-color .set-input.color { width: 34px; height: 26px; padding: 1px; flex: none; }
.nsc-color .tag-x { font-size: 12px; }

/* ── 설정 카드(노트·계정·개인정보) — 알약 배지 + 큰 제목 + 설명, 흰 카드 위에 내용. ── */
.settings-body:has(.sc-page) { background: var(--surface-2, #f6f7f9); padding: 18px 24px 26px; }
.sc-page { display: flex; flex-direction: column; gap: 16px; }
.sc { position: relative; background: var(--surface, #fff); border: 1px solid var(--line); border-radius: 16px;
      padding: 22px 24px; box-shadow: var(--shadow-xs, 0 1px 2px rgba(15,23,42,.05)); }
.sc-head { margin-bottom: 18px; }
.sc.has-aside .sc-head { padding-right: 170px; }
.sc-badge { display: inline-block; padding: 3px 11px; border-radius: 999px; margin-bottom: 9px; font-size: 11.5px; font-weight: 700;
            color: var(--accent); background: color-mix(in srgb, var(--accent) 13%, transparent); }
.sc-title { font-size: 19px; font-weight: 800; letter-spacing: -.015em; color: var(--ink); line-height: 1.25; }
.sc-desc { margin-top: 5px; font-size: 12.5px; color: var(--dim); line-height: 1.6; }
.sc-aside { position: absolute; top: 22px; right: 24px; display: flex; gap: 8px; }
.sc-aside .btn, .sc-btn { height: 38px; padding: 0 16px; display: inline-flex; align-items: center; gap: 7px; border-radius: 10px; font-weight: 600; }
.sc-btn.tint { border: 0; color: var(--accent); background: color-mix(in srgb, var(--accent) 12%, transparent); }
.sc-btn.tint:hover { background: color-mix(in srgb, var(--accent) 20%, transparent); }
.sc .ic { width: 16px; height: 16px; flex: none; }

/* 연동 버튼 3열 */
.sc-prov { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 12px; }
.sc-prov-btn { display: flex; align-items: center; gap: 14px; padding: 16px 18px; border: 1px solid var(--line); border-radius: 12px;
               background: var(--surface, #fff); color: var(--ink); font-family: inherit; text-align: left; cursor: pointer;
               transition: border-color .15s, box-shadow .15s, background .15s; }
.sc-prov-btn:hover { border-color: color-mix(in srgb, var(--accent) 55%, var(--line)); box-shadow: 0 2px 10px rgba(15,23,42,.07); }
.sc-prov-btn.active { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 6%, var(--surface, #fff)); }
.sc-prov-text { flex: 1; min-width: 0; }
.sc-prov-name { font-size: 14.5px; font-weight: 700; }
.sc-prov-sub { margin-top: 2px; font-size: 12px; color: var(--dim); }
.sc-prov-btn > .ic { width: 18px; height: 18px; color: var(--dim); }
.sc-logo { width: 42px; height: 42px; flex: none; border-radius: 11px; display: inline-flex; align-items: center; justify-content: center;
           font-weight: 800; font-size: 20px; color: #fff; }
.sc-logo svg { width: 28px; height: 28px; }
.sc-logo.g { background: var(--surface, #fff); box-shadow: inset 0 0 0 1px var(--line); }
.sc-logo.n { background: #03C75A; }
.sc-logo.i { background: linear-gradient(135deg, #6f86f2, #5a63e0); }
.sc-logo.i .ic { width: 22px; height: 22px; stroke-width: 2.2; }
.sc-logo.sm { width: 38px; height: 38px; border-radius: 10px; }

/* 연동 폼 */
.sc .acct-form { margin-top: 14px; padding: 16px 18px; border: 1px solid var(--line); border-radius: 12px;
                 background: var(--surface-2, #f6f7f9); }
.sc .acct-status { margin-top: 12px; border-radius: 10px; }

/* 네이버 로그인 카드 */
.nv-login { display: flex; flex-direction: column; gap: 12px; background: var(--surface, #fff) !important; }
.nv-head { display: flex; align-items: center; gap: 14px; }
.nv-title { font-size: 15px; font-weight: 800; }
.nv-sub { margin-top: 2px; font-size: 12px; color: var(--dim); line-height: 1.5; }
.nv-steps { margin: 0; padding: 12px 14px 12px 30px; border-radius: 10px; background: var(--surface-2, #f6f7f9);
            font-size: 12.5px; line-height: 1.7; color: var(--ink); }
.nv-steps li + li { margin-top: 2px; }
.nv-open { align-self: flex-start; height: 34px; padding: 0 14px; border-radius: 9px; display: inline-flex; align-items: center; gap: 6px; font-weight: 600; }
.nv-fields { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.nv-fields .set-input { height: 40px; border-radius: 10px; flex: none; max-width: none; }
.nv-adv summary { cursor: pointer; font-size: 12px; color: var(--dim); width: fit-content; }
.nv-adv .set-input { margin-top: 8px; width: 100%; box-sizing: border-box; max-width: none; }
.nv-go { height: 42px; border-radius: 10px; font-weight: 700; background: #03C75A !important; border-color: #03C75A !important; color: #fff !important; }
.nv-go:hover:not(:disabled) { filter: brightness(.95); }

/* 연결된 계정 줄 */
.sc-acct { display: flex; align-items: center; gap: 14px; padding: 16px 18px; border: 1px solid var(--line); border-radius: 12px; }
.sc-acct + .sc-acct { margin-top: 10px; }
.sc-acct-meta { flex: 1; min-width: 0; }
.sc-acct-title { font-size: 14.5px; font-weight: 700; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sc-acct-sub { margin-top: 3px; font-size: 12px; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sc-acct-state { flex: none; display: inline-flex; align-items: center; gap: 6px; font-size: 12px; color: var(--dim); }
.sc-dot { width: 8px; height: 8px; border-radius: 50%; background: var(--success, #16a34a); }
.sc-dot.err { background: var(--danger, #dc2626); }
.sc-acct .btn { height: 36px; padding: 0 14px; border-radius: 10px; display: inline-flex; align-items: center; gap: 6px; font-weight: 600; }

/* 설정 줄(제목+설명 ↔ 컨트롤) */
.sc-box { border: 1px solid var(--line); border-radius: 12px; }
.sc-line { display: flex; align-items: center; gap: 16px; padding: 14px 18px; }
.sc-line + .sc-line { border-top: 1px solid var(--line); }
.sc-line-main { flex: 1; min-width: 0; }
.sc-line-title { font-size: 14px; font-weight: 700; }
.sc-line-desc { margin-top: 2px; font-size: 12px; color: var(--dim); line-height: 1.5; }
.sc-chip { flex: none; padding: 7px 12px; border-radius: 9px; font-size: 12px; color: var(--dim);
           background: color-mix(in srgb, var(--ink) 6%, transparent); }
.sc-line .set-input { flex: none; width: 180px; }
.sc-line .set-check { width: 44px; height: 26px; }
.sc-line .set-check::after { width: 20px; height: 20px; top: 3px; left: 3px; }
.sc-line .set-check:checked::after { transform: translateX(18px); }

/* 입력 열 */
.sc-cols { display: grid; grid-template-columns: repeat(auto-fit, minmax(230px, 1fr)); gap: 18px; margin-top: 16px; }
.sc-field-label { font-size: 13px; font-weight: 700; margin-bottom: 8px; }
.sc-field textarea.set-input { width: 100%; height: auto; min-height: 76px; padding: 10px 12px; line-height: 1.55; border-radius: 10px;
                               resize: vertical; box-sizing: border-box; }
.sc-field textarea.np-tpl { min-height: 190px; }
.sc-hint { margin-top: 8px; font-size: 12px; color: var(--dim); line-height: 1.55; }
.sc-hint-bar { display: flex; align-items: flex-start; gap: 10px; }
.sc-hint-bar .set-link { margin-left: auto; flex: none; }
.sc-foot { display: flex; align-items: center; justify-content: flex-end; gap: 10px; margin-top: 18px; }
.sc-foot .acct-status { margin: 0; }
.sc-foot .btn { height: 38px; padding: 0 20px; border-radius: 10px; font-weight: 600; }

/* 계정 탭 — 연결 버튼 3열·폼·상태·연결 목록. */
.acct-panel { display: flex; flex-direction: column; }
.acct-connect { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px; }
.acct-btn { display: flex; align-items: center; justify-content: center; gap: 8px; height: 44px; border: 1px solid var(--line);
            border-radius: var(--radius-md, 10px); background: var(--surface-solid, var(--surface)); color: var(--ink); font: inherit; font-size: 13px; font-weight: 600; cursor: pointer; }
.acct-btn:hover, .acct-btn.active { border-color: var(--accent); color: var(--accent); }
.acct-logo { width: 20px; height: 20px; border-radius: var(--radius-xs, 6px); display: inline-flex; align-items: center; justify-content: center;
             font-size: 12px; font-weight: 800; color: #fff; }
.acct-logo.g { background: #4285F4; } .acct-logo.n { background: #03C75A; } .acct-logo.i { background: #7986CB; }
.acct-form { display: flex; flex-direction: column; gap: 8px; margin-top: 10px; padding: 12px 14px; border-radius: var(--radius-md, 10px);
             background: var(--surface-2, #f7f8fa); }
.acct-form .set-input { flex: none; max-width: none; }
.acct-form .btn.primary { align-self: flex-end; }
.acct-status { margin-top: 8px; padding: 7px 10px; border-radius: var(--radius-sm, 8px); font-size: 12.5px; }
.acct-status.run { background: var(--accent-tint, #eef3ff); color: var(--accent); }
.acct-status.ok { background: color-mix(in srgb, var(--success, #15803d) 12%, transparent); color: var(--success, #15803d); }
.acct-status.err { background: color-mix(in srgb, var(--danger) 10%, transparent); color: var(--danger); }
.acct-list-head { display: flex; align-items: center; justify-content: space-between; }
.acct-row { display: flex; align-items: center; gap: 10px; padding: 8px 4px; border-bottom: 1px solid var(--line); }
.acct-row:last-child { border-bottom: 0; }
.acct-row .acct-swatch { width: 12px; height: 12px; border-radius: 50%; flex: none; }
.acct-meta { flex: 1; min-width: 0; }
.acct-meta .acct-title { font-size: 13px; font-weight: 600; }
.acct-sub { font-size: 11.5px; color: var(--dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
/* 설정 분류 그룹 — 구분선 대신 간격으로 묶는다. 제목은 잉크색 13px로 위계를 만든다. */
.set-group { padding: 4px 0 22px; }
.set-group:last-child { padding-bottom: 8px; }
.set-group-title { font-size: 13px; font-weight: 700; letter-spacing: -.005em; color: var(--ink); margin: 0 0 10px; }
.set-group-head .set-group-title { font-size: 13px; }
/* 입력 필드 — 라벨은 입력 위(12.5px ink-2), 입력은 36px 한 높이로 통일. */
.set-fields { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 12px 16px; }
.set-fields + .set-tiles, .set-tiles + .set-fields { margin-top: 12px; }
.set-fields > .set-row { flex-direction: column; align-items: stretch; gap: 6px; min-height: 0;
                         padding: 0; border-bottom: 0; }
.set-fields > .set-row .set-label { width: auto; font-size: 12.5px; font-weight: 500; color: var(--ink-2, var(--dim)); }
.set-fields > .set-row select.set-input { max-width: none; }
.set-fields .set-input { height: 36px; line-height: 34px; }
.set-fields > .set-row .set-range { width: 100%; }
.set-fields > .set-row > .set-input { flex: none; }
.set-fields > .set-row:has(.set-inline), .set-fields > .set-row:has(.btn) { grid-column: span 2; }
.set-inline input[type=time].set-input { flex: 1; max-width: none; min-width: 0; }
.set-fields > .set-row:has(.btn) { flex-direction: row; flex-wrap: wrap; align-items: center; }
.set-fields > .set-row:has(.btn) .set-label { flex-basis: 100%; }
.set-fields > .set-row:has(.btn) select.set-input { flex: 1; }
.set-fields > .set-row .btn { height: 36px; display: inline-flex; align-items: center; gap: 6px; }
.set-inline { display: flex; align-items: center; gap: 8px; }
.set-inline .set-input.color { flex: 1; max-width: none; }
.set-sep { color: var(--dim); }
/* 토글 타일 — 중립 면(테두리 없음), 라벨 왼쪽·스위치 오른쪽. 상태색은 스위치에만. */
.set-tiles { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 8px; }
.set-tiles > .set-row.set-tile { min-height: 44px; padding: 0 12px 0 14px; border: 1px solid transparent;
                                 border-radius: var(--radius-md, 10px); gap: 10px; cursor: pointer; user-select: none;
                                 background: var(--surface-2); }
.set-tiles > .set-row.set-tile:last-child { border-bottom: 1px solid transparent; }
.set-tile .set-label { width: auto; flex: 1; font-size: 13px; font-weight: 500; color: var(--ink);
                       white-space: normal; line-height: 1.3; }
.set-tile:hover { background: var(--surface-3); }
.set-tile:has(.set-check:disabled) { cursor: default; }
.set-tile:has(.set-check:disabled) .set-label { color: var(--dim); }
.set-tile:has(.set-check:focus-visible) { border-color: var(--focus-ring, var(--accent)); }
/* 의존 항목 — 상위 토글이 꺼지면 흐리게(값은 유지, 편집은 가능). */
.set-dependent.off { opacity: .5; }
.wcal-dot { width: 10px; height: 10px; border-radius: 50%; flex: none; }
.set-note { font-size: 12px; color: var(--dim); line-height: 1.55; }
.settings-body > .set-note { padding: 10px 0 6px; }
/* 저장 액션 — 본문 하단 고정 바(스크롤해도 보인다). */
.set-actions { position: sticky; bottom: -20px; display: flex; align-items: center; justify-content: space-between; gap: 12px;
               margin: auto -24px -20px; padding: 12px 24px; border-top: 1px solid var(--line);
               background: var(--theme-modal-bg, var(--surface-solid)); }
.set-actions .btn.primary { min-width: 88px; height: 34px; }
/* 슬라이더 — 얇은 트랙 + 채워진 구간(accent) + 흰 손잡이. --fill은 인라인 %. */
input[type=range].set-range { -webkit-appearance: none; appearance: none; height: 20px; background: transparent; cursor: pointer; margin: 0; }
input[type=range].set-range::-webkit-slider-runnable-track {
  height: 4px; border-radius: 999px;
  background: linear-gradient(to right, var(--accent) 0 var(--fill, 50%), color-mix(in srgb, var(--ink) 14%, transparent) var(--fill, 50%) 100%); }
input[type=range].set-range::-webkit-slider-thumb { -webkit-appearance: none; appearance: none; width: 16px; height: 16px; margin-top: -6px;
  border-radius: 50%; background: #fff; box-shadow: 0 1px 3px rgba(15,23,42,.3), 0 0 0 1px color-mix(in srgb, var(--ink) 12%, transparent);
  transition: transform var(--theme-motion-duration, 150ms) var(--theme-motion-ease, ease); }
input[type=range].set-range:hover::-webkit-slider-thumb { transform: scale(1.1); }
input[type=range].set-range:focus-visible { outline: none; }
input[type=range].set-range:focus-visible::-webkit-slider-thumb { box-shadow: 0 0 0 3px var(--focus-ring, var(--accent)); }
.set-value { font-variant-numeric: tabular-nums; color: var(--ink); font-weight: 600; margin-left: 4px; }
/* 위젯 순서 — 드래그 없는 위/아래 이동 리스트. */
.order-list { display: flex; flex-direction: column; gap: 6px; }
.order-item { display: flex; align-items: center; gap: 10px; height: 40px; padding: 0 6px 0 12px;
              border-radius: var(--radius-md, 10px); background: var(--surface-2); font-size: 13px; font-weight: 500; }
.order-num { width: 20px; height: 20px; border-radius: 50%; display: inline-flex; align-items: center; justify-content: center;
             font-size: 11px; font-weight: 700; color: var(--dim); background: var(--surface-solid); flex: none; }
.order-name { flex: 1; min-width: 0; }
.order-btn { width: 28px; height: 28px; border: 0; border-radius: var(--radius-sm, 7px); background: transparent; color: var(--dim);
             cursor: pointer; display: inline-flex; align-items: center; justify-content: center; }
.order-btn:hover:not(:disabled) { background: var(--surface-3); color: var(--ink); }
.order-btn:disabled { opacity: .3; cursor: default; }
/* 빈 상태 — 점선 박스 + 안내. */
.set-empty { display: flex; flex-direction: column; align-items: flex-start; gap: 4px; padding: 16px 18px;
             border: 1px dashed var(--line-strong, var(--line)); border-radius: var(--radius-md, 10px); color: var(--dim); font-size: 12.5px; }
.set-empty strong { color: var(--ink); font-size: 13px; }
.set-foot { display: flex; align-items: center; gap: 8px; padding: 12px 16px;
            border-top: 1px solid var(--line); background: var(--surface-2, #fafbfc); }
.set-foot .spacer { flex: 1; }
.acct-card { display: flex; align-items: center; gap: 10px; border: 1px solid var(--line);
             border-radius: var(--radius-md, 10px); padding: 10px 12px; margin-bottom: 8px; background: var(--surface-2, #fafbfc); }
.acct-swatch { width: 11px; height: 11px; border-radius: 4px; flex: none; }
.acct-title { font-size: 12.5px; font-weight: 600; overflow: hidden;
              text-overflow: ellipsis; white-space: nowrap; }
.acct-provider { margin-left: auto; font-size: 10.5px; color: var(--dim); flex: none; }
.about-line { font-size: 12.5px; line-height: 2; padding-top: 8px; }
.about-kbd { display: inline-block; border: 1px solid var(--line); border-radius: var(--radius-xs, 4px);
             padding: 0 5px; font-size: 11px; font-family: var(--font-mono, monospace); background: var(--surface-2, #fafbfc); }
/* 시간 통계(계획 time-insights) — 카드·분포 bar. */
.insight-period { display: inline-flex; gap: 2px; padding: 3px; margin: 4px 0 2px; border-radius: var(--radius-md, 9px);
                  background: var(--surface-2); align-self: flex-start; }
.insight-cards { display: flex; gap: 10px; padding: 10px 0; }
.insight-card { flex: 1; border: 1px solid var(--theme-card-border, var(--line)); border-radius: var(--radius-md, 10px);
                background: var(--theme-card-bg, var(--surface)); box-shadow: var(--vol-card), var(--theme-card-shadow, 0 0 #0000); padding: 12px 14px; display: flex;
                flex-direction: column; gap: 3px; }
.insight-num { font-size: 20px; font-weight: 700; color: var(--ink); }
.insight-label { font-size: 11.5px; color: var(--dim); }
.insight-bars, .insight-list { display: flex; flex-direction: column; gap: 6px; flex: 1; min-width: 0; }
.insight-bar-row { display: flex; align-items: center; gap: 8px; font-size: 12px; }
.insight-bar-name { width: 90px; flex: none; overflow: hidden; text-overflow: ellipsis;
                    white-space: nowrap; color: var(--ink); font-size: 12px; }
.insight-bar-track { flex: 1; min-width: 0; height: 8px; border-radius: 4px;
                     background: color-mix(in srgb, var(--ink) 8%, transparent); overflow: hidden; }
.insight-bar { display: block; height: 100%; border-radius: 4px; background: var(--chart-1, var(--accent));
                transition: width var(--theme-motion-duration, 150ms) var(--theme-motion-ease, ease); }
.insight-bar-row:nth-child(5n+2) .insight-bar { background: var(--chart-2); }
.insight-bar-row:nth-child(5n+3) .insight-bar { background: var(--chart-3); }
.insight-bar-row:nth-child(5n+4) .insight-bar { background: var(--chart-4); }
.insight-bar-row:nth-child(5n+5) .insight-bar { background: var(--chart-5); }
.insight-bar-val { color: var(--dim); font-size: 11.5px; flex: none; min-width: 72px; text-align: right; }
/* 모션 줄이기 선호 — 스프링·리프트 제거. */
/* ── 할 일 보드(칸반 3칸) ──
   칸 = 옅은 면 + 오른쪽 아래 볼륨, 카드 = 흰 면 + 볼륨 + 호버 들림. 색 띠 없음:
   칸 구분은 머리의 점 색과 개수 배지. */
.board { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 14px; height: 100%;
         min-height: 0; padding: 2px; user-select: none; }
.board-col { display: flex; flex-direction: column; gap: 10px; min-height: 0; padding: 12px;
             background: color-mix(in srgb, var(--ink) 3%, var(--surface-solid));
             border: 1px solid var(--theme-card-border, var(--line)); border-radius: var(--radius-lg, 14px);
             box-shadow: var(--vol-card);
             animation: pop-in .44s cubic-bezier(.34,1.56,.64,1) both; animation-delay: calc(var(--i, 0) * .05s);
             transition: background .18s ease, box-shadow .22s ease, transform .3s cubic-bezier(.34,1.56,.64,1); }
.board-col.drop-on { background: color-mix(in srgb, var(--accent) 9%, var(--surface-solid));
                     box-shadow: var(--vol-card), inset 0 0 0 1.5px var(--accent); transform: translateY(-2px); }
.board-col-head { display: flex; align-items: center; gap: 8px; padding: 0 2px; }
.board-col-title { margin: 0; font-size: 13px; font-weight: 700; color: var(--ink); }
.board-dot { width: 8px; height: 8px; border-radius: 50%; flex: none; }
.board-dot.todo { background: var(--dim); }
.board-dot.doing { background: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
.board-dot.done { background: var(--success, #16a34a); }
.board-count { margin-left: auto; font-size: 11px; font-weight: 700; color: var(--dim); font-variant-numeric: tabular-nums;
               background: color-mix(in srgb, var(--ink) 6%, transparent); border-radius: var(--theme-badge-radius, 999px); padding: 1px 8px; }
.board-cards { display: flex; flex-direction: column; gap: 8px; overflow-y: auto; min-height: 60px; flex: 1; padding: 2px 2px 6px; }
.board-empty { font-size: 12px; color: var(--dim); text-align: center; padding: 22px 10px;
               border: 1.5px dashed color-mix(in srgb, var(--ink) 14%, transparent); border-radius: var(--radius-md, 10px); }
.board-add { width: 100%; padding: 8px 10px; font-size: 12.5px; color: var(--ink); background: var(--surface-solid);
             border: 1px solid var(--theme-form-border, var(--line)); border-radius: var(--radius-sm, 8px); }
.board-add::placeholder { color: var(--dim); }
.board-add:focus { outline: none; border-color: var(--theme-form-focus, var(--accent)); box-shadow: 0 0 0 3px var(--accent-soft); }
.bcard { display: flex; flex-direction: column; gap: 7px; padding: 10px 11px; cursor: grab;
         background: var(--theme-card-bg, var(--surface-solid)); color: var(--ink);
         border: 1px solid var(--theme-card-border, var(--line)); border-radius: var(--radius-md, 10px);
         box-shadow: var(--vol), 0 1px 2px rgba(15,23,42,.06);
         animation: pop-in .4s cubic-bezier(.34,1.56,.64,1) both;
         transition: transform .32s cubic-bezier(.34,1.56,.64,1), box-shadow .22s ease, opacity .15s ease; }
.bcard:hover { transform: translateY(-2px); box-shadow: var(--vol-strong), 0 10px 20px -10px rgba(15,23,42,.3); }
.bcard.lifted { transform: rotate(-1.2deg) scale(1.03); opacity: .92; cursor: grabbing;
                box-shadow: var(--vol-strong), 0 18px 32px -12px rgba(15,23,42,.42); }
.dragging-on .bcard:not(.lifted) { transition-duration: .2s; }
.bcard-top { display: flex; align-items: flex-start; gap: 8px; }
.bcard-check { margin-top: 2px; flex: none; cursor: pointer; accent-color: var(--accent); }
.bcard-title { flex: 1; min-width: 0; font-size: 13px; font-weight: 600; line-height: 1.4; word-break: break-word; }
.bcard-title.done, .bcard-subtitle.done { color: var(--dim); text-decoration: line-through; }
.bcard-del, .bcard-subdel { flex: none; border: 0; background: transparent; color: var(--dim); cursor: pointer;
                            font-size: 11px; opacity: 0; border-radius: var(--radius-xs, 5px); transition: opacity .12s ease; }
.bcard:hover .bcard-del, .bcard-sub:hover .bcard-subdel, .bcard-del:focus-visible, .bcard-subdel:focus-visible { opacity: 1; }
.bcard-del:hover, .bcard-subdel:hover { color: var(--danger); }
.bcard-meta { display: flex; align-items: center; gap: 10px; padding-left: 22px; }
.bcard-due { font-size: 11px; font-weight: 600; color: var(--dim); }
.bcard-due.overdue { color: var(--danger); }
.bcard-progress { display: inline-flex; align-items: center; gap: 6px; margin-left: auto; }
.bcard-bar { width: 54px; height: 5px; border-radius: 999px; background: color-mix(in srgb, var(--ink) 9%, transparent);
             background-image: linear-gradient(90deg, var(--accent) var(--p, 0%), transparent var(--p, 0%));
             transition: background-image .3s ease; }
.bcard-frac { font-size: 10.5px; font-weight: 700; color: var(--dim); font-variant-numeric: tabular-nums; }
.bcard-subs { list-style: none; margin: 0; padding: 0 0 0 22px; display: flex; flex-direction: column; gap: 3px; }
.bcard-sub { display: flex; align-items: center; gap: 6px; font-size: 12px; cursor: default; }
.bcard-sub input { flex: none; accent-color: var(--accent); cursor: pointer; }
.bcard-subtitle { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.bcard-subinput { margin-left: 22px; width: calc(100% - 22px); padding: 6px 8px; font-size: 12px; }
.bcard-actions { display: flex; align-items: center; gap: 4px; padding-left: 16px; }
.bcard-spacer { flex: 1; }
.bcard-act { border: 0; background: transparent; color: var(--dim); font-size: 11.5px; font-weight: 600; cursor: pointer;
             padding: 3px 7px; border-radius: var(--radius-xs, 6px); transition: background .12s ease, color .12s ease, transform .25s cubic-bezier(.34,1.56,.64,1); }
.bcard-act:hover { background: var(--accent-soft); color: var(--accent); }
.bcard-act:active { transform: scale(.92); }
.bcard-move { opacity: 0; font-size: 10px; }
.bcard:hover .bcard-move, .bcard-move:focus-visible { opacity: 1; }
.bcard-act:focus-visible, .task-subbtn:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
@media (prefers-reduced-motion: reduce) {
  .board-col, .bcard, .taskghost { animation: none !important; }
  .bcard:hover, .bcard.lifted, .board-col.drop-on, .task-row.dragging { transform: none; }
}
@media (max-width: 860px) { .board { grid-template-columns: 1fr; height: auto; } .board-cards { max-height: none; } }

/* ── 모션(Framer Motion spring 근사) ──
   spring = cubic-bezier(.34,1.56,.64,1)(살짝 오버슈트), 진입은 opacity+y+scale.
   뷰가 바뀔 때 카드가 아래에서 튀어 올라오고, 작은 카드·행은 호버에 들린다. */
@keyframes view-in { from { opacity: 0; transform: translateY(8px) scale(.992); } to { opacity: 1; transform: none; } }
@keyframes pop-in { from { opacity: 0; transform: translateY(6px) scale(.97); } to { opacity: 1; transform: none; } }
.monthview, .weekview, .dayview, .agendaview { animation: view-in .42s cubic-bezier(.34,1.56,.64,1) both; }
.ymonth, .qmonth, .daycol, .insight-card { animation: pop-in .46s cubic-bezier(.34,1.56,.64,1) both;
  transition: transform .34s cubic-bezier(.34,1.56,.64,1), box-shadow .22s ease; }
.yearview .ymonth:nth-child(2), .quarterview .qmonth:nth-child(2), .daycol:nth-child(2), .insight-card:nth-child(2) { animation-delay: .03s; }
.yearview .ymonth:nth-child(3), .quarterview .qmonth:nth-child(3), .daycol:nth-child(3), .insight-card:nth-child(3) { animation-delay: .06s; }
.yearview .ymonth:nth-child(n+4) { animation-delay: .09s; }
.yearview .ymonth:nth-child(n+7) { animation-delay: .12s; }
.yearview .ymonth:nth-child(n+10) { animation-delay: .15s; }
.ymonth:hover, .qmonth:hover, .insight-card:hover { transform: translateY(-2px);
  box-shadow: var(--vol-card), 0 12px 24px -12px rgba(15,23,42,.28); }
/* 아젠다 행 — 차례로 올라오고(10행까지), 호버에 오른쪽 음영이 짙어진다. */
.arow { animation: pop-in .38s cubic-bezier(.34,1.56,.64,1) both; transition: background .12s ease, box-shadow .2s ease, transform .3s cubic-bezier(.34,1.56,.64,1); }
.agroup:nth-child(2) .arow { animation-delay: .03s; } .agroup:nth-child(3) .arow { animation-delay: .06s; }
.agroup:nth-child(n+4) .arow { animation-delay: .09s; }
.arow:hover { box-shadow: var(--vol); transform: translateX(2px); }
/* 월 칩·바·주 블록 — 누를 때 살짝 눌림(tactile). */
.chip:active, .mbar:active { transform: scale(.97); transition-duration: .1s; }
@media (prefers-reduced-motion: reduce) {
  .monthview, .weekview, .dayview, .agendaview, .ymonth, .qmonth, .daycol, .insight-card, .arow { animation: none !important; }
  .ymonth:hover, .qmonth:hover, .insight-card:hover, .arow:hover { transform: none; }
}
@media (prefers-reduced-motion: reduce) {
  .wblock, .chip, .mbar, .hovercard { transition: none !important; }
  .wblock:hover, .chip:hover, .mbar:hover { transform: none; }
  .hovercard { transform: none; }
  .settings, .help, .search-box, .detail, .editor, .drag-confirm, .bell-panel, .sb-quick-menu, .life-pop, .mcell.flash { animation: none !important; }
  .btn:hover, .design-card:hover, .acct-btn:hover { transform: none; }
}
"#;
