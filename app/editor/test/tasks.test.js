import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EditorState, EditorSelection } from '@codemirror/state';
import { toggleTaskChange, applyToolChanges, setAllChecksChange } from '../src/tasks.js';

const st = (doc, a = 0, h = a) => EditorState.create({ doc, selection: EditorSelection.single(a, h) });
const apply = (s, spec) => s.update(spec).state.doc.toString();

test('체크박스 토글은 괄호 안 한 글자만 바꾼다', () => {
  const s = st('- [ ] 할 일');
  assert.equal(apply(s, { changes: toggleTaskChange(s, 2) }), '- [x] 할 일');
  const s2 = st('- [X] 끝');
  assert.equal(apply(s2, { changes: toggleTaskChange(s2, 2) }), '- [ ] 끝');
  assert.equal(toggleTaskChange(st('abc'), 0), null);
});

test('wrap: 선택을 감싸고, 빈 선택이면 자리표시', () => {
  const s = st('가나다', 0, 2);
  assert.equal(apply(s, applyToolChanges(s, { kind: 'wrap', a: '**', b: '**', ph: '굵게' })), '**가나**다');
  const e = st('', 0);
  assert.equal(apply(e, applyToolChanges(e, { kind: 'wrap', a: '**', b: '**', ph: '굵게' })), '**굵게**');
});

test('prefix: 선택한 줄마다(체크박스는 ASCII)', () => {
  const s = st('a\nb', 0, 3);
  assert.equal(apply(s, applyToolChanges(s, { kind: 'prefix', p: '- [ ] ' })), '- [ ] a\n- [ ] b');
});

test('block: 줄 중간이면 빈 줄을 앞에', () => {
  const s = st('글', 1);
  assert.equal(apply(s, applyToolChanges(s, { kind: 'block', b: '---' })), '글\n\n---\n');
});

test('체크박스 일괄 토글 — 미완료만 완료로', () => {
  const s = st('- [ ] 하나\n- [x] 둘\n- [X] 셋\n본문\n- [ ] 넷');
  const spec = setAllChecksChange(s, true);
  assert.equal(apply(s, spec), '- [x] 하나\n- [x] 둘\n- [X] 셋\n본문\n- [x] 넷', '이미 완료 [x]·[X]는 그대로');
});

test('체크박스 일괄 토글 — 완료를 전부 해제', () => {
  const s = st('- [x] 하나\n- [ ] 둘\n- [X] 셋');
  const spec = setAllChecksChange(s, false);
  assert.equal(apply(s, spec), '- [ ] 하나\n- [ ] 둘\n- [ ] 셋');
});

test('체크박스 일괄 토글 — 들여쓴 줄도, 없으면 null', () => {
  const s = st('  - [ ] 들여');
  const spec = setAllChecksChange(s, true);
  assert.equal(apply(s, spec), '  - [x] 들여');
  assert.equal(setAllChecksChange(st('본문뿐'), true), null);
});

test('체크박스 일괄 토글 — 코드 블록 줄은 건너뛴다', () => {
  const s = st('- [ ] 하나\n- [ ] 예시\n- [ ] 둘');
  const spec = setAllChecksChange(s, true, new Set([2]));
  assert.equal(apply(s, spec), '- [x] 하나\n- [ ] 예시\n- [x] 둘');
  assert.equal(setAllChecksChange(s, true, new Set([1, 2, 3])), null, '전부 제외면 바꿀 게 없다');
});
