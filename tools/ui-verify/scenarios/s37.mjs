// S37 일정 템플릿(rust-calendar·Fantastical) — 저장 → 새 일정 칩 → 채움·저장.
export const title = "일정 템플릿 저장·적용";
export const boot = { fixture: "seed" };

const setVal = (sel, v, proto = "HTMLInputElement") => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(${proto}.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  await t.click('.mcell[data-date="2026-09-21"]');
  await t.sleep(300);
  t.assert("처음엔 예시 템플릿 칩 8개", (await t.evalJs("document.querySelectorAll('.tpl-chip').length")) === 8);
  await t.evalJs(setVal('.editor input.editor-input[placeholder="제목"]', "스탠드업"));
  await t.evalJs(setVal("[data-testid=editor-location]", "https://meet.google.com/abc-defg-hij"));
  await t.evalJs(setVal("[data-testid=editor-memo]", "어제·오늘·막힘", "HTMLTextAreaElement"));
  await t.evalJs(setVal(".editor input[type=time]:nth-of-type(1)", "09:30"));
  const times = await t.evalJs("Array.from(document.querySelectorAll('.editor input[type=time]'))");
  await t.evalJs(`(() => { const els = document.querySelectorAll('.editor input[type=time]');
    for (const [el, v] of [[els[0], '09:30'], [els[1], '09:45']]) { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, v); el.dispatchEvent(new Event('input', { bubbles: true })); el.dispatchEvent(new Event('change', { bubbles: true })); } return true; })()`);
  await t.sleep(200);
  t.assert("템플릿 저장", await t.click("[data-testid=editor-save-template]"));
  await t.sleep(300);
  let st = await t.state();
  t.assert("알림 '템플릿 '스탠드업'을 저장'", /템플릿 '스탠드업'을 저장/.test(st.notice || ""), st.notice);
  const db = (await t.api("/db/settings")).settings || {};
  t.assert("eventTemplates 영속(스탠드업 교체·맨 앞·15분, 예시 포함 8개)", Array.isArray(db.eventTemplates) && db.eventTemplates[0]?.title === "스탠드업" && db.eventTemplates[0]?.minutes === 15 && db.eventTemplates[0]?.location.includes("meet") && db.eventTemplates.length === 8, JSON.stringify(db.eventTemplates?.map((x) => x.title)));
  await t.key("Escape");
  // 다른 날 새 일정 → 칩 → 채움.
  await t.click('.mcell[data-date="2026-09-22"]');
  await t.sleep(300);
  t.assert("칩 '스탠드업'(사용자 저장본)", await t.evalJs("(() => { const c = Array.from(document.querySelectorAll('.tpl-chip')).find(x => x.firstChild?.textContent === '스탠드업'); if (!c) return false; c.click(); return true; })()"));
  await t.sleep(250);
  const f = await t.evalJs(`({ title: document.querySelector('.editor input.editor-input[placeholder="제목"]').value,
    loc: document.querySelector('[data-testid=editor-location]').value, memo: document.querySelector('[data-testid=editor-memo]').value,
    date: document.querySelector('.editor input[type=date]').value, times: Array.from(document.querySelectorAll('.editor input[type=time]')).map(e => e.value),
    join: document.querySelector('[data-testid=editor-join]')?.textContent.trim() })`);
  t.assert("제목·장소·메모 채움, 날짜 유지", f.title === "스탠드업" && f.loc.includes("meet.google.com") && f.memo === "어제·오늘·막힘" && f.date === "2026-09-22", JSON.stringify(f));
  t.assert("길이 15분(09:00–09:15)·회의 참가 버튼", JSON.stringify(f.times) === JSON.stringify(["09:00", "09:15"]) && f.join === "Google Meet 참가", JSON.stringify(f));
  await t.shot("s37-template");
  await t.clickText("저장", ".editor button");
  await t.sleep(400);
  t.assert("저장 → 9/22 칩", await t.evalJs(`Array.from(document.querySelectorAll('.mlayer .chip')).some(c => c.textContent.includes('스탠드업'))`));
  // 편집(기존 일정)에는 칩 없음.
  await t.evalJs(`(() => { Array.from(document.querySelectorAll('.mlayer .chip')).find(c => c.textContent.includes('스탠드업')).click(); return true; })()`);
  await t.sleep(300);
  t.assert("기존 일정 편집엔 템플릿 칩 없음", !(await t.evalJs("!!document.querySelector('[data-testid=editor-templates]')")));
}
