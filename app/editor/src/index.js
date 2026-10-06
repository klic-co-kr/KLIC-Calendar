import { EditorState, Compartment, StateEffect } from '@codemirror/state';
import { EditorView, ViewPlugin, Decoration, WidgetType, keymap, lineNumbers } from '@codemirror/view';
import { standardKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { search, searchKeymap } from '@codemirror/search';
import { syntaxTree } from '@codemirror/language';
import { markdown, markdownLanguage } from '@codemirror/lang-markdown';
import { previewSpecs, wikiLinkAt, urlAt, dateAt, footnoteJumpAt } from './preview.js';
import { wikiCompleteContext, tagCompleteContext, slashContext, slashItems, filterCandidates, applyCompletion, applyTemplate } from './complete.js';
import { toggleTaskChange, applyToolChanges, setAllChecksChange } from './tasks.js';
import { continueListChange, pasteLinkChange } from './lists.js';
import { koPhrases } from './search.js';
import { formatDateKo } from './dates.js';
import { centerScroll } from './typewriter.js';

class TaskWidget extends WidgetType {
  constructor(checked) { super(); this.checked = checked; }
  eq(o) { return o.checked === this.checked; }
  toDOM() {
    const el = document.createElement('input');
    el.type = 'checkbox';
    el.checked = this.checked;
    el.className = 'cm-md-task';
    el.setAttribute('aria-label', this.checked ? '완료됨' : '할 일');
    return el;
  }
  ignoreEvent() { return false; }
}

class ImageWidget extends WidgetType {
  // cycle: 클릭 폭 순환, resize(w): 드래그 확정 폭(0=자동). 둘 다 본문 `=W` 토큰을 고쳐 쓴다.
  constructor(src, alt, width, cycle, resize) { super(); this.src = src; this.alt = alt; this.width = width; this.cycle = cycle; this.resize = resize; }
  eq(o) { return o.src === this.src && o.alt === this.alt && o.width === this.width; }
  toDOM(view) {
    // 외부(http·https) 이미지는 여기서 네트워크를 타지 않는다 — 앱이 내려받아 첨부로 바꿔 줄 때까지 자리표시.
    // (링크는 원본이 사라지면 깨지고, 열 때마다 외부 서버에 요청이 나간다.)
    if (/^https?:\/\//.test(this.src)) {
      const ph = document.createElement('span');
      ph.className = 'cm-md-img-pending';
      ph.textContent = '⬇ 이미지를 첨부로 가져오는 중…';
      ph.title = this.src;
      // 입력 중인 주소를 끝까지 치는 동안 요청하지 않도록 잠깐 기다렸다가, 아직 화면에 있을 때만.
      setTimeout(() => {
        if (ph.isConnected) { try { view.dom.dispatchEvent(new CustomEvent('ne-import-image', { detail: this.src })); } catch (_) {} }
      }, 800);
      return ph;
    }
    const img = document.createElement('img');
    img.src = this.src; // isSafeImageSrc 통과분(첨부 경로)만 도달
    img.alt = this.alt;
    img.className = 'cm-md-img';
    img.loading = 'lazy';
    img.draggable = false;
    // 너비 표기 — =300이 있으면 그 폭으로(창이 좁으면 CSS max-width:100%가 줄인다, 높이는 auto).
    if (this.width > 0) { img.style.width = Math.min(this.width, 4096) + 'px'; img.style.maxHeight = 'none'; }
    // 로드·창 크기 변화 뒤 에디터 높이 재측정 — 이미지 높이가 바뀌어도 스크롤·커서가 어긋나지 않게.
    img.addEventListener('load', () => { try { view?.requestMeasure(); } catch (_) {} });
    img.addEventListener('error', () => { img.classList.add('cm-md-img-broken'); img.title = '이미지를 불러오지 못했습니다'; });
    if (this.cycle) {
      img.title = '클릭 — 크기 순환 · 오른쪽 가장자리 드래그 — 자유 크기';
      img.addEventListener('mousemove', e => {
        const r = img.getBoundingClientRect();
        img.style.cursor = (r.right - e.clientX) <= 12 ? 'ew-resize' : 'pointer';
      });
      img.addEventListener('mousedown', e => {
        e.preventDefault();
        const r0 = img.getBoundingClientRect();
        if (!this.resize || (r0.right - e.clientX) > 12) return; // 가장자리가 아니면 클릭 순환용
        e.stopPropagation();
        const startX = e.clientX, startW = r0.width;
        let w = startW, moved = false;
        const parentW = img.parentElement?.getBoundingClientRect().width || Infinity;
        const move = ev => {
          moved = true;
          w = Math.round(Math.max(40, Math.min(startW + (ev.clientX - startX), 4096, parentW || 4096)));
          img.style.width = w + 'px'; img.style.maxHeight = 'none';
        };
        const up = () => {
          document.removeEventListener('mousemove', move, true);
          document.removeEventListener('mouseup', up, true);
          img.dataset.justResized = moved ? '1' : '';
          if (moved) this.resize(w);
        };
        document.addEventListener('mousemove', move, true);
        document.addEventListener('mouseup', up, true);
      });
      img.addEventListener('click', e => {
        e.preventDefault(); e.stopPropagation();
        if (img.dataset.justResized) { img.dataset.justResized = ''; return; } // 드래그 직후 클릭 무시
        const r = img.getBoundingClientRect();
        if (this.resize && (r.right - e.clientX) <= 12) return;
        this.cycle();
      });
    }
    return img;
  }
  ignoreEvent() { return true; }
}

// 코드 블록 우상단 복사 버튼 — 원문(펜스 포함)을 클립보드로.
// 코드 블록 헤더 — 우측 상단에 언어 표기 + 복사. 검정 배경 위 흰 글자(2026-10-05).
class CodeHeadWidget extends WidgetType {
  constructor(lang, text) { super(); this.lang = lang; this.text = text; }
  eq(o) { return o.lang === this.lang && o.text === this.text; }
  toDOM() {
    const wrap = document.createElement('span');
    wrap.className = 'cm-md-codehead';
    if (this.lang) {
      const l = document.createElement('span');
      l.className = 'cm-md-codelang';
      l.textContent = this.lang;
      wrap.appendChild(l);
    }
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'cm-md-copy';
    b.textContent = '⧉';
    b.setAttribute('aria-label', '코드 복사');
    b.title = '복사';
    b.addEventListener('mousedown', e => e.preventDefault());
    b.addEventListener('click', e => {
      e.preventDefault();
      e.stopPropagation();
      copyText(this.text, b);
    });
    wrap.appendChild(b);
    return wrap;
  }
  ignoreEvent() { return false; }
}

class CopyWidget extends WidgetType {
  constructor(text) { super(); this.text = text; }
  eq(o) { return o.text === this.text; }
  toDOM() {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'cm-md-copy';
    b.textContent = '⧉';
    b.setAttribute('aria-label', '코드 복사');
    b.title = '복사';
    b.addEventListener('mousedown', e => e.preventDefault()); // 편집기 포커스 유지
    b.addEventListener('click', e => {
      e.preventDefault();
      e.stopPropagation();
      copyText(this.text, b);
    });
    return b;
  }
  ignoreEvent() { return false; }
}

function copyText(text, b) {
  const done = () => { b.classList.add('ok'); setTimeout(() => b.classList.remove('ok'), 900); };
  const fallback = () => {
    const ta = document.createElement('textarea');
    ta.value = text;
    ta.style.position = 'fixed';
    ta.style.opacity = '0';
    document.body.appendChild(ta);
    ta.select();
    try { document.execCommand('copy'); done(); } catch { }
    ta.remove();
  };
  if (navigator.clipboard?.writeText) navigator.clipboard.writeText(text).then(done, fallback);
  else fallback();
}

// [[링크]] 호버 프리뷰 — 마우스가 0.6초 멈춰야 찾고 보낸다(이동마다 문법 트리를 훑지 않게).
// 빈 제목은 치우기. 좌표는 마침표(cooldown 끝)의 것 — 멈춘 곳이 곧 링크 위다.
function scheduleHover(e, view, inst) {
  if (inst.hoverT) { clearTimeout(inst.hoverT); inst.hoverT = 0; }
  inst.hoverT = setTimeout(() => {
    inst.hoverT = 0;
    const pos = view.posAtCoords({ x: e.clientX, y: e.clientY });
    const wiki = pos == null ? null : wikiLinkAt(view.state, pos);
    if (!wiki) {
      if (inst.hoverShown !== null) { inst.hoverShown = null; inst.send({ type: 'hoverLink', title: '', x: 0, y: 0 }); }
      return;
    }
    if (inst.hoverShown === wiki) return;
    inst.hoverShown = wiki;
    inst.send({ type: 'hoverLink', title: wiki, x: e.clientX, y: e.clientY });
  }, 600);
}

function clearHover(inst) {
  if (inst.hoverT) { clearTimeout(inst.hoverT); inst.hoverT = 0; }
  if (inst.hoverShown !== null) { inst.hoverShown = null; inst.send({ type: 'hoverLink', title: '', x: 0, y: 0 }); }
}

// ── 완성 팝업(배치 4 §1) — [[ 입력 중 노트 제목 후보. 위/아래·Enter·Tab·Esc·클릭.
// 후보는 ready 때 내려온 inst.lists.titles(최근 500건, 최대 3초 늦음).
function popupClose(inst) {
  inst.popupState = null;
  if (inst.popup) { inst.popup.remove(); inst.popup = null; }
}

function popupRender(inst) {
  const ps = inst.popupState;
  if (!ps) return;
  let el = inst.popup;
  if (!el) {
    el = document.createElement('div');
    el.className = 'cm-complete';
    el.addEventListener('mousedown', e => e.preventDefault()); // 편집기 포커스 유지
    el.addEventListener('click', e => {
      const b = e.target.closest('[data-i]');
      if (b) popupPick(inst, Number(b.dataset.i));
    });
    inst.view.dom.appendChild(el);
    inst.popup = el;
  }
  el.textContent = '';
  ps.items.forEach((t, i) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.dataset.i = String(i);
    b.textContent = typeof t === 'string' ? t : t.label;
    if (i === ps.sel) b.className = 'on';
    el.appendChild(b);
  });
  const c = inst.view.coordsAtPos(ps.from);
  if (c) {
    el.style.left = c.left + 'px';
    // 창 아래쪽에서 하단이 넘치지 않게 — 팝업 추정 최대 높이 180px 만큼만 내려간다.
    el.style.top = Math.min(c.bottom, Math.max(8, window.innerHeight - 180)) + 'px';
  }
}

function popupRefresh(inst) {
  if (inst.composing) { popupClose(inst); return; }
  const v = inst.view;
  const r = v.state.selection.main;
  // 포커스 없는(숨은 탭·setDoc 직후) 편집기에 유령 팝업을 남기지 않는다.
  if (r.empty && v.hasFocus) {
    // 커서 앞 한 줄만 — 문서 전체 문자열을 매 키 입력마다 만들지 않게.
    const before = v.state.sliceDoc(v.state.doc.lineAt(r.head).from, r.head);
    const w = wikiCompleteContext(before, before.length);
    let ctx = w, kind = 'wiki';
    if (!ctx) { ctx = tagCompleteContext(before, before.length); kind = 'tag'; }
    if (!ctx) { ctx = slashContext(before, before.length); kind = 'slash'; }
    if (ctx) {
      const items = kind === 'wiki' ? filterCandidates(inst.lists.titles, ctx.query)
        : kind === 'tag' ? filterCandidates(inst.lists.tags, ctx.query)
        : slashItems(ctx.query);
      if (items.length) {
        const prev = inst.popupState;
        inst.popupState = {
          kind,
          from: ctx.from,
          items,
          sel: prev && prev.kind === kind && prev.from === ctx.from ? Math.min(prev.sel, items.length - 1) : 0,
        };
        popupRender(inst);
        return;
      }
    }
  }
  popupClose(inst);
}

function popupNudge(inst, d) {
  const ps = inst.popupState;
  if (!ps) return false;
  ps.sel = Math.max(0, Math.min(ps.items.length - 1, ps.sel + d));
  popupRender(inst);
  return true;
}

function popupPick(inst, i = inst.popupState?.sel) {
  const ps = inst.popupState;
  if (!ps || i == null || i < 0 || i >= ps.items.length) return;
  const item = ps.items[i];
  const ch = ps.kind === 'slash'
    ? applyTemplate(inst.view.state, ps.from, item.text, item.at)
    : applyCompletion(inst.view.state, ps.from, item, ps.kind === 'wiki' ? ']]' : '');
  popupClose(inst);
  inst.view.dispatch(ch);
  inst.view.focus();
}

// 타이프라이터(배치 4 §5) — 커서 줄을 보이는 영역 한가운데로. 커서가 안 보이면
// 건드리지 않는다(페이지 넘김·찾기 이동을 방해하지 않게).
function typewriterScroll(inst) {
  if (!inst.typewriter || inst.composing) return;
  const v = inst.view;
  const c = v.coordsAtPos(v.state.selection.main.head);
  const box = v.scrollDOM.getBoundingClientRect();
  if (!c || c.top < box.top || c.bottom > box.bottom) return;
  const lineH = Math.max(1, c.bottom - c.top);
  v.scrollDOM.scrollTop = centerScroll(c.top - box.top + v.scrollDOM.scrollTop, box.height, lineH);
}

// 가져오기에 실패한 외부 이미지 주소 — 세션 동안 재시도하지 않고 링크로 둔다.
const importFailed = new Set();
const refreshImages = StateEffect.define();

function build(view) {
  const decos = [];
  const doc = view.state.doc;
  // CodeMirror는 플러그인 제공 replace 장식이 줄바꿈을 건너는 것을 금지한다(RangeError).
  const oneLine = (f, t) => doc.lineAt(f).number === doc.lineAt(t).number;
  for (const s of previewSpecs(view.state, { ranges: view.visibleRanges })) {
    if (s.kind === 'line') decos.push(Decoration.line({ class: s.cls }).range(s.from));
    else if (s.from >= s.to) continue;
    else if (s.kind === 'hide') { if (oneLine(s.from, s.to)) decos.push(Decoration.replace({}).range(s.from, s.to)); }
    else if (s.kind === 'mark') decos.push(Decoration.mark({ class: s.cls }).range(s.from, s.to));
    else if (s.kind === 'task') { if (oneLine(s.from, s.to)) decos.push(Decoration.replace({ widget: new TaskWidget(s.checked) }).range(s.from, s.to)); }
    else if (s.kind === 'copy') decos.push(Decoration.widget({ widget: new CopyWidget(view.state.sliceDoc(s.from, s.to)), side: 1 }).range(s.to));
    else if (s.kind === 'codehead') decos.push(Decoration.widget({ widget: new CodeHeadWidget(s.lang, s.text), side: -1 }).range(s.from));
    else if (s.kind === 'image') {
      if (/^https?:\/\//.test(s.src) && importFailed.has(s.src)) decos.push(Decoration.mark({ class: 'cm-md-link' }).range(s.from, s.to)); // 가져오기 실패 — 링크 원문
      else if (oneLine(s.from, s.to)) {
        // 본문 `=W` 토큰 쓰기 — 첨부·https 모두. 맨 URL(bare)은 `![](url =W)`로 승격한다.
        const setWidth = w => {
          const raw = view.state.sliceDoc(s.from, s.to);
          let next;
          if (s.bare) {
            next = `![](${raw.trim()}${w > 0 ? ` =${w}` : ''})`;
          } else {
            const m = new RegExp('^(\\s*!\\[[^\\]\\n]*\\]\\(\\S+))(?:\\s+=\\d{1,4})?(\\)\\s*)$').exec(raw);
            if (!m) return;
            next = m[1] + (w > 0 ? ` =${w}` : '') + m[2];
          }
          view.dispatch({ changes: { from: s.from, to: s.to, insert: next } });
        };
        // 클릭 폭 순환 — 자동→400→640→860→자동.
        const cycle = () => {
          const widths = [0, 400, 640, 860];
          const cur = widths.indexOf(s.width);
          setWidth(widths[(cur + 1 + widths.length) % widths.length] ?? 0);
        };
        decos.push(Decoration.replace({ widget: new ImageWidget(s.src, s.alt, s.width, cycle, w => setWidth(Math.min(Math.max(w, 1), 4096))) }).range(s.from, s.to));
      }
      else decos.push(Decoration.mark({ class: 'cm-md-link' }).range(s.from, s.to)); // 여러 줄 이미지는 링크 원문
    }
    // [[위키링크]]·맨 URL·맨 날짜 — previewSpecs가 합쳐 준 명세(별도 순회 금지: 계산 두 번이 된다).
    else if (s.kind === 'wiki') decos.push(Decoration.mark({ class: 'cm-md-wikilink' }).range(s.from, s.to));
    else if (s.kind === 'url') decos.push(Decoration.mark({ class: 'cm-md-link' }).range(s.from, s.to));
    else if (s.kind === 'date') decos.push(Decoration.mark({ class: 'cm-md-date' }).range(s.from, s.to));
    else if (s.kind === 'footref' || s.kind === 'footdef') decos.push(Decoration.mark({ class: 'cm-md-footnote' }).range(s.from, s.to));
    else if (s.kind === 'highlight') decos.push(Decoration.mark({ class: 'cm-md-highlight' }).range(s.from, s.to));
    else if (s.kind === 'tok') decos.push(Decoration.mark({ class: `cm-tok-${s.cls}` }).range(s.from, s.to));
  }
  return Decoration.set(decos, true);
}

// mount가 뷰를 만드는 동안만 세팅 — 프리뷰 플러그인이 send 채널을 물려받는다(오류 보고용).
let activeSend = null;

const preview = ViewPlugin.fromClass(class {
  constructor(view) {
    this.send = activeSend;
    this.decorations = this.rebuild(view);
  }
  rebuild(view) {
    try {
      return build(view);
    } catch (e) {
      this.report(e);
      return Decoration.none;
    }
  }
  report(e) {
    try { if (this.send) this.send({ type: 'error', message: String(e && e.message || e) }); } catch { }
  }
  update(u) {
    try {
      if (u.view.composing) {
        // 조합 중엔 재계산하지 않고 위치만 옮긴다(조합 구간 DOM 재생성 금지 — 스펙 3.8b).
        this.decorations = this.decorations.map(u.changes);
        return;
      }
      if (u.docChanged || u.selectionSet || u.viewportChanged || syntaxTree(u.startState) !== syntaxTree(u.state) || u.transactions.some(t => t.effects.some(e => e.is(refreshImages)))) {
        this.decorations = this.rebuild(u.view);
      }
    } catch (e) {
      // 플러그인 update에서 예외가 새면 편집기 전체가 죽는다 — 장식을 비우고 오류를 알린다.
      this.report(e);
      this.decorations = Decoration.none;
    }
  }
}, { decorations: v => v.decorations });

const instances = new Map();

// compartment는 인스턴스마다 새로 — CM6는 같은 Compartment 인스턴스를 여러 상태가
// 못 쓴다(모듈 공유하면 두 번째 탭 마운트부터 reconfigure가 깨졌다 — 실측).

function mount(el, key, doc, send) {
  if (instances.has(key)) destroy(key);
  const comps = { readonly: new Compartment(), wrap: new Compartment(), gutter: new Compartment() };
  const inst = { view: null, send, composing: false, dirty: false, raf: 0, deferred: [], pendingDoc: null, hoverT: 0, hoverShown: null, popup: null, popupState: null, lists: { titles: [], tags: [] }, typewriter: false, readonly: false, comps };
  const emit = () => { inst.raf = 0; send({ type: 'change', doc: inst.view.state.doc.toString() }); };
  inst.importing = new Set();
  // 본문이 바뀌면 호버 카드는 옛 발췌 — 치운다.
  const emitChanged = () => { clearHover(inst); emit(); };
  const schedule = () => {
    if (inst.composing) { inst.dirty = true; return; }
    if (!inst.raf) inst.raf = requestAnimationFrame(emitChanged);
  };
  // 잠금 노트 — 앱이 보내는 insert·tool도 버린다(readonly 컴파트먼트가 조용히 폐기하기 전에).
  inst.readonly = false;
  const tool = t => view => { if (view.state.readOnly) return true; view.dispatch(applyToolChanges(view.state, t)); return true; };
  activeSend = send;
  try {
    inst.view = new EditorView({
    parent: el,
    state: EditorState.create({
      doc,
      extensions: [
        history(),
        // 워드랩(배치 5 §6) — ready 때 wordWrap 커맨드로 끄고 켠다. 기본 켬.
        comps.wrap.of(EditorView.lineWrapping),
        // 줄 번호(배치 5 §10) — 기본 끔, ready 때 lineNumbers 커맨드로.
        comps.gutter.of([]),
        // 노트 잠금(배치 4 §6) — ready 때 setReadonly로 채운다.
        comps.readonly.of(EditorState.readOnly.of(false)),
        markdown({ base: markdownLanguage, completeHTMLTags: false }),
        preview,
        search({ top: true }),
        EditorState.phrases.of(koPhrases),
        // ⌘⇧L(할 일 접두)이 searchKeymap의 selectSelectionMatches에 덮이지 않게 맨 앞에.
        keymap.of([
          // 완성 팝업이 열려 있으면 화살표·Enter·Tab·Esc를 가로챈다(닫혔으면 false — 기본 동작).
          { key: 'ArrowDown', run: () => popupNudge(inst, 1) },
          { key: 'ArrowUp', run: () => popupNudge(inst, -1) },
          { key: 'Enter', run: v => { if (v.composing || !inst.popupState) return false; popupPick(inst, inst.popupState.sel); return true; } },
          { key: 'Tab', run: v => { if (v.composing || !inst.popupState) return false; popupPick(inst, inst.popupState.sel); return true; } },
          { key: 'Escape', run: v => { if (inst.popupState) { popupClose(inst); return true; } if (v.composing) return false; send({ type: 'escape' }); return true; } },
          { key: 'Mod-Shift-l', run: tool({ kind: 'prefix', p: '- [ ] ' }) },
          // 날짜 삽입 — 커서(선택 자리)에 오늘을 쓴다. 잠금 노트에서는 무시.
          { key: 'Mod-Shift-d', run: v => { if (v.composing || v.state.readOnly) return false; v.dispatch(v.state.replaceSelection(formatDateKo(new Date()))); return true; } },
          ...searchKeymap,
          // 목록 이어쓰기 — null이면 기본 Enter(표준 키맵)로 넘긴다. 잠금 노트는 기본(readOnly가 막음).
          { key: 'Enter', run: v => { if (v.composing || v.state.readOnly) return false; const ch = continueListChange(v.state); if (!ch) return false; v.dispatch(ch); return true; } },
          { key: 'Mod-b', run: tool({ kind: 'wrap', a: '**', b: '**', ph: '굵게' }) },
          { key: 'Mod-i', run: tool({ kind: 'wrap', a: '*', b: '*', ph: '기울임' }) },
          { key: 'Mod-e', run: tool({ kind: 'wrap', a: '`', b: '`', ph: 'code' }) },
          ...historyKeymap, ...standardKeymap, indentWithTab,
        ]),
        EditorView.updateListener.of(u => {
          if (u.docChanged) schedule();
          // 완성 팝업 — 문서·선택이 바뀔 때마다 문맥을 다시 본다(조합 중엔 치운다).
          if (u.docChanged || u.selectionSet) { try { popupRefresh(inst); } catch { } }
          // 타이프라이터 — 커서(선택)가 움직일 때만.
          if (u.selectionSet) { try { typewriterScroll(inst); } catch { } }
        }),
        EditorView.domEventHandlers({
          // 파일 끌어 놓기는 Rust 래퍼(ondrop)가 첨부로 처리 — CodeMirror 기본 drop은 파일을
          // 텍스트로 읽어 삽입하므로(이미지 → 깨진 글자) 막는다. 전파는 막지 않는다(P5).
          drop(e) {
            if (e.dataTransfer && e.dataTransfer.files && e.dataTransfer.files.length) {
              e.preventDefault();
              return true;
            }
            return false;
          },
          mousemove(e, view) {
            if (inst.composing) return false;
            scheduleHover(e, view, inst);
            return false;
          },
          mouseleave() { clearHover(inst); return false; },
          compositionstart() { inst.composing = true; clearHover(inst); popupClose(inst); send({ type: 'compose', active: true }); return false; },
          compositionend() {
            inst.composing = false;
            send({ type: 'compose', active: false });
            const q = inst.deferred.splice(0);
            for (const f of q) f();
            if (inst.dirty) { inst.dirty = false; schedule(); }
            return false;
          },
          focus() { send({ type: 'focus', focused: true }); return false; },
          blur(e, view) {
            send({ type: 'focus', focused: false });
            popupClose(inst); // 유령 팝업 방지
            // 노트별 커서 기억 — 포커스를 잃을 때의 위치를 저장한다.
            send({ type: 'selection', pos: view.state.selection.main.head });
            if (inst.pendingDoc !== null) { setDoc(inst, inst.pendingDoc); inst.pendingDoc = null; }
            return false;
          },
          mousedown(e, view) {
            clearHover(inst);
            if (e.target instanceof HTMLElement && e.target.classList.contains('cm-md-task')) {
              // 잠금 노트 — 위젯 경로는 readOnly를 우회하므로 여기서 막는다.
              if (view.state.readOnly) { e.preventDefault(); return true; }
              const ch = toggleTaskChange(view.state, view.posAtDOM(e.target));
              if (ch) view.dispatch({ changes: ch });
              e.preventDefault();
              return true;
            }
            if (e.metaKey || e.ctrlKey) {
              const pos = view.posAtCoords({ x: e.clientX, y: e.clientY });
              if (pos == null) return false;
              // [[위키링크]] 먼저 — 문법 트리 노드가 아니다.
              const wiki = wikiLinkAt(view.state, pos);
              if (wiki) {
                send({ type: 'openLink', url: 'wiki:' + wiki });
                e.preventDefault();
                return true;
              }
              // 맨 날짜 — 그날 일일 노트로(줄 단위 정규식이라 싸다).
              const dt = dateAt(view.state, pos);
              if (dt) {
                send({ type: 'openLink', url: 'date:' + dt });
                e.preventDefault();
                return true;
              }
              // 각주 — 참조↔정의 건너뛰기(에디터 안에서 바로). 전체 문서를 훑으므로 뒤로.
              const jump = footnoteJumpAt(view.state, pos);
              if (jump) {
                view.dispatch({ selection: { anchor: jump.pos }, scrollIntoView: true });
                e.preventDefault();
                return true;
              }
              // 맨 URL — 트리 노드가 아니므로 여기서 연다.
              const bare = urlAt(view.state, pos);
              if (bare) {
                send({ type: 'openLink', url: bare });
                e.preventDefault();
                return true;
              }
              let n = syntaxTree(view.state).resolveInner(pos, 1);
              while (n && n.name !== 'Link' && n.name !== 'Image') n = n.parent;
              const url = n?.getChild('URL');
              if (!url) return false;
              send({ type: 'openLink', url: view.state.sliceDoc(url.from, url.to) });
              e.preventDefault();
              return true;
            }
            return false;
          },
          paste(e, view) {
            // 잠금 노트 — 이미지 전송·URL 링크화 전부 무시(텍스트는 readOnly가 막는다).
            if (view.state.readOnly) return false;
            const dt = e.clipboardData;
            const files = [...(dt?.files || [])].filter(f => f.type.startsWith('image/'));
            if (files.length) {
              e.preventDefault();
              for (const f of files) {
                const r = new FileReader();
                r.onload = () => send({ type: 'pasteImage', mime: f.type, data: String(r.result) });
                r.readAsDataURL(f);
              }
              return true;
            }
            // 선택 위에 URL 붙이면 마크다운 링크로 감싼다(아니면 기본 붙여넣기).
            if (!view.state.selection.main.empty) {
              const ch = pasteLinkChange(view.state, dt?.getData('text/plain') || '');
              if (ch) { view.dispatch(ch); e.preventDefault(); return true; }
            }
            return false;
          },
        }),
      ],
    }),
    });
  } catch (e) {
    send({ type: 'error', message: String(e && e.message || e) });
    throw e; // 인스턴스를 등록하지 않는다 — 이 키의 command는 no-op으로 무해하다.
  } finally {
    activeSend = null;
  }
  // 스크롤하면 카드는 치우고, 팝업은 앵커를 다시 붙인다(타이프라이터·scrollIntoView의
  // 프로그래매틱 스크롤에도 팝업이 살아 있어야 한다).
  inst.view.scrollDOM.addEventListener('scroll', () => { clearHover(inst); if (inst.popupState) popupRender(inst); });
  // 외부 이미지 위젯이 보낸 가져오기 요청 — 잠금 노트는 본문을 못 고치니 요청하지 않고, 같은 주소는 한 번만.
  inst.view.dom.addEventListener('ne-import-image', e => {
    const url = String(e.detail ?? '');
    if (!url || inst.readonly || inst.importing.has(url) || importFailed.has(url)) return;
    inst.importing.add(url);
    send({ type: 'importImage', url });
  });
  // 컨테이너 크기 변화(창·AI 패널 도킹) → CM 재측정. 파괴 시 해제.
  inst.ro = new ResizeObserver(() => { try { inst.view.requestMeasure(); } catch (_) {} });
  inst.ro.observe(el);
  instances.set(key, inst);
  send({ type: 'ready' });
}

function setDoc(inst, doc) {
  const v = inst.view;
  if (v.state.doc.toString() === doc) return;
  v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: doc } });
}

function runOrDefer(inst, f) { if (inst.composing) inst.deferred.push(f); else f(); }

function command(key, cmd) {
  const inst = instances.get(key);
  if (!inst || !cmd || typeof cmd.type !== 'string') return;
  const v = inst.view;
  switch (cmd.type) {
    case 'setDoc':
      // 포커스·조합 중인 편집기의 문서는 덮지 않는다(스펙 3.8a) — blur 후 적용.
      if (v.hasFocus || inst.composing) inst.pendingDoc = String(cmd.doc ?? '');
      else setDoc(inst, String(cmd.doc ?? ''));
      break;
    case 'insert':
      if (inst.readonly) break; // 잠금 노트 — 앱 발신 삽입도 버린다
      runOrDefer(inst, () => {
        const r = v.state.selection.main;
        const pre = r.from > 0 && v.state.sliceDoc(r.from - 1, r.from) !== '\n' ? '\n' : '';
        v.dispatch({ changes: { from: r.from, to: r.to, insert: pre + String(cmd.text ?? '') + '\n' } });
        v.focus();
      });
      break;
    case 'tool':
      if (inst.readonly) break;
      runOrDefer(inst, () => { v.dispatch(applyToolChanges(v.state, cmd.tool || {})); v.focus(); });
      break;
    case 'setCursor':
      runOrDefer(inst, () => {
        const len = v.state.doc.length;
        const pos = Math.max(0, Math.min(Number(cmd.pos ?? 0), len));
        v.dispatch({ selection: { anchor: pos }, scrollIntoView: true });
      });
      break;
    case 'setLists':
      // [[ 제목·# 태그 자동완성 후보(배치 4 §1·2) — 문자열만 남긴다.
      inst.lists = {
        titles: Array.isArray(cmd.titles) ? cmd.titles.filter(t => typeof t === 'string' && t) : [],
        tags: Array.isArray(cmd.tags) ? cmd.tags.filter(t => typeof t === 'string' && t) : [],
      };
      break;
    case 'typewriter':
      inst.typewriter = !!cmd.on;
      runOrDefer(inst, () => typewriterScroll(inst));
      break;
    case 'setReadonly':
      // 노트 잠금(배치 4 §6) — 편집 차단. 커서·선택·찾기는 그대로 둔다.
      inst.readonly = !!cmd.on;
      // Compartment.effect는 reconfigure — of()는 초기 확장용 인스턴스라 effects에 넣으면 크래시(실측).
      v.dispatch({ effects: inst.comps.readonly.reconfigure(EditorState.readOnly.of(inst.readonly)) });
      break;
    case 'wordWrap':
      // 워드랩(배치 5 §6) — 긴 줄 접기를 끄고 켠다.
      v.dispatch({ effects: inst.comps.wrap.reconfigure(cmd.on ? EditorView.lineWrapping : []) });
      break;
    case 'lineNumbers':
      // 줄 번호(배치 5 §10).
      v.dispatch({ effects: inst.comps.gutter.reconfigure(cmd.on ? lineNumbers() : []) });
      break;
    case 'imageImported':
      // 외부 이미지 → 첨부 경로로 치환. 지금 이미지로 보이는 구간(코드 안·일반 링크 제외)만 바꾼다.
      runOrDefer(inst, () => {
        const url = String(cmd.url ?? ''), path = String(cmd.path ?? '');
        inst.importing.delete(url);
        if (!url || !path.startsWith('/attachments/') || path.includes('..')) return;
        const changes = [];
        for (const s of previewSpecs(v.state)) {
          if (s.kind !== 'image' || s.src !== url) continue;
          if (s.bare) { changes.push({ from: s.from, to: s.to, insert: `![](${path})` }); continue; }
          const raw = v.state.sliceDoc(s.from, s.to);
          const i = raw.indexOf('](');
          const j = i < 0 ? -1 : raw.indexOf(url, i);
          if (j < 0) continue;
          changes.push({ from: s.from, to: s.to, insert: raw.slice(0, j) + path + raw.slice(j + url.length) });
        }
        if (changes.length) v.dispatch({ changes });
      });
      break;
    case 'imageImportFailed': {
      const url = String(cmd.url ?? '');
      inst.importing.delete(url);
      importFailed.add(url);
      v.dispatch({ effects: refreshImages.of(null) });
      break;
    }
    case 'checkAll':
      // 체크박스 일괄(배치 5 §7) — 미완료가 하나라도 있으면 전부 완료, 아니면 전부 해제.
      if (inst.readonly) break;
      runOrDefer(inst, () => {
        const s = v.state;
        // 코드 블록 줄 — 예시 체크박스는 일괄에서 뺀다(위젯 토글 경로와 같은 규칙).
        const skip = new Set();
        syntaxTree(s).iterate({
          from: 0,
          to: s.doc.length,
          enter(r) {
            if (r.name === 'FencedCode' || r.name === 'CodeBlock') {
              for (let ln = s.doc.lineAt(r.from).number; ln <= s.doc.lineAt(r.to).number; ln++) skip.add(ln);
              return false;
            }
          },
        });
        let unchecked = false;
        for (let i = 1; i <= s.doc.lines && !unchecked; i++) {
          if (skip.has(i)) continue;
          if (s.doc.line(i).text.trimStart().startsWith('- [ ] ')) unchecked = true;
        }
        const ch = setAllChecksChange(s, unchecked, skip);
        if (ch) v.dispatch(ch);
        v.focus();
      });
      break;
    case 'focus': v.focus(); break;
    case 'destroy': destroy(key); break;
  }
}

function destroy(key) {
  const inst = instances.get(key);
  if (!inst) return;
  if (inst.raf) cancelAnimationFrame(inst.raf);
  if (inst.hoverT) clearTimeout(inst.hoverT);
  popupClose(inst);
  // 마지막 커서도 저장 — blur가 노는 닫힘(탭 닫기·앱 종료)에서도 기억한다.
  try { inst.send({ type: 'selection', pos: inst.view.state.selection.main.head }); } catch { }
  if (inst.ro) inst.ro.disconnect();
  inst.view.destroy();
  instances.delete(key);
}

window.NoteEditor = { version: '1', mount, command, destroy };
