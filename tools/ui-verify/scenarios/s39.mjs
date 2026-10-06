// S39 예시 템플릿 + 상태바 '빠른 추가' — 메뉴·다음 30분 칸 편집기·바깥 클릭 닫힘·삭제 후 사용자 목록.
export const title = "예시 템플릿·상태바 빠른 추가";
export const boot = { fixture: "seed" };

const real = (sel, type) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false; const r = el.getBoundingClientRect();
  el.dispatchEvent(new MouseEvent('${type}', { bubbles: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 })); return true; })()`;

export async function run(t) {
  t.assert("상태바 '＋ 빠른 추가' 버튼", (await t.evalJs("document.querySelector('[data-testid=sb-quick]')?.textContent.trim()")) === "＋ 빠른 추가");
  await t.click("[data-testid=sb-quick]");
  await t.sleep(200);
  const items = await t.evalJs("Array.from(document.querySelectorAll('[data-testid=sb-quick-menu] .sbq-item')).map(b => b.querySelector('.sbq-title').textContent + '|' + b.querySelector('.sbq-meta').textContent)");
  t.assert("메뉴: 빈 일정 + 예시 8종", items.length === 9 && items[0] === "빈 일정|1시간" && items.includes("스탠드업|15분") && items.includes("휴가|종일") && items.includes("집중 작업|2시간"), JSON.stringify(items));
  const inView = await t.evalJs("(() => { const r = document.querySelector('[data-testid=sb-quick-menu]').getBoundingClientRect(); return r.top >= 0 && r.bottom <= innerHeight && r.left >= 0; })()");
  t.assert("메뉴가 창 안(상태바 위로)", inView === true);
  await t.shot("s39-menu");
  // 스탠드업 → 편집기(다음 30분 칸, 15분).
  await t.clickText("스탠드업", "[data-testid=sb-quick-menu] .sbq-title");
  await t.evalJs("(() => { Array.from(document.querySelectorAll('.sbq-item')).find(b => b.textContent.includes('스탠드업'))?.click(); return true; })()");
  await t.sleep(400);
  const ed = await t.evalJs(`(() => ({ title: document.querySelector('.editor input.editor-input[placeholder="제목"]')?.value,
    times: Array.from(document.querySelectorAll('.editor input[type=time]')).map(e => e.value),
    memo: document.querySelector('[data-testid=editor-memo]')?.value, menu: !!document.querySelector('[data-testid=sb-quick-menu]') }))()`);
  const [s, e] = ed.times;
  const mins = (x) => +x.slice(0, 2) * 60 + +x.slice(3);
  t.assert("편집기: 스탠드업·30분 경계 시작·15분", ed.title === "스탠드업" && mins(s) % 30 === 0 && mins(e) - mins(s) === 15 && ed.memo.includes("오늘 할 일") && !ed.menu, JSON.stringify(ed));
  t.assert("저장", await t.clickText("저장", ".editor button"));
  await t.sleep(400);
  const n = (await t.api("/db/events")).titles.filter((x) => x === "스탠드업").length;
  t.assert("DB에 스탠드업 1건", n === 1, `n=${n}`);
  // 바깥 클릭 → 메뉴 닫힘.
  await t.click("[data-testid=sb-quick]");
  await t.sleep(150);
  await t.evalJs(real(".content", "mousedown"));
  await t.sleep(200);
  t.assert("바깥 누름 → 메뉴 닫힘", !(await t.evalJs("!!document.querySelector('[data-testid=sb-quick-menu]')")));
  // 편집기 칩에서 예시 삭제 → 사용자 목록으로 전환(7종).
  await t.click("[data-testid=sb-quick]");
  await t.sleep(150);
  await t.evalJs("(() => { Array.from(document.querySelectorAll('.sbq-item'))[0].click(); return true; })()");
  await t.sleep(300);
  await t.evalJs("(() => { const c = Array.from(document.querySelectorAll('.tpl-chip')).find(x => x.textContent.includes('병원 예약')); c.querySelector('[data-testid=tpl-del]').click(); return true; })()");
  await t.sleep(300);
  const db = (await t.api("/db/settings")).settings || {};
  t.assert("삭제 → eventTemplates 7종 저장(병원 예약 없음)", Array.isArray(db.eventTemplates) && db.eventTemplates.length === 7 && !db.eventTemplates.some((x) => x.title === "병원 예약"), JSON.stringify(db.eventTemplates?.map((x) => x.title)));
}
