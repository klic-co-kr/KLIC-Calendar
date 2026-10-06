// S48 이 캘린더만 보기(Google "Display this only" · Fantastical 캘린더 세트) —
// 캘린더 2개 → 기본 "이것만" → 다른 캘린더 숨김·일정 필터 → "모두" → 전부 표시.
export const title = "이 캘린더만 보기·캘린더 세트";
export const boot = { fixture: "seed" };

const rows = `Array.from(document.querySelectorAll('.side-cal')).map(r => ({
  name: r.querySelector('.side-cal-name')?.textContent.trim(), visible: r.querySelector('.side-cal-check')?.checked,
  solo: r.querySelector('.side-cal-solo')?.textContent.trim() }))`;
const soloOf = (name) => `(() => { const r = Array.from(document.querySelectorAll('.side-cal')).find(x => x.querySelector('.side-cal-name')?.textContent.trim() === ${JSON.stringify(name)});
  const b = r && r.querySelector('.side-cal-solo'); if (!b) return false; b.click(); return true; })()`;

const setVal = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
const clickCmd = (text) => `(() => { const c = Array.from(document.querySelectorAll('.cmd-hit')).find(x => x.textContent.includes(${JSON.stringify(text)})); if (!c) return false; c.click(); return true; })()`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  t.assert("캘린더 1개면 버튼 없음", (await t.evalJs("document.querySelectorAll('.side-cal-solo').length")) === 0);
  await t.click(".side-add");
  await t.evalJs(`(() => { const el = document.querySelector('.cal-add-input');
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, 'S48 개인');
    el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
  await t.sleep(150);
  await t.clickText("추가", ".cal-add button");
  await t.sleep(400);
  let r = await t.evalJs(rows);
  t.assert("2개·모두 표시·버튼 '이것만'", r.length === 2 && r.every((x) => x.visible && x.solo === "이것만"), JSON.stringify(r));
  const chipsBefore = await t.evalJs("document.querySelectorAll('.mlayer .chip, .mlayer .mbar').length");
  t.assert("'S48 개인'만 보기", await t.evalJs(soloOf("S48 개인")));
  await t.sleep(500);
  r = await t.evalJs(rows);
  const base = r.find((x) => x.name !== "S48 개인");
  t.assert("기본 숨김·S48 표시·라벨 '모두'", !base.visible && r.find((x) => x.name === "S48 개인").visible
    && r.find((x) => x.name === "S48 개인").solo === "모두", JSON.stringify(r));
  t.assert("시드 일정 가려짐", (await t.evalJs("document.querySelectorAll('.mlayer .chip, .mlayer .mbar').length")) === 0, `before=${chipsBefore}`);
  t.assert("'모두' → 전부 표시", await t.evalJs(soloOf("S48 개인")));
  await t.sleep(500);
  r = await t.evalJs(rows);
  t.assert("전부 표시·시드 복귀", r.every((x) => x.visible)
    && (await t.evalJs("document.querySelectorAll('.mlayer .chip, .mlayer .mbar').length")) === chipsBefore, JSON.stringify(r));

  // 캘린더 세트(Fantastical ⌃1) — 둘 다 보이는 상태를 세트 1로 저장 → 단독 → Ctrl+1 복원.
  await t.key("k", true);
  await t.evalJs(setVal("input.search-input", "세트 1로 저장"));
  await t.sleep(300);
  t.assert("팔레트 '세트 1로 저장'", await t.evalJs(clickCmd("캘린더 세트 1로 저장")));
  await t.sleep(400);
  const sets = ((await t.api("/db/settings")).settings || {}).calendarSets || [];
  t.assert("DB 세트 1 = 캘린더 2개", sets.length === 3 && sets[0].length === 2, JSON.stringify(sets));
  await t.evalJs(soloOf("S48 개인"));
  await t.sleep(400);
  t.assert("단독 상태", (await t.evalJs(rows)).filter((x) => x.visible).length === 1);
  await t.key("1", true);
  await t.sleep(500);
  t.assert("Ctrl+1 → 세트 1(둘 다 표시)", (await t.evalJs(rows)).every((x) => x.visible) && /세트 1을 적용/.test((await t.state()).notice || ""));
  await t.key("2", true);
  await t.sleep(300);
  t.assert("빈 세트 2 → 안내", /세트 2가 비어 있습니다/.test((await t.state()).notice || ""), (await t.state()).notice);

  // 위젯 표시 캘린더(네이버 위젯 편집) — 위젯 탭에서 기본 캘린더 해제 → 위젯 전용 선택 저장.
  await t.click("button[title=설정]");
  await t.clickText("위젯", ".settings-tab");
  await t.sleep(300);
  const tiles = await t.evalJs("Array.from(document.querySelectorAll('[data-testid=wcal-tile]')).map(x => [x.textContent.trim(), x.querySelector('input').checked])");
  t.assert("위젯 캘린더 타일 2개·모두 켜짐(본체 따름)", tiles.length === 2 && tiles.every((x) => x[1]), JSON.stringify(tiles));
  await t.evalJs("(() => { const tl = Array.from(document.querySelectorAll('[data-testid=wcal-tile]')).find(x => !x.textContent.includes('S48')); tl.querySelector('input').click(); return true; })()");
  await t.sleep(400);
  const wc = ((await t.api("/db/settings")).settings || {}).widgetCalendars || [];
  t.assert("DB widgetCalendars = S48만", wc.length === 1, JSON.stringify(wc));
  t.assert("'본체와 같게' 버튼", await t.click("[data-testid=wcal-reset]"));
  await t.sleep(300);
  t.assert("초기화 → 빈 값(본체 따름)", (((await t.api("/db/settings")).settings || {}).widgetCalendars || []).length === 0);
  await t.click(".settings-close");
}
