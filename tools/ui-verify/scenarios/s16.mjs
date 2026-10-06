// S16 자연어 /캘린더 토큰(oss-insights #3, Fantastical 관례) — 팔레트 프리뷰 배지·
// 에디터 캘린더 프리필·저장 캘린더.
export const title = "자연어 /캘린더 토큰(프리뷰 배지·에디터 프리필·저장)";
export const boot = { fixture: "seed" };

const setInput = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)});
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;

export async function run(t) {
  // 캘린더 "업무" 추가(s9 경로).
  await t.click(".side-add");
  await t.evalJs(setInput(".cal-add-input", "업무"));
  await t.sleep(150);
  await t.clickText("추가", ".cal-add button");
  await t.sleep(400);

  await t.key("k", true);
  await t.evalJs(setInput("input.search-input", "내일 오후 3시 기획 회의 /업"));
  await t.sleep(400);
  const pv = await t.evalJs(`(() => { const h = document.querySelector('.natural-hit'); return h ? { text: h.textContent.trim(), cal: h.querySelector('.nat-cal')?.textContent.trim() } : null; })()`);
  t.assert("프리뷰에 캘린더 배지 = 업무", pv && pv.cal === "업무", JSON.stringify(pv));
  t.assert("프리뷰 제목에서 토큰 제거", pv && pv.text.includes("기획 회의") && !pv.text.includes("/업"), pv?.text);
  await t.shot("s16-palette");

  await t.click(".natural-hit");
  await t.sleep(400);
  const ed = await t.evalJs(`(() => ({ open: !!document.querySelector('.editor'),
    active: document.querySelector('.editor .cal-opt.active')?.textContent.trim(),
    title: document.querySelector('.editor input.editor-input[placeholder="제목"]')?.value,
    times: Array.from(document.querySelectorAll('.editor input[type=time]')).map(i => i.value) }))()`);
  t.assert("에디터 캘린더 = 업무", ed.open && ed.active === "업무", JSON.stringify(ed));
  t.assert("에디터 제목·시각 = 기획 회의 15:00", ed.title === "기획 회의" && ed.times[0] === "15:00", JSON.stringify(ed));

  // 저장 → 칩 색 = 업무 캘린더 색(기본과 다름).
  await t.clickText("저장", ".editor button");
  await t.sleep(600);
  const db = await t.api("/db/events");
  t.assert("DB에 저장", db.titles?.includes("기획 회의"), JSON.stringify(db.titles));

  // 토큰 불일치 → 원문 유지·배지 없음.
  await t.key("k", true);
  await t.evalJs(setInput("input.search-input", "내일 10시 점심 /없는캘"));
  await t.sleep(400);
  const nm = await t.evalJs(`(() => { const h = document.querySelector('.natural-hit'); return h ? { text: h.textContent.trim(), cal: !!h.querySelector('.nat-cal') } : null; })()`);
  t.assert("불일치 토큰 = 배지 없음·제목에 남음", nm && !nm.cal && nm.text.includes("/없는캘"), JSON.stringify(nm));
}
