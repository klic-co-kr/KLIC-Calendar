// S45 월 보기 범위(Killendar "Month zooms from one to six visible weeks") —
// 설정 '이번 주부터 N주' → 행 수·제목·이동 간격·1일 월 표기·lane 증가, 6주 복귀.
export const title = "월 보기 N주 연속";
export const boot = { fixture: "seed" };

const setSelect = (sel, v) => `(() => { const s = document.querySelector(${JSON.stringify(sel)}); if (!s) return false;
  s.value = ${JSON.stringify(v)}; s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  const lanes6 = await t.evalJs("getComputedStyle(document.querySelector('.mgrid')).getPropertyValue('--mrow-min').trim()");
  t.assert("기본 6행", (await t.evalJs("document.querySelectorAll('.mrow').length")) === 6);
  t.assert("설정 열기", await t.click("button[title=설정]"));
  t.assert("'이번 주부터 3주' 선택", await t.evalJs(setSelect("[data-testid=set-month-weeks]", "3")));
  await t.sleep(400);
  t.assert("DB monthWeeks=3", ((await t.api("/db/settings")).settings || {}).monthWeeks === 3);
  await t.click(".settings-close");
  await t.sleep(400);
  t.assert("3행", (await t.evalJs("document.querySelectorAll('.mrow').length")) === 3);
  let title = await t.evalJs("document.querySelector('.tb-title')?.textContent || ''");
  t.assert("제목 '2026년 9월 14일 – 10월 4일'", title.includes("2026년 9월 14일 – 10월 4일"), title);
  const first = await t.evalJs("document.querySelector('.mcell .daynum')?.textContent");
  t.assert("첫 칸 = 앵커 주 월요일(14)", first === "14", first);
  const oct1 = await t.evalJs("Array.from(document.querySelectorAll('.mcell .daynum')).some(e => e.textContent === '10월 1일')");
  t.assert("달 바뀌는 날 '10월 1일'", oct1 === true);
  t.assert("흐린(out) 칸 없음", (await t.evalJs("document.querySelectorAll('.mcell.out').length")) === 0);
  const lanes3 = await t.evalJs("getComputedStyle(document.querySelector('.mgrid')).getPropertyValue('--mrow-min').trim()");
  t.assert("행이 적어 lane 증가(--mrow-min 커짐)", parseInt(lanes3) > parseInt(lanes6), `${lanes6} → ${lanes3}`);
  const chips = await t.evalJs("Array.from(document.querySelectorAll('.chip-title, .mbar')).map(e => e.textContent).join('|')");
  t.assert("시드 일정 표시", chips.includes("시드 단일 타임드") && chips.includes("시드 다일 종일"), chips);
  await t.shot("s45-3weeks");
  // 쓰기 후 재조회도 N주 창(회귀) — 10/12 이후 일정을 만들고 다른 쓰기를 해도 남아 있어야 한다.
  await t.key("ArrowRight");
  await t.sleep(300);
  await t.evalJs("(() => { const c = Array.from(document.querySelectorAll('.mcell')).find(x => x.querySelector('.daynum')?.textContent.trim() === '20'); if (!c) return false; c.click(); return true; })()");
  await t.sleep(400);
  await t.evalJs(`(() => { const el = document.querySelector('.editor input[placeholder="제목"]'); if (!el) return false;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, 'S45 먼 주');
    el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
  await t.evalJs("(() => { const b = Array.from(document.querySelectorAll('.editor .btn.primary')).find(x => x.textContent.trim() === '저장'); b && b.click(); return !!b; })()");
  await t.sleep(600);
  const far = await t.evalJs("Array.from(document.querySelectorAll('.chip-title')).some(e => e.textContent.includes('S45 먼 주'))");
  const dbg = await t.api("/db/events");
  t.assert("10/20 새 일정 표시(N주 창 재조회)", far === true, JSON.stringify({ titles: dbg.titles, st: (await t.state()).editor_open, err: (await t.state()).notice }));
  await t.key("ArrowLeft");
  await t.sleep(300);
  // 이동 = 3주.
  await t.key("ArrowRight");
  await t.sleep(300);
  t.assert("→ 3주 뒤 앵커", (await t.state()).anchor === "2026-10-07");
  title = await t.evalJs("document.querySelector('.tb-title')?.textContent || ''");
  t.assert("제목 '10월 5일 – 10월 25일'", title.includes("2026년 10월 5일 – 10월 25일"), title);
  await t.key("ArrowLeft");
  await t.sleep(300);
  t.assert("← 복귀", (await t.state()).anchor === "2026-09-16");
  // RSI 16 — 미니 달력에 본 화면 범위(3주 = 21칸) 띠.
  t.assert("미니 inview 21칸", (await t.evalJs("document.querySelectorAll('.mini-cell.inview').length")) === 21);
  await t.key("w");
  await t.sleep(300);
  t.assert("주 보기 → 미니 inview 7칸", (await t.evalJs("document.querySelectorAll('.mini-cell.inview').length")) === 7);
  await t.key("m");
  // 6주로 되돌리기.
  await t.api("/dispatch", { cmd: "update_setting", key: "monthWeeks", value: 6 });
  await t.sleep(400);
  t.assert("6주 복귀 = 6행·달력 월 제목", (await t.evalJs("document.querySelectorAll('.mrow').length")) === 6
    && (await t.evalJs("document.querySelector('.tb-title')?.textContent || ''")).includes("2026년 9월"));
  t.assert("달력 월 → 미니 띠 없음", (await t.evalJs("document.querySelectorAll('.mini-cell.inview').length")) === 0);
}
