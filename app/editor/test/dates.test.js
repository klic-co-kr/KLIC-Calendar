import { test } from 'node:test';
import assert from 'node:assert/strict';
import { formatDateKo } from '../src/dates.js';

test('formatDateKo — YYYY-MM-DD (요일)', () => {
  assert.equal(formatDateKo(new Date(2026, 9, 3)), '2026-10-03 (토)', '2026-10-10이 심날(토)이므로 10-03도 토');
  assert.equal(formatDateKo(new Date(2026, 0, 1)), '2026-01-01 (목)');
  assert.equal(formatDateKo(new Date(2026, 0, 4)), '2026-01-04 (일)', '2026-01-01 목에서 +3일');
  assert.equal(formatDateKo(new Date(2027, 2, 5)), '2027-03-05 (금)');
});
