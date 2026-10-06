import { test } from 'node:test';
import assert from 'node:assert/strict';
import { EditorState, EditorSelection } from '@codemirror/state';
import { markdown, markdownLanguage } from '@codemirror/lang-markdown';
import { ensureSyntaxTree } from '@codemirror/language';
import { previewSpecs, isSafeImageSrc, isRemoteImageSrc, wikiLinkAt, urlAt, dateAt, footnoteJumpAt, highlightSpecs } from '../src/preview.js';

function st(doc, cursor = doc.length) {
  const s = EditorState.create({ doc, selection: EditorSelection.cursor(cursor), extensions: [markdown({ base: markdownLanguage })] });
  ensureSyntaxTree(s, s.doc.length, 5000);
  return s;
}
const kinds = (specs, kind) => specs.filter(s => s.kind === kind);

test('커서 줄은 원문, 다른 줄의 제목 기호는 숨김', () => {
  const s = st('# 제목\n본문'); // 커서는 문서 끝(2번째 줄)
  const hide = kinds(previewSpecs(s), 'hide');
  assert.deepEqual(hide.map(h => s.sliceDoc(h.from, h.to)), ['# ']);
  const s2 = st('# 제목\n본문', 1); // 커서가 제목 줄
  assert.equal(kinds(previewSpecs(s2), 'hide').length, 0);
  assert.ok(kinds(previewSpecs(s2), 'line').some(l => l.cls === 'cm-md-h1'), '줄 스타일은 커서 줄에도');
});

test('굵게·기울임·취소선·코드 기호 숨김', () => {
  const s = st('**굵게** *기울* ~~취소~~ `코드`\n', 0);
  const s2 = st('**굵게** *기울* ~~취소~~ `코드`\n끝');
  const hidden = kinds(previewSpecs(s2), 'hide').map(h => s2.sliceDoc(h.from, h.to));
  assert.deepEqual(hidden, ['**', '**', '*', '*', '~~', '~~', '`', '`']);
  assert.equal(kinds(previewSpecs(s), 'hide').length, 0, '커서 줄');
});

test('체크박스는 위젯, 목록 기호는 숨김', () => {
  const s = st('- [ ] 할 일\n- [x] 끝\n끝');
  const tasks = kinds(previewSpecs(s), 'task');
  assert.deepEqual(tasks.map(t => [s.sliceDoc(t.from, t.to), t.checked]), [['[ ]', false], ['[x]', true]]);
});

test('첨부·http(s) 이미지는 위젯, 다른 스킴은 링크로', () => {
  const s = st('![사진](/attachments/a/b.png)\n![외부](https://x.y/p.gif)\n![평문](ftp://x.y/q.gif)\n끝');
  const imgs = kinds(previewSpecs(s), 'image');
  assert.equal(imgs.length, 2);
  assert.equal(imgs[0].src, '/attachments/a/b.png');
  assert.equal(imgs[0].alt, '사진');
  assert.equal(imgs[1].src, 'https://x.y/p.gif');
  const links = kinds(previewSpecs(s), 'mark').filter(m => m.cls === 'cm-md-link');
  assert.equal(links.length, 1, '다른 스킴 이미지는 링크 표시');
});

test('맨 이미지 URL(https, 이미지 확장자)은 위젯 · 일반 URL은 링크', () => {
  const s = st('https://x.y/a.png\nhttps://x.y/page\n끝');
  const imgs = kinds(previewSpecs(s), 'image');
  assert.equal(imgs.length, 1);
  assert.equal(imgs[0].src, 'https://x.y/a.png');
  assert.equal(kinds(previewSpecs(s), 'url').length, 1);
});

test('너비 표기 https 이미지', () => {
  const s = st('![외부](https://x.y/p.png =300)\n끝');
  const imgs = kinds(previewSpecs(s), 'image');
  assert.equal(imgs.length, 1);
  assert.equal(imgs[0].width, 300);
});

test('isSafeImageSrc', () => {
  assert.ok(isSafeImageSrc('/attachments/a/b.png'));
  assert.ok(!isSafeImageSrc('/attachments/../etc/passwd'));
  assert.ok(!isSafeImageSrc('https://x.y/a.png'));
  assert.ok(isRemoteImageSrc('https://x.y/a.png'));
  assert.ok(isRemoteImageSrc('http://192.168.0.5/a.png'));
  assert.ok(!isRemoteImageSrc('ftp://x.y/a.png'));
  assert.ok(!isRemoteImageSrc('javascript:alert(1)'));
  assert.ok(!isSafeImageSrc('javascript:alert(1)'));
});

test('펜스 헤더 — 언어 표기 + 원문 복사 명세(우측 상단 바)', () => {
  const doc = '```js\nconst a = 1;\n```\n끝';
  const s = st(doc);
  const heads = kinds(previewSpecs(s), 'codehead');
  assert.equal(heads.length, 1, '펜스마다 헤더 하나 — 종말 ⧉는 이제 없다');
  assert.equal(heads[0].lang, 'js');
  assert.equal(heads[0].text, '```js\nconst a = 1;\n```', '복사본은 펜스 포함 원문');
  assert.equal(kinds(previewSpecs(s), 'copy').length, 0, '펜스는 copy 대신 codehead');
  const s2 = st(doc, 10);
  assert.equal(kinds(previewSpecs(s2), 'codehead').length, 0, '커서 안은 원문');
  const noLang = st('```\na\n```\n끝');
  assert.equal(kinds(previewSpecs(noLang), 'codehead')[0].lang, '', '언어 없으면 빈 표기');
});

test('들여쓴 코드 블록에도 복사 명세, 표·HTML에는 없다', () => {
  const s = st('    code line\n\n| a |\n| - |\n끝');
  const copies = kinds(previewSpecs(s), 'copy');
  assert.equal(copies.length, 1);
  assert.equal(s.sliceDoc(copies[0].from, copies[0].to), 'code line', '들여쓰기 4칸은 문법 기호 — 복사본에서 뺀다');
  const t = st('| a |\n| - |\n끝');
  assert.equal(kinds(previewSpecs(t), 'copy').length, 0, '표는 복사 대상 아님');
});

test('위키링크 [[제목]] 명세 — 코드 펜스 안은 제외', () => {
  const s = st('[[회의 메모]]와 [[일지]]\n```\n[[코드안]]\n```\n끝');
  const w = kinds(previewSpecs(s), 'wiki');
  assert.deepEqual(w.map(x => s.sliceDoc(x.from, x.to)), ['[[회의 메모]]', '[[일지]]']);
  const s2 = st('[[ ]] [[   ]]');
  assert.equal(kinds(previewSpecs(s2), 'wiki').length, 0, '공백뿐인 제목은 링크 아님');
  assert.equal(wikiLinkAt(st('[[빈 ]] 끝'), 1), '빈', '제목은 양옆 공백 정리');
  const inline = st('앞 `[[코드]]` 뒤');
  assert.equal(kinds(previewSpecs(inline), 'wiki').length, 0, '인라인 코드 안은 링크 아님');
  assert.equal(wikiLinkAt(inline, 5), null, '인라인 코드 안 위치');
});

test('wikiLinkAt — 위치가 위키링크 위면 제목', () => {
  const s = st('앞 [[제목]] 뒤');
  assert.equal(wikiLinkAt(s, 4), '제목');
  assert.equal(wikiLinkAt(s, 7), '제목', '닫는 괄호 위에서도');
  assert.equal(wikiLinkAt(s, 0), null);
  assert.equal(wikiLinkAt(s, 9), null);
  const f = st('```\n[[x]]\n```\n끝');
  assert.equal(wikiLinkAt(f, 6), null, '펜스 안은 링크 아님');
});

test('맨 URL 자동 링크 — 마크다운 링크·펜스·괄호 안은 제외', () => {
  const s = st('보기 https://example.com/a?b=1 끝.\n[이미](https://x.y)\n```\nhttps://in.code\n```\n![그림](https://p.q/r.png)\n끝');
  const us = kinds(previewSpecs(s), 'url');
  assert.deepEqual(us.map(u => s.sliceDoc(u.from, u.to)), ['https://example.com/a?b=1'], '이미 링크인 것·펜스 안은 제외');
  const trail = st('https://a.b/c. 다음');
  const t = kinds(previewSpecs(trail), 'url')[0];
  assert.equal(trail.sliceDoc(t.from, t.to), 'https://a.b/c', '끝 문장부호는 뺀다');
});

test('urlAt — 맨 URL 위면 주소', () => {
  const s = st('보기 https://a.b/c. 끝');
  assert.equal(urlAt(s, 5), 'https://a.b/c');
  assert.equal(urlAt(s, 15), 'https://a.b/c', '마지막 글자 위');
  assert.equal(urlAt(s, 16), null, '문장부호 위는 아님');
  assert.equal(urlAt(s, 0), null);
});

test('맨 URL — 균형 잡힌 괄호는 주소에 남긴다', () => {
  const s = st('위키 https://en.wikipedia.org/wiki/Foo_(bar) 문서');
  const u = kinds(previewSpecs(s), 'url')[0];
  assert.equal(s.sliceDoc(u.from, u.to), 'https://en.wikipedia.org/wiki/Foo_(bar)');
  const lone = st('(https://a.b) 끝');
  const l = kinds(previewSpecs(lone), 'url')[0];
  assert.equal(lone.sliceDoc(l.from, l.to), 'https://a.b', '혼자 닫는 괄호는 뺀다');
});

test('맨 URL·위키링크 — 인라인 코드 안은 제외', () => {
  const s = st('앞 `https://in.code` 뒤');
  assert.equal(kinds(previewSpecs(s), 'url').length, 0, '인라인 코드 안 URL');
  assert.equal(urlAt(s, 8), null);
});

test('표·HTML은 고정폭 줄 스타일', () => {
  const s = st('| a | b |\n| --- | --- |\n| 1 | 2 |\n\n<details>x</details>\n끝');
  const lines = kinds(previewSpecs(s), 'line').map(l => l.cls);
  assert.ok(lines.filter(c => c === 'cm-md-mono').length >= 4);
});

test('ranges 밖은 명세를 만들지 않는다(가시 영역만)', () => {
  const doc = Array.from({ length: 200 }, (_, i) => `# 제목 ${i}`).join('\n') + '\n끝';
  const s = st(doc);
  const all = kinds(previewSpecs(s), 'hide').length;
  const part = kinds(previewSpecs(s, { ranges: [{ from: 0, to: s.doc.line(10).to }] }), 'hide').length;
  assert.equal(all, 200);
  assert.ok(part <= 11, `가시 영역 ${part}`);
});

test('여러 줄에 걸친 이미지·링크 제목은 위젯·숨김 명세를 만들지 않는다', () => {
  const s = st('첫줄\n\n![a\nb](/attachments/x.png)\n끝');
  const img = kinds(previewSpecs(s), 'image');
  assert.equal(img.length, 0, '여러 줄 이미지는 위젯 대상이 아니다');
  for (const p of previewSpecs(s)) {
    if (p.kind === 'line' || p.kind === 'mark') continue; // 마크·줄 스타일은 줄을 건너도 된다(대체 표현)
    assert.equal(s.doc.lineAt(p.from).number, s.doc.lineAt(p.to).number, `줄을 건넘: ${JSON.stringify(p)}`);
  }
  assert.ok(kinds(previewSpecs(s), 'mark').some(m => m.cls === 'cm-md-link'), '여러 줄 이미지는 링크 마크로 원문 유지');
  const s2 = st('[a](/attachments/a.png "제\n목")\n끝');
  for (const h of kinds(previewSpecs(s2), 'hide')) {
    assert.equal(s2.doc.lineAt(h.from).number, s2.doc.lineAt(h.to).number, `hide가 줄을 건넘: ${JSON.stringify(h)}`);
  }
});

test('CJK 강조 케이스: 정본(pulldown-cmark)과 다른 케이스는 서식 미적용', async () => {
  const { default: cases } = await import('./cjk_emphasis.json', { with: { type: 'json' } });
  for (const c of cases) {
    const s = st(c.src + '\n끝');
    const strong = kinds(previewSpecs(s), 'mark').some(m => m.cls === 'cm-md-strong');
    // 라이브는 "정본이 굵게로 렌더하는 경우에만" 굵게 — 정본과 다르면 원문 유지.
    if (!c.strong) assert.equal(strong, false, c.src);
  }
});

test('본문 날짜 링크 — 진짜 날짜만, 코드·링크 안은 제외', () => {
  const s = st('회의 2026-10-03, 마감 2026.10.12 끝\n2026-02-30 가짜\n`2026-01-01` 코드\n[링크](2026-05-05)');
  const ds = kinds(previewSpecs(s), 'date');
  assert.deepEqual(ds.map(d => s.sliceDoc(d.from, d.to)), ['2026-10-03', '2026.10.12'], '가짜 날짜·코드·링크 안은 제외');
});

test('본문 날짜 — 숫자가 이어 붙으면 날짜 아님', () => {
  const s = st('12026-10-03 와 2026-10-031 은 아님');
  assert.deepEqual(kinds(previewSpecs(s), 'date'), []);
});

test('dateAt — 위치가 날짜 위면 ISO', () => {
  const s = st('회의 2026-10-03 끝');
  assert.equal(dateAt(s, 8), '2026-10-03');
  assert.equal(dateAt(s, 12), '2026-10-03', '마지막 글자 위');
  assert.equal(dateAt(s, 13), null);
  assert.equal(dateAt(s, 3), '2026-10-03', '첫 글자 위');
});

test('각주 명세 — 참조·정의, 코드 안은 제외', () => {
  const s = st('본문[^1] 끝\n\n[^1]: 내용\n또[^2]\n`[^x]` 코드\n```\n[^y]\n```');
  const refs = kinds(previewSpecs(s), 'footref');
  const defs = kinds(previewSpecs(s), 'footdef');
  assert.deepEqual(refs.map(r => s.sliceDoc(r.from, r.to)), ['[^1]', '[^2]']);
  assert.deepEqual(defs.map(d => s.sliceDoc(d.from, d.to)), ['[^1]'], '정의 스펙은 라벨까지만 — 콜론은 밖');
});

test('각주 정의 — 줄 머리(3칸 들여쓰기까지)만 정의다', () => {
  const s = st('오늘 [^1]: 메모\n [^2]: 한 칸\n    [^3]: 네 칸은 코드');
  const defs = kinds(previewSpecs(s), 'footdef');
  assert.deepEqual(defs.map(d => d.label), ['2'], '행 중간·4칸 들여쓰기는 정의가 아니다');
});

test('footnoteJumpAt — 참조는 정의로, 정의는 첫 참조로', () => {
  const s = st('본문[^1] 끝\n다른[^2]\n\n[^1]: 내용\n\n[^2]: 둘째');
  assert.deepEqual(footnoteJumpAt(s, 3), { pos: 17 }, '참조 → 정의');
  assert.deepEqual(footnoteJumpAt(s, 18), { pos: 2 }, '정의 → 참조');
  assert.deepEqual(footnoteJumpAt(s, 12), { pos: 27 }, '둘째 참조');
  assert.equal(footnoteJumpAt(s, 0), null);
  assert.deepEqual(footnoteJumpAt(s, 28), { pos: 11 }, '둘째 정의 → 참조');
});

test('콜아웃 — [!note] 인용은 종류 색 줄, 첫 줄은 제목, 기호는 숨김', () => {
  const s = st('> [!note] 제목\n> 내용\n\n> [!tip] 다음\n> 팁');
  const co = kinds(previewSpecs(s), 'line').filter(l => l.cls.includes('cm-md-callout'));
  assert.equal(co.length, 4);
  assert.ok(co[0].cls.includes('cm-md-callout-note'), JSON.stringify(co[0]));
  assert.ok(co[0].cls.includes('cm-md-callout-title'), '첫 줄은 제목');
  assert.ok(co[1].cls.includes('cm-md-callout-note') && !co[1].cls.includes('title'), JSON.stringify(co[1]));
  assert.ok(co[2].cls.includes('cm-md-callout-tip'));
  const hides = kinds(previewSpecs(s), 'hide').filter(h => s.sliceDoc(h.from, h.to).startsWith('[!'));
  assert.deepEqual(hides.map(h => s.sliceDoc(h.from, h.to)), ['[!note]', '[!tip]'], '종류 기호만 숨김');
});

test('콜아웃 — 제목 안의 다른 마커를 숨기지 않는다', () => {
  const s = st('> [!tip] x [!note] y\n> 본문');
  const hides = kinds(previewSpecs(s), 'hide').filter(h => s.sliceDoc(h.from, h.to).startsWith('[!'));
  assert.deepEqual(hides.map(h => s.sliceDoc(h.from, h.to)), ['[!tip]'], '실제 종류 기호만');
});

test('콜아웃 아님 — 모르는 종류·일반 인용은 인용 스타일', () => {
  const s = st('> [!mystery] x\n> 그냥 인용');
  const lines = kinds(previewSpecs(s), 'line');
  assert.ok(lines.some(l => l.cls === 'cm-md-quote'), '일반 인용 유지');
  assert.ok(lines.every(l => !l.cls.includes('cm-md-callout')));
});

test('콜아웃 — 제목 없는 마커도 콜아웃', () => {
  const s = st('> [!warning]\n> 조심');
  const co = kinds(previewSpecs(s), 'line').filter(l => l.cls.includes('cm-md-callout'));
  assert.equal(co.length, 2);
  assert.ok(co[0].cls.includes('cm-md-callout-warning'));
});

test('하이라이트 ==텍스트== — 보기 전용 마크', () => {
  const s = st('중요한 ==강조 표시==다');
  const hl = kinds(previewSpecs(s), 'highlight');
  assert.deepEqual(hl.map(h => s.sliceDoc(h.from, h.to)), ['==강조 표시==']);
});

test('하이라이트 아님 — 빈 것·공백만·===·코드 안', () => {
  const nohl = t => kinds(previewSpecs(st(t)), 'highlight').length;
  assert.equal(nohl('===='), 0, '네 개는 짝이 아니다');
  assert.equal(nohl('== == '), 0, '공백만 있는 안쪽');
  assert.equal(nohl('a == b'), 0, '짝이 없다');
  assert.equal(nohl('a===b'), 0, '===는 강조가 아니다');
  assert.equal(nohl('본문 `==x==` 끝'), 0, '인라인 코드 제외');
  assert.equal(nohl('```\n==x==\n```'), 0, '펜스 제외');
  const s = st('앞 ==1== == == ==2==');
  assert.deepEqual(kinds(previewSpecs(s), 'highlight').map(h => s.sliceDoc(h.from, h.to)), ['==1==', '==2=='], '공백만은 건너뛰고 뒤를 잡는다');
});

test('하이라이트 — 비교문 == 짝이 아니다(안쪽 끝 비공백)', () => {
  const nohl = t => kinds(previewSpecs(st(t)), 'highlight').length;
  assert.equal(nohl('a == b == c'), 0, '공백만 낀 ==는 짝이 아니다');
  assert.equal(nohl('==a ==b'), 0, '짝 안 맞는 것');
  const s = st('앞 ==강조== == == ==뒤==');
  assert.deepEqual(kinds(previewSpecs(s), 'highlight').map(h => s.sliceDoc(h.from, h.to)), ['==강조==', '==뒤==']);
});

test('코드 펜스 마크 — 커서 밖 줄에서는 숨긴다', () => {
  const s = st('```js\nconst a = 1;\n```\n본문');
  const hides = kinds(previewSpecs(s), 'hide').filter(h => {
    const t = s.sliceDoc(h.from, h.to);
    return t.trim().startsWith('```');
  });
  assert.deepEqual(hides.map(h => s.sliceDoc(h.from, h.to)), ['```js', '```'], '열기·닫기 펜스 숨김');
  const s2 = st('```\n코드', 2);
  assert.equal(kinds(previewSpecs(s2), 'hide').filter(h => s2.sliceDoc(h.from, h.to).includes('```')).length, 0, '펜스 줄에 커서면 원문');
});

test('이미지 너비 — =300 표기로 폭 지정', () => {
  const s = st('앞 ![](/attachments/a/b.png =300) 뒤\n본문');
  const img = kinds(previewSpecs(s), 'image');
  assert.equal(img.length, 1);
  assert.equal(img[0].src, '/attachments/a/b.png');
  assert.equal(img[0].width, 300);
  const s2 = st('![사진](/attachments/a/b.png)\n본문');
  assert.equal(kinds(previewSpecs(s2), 'image')[0].width || 0, 0, '표기 없으면 폭 없음');
});

test('이미지 너비 — 안전 경로가 아니면 위젯이 아니다', () => {
  const s = st('![사진](/attachments/../secret.png =300)\n본문');
  assert.equal(kinds(previewSpecs(s), 'image').length, 0, '.. 포함은 차단');
});

test('이미지 너비 — 커서 줄은 원문(편집 가능)', () => {
  const s = st('![사진](/attachments/a/b.png =300)\n본문', 20);
  assert.equal(kinds(previewSpecs(s), 'image').length, 0, '커서가 이미지 줄에 있으면 명세 없음');
});

test('이미지 — 커서가 줄에 있어도 이미지 밖이면 위젯(붙여넣기 직후)', () => {
  const doc = '![](/attachments/a/b.png)';
  // 커서 = 문서 끝(이미지 to) — 붙여넣기 직후 위치. 이미지 안이 아니므로 위젯.
  const s = st(doc);
  assert.equal(kinds(previewSpecs(s), 'image').length, 1, '이미지 직후 커서는 위젯');
  // 커서가 이미지 내부(alt 안) — 원문.
  const s2 = st(doc, 2);
  assert.equal(kinds(previewSpecs(s2), 'image').length, 0, '내부 커서는 원문');
});
