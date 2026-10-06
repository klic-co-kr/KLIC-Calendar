import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EditorState, EditorSelection } from '@codemirror/state';
import { markdown, markdownLanguage } from '@codemirror/lang-markdown';
import { continueListChange, pasteLinkChange } from '../src/lists.js';

const st = (doc, a = 0, h = a) => EditorState.create({ doc, selection: EditorSelection.single(a, h) });
const end = doc => st(doc, doc.length);
const cursor = s => {
  const spec = continueListChange(s);
  if (!spec) return null;
  const r = s.update(spec).state.selection.main;
  return [r.from, r.to];
};
const apply = (s, spec) => s.update(spec).state.doc.toString();

test('불릿 줄 끝 Enter — 다음 줄에 같은 마커', () => {
  const s = end('- 할 일');
  assert.equal(apply(s, continueListChange(s)), '- 할 일\n- ');
  assert.deepEqual(cursor(s), [8, 8]);
});

test('* · + 마커도 그대로 이어 쓴다', () => {
  const a = st('* 별', 3);
  assert.equal(apply(a, continueListChange(a)), '* 별\n* ');
  const b = st('+ 더하기', 5);
  assert.equal(apply(b, continueListChange(b)), '+ 더하기\n+ ');
});

test('할 일 줄 끝 Enter — 다음은 빈 체크박스', () => {
  const s = end('- [x] 끝낸 일');
  assert.equal(apply(s, continueListChange(s)), '- [x] 끝낸 일\n- [ ] ');
  assert.deepEqual(cursor(s), [17, 17]);
});

test('번호 줄 끝 Enter — 번호를 더하고 구분자 유지', () => {
  const s = st('1. 첫', 4);
  assert.equal(apply(s, continueListChange(s)), '1. 첫\n2. ');
  const p = st('3) 셋', 4);
  assert.equal(apply(p, continueListChange(p)), '3) 셋\n4) ');
});

test('빈 마커 줄에서 Enter — 마커를 지워 목록을 빠져나간다', () => {
  const s = st('- ', 2);
  assert.equal(apply(s, continueListChange(s)), '');
  const t = st('- [ ] ', 6);
  assert.equal(apply(t, continueListChange(t)), '');
  const n = st('2. ', 3);
  assert.equal(apply(n, continueListChange(n)), '');
});

test('들여쓰기는 유지된다', () => {
  const s = st('  - 들여', 6);
  assert.equal(apply(s, continueListChange(s)), '  - 들여\n  - ');
});

test('커서가 줄 중간이면 기본 동작에 맡긴다(null)', () => {
  const s = st('- 할 일', 3);
  assert.equal(continueListChange(s), null);
});

test('목록 아닌 줄은 null — 기본 Enter', () => {
  assert.equal(continueListChange(st('보통 문장', 4)), null);
  assert.equal(continueListChange(st('', 0)), null);
});

test('코드 펜스 안의 목록 줄은 null — 이어쓰기하지 않는다', () => {
  const doc = '```\n- 항목\n```';
  const s = EditorState.create({ doc, selection: EditorSelection.cursor(doc.indexOf('\n```')), extensions: [markdown({ base: markdownLanguage })] });
  assert.equal(continueListChange(s), null);
});

test('여러 커서·선택이 있으면 null — 기본 동작', () => {
  const s = EditorState.create({ doc: '- a', selection: EditorSelection.create([EditorSelection.cursor(0), EditorSelection.cursor(3)]) });
  assert.equal(continueListChange(s), null);
  const sel = st('- 할 일', 2, 5);
  assert.equal(continueListChange(sel), null);
});

test('URL 붙여넣기 + 선택 — [선택](url)로 감싼다', () => {
  const s = st('가나다', 0, 3);
  const spec = pasteLinkChange(s, 'https://example.com');
  assert.equal(apply(s, spec), '[가나다](https://example.com)');
  const r = s.update(spec).state.selection.main;
  assert.deepEqual([r.from, r.to], [1, 4]);
});

test('선택 없거나 URL이 아니면 null', () => {
  assert.equal(pasteLinkChange(st('가나', 1, 2), '그냥 텍스트'), null);
  assert.equal(pasteLinkChange(st('가나', 1, 1), 'https://ok.com'), null, '선택 없음');
  assert.equal(pasteLinkChange(st('가나', 0, 0), ''), null);
});

test('URL 판정 — http(s)·메일·상대경로 아님', () => {
  const s = st('단어', 0, 2);
  assert.ok(pasteLinkChange(s, 'http://a.b'));
  assert.ok(pasteLinkChange(s, 'https://a.b/x?y=1'));
  assert.ok(pasteLinkChange(s, 'mailto:a@b.c'));
  assert.equal(pasteLinkChange(s, 'ftp://a.b'), null, '미지원 스킴');
  assert.equal(pasteLinkChange(s, '//a.b'), null);
});
