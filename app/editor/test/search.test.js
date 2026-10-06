import { test } from 'node:test';
import assert from 'node:assert/strict';
import { koPhrases } from '../src/search.js';

// @codemirror/search 패널이 참조하는 구절 키 — 한국어 라벨 사전이 전부 덮는지.
const PANEL_KEYS = ['Find', 'Replace', 'next', 'previous', 'all', 'close', 'replace all', 'match case', 'regexp', 'by word', 'current match', 'on line'];

test('한국어 구절 사전은 패널 키를 전부 덮는다', () => {
  for (const k of PANEL_KEYS) {
    assert.ok(koPhrases[k], `빠진 키: ${k}`);
    assert.notEqual(koPhrases[k], k, `번역 안 됨: ${k}`);
  }
});
