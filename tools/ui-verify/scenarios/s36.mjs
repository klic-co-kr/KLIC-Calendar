// S36 진행 중 다일 종일 바(rust-calendar 리본 진행 표시) — 경과 음영·"N/M일째".
export const title = "진행 중 다일 종일 바 진행 표시";
export const boot = { fixture: "seed" };

const setVal = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
const fire = (date, type) => `(() => { const c = document.querySelector('.mcell[data-date="${date}"]'); const r = c.getBoundingClientRect();
  c.dispatchEvent(new MouseEvent('${type}', { bubbles: true, clientX: r.left + 20, clientY: r.top + 40, button: 0, buttons: '${type}' === 'mouseup' ? 0 : 1 })); return true; })()`;

export async function run(t) {
  const today = (await t.state()).anchor;
  const plus = (n) => new Date(Date.parse(today) + n * 86400e3).toISOString().slice(0, 10);
  const [a, b] = [plus(-1), plus(1)]; // 3일(어제~내일) — 같은 주면 한 조각
  await t.gotoDate(today, "m");
  await t.evalJs(fire(a, "mousedown"));
  await t.evalJs(fire(b, "mouseenter"));
  await t.evalJs(fire(b, "mouseup"));
  await t.sleep(400);
  t.assert("범위 드래그 → 종일 편집기", await t.evalJs("!!document.querySelector('.editor')"));
  await t.evalJs(setVal('.editor input.editor-input[placeholder="제목"]', "S36 출장"));
  await t.clickText("저장", ".editor button");
  await t.sleep(500);
  const bars = await t.evalJs(`Array.from(document.querySelectorAll('.mlayer .mbar')).filter(b => b.textContent.includes('S36 출장')).map(b => ({ t: b.textContent.trim(), inprog: b.classList.contains('inprog'), prog: b.style.getPropertyValue('--prog') }))`);
  t.assert("진행 중 바 표시·'2/3일째'", bars.length >= 1 && bars.every((x) => x.inprog) && bars[0].t.includes("2/3일째"), JSON.stringify(bars));
  const first = bars[0];
  t.assert("경과 비율 >0·<100%", parseFloat(first.prog) > 0 && parseFloat(first.prog) < 100, first.prog);
  await t.shot("s36-progress");
  // 상태바 폴백 — 시간 일정이 없으면 "오늘 종일 · S36 출장 (2/3일째)".
  let sb = null;
  for (let i = 0; i < 12 && !sb; i++) { await t.sleep(250); sb = await t.evalJs("document.querySelector('[data-testid=sb-allday]')?.textContent.trim() ?? null"); }
  t.assert("상태바 '오늘 종일 · S36 출장 (2/3일째)'", sb === "오늘 종일 · S36 출장 (2/3일째)", sb);
  // 주 뷰 종일 밴드도 같은 진행 표시.
  await t.key("w");
  await t.sleep(300);
  const wb = await t.evalJs(`Array.from(document.querySelectorAll('.wbandrow .mbar')).filter(b => b.textContent.includes('S36 출장')).map(b => ({ t: b.textContent.trim(), inprog: b.classList.contains('inprog') }))`);
  t.assert("주 뷰 밴드 진행 표시·'2/3일째'", wb.length >= 1 && wb.every((x) => x.inprog) && wb[0].t.includes("2/3일째"), JSON.stringify(wb));
  await t.key("m");
  // 끝난 다일(시드 9/17–19)은 진행 표시 없음.
  await t.gotoDate("2026-09-16", "m");
  const seed = await t.evalJs(`Array.from(document.querySelectorAll('.mlayer .mbar')).filter(b => b.textContent.includes('시드 다일 종일')).map(b => b.classList.contains('inprog'))`);
  t.assert("지난 다일 종일은 진행 표시 없음", seed.length > 0 && seed.every((x) => !x), JSON.stringify(seed));
}
