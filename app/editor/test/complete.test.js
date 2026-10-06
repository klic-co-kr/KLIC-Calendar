import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EditorState, EditorSelection } from '@codemirror/state';
import { wikiCompleteContext, tagCompleteContext, slashContext, slashItems, filterCandidates, applyCompletion, applyTemplate } from '../src/complete.js';

const st = (doc, a = 0, h = a) => EditorState.create({ doc, selection: EditorSelection.single(a, h) });
const end = doc => st(doc, doc.length);

test('[[ 뒤 커서 — 트리거 위치와 입력 중 제목을 돌려준다', () => {
  const doc = '회의 노트 [[회';
  const ctx = wikiCompleteContext(doc, doc.length);
  assert.deepEqual(ctx, { from: 8, query: '회' });
  assert.equal(doc.slice(ctx.from, doc.length), '회', 'from은 입력 중 제목 첫 글자');
});

test('[[만 입력 — 빈 질의로 전체 후보', () => {
  const doc = '[[';
  assert.deepEqual(wikiCompleteContext(doc, 2), { from: 2, query: '' });
});

test(']]를 다 쓰기 전까지는 트리거 — 다 쓰면 아니다', () => {
  const doc = '[[회의]]';
  assert.deepEqual(wikiCompleteContext(doc, 4), { from: 2, query: '회의' }, '제목 끝 — ] 아직 안 씀');
  assert.equal(wikiCompleteContext(doc, 8), null, '닫는 괄호 뒤');
});

test('[[ 없이 [ 한 개만 — null', () => {
  const doc = '[링크](x)';
  assert.equal(wikiCompleteContext(doc, 2), null);
});

test('여는 [[ 앞의 글자는 상관없다 — 줄 어디든', () => {
  const doc = '- 목록 [[가나';
  const ctx = wikiCompleteContext(doc, doc.length);
  assert.equal(doc.slice(ctx.from, doc.length), '가나');
});

test('다른 줄의 [[는 무시한다 — 줄마다 판단', () => {
  const doc = '[[위\n보통';
  assert.equal(wikiCompleteContext(doc, doc.length), null);
});

test('후보 필터 — 앞머리 일치가 포함 일치보다 앞에', () => {
  const list = ['회의록', '주간 회의', '회의', '일일 회의 노트'];
  assert.deepEqual(filterCandidates(list, '회'), ['회의록', '회의', '주간 회의', '일일 회의 노트'], '같은 버킷 안에서는 목록 순서 유지');
});

test('후보 필터 — 대소문자 무시, 정확히 같은 항목은 제외', () => {
  const list = ['Note', 'notebook', 'NOTION'];
  assert.deepEqual(filterCandidates(list, 'note'), ['notebook'], 'Note는 정확히 같아 제외, NOTION은 note를 담지 않는다');
  assert.deepEqual(filterCandidates(list, 'notion'), [], '정확히 같으면 제안 불필요');
});

test('후보 필터 — 빈 질의는 목록 순서대로 limit만큼', () => {
  assert.deepEqual(filterCandidates(['가', '나', '다'], '', 2), ['가', '나']);
  assert.deepEqual(filterCandidates([], '회'), []);
  assert.deepEqual(filterCandidates([null, '', '있음'], ''), ['있음'], '빈 항목은 건너뛴다');
});

test('완성 적용 — 질의를 후보로 바꾸고 ]]를 보태 커서는 닫는 괄호 뒤', () => {
  const doc = '[[회';
  const s = end(doc);
  const ctx = wikiCompleteContext(doc, doc.length);
  const spec = applyCompletion(s, ctx.from, '회의록', ']]');
  assert.equal(s.update(spec).state.doc.toString(), '[[회의록]]');
  const r = s.update(spec).state.selection.main;
  assert.equal(r.anchor, '[[회의록]]'.length, '커서는 닫는 괄호 뒤');
});

test('완성 적용 — 이미 ]]를 쓴 순간은 트리거가 아니므로 여기까지 안 온다', () => {
  // 방어용: 닫는 괄호가 바로 뒤에 이미 있으면 보태지 않는다
  const doc = '[[회]]';
  const s = st(doc, 3);
  const spec = applyCompletion(s, 2, '회의록');
  assert.equal(s.update(spec).state.doc.toString(), '[[회의록]]');
  const r = s.update(spec).state.selection.main;
  assert.equal(r.anchor, '[[회의록]]'.length - 2, '커서는 이미 있던 ]] 앞');
});

test('# 뒤 커서(줄 시작·공백 뒤) — 태그 트리거', () => {
  const doc = '오늘 #회';
  const ctx = tagCompleteContext(doc, doc.length);
  assert.deepEqual(ctx, { from: 4, query: '회' });
  assert.deepEqual(tagCompleteContext('#회', 2), { from: 1, query: '회' }, '줄 시작 #도 트리거');
});

test('태그 트리거 아닌 것 — 글자 뒤 #·공백 #·제목 #', () => {
  assert.equal(tagCompleteContext('한글#회', 4), null, '글자 바로 뒤 #는 태그 아님');
  assert.equal(tagCompleteContext('# 회', 3), null, '# 뒤 공백은 제목');
  assert.equal(tagCompleteContext('## 회', 4), null, '제목 수준');
  assert.equal(tagCompleteContext('### 회', 5), null, '제목 수준');
  assert.equal(tagCompleteContext('#', 1), null, '#만으로는 트리거 아님');
  assert.equal(tagCompleteContext('오늘 #회의 ', 7), null, '뒤에 공백까지 쓰면 끝');
});

test('태그 완성 적용 — # 앞부분만 바꾸고 닫는 기호 없다', () => {
  const doc = '오늘 #회';
  const s = end(doc);
  const ctx = tagCompleteContext(doc, doc.length);
  const spec = applyCompletion(s, ctx.from, '회의록');
  assert.equal(s.update(spec).state.doc.toString(), '오늘 #회의록');
  const r = s.update(spec).state.selection.main;
  assert.equal(r.anchor, '오늘 #회의록'.length, '커서는 태그 끝');
});

test('/ 뒤 커서 — 줄이 공백뿐일 때만 트리거, from은 슬래시 자리(/까지 치환)', () => {
  assert.deepEqual(slashContext('/표', 2), { from: 0, query: '표', indent: '' });
  const doc = '  /코';
  assert.deepEqual(slashContext(doc, doc.length), { from: 2, query: '코', indent: '  ' }, '들여쓰기 뒤도 가능');
  assert.equal(slashContext('메모 /표', 5), null, '앞에 글자가 있으면 아니다');
  assert.equal(slashContext('/표 더', 5), null, '질의에 공백은 없다');
  assert.equal(slashContext('그냥 /', 4), null);
});

test('슬래시 항목 — 라벨 부분일치, 빈 질의는 전체', () => {
  const all = slashItems('');
  assert.ok(all.length > 5, `전체 항목 ${all.length}개`);
  assert.ok(all.every(it => it.label && typeof it.text === 'string'));
  assert.deepEqual(slashItems('코').map(it => it.label), ['코드 블록'], '콜아웃은 코가 아니라 콜');
  assert.deepEqual(slashItems('제목').map(it => it.label), ['제목 1', '제목 2', '제목 3']);
  assert.deepEqual(slashItems('없는것'), []);
});

test('템플릿 삽입 — 슬래시까지 템플릿으로, 커서는 지정 자리', () => {
  const doc = '/표';
  const s = end(doc);
  const spec = applyTemplate(s, 0, '| 항목 | 내용 |\n| --- | --- |\n|  |  |');
  assert.equal(s.update(spec).state.doc.toString(), '| 항목 | 내용 |\n| --- | --- |\n|  |  |');
  const r = s.update(spec).state.selection.main;
  assert.equal(r.anchor, 33, '커서는 템플릿 끝');

  const code = applyTemplate(end('/코'), 0, '```\n```', 4);
  const after = end('/코').update(code).state;
  assert.equal(after.doc.toString(), '```\n```');
  assert.equal(after.selection.main.anchor, 4, '커서는 코드 자리(첫 줄 다음)');

  const h1 = applyTemplate(end('/제'), 0, '# ', 2);
  assert.equal(end('/제').update(h1).state.doc.toString(), '# ');
});

test('템플릿 커서 자리는 텍스트 범위 안으로 몰아넣는다', () => {
  const s = end('/제');
  const spec = applyTemplate(s, 0, '# ', 99);
  assert.equal(s.update(spec).state.selection.main.anchor, 2, '끝을 넘으면 텍스트 끝');
  const spec2 = applyTemplate(end('/제'), 0, '# ', -1);
  assert.equal(end('/제').update(spec2).state.selection.main.anchor, 0, '음수는 0');
});
