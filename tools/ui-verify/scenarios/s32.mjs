// S32 D-day(한국 D-Day 앱 관례) — 편집기 태그 → 사이드바 카운트다운·당일·지난 날·해제.
export const title = "D-day 카운트다운(사이드바)";
export const boot = { fixture: "seed" };

const setVal = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
const rows = "Array.from(document.querySelectorAll('[data-testid=dday-panel] .dday-row')).map(r => r.querySelector('.dday-badge').textContent.trim() + ' ' + r.querySelector('.dday-title').textContent.trim())";

async function tagNew(t, date, title) {
  await t.evalJs(`(() => { document.querySelector('.mcell[data-date="${date}"]')?.click(); return true; })()`);
  await t.sleep(300);
  await t.evalJs(setVal('.editor input.editor-input[placeholder="제목"]', title));
  await t.evalJs(setVal('.editor input[type=date]', date));
  await t.sleep(150);
  await t.click("[data-testid=editor-dday] input");
  await t.sleep(150);
  await t.clickText("저장", ".editor button");
  await t.sleep(500);
}

export async function run(t) {
  const today = (await t.state()).anchor;
  t.assert("태그 없으면 패널 숨김", !(await t.evalJs("!!document.querySelector('[data-testid=dday-panel]')")));
  await t.gotoDate(today, "m");
  await tagNew(t, today, "S32 오늘 발표");
  // 10일 뒤·5일 전(같은 달 칸이 아니면 앵커 이동).
  const plus = (n) => new Date(Date.parse(today) + n * 86400e3).toISOString().slice(0, 10);
  await t.gotoDate(plus(10), "m");
  await tagNew(t, plus(10), "S32 시험");
  await t.gotoDate(plus(-5), "m");
  await tagNew(t, plus(-5), "S32 시작일");
  const r = await t.evalJs(rows);
  t.assert("정렬·라벨: D-Day → D-10 → D+5", JSON.stringify(r) === JSON.stringify(["D-Day S32 오늘 발표", "D-10 S32 시험", "D+5 S32 시작일"]), JSON.stringify(r));
  const db = (await t.api("/db/settings")).settings || {};
  t.assert("ddayEvents 영속 3개", Array.isArray(db.ddayEvents) && db.ddayEvents.length === 3, JSON.stringify(db.ddayEvents));
  await t.shot("s32-dday");
  // 행 클릭 → 편집기(태그 체크 유지) → 해제 저장 → 패널에서 빠짐.
  await t.evalJs(`(() => { Array.from(document.querySelectorAll('.dday-row')).find(r => r.textContent.includes('S32 시험')).click(); return true; })()`);
  await t.sleep(400);
  t.assert("재오픈 시 D-day 체크됨", await t.evalJs("document.querySelector('[data-testid=editor-dday] input').checked"));
  await t.click("[data-testid=editor-dday] input");
  await t.clickText("저장", ".editor button");
  await t.sleep(500);
  const r2 = await t.evalJs(rows);
  t.assert("해제 → 2개", r2.length === 2 && !r2.some((x) => x.includes("S32 시험")), JSON.stringify(r2));
}
