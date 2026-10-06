// S40 새 일정 트리거 — 기본 더블클릭(한 번 클릭은 안 열림), 옵션 '클릭으로'. 월 칸·시간 그리드 공통.
export const title = "새 일정: 더블클릭(기본)·클릭 옵션";
export const boot = { fixture: "seed" };
export const keepNewEventDefault = true;

const editorOpen = "!!document.querySelector('.editor')";
const gridClick = (date, y) => `(() => { const g = document.querySelector('.wdaycol[data-date="${date}"] .wtimegrid'); const r = g.getBoundingClientRect();
  const o = { bubbles: true, clientX: r.left + 20, clientY: r.top + ${y}, button: 0, buttons: 1 };
  g.dispatchEvent(new MouseEvent('mousedown', o)); g.dispatchEvent(new MouseEvent('mouseup', { ...o, buttons: 0 })); return true; })()`;

export async function run(t) {
  const st = await t.state();
  t.assert("기본값 = 더블클릭", st.settings.new_event_single === false, JSON.stringify(st.settings.new_event_single));
  await t.gotoDate("2026-09-16", "m");
  await t.click('.mcell[data-date="2026-09-08"]');
  await t.sleep(600); // 더블클릭 창(450ms) 밖으로
  t.assert("월 칸 한 번 클릭 → 안 열림", !(await t.evalJs(editorOpen)));
  await t.evalJs(`(() => { const c = document.querySelector('.mcell[data-date="2026-09-09"]'); c.click(); c.click(); return true; })()`);
  await t.sleep(250);
  t.assert("월 칸 더블클릭 → 새 일정(9/9)", (await t.evalJs(editorOpen)) && (await t.evalJs("document.querySelector('.editor input[type=date]').value")) === "2026-09-09");
  await t.key("Escape");
  // 서로 다른 날 연속 클릭은 더블클릭이 아니다.
  await t.evalJs(`(() => { document.querySelector('.mcell[data-date="2026-09-10"]').click(); document.querySelector('.mcell[data-date="2026-09-11"]').click(); return true; })()`);
  await t.sleep(250);
  t.assert("다른 날 연속 클릭 → 안 열림", !(await t.evalJs(editorOpen)));
  await t.sleep(500);
  // 주 뷰 시간 그리드.
  await t.key("w");
  await t.sleep(300);
  await t.evalJs(gridClick("2026-09-15", 600));
  await t.sleep(600);
  t.assert("시간 그리드 한 번 클릭 → 안 열림", !(await t.evalJs(editorOpen)));
  await t.evalJs(gridClick("2026-09-15", 600));
  await t.evalJs(gridClick("2026-09-15", 600));
  await t.sleep(250);
  t.assert("시간 그리드 더블클릭 → 새 일정", await t.evalJs(editorOpen));
  await t.key("Escape");
  // 옵션 — 클릭으로.
  t.assert("설정 열기", await t.click("button[title=설정]"));
  await t.evalJs(`(() => { const s = document.querySelector('[data-testid=set-new-event-on]'); s.value = 'single'; s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
  await t.sleep(300);
  const db = (await t.api("/db/settings")).settings || {};
  t.assert("newEventOn=single 영속", db.newEventOn === "single", db.newEventOn);
  await t.key("Escape");
  await t.key("m");
  await t.click('.mcell[data-date="2026-09-22"]');
  await t.sleep(250);
  t.assert("클릭 모드 → 한 번 클릭으로 열림", await t.evalJs(editorOpen));
}
