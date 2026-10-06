// 목록 이어쓰기·URL 붙여넣기 링크화 — 순수 변경 명세(EditorState → TransactionSpec|null).
// null은 "이 기능이 관여하지 않는다" — 기본 동작(기본 Enter·기본 붙여넣기)에 맡긴다.
import { EditorSelection } from '@codemirror/state';
import { syntaxTree } from '@codemirror/language';

const BULLET = /^([ \t]*)([-*+]) (?:\[([ xX])\] )?(.*)$/;
const ORDERED = /^([ \t]*)(\d+)([.)]) (.*)$/;
const URL = /^(https?:\/\/\S+|mailto:\S+)$/i;

/// 위치가 코드 블록(펜스·들여쓰기) 안이면 true — 코드 안의 목록은 이어쓰기하지 않는다.
function inCode(state, pos) {
  let n = syntaxTree(state).resolveInner(pos, 1);
  while (n) {
    if (n.name === 'FencedCode' || n.name === 'CodeBlock') return true;
    n = n.parent;
  }
  return false;
}

export function isPasteableUrl(t) {
  return typeof t === 'string' && URL.test(t) && !t.includes(')');
}

/// Enter 이어쓰기: 줄 끝에서만. 마커만 있던 빈 줄이면 마커를 지워 목록을 빠져나간다.
export function continueListChange(state) {
  const main = state.selection.main;
  if (!main.empty || state.selection.ranges.length > 1) return null;
  const line = state.doc.lineAt(main.from);
  if (main.to !== line.to) return null; // 줄 중간·선택 상태는 기본 동작
  if (inCode(state, main.from)) return null; // 코드 안은 원문 유지
  const text = state.sliceDoc(line.from, line.to);
  const b = BULLET.exec(text);
  const o = b ? null : ORDERED.exec(text);
  if (!b && !o) return null;
  if (b && b[4] === '') return { changes: { from: Math.max(line.from - 1, 0), to: line.to, insert: '' } };
  if (o && o[4] === '') return { changes: { from: Math.max(line.from - 1, 0), to: line.to, insert: '' } };
  const indent = b ? b[1] : o[1];
  const marker = b ? b[2] + ' ' + (b[3] !== undefined ? '[ ] ' : '') : Number(o[2]) + 1 + o[3] + ' ';
  const ins = '\n' + indent + marker;
  return {
    changes: { from: main.to, to: main.to, insert: ins },
    selection: EditorSelection.cursor(main.to + ins.length),
    scrollIntoView: true,
  };
}

/// 선택 위에 URL을 붙이면 마크다운 링크로 감싸고, 감싼 텍스트를 선택해 둔다.
export function pasteLinkChange(state, text) {
  if (!isPasteableUrl(text)) return null;
  const main = state.selection.main;
  if (main.empty) return null;
  const sel = state.sliceDoc(main.from, main.to);
  if (sel.includes('](')) return null; // 이미 링크 원문 — 건드리지 않는다
  const ins = `[${sel}](${text})`;
  return {
    changes: { from: main.from, to: main.to, insert: ins },
    selection: EditorSelection.range(main.from + 1, main.from + 1 + sel.length),
  };
}
