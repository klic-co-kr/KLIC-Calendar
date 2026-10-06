import { test } from 'node:test';
import assert from 'node:assert/strict';
import { detectLang, codeTokens } from '../src/highlight.js';

test('언어 판정 — 별칭·대소문자, 모르면 null', () => {
  assert.equal(detectLang('rust'), 'rust');
  assert.equal(detectLang('Rust'), 'rust');
  assert.equal(detectLang('js'), 'js');
  assert.equal(detectLang('JavaScript'), 'js');
  assert.equal(detectLang('ts'), 'js'), 'ts는 js 규칙을 쓴다';
  assert.equal(detectLang('py'), 'py');
  assert.equal(detectLang('python3'), 'py');
  assert.equal(detectLang('bash'), 'bash');
  assert.equal(detectLang('sh'), 'bash');
  assert.equal(detectLang('sql'), 'sql');
  assert.equal(detectLang('json'), 'json');
  assert.equal(detectLang('css'), 'css');
  assert.equal(detectLang(''), null);
  assert.equal(detectLang('텍스트'), null);
});

test('js — 줄·블록 주석, 문자열, 숫자, 키워드', () => {
  const toks = codeTokens('const a = 1; // 메모', 'js');
  assert.deepEqual(toks[0], [0, 5, 'kw'], 'const');
  assert.deepEqual(toks[1], [10, 11, 'num']);
  assert.deepEqual(toks[2], [13, 18, 'com']);
  const s = codeTokens('x = "가나다" + `템`;', 'js');
  assert.deepEqual(s[0], [4, 9, 'str']);
  assert.deepEqual(s[1], [12, 15, 'str']);
  const b = codeTokens('/* 여러\n줄 */ let', 'js');
  assert.deepEqual(b[0], [0, 10, 'com'], '블록 주석은 줄을 건넌다');
  assert.deepEqual(b[1], [11, 14, 'kw']);
});

test('py·rust·sql·bash — 주석 기호가 다르다', () => {
  assert.deepEqual(codeTokens('# 주석\ndef f(): pass', 'py')[0], [0, 4, 'com']);
  const r = codeTokens('let x = 1; // 코', 'rust');
  assert.deepEqual(r[0], [0, 3, 'kw'], 'let');
  assert.deepEqual(r[2], [11, 15, 'com'], 'rust도 // 주석');
  assert.deepEqual(codeTokens('-- 메모\nSELECT a', 'sql')[0], [0, 5, 'com']);
  assert.equal(codeTokens('-- 메모\nSELECT a', 'sql')[1][2], 'kw');
  assert.deepEqual(codeTokens('# 셸\necho hi', 'bash')[0], [0, 3, 'com']);
});

test('json — 전부 문자열 취급, 참거짓은 키워드', () => {
  const t = codeTokens('{"a": 1, "ok": true}', 'json');
  assert.deepEqual(t[0], [1, 4, 'str']);
  assert.deepEqual(t[1], [6, 7, 'num']);
  assert.equal(t[3][2], 'kw', 'true는 네 번째 토큰');
});

test('모르는 언어·빈 텍스트 — 토큰 없음', () => {
  assert.deepEqual(codeTokens('const', 'txt'), []);
  assert.deepEqual(codeTokens('', 'js'), []);
});

test('키워드는 단어 경계 — 식별자 속에 안 건드린다', () => {
  const t = codeTokens('constant', 'js');
  assert.deepEqual(t, [], 'constant 안의 const는 아니다');
});

test('py 문서 문자열 — 삼중따옴표 전체가 하나(우선 규칙)', () => {
  const t = codeTokens('"""doc\nmulti\n"""', 'py');
  assert.equal(t.length, 1);
  assert.equal(t[0][2], 'str');
  assert.equal(t[0][1], '"""doc\nmulti\n"""'.length);
});
