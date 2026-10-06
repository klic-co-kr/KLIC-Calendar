// S25 편집기 반복 선택(calendar-widget 관례) — 매주·종료일 → 월 그리드 회차·호버 요약·재오픈 유지.
export const title = "편집기 반복(매주·평일·종료일)";
export const boot = { fixture: "seed" };

const setVal = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
const setSelect = (sel, v) => `(() => { const s = document.querySelector(${JSON.stringify(sel)}); if (!s) return false;
  s.value = ${JSON.stringify(v)}; s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`;
const chipsOf = (title) => `Array.from(document.querySelectorAll('.mlayer .chip')).filter(c => c.textContent.includes(${JSON.stringify(title)})).map(c => c.closest('.mrow') && c.getBoundingClientRect().left | 0).length`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  await t.click('.mcell[data-date="2026-09-01"]');
  await t.sleep(300);
  await t.evalJs(setVal('.editor input.editor-input[placeholder="제목"]', "S25 주간 회의"));
  const opts = await t.evalJs("Array.from(document.querySelectorAll('[data-testid=editor-repeat] option')).map(o => o.textContent.trim())");
  t.assert("반복 선택지 7종(음력 날짜 표기)", opts.join(",") === "반복 안 함,매일,평일(월~금),매주,매월,매년,매년 음력 7월 20일", opts.join(","));
  t.assert("종료일 칸 숨김(반복 안 함)", !(await t.evalJs("!!document.querySelector('[data-testid=editor-repeat-until]')")));
  t.assert("매주 선택", await t.evalJs(setSelect("[data-testid=editor-repeat]", "weekly")));
  await t.sleep(250);
  t.assert("종료일 칸 표시", await t.evalJs(setVal("[data-testid=editor-repeat-until]", "2026-09-22")));
  await t.sleep(200);
  // 개별 색 — 빨강.
  t.assert("색 칸 11개(캘린더 색 + 10)", (await t.evalJs("document.querySelectorAll('[data-testid=editor-colors] .cal-color').length")) === 11);
  t.assert("기본 = 캘린더 색 선택", await t.evalJs("document.querySelector('[data-testid=editor-colors] .cal-color-auto').classList.contains('active')"));
  await t.click('[data-testid=editor-colors] .cal-color[title="빨강"]');
  t.assert("빨강 선택 표시", await t.evalJs(`document.querySelector('[data-testid=editor-colors] .cal-color[title="빨강"]').classList.contains('active')`));
  t.assert("저장", await t.clickText("저장", ".editor button"));
  await t.sleep(600);
  const dot = await t.evalJs(`(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('S25 주간 회의')); return c && getComputedStyle(c.querySelector('.chip-dot')).backgroundColor; })()`);
  t.assert("칩 점 = 빨강(rgb 213,0,0)", dot === "rgb(213, 0, 0)", dot);
  const dates = await t.evalJs(`Array.from(document.querySelectorAll('.mlayer .chip')).filter(c => c.textContent.includes('S25 주간 회의')).map(c => {
    const r = c.getBoundingClientRect(); const cell = document.elementsFromPoint(r.left + 2, r.top + r.height / 2).find(e => e.classList?.contains('mcell'));
    return cell?.dataset.date; })`);
  t.assert("회차 9/1·9/8·9/15·9/22(종료일 포함), 9/29 없음", JSON.stringify(dates) === JSON.stringify(["2026-09-01", "2026-09-08", "2026-09-15", "2026-09-22"]), JSON.stringify(dates));

  // 호버 요약.
  await t.evalJs(`(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('S25 주간 회의'));
    const r = c.getBoundingClientRect(); c.dispatchEvent(new MouseEvent('mouseenter', { bubbles: true, clientX: r.left + 5, clientY: r.top + 5 })); return true; })()`);
  await t.sleep(300);
  const hc = await t.evalJs("Array.from(document.querySelectorAll('.hovercard .hc-row')).map(e => e.textContent.trim()).find(x => x.startsWith('↻'))");
  t.assert("호버 '↻ 매주 · 9월 22일까지'", hc === "↻ 매주 · 9월 22일까지", hc);

  // 재오픈 → 매주·종료일 유지, 평일로 바꾸고 종료일 비움.
  await t.evalJs(`(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('S25 주간 회의')); c.click(); return true; })()`);
  await t.sleep(400);
  const rv = await t.evalJs("({ r: document.querySelector('[data-testid=editor-repeat]')?.value, u: document.querySelector('[data-testid=editor-repeat-until]')?.value })");
  t.assert("재오픈 반복 유지", rv.r === "weekly" && rv.u === "2026-09-22", JSON.stringify(rv));
  await t.evalJs(setSelect("[data-testid=editor-repeat]", "weekdays"));
  await t.sleep(200);
  await t.evalJs(setVal("[data-testid=editor-repeat-until]", ""));
  await t.sleep(200);
  await t.clickText("저장", ".editor button");
  await t.sleep(600);
  const n = await t.evalJs(`Array.from(document.querySelectorAll('.mlayer .chip, .more')).filter(c => c.textContent.includes('S25 주간 회의')).length`);
  t.assert("평일 반복 → 9월 평일 다수 회차(≥15)", n >= 15, `n=${n}`);
  await t.shot("s25-weekdays");

  // 음력 매년 — 9/25(음 8/15) 생일 → 2027년 9/15, 2028년 10/3에 표시.
  await t.key("Escape");
  await t.click('.mcell[data-date="2026-09-25"]');
  await t.sleep(300);
  await t.evalJs(setVal('.editor input.editor-input[placeholder="제목"]', "S25 할머니 생신"));
  const lopt = await t.evalJs("Array.from(document.querySelectorAll('[data-testid=editor-repeat] option')).find(o => o.value === 'lunar-yearly')?.textContent.trim()");
  t.assert("9/25 → '매년 음력 8월 15일'", lopt === "매년 음력 8월 15일", lopt);
  await t.evalJs(setSelect("[data-testid=editor-repeat]", "lunar-yearly"));
  await t.sleep(200);
  await t.clickText("저장", ".editor button");
  await t.sleep(500);
  const onDate = (date) => `Array.from(document.querySelectorAll('.mlayer .chip')).filter(c => c.textContent.includes('S25 할머니 생신')).map(c => {
    const r = c.getBoundingClientRect(); return document.elementsFromPoint(r.left + 2, r.top + r.height / 2).find(e => e.classList?.contains('mcell'))?.dataset.date; })`;
  await t.gotoDate("2027-09-15", "m");
  t.assert("2027 → 9/15(음 8/15)", JSON.stringify(await t.evalJs(onDate())) === JSON.stringify(["2027-09-15"]), JSON.stringify(await t.evalJs(onDate())));
  await t.gotoDate("2028-10-03", "m");
  t.assert("2028 → 10/3(음 8/15)", JSON.stringify(await t.evalJs(onDate())) === JSON.stringify(["2028-10-03"]), JSON.stringify(await t.evalJs(onDate())));
}
