// 라이브 프리뷰 명세 — 구문 트리 → {kind, from, to, ...}. DOM 없이 테스트 가능.
import { syntaxTree, ensureSyntaxTree } from '@codemirror/language';
import { detectLang, codeTokens } from './highlight.js';

export const SAFE_IMG_PREFIX = '/attachments/';
export function isSafeImageSrc(src) {
  return typeof src === 'string' && src.startsWith(SAFE_IMG_PREFIX) && !src.includes('..');
}

/// 외부 이미지 — http(s)만(data·javascript 제외). 앱이 첨부로 내려받아 치환한다.
export function isRemoteImageSrc(src) {
  return typeof src === 'string' && /^https?:\/\/[^\s<>"'`]+$/.test(src) && src.length <= 2048;
}
const IMG_EXT = /\.(?:png|jpe?g|gif|webp|avif|bmp|svg)(?:[?#][^\s]*)?$/i;

export function activeLines(state) {
  const set = new Set();
  for (const r of state.selection.ranges) {
    const a = state.doc.lineAt(r.from).number, b = state.doc.lineAt(r.to).number;
    for (let n = a; n <= b; n++) set.add(n);
  }
  return set;
}

const MARK_CLS = { StrongEmphasis: 'cm-md-strong', Emphasis: 'cm-md-em', Strikethrough: 'cm-md-strike', InlineCode: 'cm-md-code' };
const INLINE_MARKS = { EmphasisMark: ['StrongEmphasis', 'Emphasis'], StrikethroughMark: ['Strikethrough'], CodeMark: ['InlineCode'] };
const LINE_BLOCKS = { Blockquote: 'cm-md-quote', FencedCode: 'cm-md-codeblock', CodeBlock: 'cm-md-codeblock', Table: 'cm-md-mono', HTMLBlock: 'cm-md-mono' };
// 콜아웃 — `> [!종류]`로 시작하는 인용(배치 3 §9). Obsidian·GitHub 알림과 같은 다섯 종류.
const CALLOUT = /^\s*>?\s*\[!(note|tip|warning|important|caution)\][-+]?(\s|$)/;

/// 위치가 콜아웃 인용의 시작이면 정규식 결과(종류는 1번 그룹) — 아니면 null.
function calloutKindAt(state, from) {
  const line = state.doc.lineAt(from);
  return CALLOUT.exec(state.sliceDoc(line.from, line.to));
}

// opts.ranges: [{from,to}] — 뷰에서는 view.visibleRanges만 순회(큰 문서 성능, P8). 기본은 문서 전체.
export function previewSpecs(state, opts = {}) {
  const ranges = opts.ranges ?? [{ from: 0, to: state.doc.length }];
  // syntaxTree(state)는 백그라운드 파싱 미완이면 부분 트리 — 가시 영역 끝까지 최대 20ms 보강(Q6).
  const upto = ranges.reduce((m, r) => Math.max(m, r.to), 0);
  const tree = opts.tree ?? ensureSyntaxTree(state, upto, 20) ?? syntaxTree(state);
  const active = opts.active ?? activeLines(state);
  const out = [];
  const doc = state.doc;
  const touches = (from, to) => {
    const a = doc.lineAt(from).number, b = doc.lineAt(to).number;
    for (let n = a; n <= b; n++) if (active.has(n)) return true;
    return false;
  };
  const linesOf = (from, to, cls) => {
    for (let n = doc.lineAt(from).number; n <= doc.lineAt(to).number; n++) out.push({ kind: 'line', from: doc.line(n).from, cls });
  };
  for (const range of ranges) tree.iterate({
    from: range.from,
    to: range.to,
    enter(ref) {
      const name = ref.name, from = ref.from, to = ref.to;
      const parent = ref.node.parent?.name;
      const m = /^ATXHeading([1-6])$/.exec(name);
      if (m) {
        out.push({ kind: 'line', from: doc.lineAt(from).from, cls: `cm-md-h${Math.min(Number(m[1]), 4)}` });
        return;
      }
      if (LINE_BLOCKS[name]) {
        // 콜아웃 인용 — 인용 스타일 대신 종류 색 줄, 첫 줄은 제목, 기호는 숨김.
        if (name === 'Blockquote') {
          const co = calloutKindAt(state, from);
          if (co) {
            const kind = co[1];
            const a = doc.lineAt(from).number, b = doc.lineAt(to).number;
            for (let n = a; n <= b; n++) {
              const first = n === a ? ' cm-md-callout-title' : '';
              out.push({ kind: 'line', from: doc.line(n).from, cls: `cm-md-callout cm-md-callout-${kind}${first}` });
            }
            // 기호 위치는 정규식이 잡은 그곳 — 제목 텍스트 속 다른 [!종류]를 숨기지 않게.
            const l1 = doc.lineAt(from);
            const at = co.index + co[0].indexOf('[!');
            out.push({ kind: 'hide', from: l1.from + at, to: l1.from + at + kind.length + 3 });
            return false; // 내부 서식 없음(원문) — 인용과 같다.
          }
        }
        linesOf(from, to, LINE_BLOCKS[name]);
        // 코드 블록(펜스·들여쓰기)은 커서 밖일 때 복사 — 펜스는 헤더(언어+복사)로,
        // 들여쓰기는 종말 복사 버튼으로. 원문 그대로 복사한다.
        if ((name === 'FencedCode' || name === 'CodeBlock') && !touches(from, to)) {
          if (name === 'FencedCode') {
            const info = ref.node.getChild('CodeInfo');
            const fenceLang = info ? state.sliceDoc(info.from, info.to).trim() : '';
            out.push({ kind: 'codehead', from: doc.lineAt(from).to, lang: fenceLang, text: state.sliceDoc(from, to) });
          } else {
            out.push({ kind: 'copy', from, to });
          }
        }
        // 펜스 마크(```·언어 표기)는 줄째로 숨기고, 커서가 밖이면 본문에 구문 강조를 얹는다.
        if (name === 'FencedCode' && !touches(from, to)) {
          out.push({ kind: 'hide', from, to: doc.lineAt(from).to });
          const first = doc.lineAt(from).number;
          const last = doc.lineAt(to - 1);
          // 닫는 펜스 — 들여쓰기(3칸까지)를 벗겨 ```·~~~를 본다(CommonMark 허용, 적대검토).
          const lastText = state.sliceDoc(last.from, last.to).replace(/^ {1,3}/, '');
          const closed = last.number > first && (lastText.startsWith('```') || lastText.startsWith('~~~'));
          if (closed) {
            out.push({ kind: 'hide', from: last.from, to: last.to });
          }
          // 구문 강조(배치 5 §1) — 펜스 안 본문만, 아는 언어만. 미닫힌 펜스는 가시 범위까지만
          // 토큰화 — 편집마다 남은 문서 전체를 다시 읽지 않게(적대검토).
          const info = ref.node.getChild('CodeInfo');
          const lang = detectLang(info ? state.sliceDoc(info.from, info.to) : '');
          if (lang) {
            const bodyFrom = doc.lineAt(from).to;
            const bodyTo = closed ? last.from : Math.min(to, upto);
            const body = state.sliceDoc(bodyFrom, bodyTo);
            for (const [tf, tt, cls] of codeTokens(body, lang)) {
              out.push({ kind: 'tok', from: bodyFrom + tf, to: bodyFrom + tt, cls });
            }
          }
        }
        if (name !== 'Blockquote') return false; // 내부 서식 미적용(원문)
        return;
      }
      if (name === 'HorizontalRule') {
        if (!touches(from, to)) out.push({ kind: 'line', from: doc.lineAt(from).from, cls: 'cm-md-hr' });
        return;
      }
      if (name === 'Image') {
        const url = ref.node.getChild('URL');
        const src = url ? state.sliceDoc(url.from, url.to) : '';
        if (isSafeImageSrc(src) || isRemoteImageSrc(src)) {
          // 이미지는 커서가 이미지 **안**에 있을 때만 원문 — 줄 단위 게이트는 붙여넣기
          // 직후(커서가 줄 끝)에도 링크 텍스트로 보여 잘못된 느낌을 줬다(실사용 피드백).
          const inside = state.selection.ranges.some(r => r.from < to && r.to > from);
          if (!inside) {
            const raw = state.sliceDoc(from, to);
            // 너비 표기(배치 5 §9) — `![…](src =300)` 끝의 =숫자.
            const wm = /\s=(\d{1,4})\s*\)\s*$/.exec(raw);
            const width = wm ? Number(wm[1]) : 0;
            const alt = raw.replace(/^!\[/, '').replace(/\]\(.*$/s, '');
            out.push({ kind: 'image', from, to, src, alt, width });
            return false;
          }
          return false; // 커서가 이미지 안 — 원문 유지(장식 없음)
        }
        out.push({ kind: 'mark', from, to, cls: 'cm-md-link' });
        return;
      }
            if (touches(from, to)) {
        // 커서 줄: 숨김·위젯 없이 원문. 서식 마크는 유지.
        if (MARK_CLS[name]) out.push({ kind: 'mark', from, to, cls: MARK_CLS[name] });
        return;
      }
      if (name === 'HeaderMark') {
        const end = state.sliceDoc(to, to + 1) === ' ' ? to + 1 : to;
        out.push({ kind: 'hide', from, to: end });
        return;
      }
      if (name === 'QuoteMark') {
        const end = state.sliceDoc(to, to + 1) === ' ' ? to + 1 : to;
        out.push({ kind: 'hide', from, to: end });
        return;
      }
      if (MARK_CLS[name]) {
        out.push({ kind: 'mark', from, to, cls: MARK_CLS[name] });
        return;
      }
      if (INLINE_MARKS[name] && INLINE_MARKS[name].includes(parent)) {
        out.push({ kind: 'hide', from, to });
        return;
      }

      if (name === 'Link') {
        out.push({ kind: 'mark', from, to, cls: 'cm-md-link' });
        return;
      }
      if ((name === 'LinkMark' || name === 'URL' || name === 'LinkTitle') && (parent === 'Link' || parent === 'Image')) {
        out.push({ kind: 'hide', from, to });
        return;
      }
      if (name === 'TaskMarker') {
        out.push({ kind: 'task', from, to, checked: /x/i.test(state.sliceDoc(from, to)) });
        return;
      }
      if (name === 'ListMark' && ref.node.nextSibling?.name === 'Task') {
        const end = state.sliceDoc(to, to + 1) === ' ' ? to + 1 : to;
        out.push({ kind: 'hide', from, to: end });
      }
    },
  });
  // 위키링크는 문법 트리 밖 — 정규식 명세를 합친다(공백뿐인 제목 제외).
  // 제외 구간은 여기서 한 번만 구해 내려보낸다 — 명세마다 전체 트리를 다시 훑지 않게(검토 반영).
  // 위키·URL·날짜는 Link·Image도 제외, 각주·하이라이트는 코드만(`[^1]`도 Link로 파싱되므로).
  const ex = excludedRanges(state, { ranges, tree });
  const exCode = excludedRanges(state, { ranges, tree }, ['FencedCode', 'CodeBlock', 'InlineCode']);
  // 이미 구해 둔 트리를 내린다 — 명세마다 ensureSyntaxTree(20ms)를 다시 쓰지 않게.
  for (const w of wikiSpecs(state, { ranges, tree, ex })) {
    const inner = state.sliceDoc(w.from + 2, w.to - 2);
    if (inner.trim()) out.push(w);
  }
  // 맨 URL — 문법 트리로 걸러진 것만 링크 보기로.
  out.push(...urlSpecs(state, { ranges, tree, ex }));
  // 맨 날짜 — 일일 노트로 가는 링크 보기.
  out.push(...dateSpecs(state, { ranges, tree, ex }));
  // 각주 참조·정의 — ⌘클릭으로 서로를 건너뛴다.
  out.push(...footnoteSpecs(state, { ranges, tree, ex: exCode }));
  // 하이라이트 ==텍스트== — Obsidian식 강조 보기.
  out.push(...highlightSpecs(state, { ranges, tree, ex: exCode }));
  // 너비 표기 이미지(배치 5 §9) — ![…](src =300)는 CommonMark 문법 밖(트리가 못 읽음).
  out.push(...wideImageSpecs(state, { ranges, tree, ex, active }));
  // CodeMirror는 줄바꿈을 건너는 replace(위젯·숨김)를 플러그인에서 금지한다 — 여러 줄 이미지는
  // 링크 마크로, 여러 줄 hide·task는 명세 없이 원문 유지. 지점맘이 아니라 출구에서 한 번 걷는다.
  const oneLine = (f, t) => doc.lineAt(f).number === doc.lineAt(t).number;
  // CJK 강조 정본 규칙: 정본이 강조로 보지 않는 패턴(문장부호 인접)은 서식·숨김을 걷는다.
  return out
    .map(s => (s.kind === 'image' && !oneLine(s.from, s.to)) ? { kind: 'mark', from: s.from, to: s.to, cls: 'cm-md-link' } : s)
    .filter(s => !((s.kind === 'hide' || s.kind === 'task') && !oneLine(s.from, s.to)))
    .filter(s => !(s.kind === 'mark' && s.cls === 'cm-md-strong' && cjkPunctAdjacent(state, s)))
    .filter(s => !(s.kind === 'hide' && insideRejectedStrong(state, s, out)));
}

const CJK_PUNCT = /[　-〿＀-￯「」『』（）。、・！？]/u;
function cjkPunctAdjacent(state, s) {
  const inner = state.sliceDoc(s.from + 2, s.to - 2);
  const before = state.sliceDoc(s.from - 1, s.from), after = state.sliceDoc(s.to, s.to + 1);
  const wordy = c => c !== '' && !/\s/u.test(c);
  // 닫는 ** 앞이 문장부호이고 뒤가 글자(또는 여는 ** 뒤가 문장부호이고 앞이 글자)면 CommonMark 비강조.
  return (CJK_PUNCT.test(inner.slice(-1)) && wordy(after)) || (CJK_PUNCT.test(inner.slice(0, 1)) && wordy(before));
}
function insideRejectedStrong(state, h, all) {
  return all.some(s => s.kind === 'mark' && s.cls === 'cm-md-strong' && h.from >= s.from && h.to <= s.to && cjkPunctAdjacent(state, s));
}

// ── 위키링크 [[제목]] — 문법 트리 밖의 텍스트 링크라 정규식으로 찾는다. ──
const WIKI = /\[\[([^\[\]\n]+)\]\]/g;

/// 지정 노트가 차지하는 구간 — 위키·URL은 코드+Link·Image, 각주는 코드만
/// (`[^1]`도 참조형 Link로 파싱되므로 Link 제외를 걸면 각주가 통째로 빠진다).
/// opts.ex가 주어지면 그 결과를 그대로 쓴다(previewSpecs가 한 번만 계산하게).
function excludedRanges(state, opts = {}, names = ['FencedCode', 'CodeBlock', 'InlineCode', 'Link', 'Image']) {
  if (opts.ex) return opts.ex;
  const tree = opts.tree ?? ensureSyntaxTree(state, state.doc.length, 20) ?? syntaxTree(state);
  const ranges = opts.ranges ?? [{ from: 0, to: state.doc.length }];
  const out = [];
  for (const range of ranges) {
    tree.iterate({
      from: range.from,
      to: range.to,
      enter(ref) {
        if (names.includes(ref.name)) {
          out.push([ref.from, ref.to]);
        }
      },
    });
  }
  return out;
}

const inRanges = (f, t, rs) => rs.some(([rf, rt]) => f >= rf && t <= rt);

export function wikiSpecs(state, opts = {}) {
  const ranges = opts.ranges ?? [{ from: 0, to: state.doc.length }];
  const ex = excludedRanges(state, opts);
  const out = [];
  for (const range of ranges) {
    const a = state.doc.lineAt(range.from).number, b = state.doc.lineAt(range.to).number;
    for (let n = a; n <= b; n++) {
      const line = state.doc.line(n);
      const text = state.sliceDoc(line.from, line.to);
      WIKI.lastIndex = 0;
      let m;
      while ((m = WIKI.exec(text))) {
        const from = line.from + m.index, to = from + m[0].length;
        if (inRanges(from, to, ex)) continue;
        out.push({ kind: 'wiki', from, to });
      }
    }
  }
  return out;
}

/// 위치가 위키링크 위면 제목(공백 정리) — 아니면 null.
export function wikiLinkAt(state, pos) {
  const line = state.doc.lineAt(pos);
  const off = pos - line.from;
  const text = state.sliceDoc(line.from, line.to);
  const ex = excludedRanges(state);
  WIKI.lastIndex = 0;
  let m;
  while ((m = WIKI.exec(text))) {
    if (off >= m.index && off < m.index + m[0].length && !inRanges(line.from + m.index, line.from + m.index + m[0].length, ex)) {
      return m[1].trim();
    }
  }
  return null;
}

// ── 맨 URL 자동 링크 — CommonMark는 <URL>·[t](url)만 링크로 치니 나머지를 보기 전용으로 치장한다. ──
// 괄호는 균형이 맞을 때만 주소에 남긴다(GFM 방식 — 위키백과 괄호 문서명 보존).
const BARE_URL = /https?:\/\/(?:\([^\s()]*\)|[^\s<>()\[\]])+/g;
const URL_TRAIL = /[.,;:!?'"\]}。、»"'）」』]+$/;

/// 끝의 혼자 닫힌 괄호와 문장부호를 벗긴다.
function trimUrlTail(raw) {
  let url = raw;
  while (url.endsWith(')')) {
    const open = (url.match(/\(/g) || []).length;
    const close = (url.match(/\)/g) || []).length;
    if (close <= open) break;
    url = url.slice(0, -1);
  }
  return url.replace(URL_TRAIL, '');
}

/// 맨 URL 명세 — 마크다운 Link·Image 구간과 코드는 제외.
export function urlSpecs(state, opts = {}) {
  const ranges = opts.ranges ?? [{ from: 0, to: state.doc.length }];
  const ex = excludedRanges(state, opts);
  const out = [];
  for (const range of ranges) {
    const a = state.doc.lineAt(range.from).number, b = state.doc.lineAt(range.to).number;
    for (let n = a; n <= b; n++) {
      const line = state.doc.line(n);
      const text = state.sliceDoc(line.from, line.to);
      BARE_URL.lastIndex = 0;
      let m;
      while ((m = BARE_URL.exec(text))) {
        const url = trimUrlTail(m[0]);
        if (!url) continue;
        const from = line.from + m.index, to = from + url.length;
        if (inRanges(from, to, ex)) continue;
        // `![..](https://… =300)` — 너비 표기 이미지(wideImageSpecs 몫)의 주소 부분은 건너뛴다.
        if (text[m.index - 1] === '(' && /^\s+=\d{1,4}\)/.test(text.slice(m.index + url.length))) continue;
        // 이미지 주소(확장자로 판정)는 링크 대신 이미지로 — 커서가 안에 있으면 원문.
        if (isRemoteImageSrc(url) && IMG_EXT.test(url)) {
          const inside = state.selection.ranges.some(r => r.from < to && r.to > from);
          if (!inside) { out.push({ kind: 'image', from, to, src: url, alt: '', width: 0, bare: true }); continue; }
        }
        out.push({ kind: 'url', from, to, url });
      }
    }
  }
  return out;
}

/// 위치가 맨 URL 위면 주소 — 아니면 null.
export function urlAt(state, pos) {
  for (const u of urlSpecs(state, { ranges: [{ from: pos, to: pos }] })) {
    if (pos >= u.from && pos < u.to) return u.url ?? u.src;
  }
  return null;
}

// ── 본문 날짜 링크 — `YYYY-MM-DD`·`YYYY.MM.DD`만 보기 전용 장식·⌘클릭으로 그날 일일 노트. ──
// 두 자리 월·일만(짧은 2026-1-1은 안 건드린다) 검사하되, 이어 붙은 숫자 경계는 날짜에서 뺀다.
const BARE_DATE = /\d{4}[-.]\d{2}[-.]\d{2}/g;

/// `2026-10-03`·`2026.10.12` → ISO. 달력에 없는 날(2026-02-30)은 null.
export function isoDate(raw) {
  const m = /^(\d{4})[-.](\d{2})[-.](\d{2})$/.exec(raw);
  if (!m) return null;
  const y = Number(m[1]), mo = Number(m[2]), d = Number(m[3]);
  const dt = new Date(Date.UTC(y, mo - 1, d));
  if (dt.getUTCFullYear() !== y || dt.getUTCMonth() !== mo - 1 || dt.getUTCDate() !== d) return null;
  return `${m[1]}-${m[2]}-${m[3]}`;
}

function digitTouch(text, from, to) {
  return (from > 0 && /\d/.test(text[from - 1])) || (to < text.length && /\d/.test(text[to]));
}

/// 맨 날짜 명세 — 코드·마크다운 Link·Image 구간은 제외.
export function dateSpecs(state, opts = {}) {
  const ranges = opts.ranges ?? [{ from: 0, to: state.doc.length }];
  const ex = excludedRanges(state, opts);
  const out = [];
  for (const range of ranges) {
    const a = state.doc.lineAt(range.from).number, b = state.doc.lineAt(range.to).number;
    for (let n = a; n <= b; n++) {
      const line = state.doc.line(n);
      const text = state.sliceDoc(line.from, line.to);
      BARE_DATE.lastIndex = 0;
      let m;
      while ((m = BARE_DATE.exec(text))) {
        const iso = isoDate(m[0]);
        if (!iso) continue;
        const from = line.from + m.index, to = from + m[0].length;
        if (digitTouch(text, m.index, m.index + m[0].length) || inRanges(from, to, ex)) continue;
        out.push({ kind: 'date', from, to, iso });
      }
    }
  }
  return out;
}

/// 위치가 맨 날짜 위면 ISO — 아니면 null.
export function dateAt(state, pos) {
  for (const d of dateSpecs(state, { ranges: [{ from: pos, to: pos }] })) {
    if (pos >= d.from && pos < d.to) return d.iso;
  }
  return null;
}

// ── 각주 [^라벨] — 참조·정의를 보기 전용으로 치장하고 ⌘클릭으로 서로를 건너뛴다. ──
// 라벨에 공백은 없다(레이블 뒤에 곧장 ]가 와야 한다는 뜻). 정의는 줄에서 `[^라벨]:`로 시작.
const FOOTNOTE = /\[\^([^\]\s]+)\]/g;

/// 각주 명세 — 코드·마크다운 Link·Image 구간은 제외. kind는 참조(footref)·정의(footdef).
export function footnoteSpecs(state, opts = {}) {
  const ranges = opts.ranges ?? [{ from: 0, to: state.doc.length }];
  const ex = excludedRanges(state, opts, ['FencedCode', 'CodeBlock', 'InlineCode']);
  const out = [];
  for (const range of ranges) {
    const a = state.doc.lineAt(range.from).number, b = state.doc.lineAt(range.to).number;
    for (let n = a; n <= b; n++) {
      const line = state.doc.line(n);
      const text = state.sliceDoc(line.from, line.to);
      FOOTNOTE.lastIndex = 0;
      let m;
      while ((m = FOOTNOTE.exec(text))) {
        const from = line.from + m.index, to = from + m[0].length;
        if (inRanges(from, to, ex)) continue;
        // 정의는 줄 머리(공백 3칸까지)의 `[^라벨]:`뿐 — 행 중간의 "[^1]:"은 그냥 텍스트다.
        const isDef = /^[ \t]{0,3}$/.test(text.slice(0, m.index)) && text[m.index + m[0].length] === ':';
        out.push({ kind: isDef ? 'footdef' : 'footref', from, to, label: m[1] });
      }
    }
  }
  return out;
}

/// 위치가 각주 위면 건너갈 곳 — 참조는 그 정의로, 정의는 첫 참조로. 아니면 null.
export function footnoteJumpAt(state, pos) {  const specs = footnoteSpecs(state);
  const f = specs.find(s => pos >= s.from && pos < s.to);
  if (!f) return null;
  const targetKind = f.kind === 'footref' ? 'footdef' : 'footref';
  const t = specs.find(s => s.kind === targetKind && s.label === f.label);
  return t ? { pos: t.from } : null;
}

// ── 하이라이트 ==텍스트== — Obsidian식 강조. 문법 트리 밖 텍스트라 정규식으로 찾는다. ──
// 안쪽 끝은 비공백 — `가 == 나` 같은 비교문이 짝으로 보이지 않게.
const HL = /==(\S(?:[^=\n]*\S)?)==/g;

/// 하이라이트 명세 — 코드(펜스·들여쓰기·인라인) 구간은 제외.
export function highlightSpecs(state, opts = {}) {  const ranges = opts.ranges ?? [{ from: 0, to: state.doc.length }];
  const ex = excludedRanges(state, opts, ['FencedCode', 'CodeBlock', 'InlineCode']);
  const out = [];
  for (const range of ranges) {
    const a = state.doc.lineAt(range.from).number, b = state.doc.lineAt(range.to).number;
    for (let n = a; n <= b; n++) {
      const line = state.doc.line(n);
      const text = state.sliceDoc(line.from, line.to);
      HL.lastIndex = 0;
      let m;
      while ((m = HL.exec(text))) {
        const from = line.from + m.index, to = from + m[0].length;
        if (inRanges(from, to, ex)) continue;
        out.push({ kind: 'highlight', from, to });
      }
    }
  }
  return out;
}

// ── 너비 표기 이미지 ![…](/attachments/… =300) — CommonMark가 못 읽는 확장 문법. ──
// 첨부 경로만(에디터 위젯·보기 렌더와 같은 안전 규칙). 폭은 1~4096px.
const WIDE_IMG = /!\[([^\]\n]*)\]\((\/attachments\/[^\s)]+|https?:\/\/[^\s)]+)\s+=(\d{1,4})\)/g;

/// 너비 표기 이미지 명세 — 트리가 잡은 링크·이미지와 안 겹치게 제외 구간을 본다.
export function wideImageSpecs(state, opts = {}) {
  const ranges = opts.ranges ?? [{ from: 0, to: state.doc.length }];
  const ex = excludedRanges(state, opts);
  // 커서가 이미지 **안**에 있을 때만 원문 — 줄 게이트와 동일 기준으로 통일(실사용 피드백).
  const out = [];
  for (const range of ranges) {
    const a = state.doc.lineAt(range.from).number, b = state.doc.lineAt(range.to).number;
    for (let n = a; n <= b; n++) {
      const line = state.doc.line(n);
      const text = state.sliceDoc(line.from, line.to);
      WIDE_IMG.lastIndex = 0;
      let m;
      while ((m = WIDE_IMG.exec(text))) {
        const from = line.from + m.index, to = from + m[0].length;
        if (!isSafeImageSrc(m[2]) && !isRemoteImageSrc(m[2])) continue; // .. 포함 경로 차단 — 위젯 불변식(적대검토).
        if (inRanges(from, to, ex)) continue;
        const inside = state.selection.ranges.some(r => r.from < to && r.to > from);
        if (inside) continue; // 커서가 이미지 안 — 원문
        out.push({ kind: 'image', from, to, src: m[2], alt: m[1], width: Number(m[3]) });
      }
    }
  }
  return out;
}
