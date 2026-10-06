import { test } from 'node:test';
import assert from 'node:assert/strict';
import { centerScroll } from '../src/typewriter.js';

test('커서 줄을 보이는 높이의 가운데에 둔다', () => {
  assert.equal(centerScroll(600, 400, 20), 410, '600 - (400-20)/2');
  assert.equal(centerScroll(190, 400, 20), 0, '(400-20)/2 = 190 → 꼭대기 줄이면 0');
});

test('계산이 음수면 0 — 문서 맨 위는 위로 올리지 않는다', () => {
  assert.equal(centerScroll(10, 400, 20), 0);
  assert.equal(centerScroll(0, 0, 0), 0, '높이 0도 안전');
});
