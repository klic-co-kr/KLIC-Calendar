// S17 시점 상태(oss-insights #4) — 지난 블록 흐림·진행 중 블록 진행률 막대.
export const title = "시점 상태(지난 일정 흐림·진행 중 진행률)";
export const boot = { fixture: "seed" };

const setInput = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)});
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "w");
  const seed = await t.evalJs(`Array.from(document.querySelectorAll('.wblock')).map(b => ({ t: b.textContent.trim(), past: b.classList.contains('past'), op: getComputedStyle(b).opacity,
    ink: getComputedStyle(b).color, sat: getComputedStyle(b).backgroundColor }))`);
  // RSI 12 — 흐림은 투명도가 아니라 색 혼합(글자 대비 유지): 불투명 + 잉크가 본문보다 옅다.
  const bodyInk = await t.evalJs("getComputedStyle(document.body).color");
  t.assert("지난 시드 블록 = .past·색으로 가라앉음(불투명 유지)", seed.length > 0 && seed.every((b) => b.past && b.op === "1" && b.ink !== bodyInk), JSON.stringify(seed));

  // 오늘 일 뷰에서 지금 앞뒤로 드래그 생성 → 진행 중 일정.
  await t.key("t");
  await t.key("d");
  await t.sleep(300);
  const now = new Date();
  const nowMin = now.getHours() * 60 + now.getMinutes();
  const a = Math.max(0, nowMin - 40), b = Math.min(1439, nowMin + 40);
  await t.evalJs(`(() => { const g = document.querySelector('.daygrid .wtimegrid'); const r = g.getBoundingClientRect();
    const f = (type, m) => g.dispatchEvent(new MouseEvent(type, { bubbles: true, clientX: r.left + 40, clientY: r.top + m / 1440 * r.height, button: 0, buttons: type === 'mouseup' ? 0 : 1 }));
    f('mousedown', ${a}); f('mousemove', ${b}); return true; })()`);
  await t.sleep(200);
  await t.evalJs(`(() => { const g = document.querySelector('.daygrid .wtimegrid'); const r = g.getBoundingClientRect();
    g.dispatchEvent(new MouseEvent('mouseup', { bubbles: true, clientX: r.left + 40, clientY: r.top + ${b} / 1440 * r.height, button: 0, buttons: 0 })); return true; })()`);
  await t.sleep(400);
  await t.evalJs(setInput('.editor input.editor-input[placeholder="제목"]', "진행 중 집중 작업"));
  await t.sleep(150);
  await t.clickText("저장", ".editor button");
  await t.sleep(700);
  const on = await t.evalJs(`(() => { const b = Array.from(document.querySelectorAll('.daygrid .wblock')).find(x => x.textContent.includes('진행 중 집중 작업'));
    if (!b) return null; const p = b.querySelector('.wblock-progress'); return { cls: b.className, pct: p ? parseFloat(p.style.height) : null }; })()`);
  t.assert("진행 중 블록 = .ongoing", on && on.cls.includes("ongoing") && !on.cls.includes("past"), JSON.stringify(on));
  t.assert("진행률 막대 10~90%", on && on.pct > 10 && on.pct < 90, JSON.stringify(on));
  await t.shot();

  // 아젠다(RSI 4) — 진행 중 행 강조·범위 시각·오늘 배지.
  await t.key("a");
  await t.sleep(400);
  const ag = await t.evalJs(`(() => { const r = Array.from(document.querySelectorAll('.arow')).find(x => x.textContent.includes('진행 중 집중 작업'));
    return r ? { cls: r.className, time: r.querySelector('.arow-time').textContent, today: !!document.querySelector('.agroup-head.today .agroup-today') } : null; })()`);
  t.assert("아젠다 진행 중 행 = .ongoing·범위 시각·오늘 배지", ag && ag.cls.includes("ongoing") && /\d\d:\d\d–\d\d:\d\d/.test(ag.time) && ag.today, JSON.stringify(ag));
  await t.shot("s17-agenda");
}
