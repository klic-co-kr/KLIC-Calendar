// S30 편집기 겹침 경고(Fantastical·Vimcal) — 시각 입력에 따라 실시간 표시·해제.
export const title = "편집기 겹치는 일정 경고";
export const boot = { fixture: "seed" };

const setTime = (i, v) => `(() => { const el = document.querySelectorAll('.editor input[type=time]')[${i}]; if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, '${v}');
  el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`;
const warn = "document.querySelector('[data-testid=editor-conflict]')?.textContent.trim() ?? null";

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  await t.click('.mcell[data-date="2026-09-16"]');
  await t.sleep(300);
  // 기본 09:00–10:00 → 시드 10:00 일정과 경계 접촉만 → 경고 없음.
  t.assert("09:00–10:00 = 경계 접촉 → 경고 없음", (await t.evalJs(warn)) === null, await t.evalJs(warn));
  await t.evalJs(setTime(1, "10:40"));
  await t.sleep(300);
  const w = await t.evalJs(warn);
  t.assert("~10:40 → 겹침 2개(단일 10:00·겹침 10:30)", w?.includes("겹치는 일정 2개") && w.includes("시드 단일 타임드") && w.includes("시드 겹침 타임드"), w);
  await t.shot("s30-conflict");
  await t.evalJs(setTime(0, "12:00"));
  await t.evalJs(setTime(1, "13:00"));
  await t.sleep(300);
  t.assert("12:00–13:00 → 경고 해제", (await t.evalJs(warn)) === null, await t.evalJs(warn));
  // 기존 일정 편집 — 자기 자신은 제외, 겹침 상대만.
  await t.key("Escape");
  await t.evalJs(`(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('시드 단일 타임드')); c.click(); return true; })()`);
  await t.sleep(400);
  const w2 = await t.evalJs(warn);
  t.assert("편집: 자기 제외·상대 1개", w2?.includes("겹치는 일정 1개") && w2.includes("시드 겹침 타임드") && !w2.includes("시드 단일 타임드"), w2);
}
