// S46 반복 일정 한 회차만 삭제(Killendar "per-date exceptions" · RFC EXDATE) —
// 회차 칩 → 편집기 "M/D 만 삭제" → 그 날만 사라짐 · 나머지 유지 · Ctrl+Z 복구 · Delete 키도 회차만.
export const title = "반복 일정 한 회차만 삭제";
export const boot = { fixture: "seed" };

const chipDays = `(() => { const out = [];
  document.querySelectorAll('.mrow').forEach(row => {
    const cells = Array.from(row.querySelectorAll('.mcell'));
    row.querySelectorAll('.mslot').forEach(sl => {
      if (!sl.textContent.includes('시드 주간 반복')) return;
      const col = parseInt((sl.getAttribute('style') || '').match(/grid-column:\\s*(\\d+)/)?.[1] || '0', 10);
      const cell = cells[col - 1]; if (cell) out.push(cell.querySelector('.daynum')?.textContent.trim());
    }); });
  return out; })()`;
const openChipOn = (day) => `(() => { const rows = Array.from(document.querySelectorAll('.mrow'));
  for (const row of rows) { const cells = Array.from(row.querySelectorAll('.mcell'));
    for (const sl of row.querySelectorAll('.mslot')) {
      if (!sl.textContent.includes('시드 주간 반복')) continue;
      const col = parseInt((sl.getAttribute('style') || '').match(/grid-column:\\s*(\\d+)/)?.[1] || '0', 10);
      if (cells[col - 1]?.querySelector('.daynum')?.textContent.trim() === '${day}') { sl.querySelector('.chip')?.click(); return true; } } }
  return false; })()`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  const before = await t.evalJs(chipDays);
  t.assert("주간 반복 회차 14·21·28", ["14", "21", "28"].every((d) => before.includes(d)), JSON.stringify(before));
  t.assert("21일 회차 열기", await t.evalJs(openChipOn("21")));
  await t.sleep(400);
  const note = await t.evalJs("document.querySelector('[data-testid=editor-series-note]')?.textContent || ''");
  await t.shot("s46-editor");
  t.assert("회차 안내(9월 21일·전체 적용)", note.includes("9월 21일 회차") && note.includes("반복 전체"), note);
  const btn = await t.evalJs("document.querySelector('[data-testid=editor-skip-occurrence]')?.textContent || ''");
  t.assert("버튼 '9/21 만 삭제'·'모두 삭제'", btn === "9/21 만 삭제"
    && (await t.evalJs("Array.from(document.querySelectorAll('.editor .btn')).some(b => b.textContent.trim() === '모두 삭제')")), btn);
  const n0 = (await t.api("/db/events")).count;
  await t.click("[data-testid=editor-skip-occurrence]");
  await t.sleep(500);
  let after = await t.evalJs(chipDays);
  t.assert("21일만 사라짐·14·28 유지·이벤트 수 불변", !after.includes("21") && after.includes("14") && after.includes("28")
    && (await t.api("/db/events")).count === n0, JSON.stringify(after));
  await t.key("Undo");
  await t.sleep(500);
  after = await t.evalJs(chipDays);
  t.assert("Ctrl+Z → 21일 복구", after.includes("21"), JSON.stringify(after));
  // Delete 키 — 반복 회차면 그 날만.
  t.assert("28일 회차 열기", await t.evalJs(openChipOn("28")));
  await t.sleep(400);
  await t.evalJs("document.activeElement && document.activeElement.blur()");
  await t.sleep(150);
  await t.key("Delete");
  await t.sleep(500);
  after = await t.evalJs(chipDays);
  const st = await t.state();
  t.assert("Delete → 28일만 삭제·안내", !after.includes("28") && after.includes("14") && /9월 28일 회차만 삭제했습니다/.test(st.notice || ""),
    `${JSON.stringify(after)} ${st.notice}`);
  t.assert("시리즈는 남음(이벤트 수 불변)", (await t.api("/db/events")).count === n0);
}
