// S9 캘린더 관리 — 사이드바 추가·표시 토글·색 변경·색상 필터·일정색 반영.
export const title = "캘린더 추가·표시 토글·색 변경·색상 필터";
export const boot = { fixture: "seed" };

const NAME = "S9 업무";

const calRows = `Array.from(document.querySelectorAll('.side-cal')).map(r => ({
  name: r.querySelector('.side-cal-name')?.textContent.trim(),
  color: r.querySelector('.side-cal-swatch')?.style.background,
  visible: r.querySelector('.side-cal-check')?.checked }))`;

// 시드 칩("시드 단일 타임드")의 배경 rgb — 캘린더 색 틴트 확인용.
const seedChipBg = `(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('시드 단일 타임드')); const d = c && c.querySelector('.chip-dot'); return d ? getComputedStyle(d).backgroundColor : null; })()`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  const before = await t.evalJs(calRows);
  t.assert("기본 캘린더 1개", before.length === 1, JSON.stringify(before));
  t.assert("색상 필터 숨김(색 1개)", !(await t.evalJs("!!document.querySelector('.color-pills')")));

  // 추가 폼 — 이름·색(남색 #3F51B5) → 추가.
  t.assert("+ 버튼 → 추가 폼", await t.click(".side-add") && (await t.evalJs("!!document.querySelector('.cal-add')")));
  await t.evalJs(`(() => { const el = document.querySelector('.cal-add-input');
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(NAME)});
    el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
  await t.sleep(150);
  await t.click('.cal-add .cal-color[title="남색"]');
  t.assert("추가 클릭", await t.clickText("추가", ".cal-add button"));
  await t.sleep(400);
  const after = await t.evalJs(calRows);
  const added = after.find((r) => r.name === NAME);
  t.assert("캘린더 추가됨(남색)", after.length === 2 && added?.color === "rgb(63, 81, 181)", JSON.stringify(after));
  t.assert("추가 폼 닫힘", !(await t.evalJs("!!document.querySelector('.cal-add')")));
  const pills = await t.evalJs("Array.from(document.querySelectorAll('.color-pill .color-pill-label')).map(e => e.textContent.trim())");
  t.assert("색상 필터 = 캘린더명 2개", pills.length === 2 && pills.includes(NAME) && pills.includes("기본"), pills.join(","));

  // 기본 캘린더 색 변경(빨강) → 시드 칩 틴트가 바뀐다(일정색 = 캘린더색).
  const bg0 = await t.evalJs(seedChipBg);
  await t.evalJs("(() => { const r = Array.from(document.querySelectorAll('.side-cal')).find(x => x.textContent.includes('기본')); r.querySelector('.side-cal-swatch').click(); return true; })()");
  await t.sleep(200);
  t.assert("색 팔레트 열림", await t.evalJs("!!document.querySelector('.cal-palette.inline')"));
  await t.click('.cal-palette.inline .cal-color[title="빨강"]');
  await t.sleep(400);
  const bg1 = await t.evalJs(seedChipBg);
  const baseRow = (await t.evalJs(calRows)).find((r) => r.name === "기본");
  t.assert("기본 캘린더 색 = 빨강", baseRow?.color === "rgb(213, 0, 0)", baseRow?.color);
  t.assert("시드 칩 색이 캘린더 색을 따름", bg0 && bg1 && bg0 !== bg1, `${bg0} → ${bg1}`);

  // 색상 필터 — 새 캘린더 색만 → 기본 캘린더 칩 사라짐.
  await t.evalJs(`(() => { const p = Array.from(document.querySelectorAll('.color-pill')).find(x => x.textContent.includes(${JSON.stringify(NAME)})); p.click(); return true; })()`);
  await t.sleep(300);
  t.assert("색상 필터 적용 → 기본 칩 숨김", (await t.evalJs(seedChipBg)) === null);
  t.assert("'전체'로 필터 해제", await t.clickText("전체", ".side-add"));
  await t.sleep(300);
  t.assert("필터 해제 → 칩 복귀", (await t.evalJs(seedChipBg)) !== null);

  // 표시 토글 — 기본 끄기 → 칩 사라짐·행 취소선, 다시 켜기.
  await t.evalJs("(() => { const r = Array.from(document.querySelectorAll('.side-cal')).find(x => x.textContent.includes('기본')); r.querySelector('.side-cal-check').click(); return true; })()");
  await t.sleep(400);
  t.assert("기본 숨김 → 칩 사라짐", (await t.evalJs(seedChipBg)) === null &&
    (await t.evalJs("!!document.querySelector('.side-cal.hidden')")));
  await t.shot();
  await t.evalJs("(() => { const r = Array.from(document.querySelectorAll('.side-cal')).find(x => x.textContent.includes('기본')); r.querySelector('.side-cal-check').click(); return true; })()");
  await t.sleep(400);
  t.assert("기본 다시 표시 → 칩 복귀", (await t.evalJs(seedChipBg)) !== null);

  // 에디터 캘린더 선택지에 새 캘린더(색 점 포함).
  await t.click('.mcell[data-date="2026-09-24"]');
  await t.sleep(300);
  const opts = await t.evalJs("Array.from(document.querySelectorAll('.editor .cal-opt')).map(b => b.textContent.trim() + '|' + !!b.querySelector('.cal-opt-dot'))");
  t.assert("에디터 캘린더 선택지 2개·색 점", opts.length === 2 && opts.every((o) => o.endsWith("|true")) && opts.some((o) => o.startsWith(NAME)), opts.join(","));
}
