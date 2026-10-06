// S13 일 뷰 시간 그리드 — 블록 배치·나란히 lane·시각선·빈 시간 클릭 생성.
export const title = "일 뷰 시간 그리드(블록·겹침 lane·시각선·클릭 생성)";
export const boot = { fixture: "seed" };

export async function run(t) {
  await t.gotoDate("2026-09-16", "d");
  const g = await t.evalJs(`(() => ({
    hours: document.querySelectorAll('.daygrid .whour').length,
    blocks: Array.from(document.querySelectorAll('.daygrid .wblock')).map(b => ({ t: b.textContent.trim(), top: parseFloat(b.style.top), l: b.getBoundingClientRect().left, r: b.getBoundingClientRect().right })),
    band: Array.from(document.querySelectorAll('.dayband .chip')).map(c => c.textContent.trim()),
    now: document.querySelectorAll('.daygrid .nowline').length }))()`);
  t.assert("24시간 거터", g.hours === 24, `hours=${g.hours}`);
  const a = g.blocks.find((b) => b.t.includes("시드 단일 타임드"));
  const b = g.blocks.find((x) => x.t.includes("시드 겹침 타임드"));
  t.assert("10:00 블록 top%", a && Math.abs(a.top - (600 / 1440) * 100) < 0.01, JSON.stringify(a));
  t.assert("겹침 = 나란히(겹치지 않음)", a && b && a.r <= b.l + 1, `${a?.r} vs ${b?.l}`);
  t.assert("과거 날짜엔 시각선 없음", g.now === 0);

  await t.key("t");
  await t.sleep(300);
  t.assert("오늘 → 시각선 1개", (await t.evalJs("document.querySelectorAll('.daygrid .nowline').length")) === 1);

  // 빈 시간 클릭(14:00 부근) → 에디터 14:00~15:00.
  const ok = await t.evalJs(`(() => { const g = document.querySelector('.daygrid .wtimegrid'); const r = g.getBoundingClientRect();
    const y = r.top + (14 * 60 + 5) / 1440 * r.height; const el = document.elementFromPoint(r.left + r.width * 0.5, y);
    if (!el) return 'none'; const o = { bubbles: true, clientX: r.left + r.width * 0.5, clientY: y, button: 0 };
    el.dispatchEvent(new MouseEvent('mousedown', { ...o, buttons: 1 })); return el.className; })()`);
  await t.sleep(150);
  await t.evalJs(`(() => { const g = document.querySelector('.daygrid .wtimegrid'); const r = g.getBoundingClientRect();
    const y = r.top + (14 * 60 + 5) / 1440 * r.height; g.dispatchEvent(new MouseEvent('mouseup', { bubbles: true, clientX: r.left + r.width * 0.5, clientY: y, button: 0, buttons: 0 })); return true; })()`);
  await t.sleep(400);
  const times = await t.evalJs("Array.from(document.querySelectorAll('.editor input[type=time]')).map(i => i.value)");
  t.assert("빈 시간 클릭 → 14:00~15:00 에디터", (await t.state()).editor_open && times[0] === "14:00" && times[1] === "15:00",
    `${ok} ${JSON.stringify(times)}`);
  await t.shot();

  // RSI — 현재 시각으로 스크롤돼도 날짜 헤더는 상단 고정.
  await t.evalJs("(() => { const c = document.querySelector('.content'); c.scrollTop = 600; return true; })()");
  await t.sleep(200);
  const hd = await t.evalJs("(() => { const h = document.querySelector('.dayhead').getBoundingClientRect(); const c = document.querySelector('.content').getBoundingClientRect(); return { top: h.top - c.top, pos: getComputedStyle(document.querySelector('.dayhead')).position }; })()");
  t.assert("스크롤 중 일 헤더 고정(sticky, 상단)", hd.pos === "sticky" && hd.top >= -12 && hd.top < 20, JSON.stringify(hd));
}
