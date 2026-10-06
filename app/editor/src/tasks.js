// 체크박스 토글·툴바 도구 — 순수 변경 명세(EditorState → ChangeSpec/TransactionSpec).
import { EditorSelection } from '@codemirror/state';

export function toggleTaskChange(state, from) {
  const t = state.sliceDoc(from, from + 3);
  if (t === '[ ]') return { from: from + 1, to: from + 2, insert: 'x' };
  if (t === '[x]' || t === '[X]') return { from: from + 1, to: from + 2, insert: ' ' };
  return null;
}

export function applyToolChanges(state, tool) {
  if (tool.kind === 'wrap') {
    return state.changeByRange(r => {
      const sel = state.sliceDoc(r.from, r.to) || tool.ph;
      const insert = tool.a + sel + tool.b;
      const start = r.from + tool.a.length;
      return { changes: { from: r.from, to: r.to, insert }, range: EditorSelection.range(start, start + sel.length) };
    });
  }
  if (tool.kind === 'prefix') {
    return state.changeByRange(r => {
      const a = state.doc.lineAt(r.from), b = state.doc.lineAt(r.to);
      const changes = [];
      for (let n = a.number; n <= b.number; n++) changes.push({ from: state.doc.line(n).from, insert: tool.p });
      const add = tool.p.length * (b.number - a.number + 1);
      return { changes, range: EditorSelection.cursor(r.to + add) };
    });
  }
  if (tool.kind === 'block') {
    return state.changeByRange(r => {
      const pre = r.from > 0 && state.sliceDoc(r.from - 1, r.from) !== '\n' ? '\n\n' : '';
      const insert = pre + tool.b + '\n';
      return { changes: { from: r.from, to: r.to, insert }, range: EditorSelection.cursor(r.from + insert.length) };
    });
  }
  return {};
}

// 체크박스 일괄 토글(배치 5 §7) — done=true면 미완료를 전부 완료로, false면 반대.
// skipLines(코드 블록 줄 번호 집합)의 줄은 예시라 건드리지 않는다(적대검토 — 위젯 경로와 맞춤).
// 바뀔 줄이 없으면 null. 순수 — 테스트 대상.
export function setAllChecksChange(state, done, skipLines) {
  const changes = [];
  for (let i = 1; i <= state.doc.lines; i++) {
    if (skipLines?.has(i)) continue;
    const line = state.doc.line(i);
    const t = line.text.trimStart();
    const unchecked = t.startsWith('- [ ] ');
    const checked = /^- \[[xX]\] /.test(t);
    if ((done && unchecked) || (!done && checked)) {
      const indent = line.text.length - t.length;
      changes.push({ from: line.from + indent, to: line.from + indent + 6, insert: done ? '- [x] ' : '- [ ] ' });
    }
  }
  return changes.length ? { changes } : null;
}
