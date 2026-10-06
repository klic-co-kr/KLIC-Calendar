// S15 시간 그리드 드래그(oss-insights #1·#2) — 범위 생성·블록 이동·하단 리사이즈.
// 실물 dioxus 핸들러에 좌표 있는 MouseEvent(buttons=1)를 순서대로 흘린다.
export const title = "시간 그리드 드래그(범위 생성·블록 이동·리사이즈·반복 잠금)";
export const boot = null;

/** 페이지 헬퍼 — 열 날짜·분 → 좌표, 좌표 지점의 요소에 마우스 이벤트. */
const HELP = `window.__g = {
  col(date) { return document.querySelector('.wdaycol[data-date="' + date + '"] .wtimegrid'); },
  pt(date, min) { const r = this.col(date).getBoundingClientRect(); return { x: r.left + r.width * 0.3, y: r.top + min / 1440 * r.height }; },
  fire(type, x, y, target) { const el = target || document.elementFromPoint(x, y);
    el.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0, buttons: type === 'mouseup' || type === 'click' ? 0 : 1 }));
    return el.className; },
  block(title) { return Array.from(document.querySelectorAll('.wblock')).find(b => b.textContent.includes(title)); },
  info(title) { const b = this.block(title); if (!b) return null; const c = b.closest('.wdaycol');
    return { date: c && c.dataset.date, top: parseFloat(b.style.top), height: parseFloat(b.style.height), cls: b.className, text: b.textContent.trim() }; },
}; true`;

export async function run(t) {
  const ev = (js) => t.evalJs(`(() => { ${js} })()`);
  const step = async (js) => { const r = await ev(js); await t.sleep(160); return r; };
  const dir = t.tempDir();
  await t.startApp({ dataDir: dir, fixture: "seed" });
  await t.gotoDate("2026-09-16", "w");
  await t.evalJs(HELP);

  // ① 빈 시간 드래그 생성 — 9/17 13:05 → 14:50 = 13:00~15:00.
  await step(`const p = __g.pt('2026-09-17', 13*60+5); return __g.fire('mousedown', p.x, p.y);`);
  await step(`const p = __g.pt('2026-09-17', 14*60); return __g.fire('mousemove', p.x, p.y);`);
  await step(`const p = __g.pt('2026-09-17', 14*60+50); return __g.fire('mousemove', p.x, p.y);`);
  const ghost = await ev(`const g = document.querySelector('.wdaycol[data-date="2026-09-17"] .wghost'); return g ? g.textContent.trim() : null;`);
  t.assert("드래그 중 미리보기 = 13:00 – 15:00", ghost && ghost.startsWith("13:00 – 15:00"), ghost);
  t.assert("드래그 중 컨테이너 .gdrag", await ev(`return !!document.querySelector('.wtimebody.gdrag');`));
  await step(`const p = __g.pt('2026-09-17', 14*60+50); return __g.fire('mouseup', p.x, p.y);`);
  await t.sleep(300);
  const times = await t.evalJs("Array.from(document.querySelectorAll('.editor input[type=time]')).map(i => i.value)");
  t.assert("놓기 → 에디터 13:00~15:00", (await t.state()).editor_open && times[0] === "13:00" && times[1] === "15:00", JSON.stringify(times));
  t.assert("놓으면 미리보기 사라짐", !(await ev(`return !!document.querySelector('.wghost');`)));
  await t.key("Escape");
  await t.sleep(250);

  // ② 블록 이동 — 시드 단일 타임드(9/16 10:00) → 9/18 15:00.
  const before = await ev(`return __g.info('시드 단일 타임드');`);
  t.assert("이동 대상 블록 = 9/16 10:00·movable", before && before.date === "2026-09-16" && before.cls.includes("movable"), JSON.stringify(before));
  const dur = before ? before.height / 100 * 1440 : 60;
  // 블록 상단에서 14분 지점(10px)을 잡는다.
  await step(`const b = __g.block('시드 단일 타임드'); const r = b.getBoundingClientRect(); window.__gy = r.top + 10;
    return __g.fire('mousedown', r.left + 8, r.top + 10, b);`);
  await step(`const b = __g.block('시드 단일 타임드'); const r = b.getBoundingClientRect(); return __g.fire('mousemove', r.left + 8, window.__gy + 12, b);`);
  await step(`const p = __g.pt('2026-09-18', 15*60+14); return __g.fire('mousemove', p.x, p.y);`);
  t.assert("이동 중 원본 흐림(.lifted)", await ev(`return !!document.querySelector('.wblock.lifted');`));
  const mg = await ev(`const g = document.querySelector('.wdaycol[data-date="2026-09-18"] .wghost'); return g ? g.textContent.trim() : null;`);
  t.assert("이동 미리보기 = 9/18 15:00", mg && mg.startsWith("15:00"), mg);
  await t.shot("s15-moving");
  await step(`const p = __g.pt('2026-09-18', 15*60+14); return __g.fire('mouseup', p.x, p.y);`);
  await t.sleep(500);
  const after = await ev(`return __g.info('시드 단일 타임드');`);
  t.assert("놓기 → 9/18 15:00 블록(길이 보존)", after && after.date === "2026-09-18" && Math.abs(after.top - 900 / 1440 * 100) < 0.01
    && Math.abs(after.height / 100 * 1440 - dur) < 0.5, JSON.stringify(after));
  t.assert("이동 후 에디터·상세 안 열림", !(await t.state()).editor_open);

  // ③ 하단 리사이즈 — 끝을 17:10으로 → 17:15(올림 스냅).
  await step(`const h = __g.block('시드 단일 타임드').querySelector('.wblock-resize'); const r = h.getBoundingClientRect();
    return __g.fire('mousedown', r.left + r.width / 2, r.top + 2, h);`);
  await step(`const p = __g.pt('2026-09-18', 17*60+10); return __g.fire('mousemove', p.x, p.y);`);
  await step(`const p = __g.pt('2026-09-18', 17*60+10); return __g.fire('mouseup', p.x, p.y);`);
  await t.sleep(500);
  const rs = await ev(`return __g.info('시드 단일 타임드');`);
  t.assert("리사이즈 → 15:00~17:15", rs && Math.abs(rs.height / 100 * 1440 - 135) < 0.5 && Math.abs(rs.top - 900 / 1440 * 100) < 0.01, JSON.stringify(rs));

  // ④ 반복 일정은 잠금 — 손잡이·movable 없음, 끌어도 제자리.
  const rec = await ev(`const b = __g.block('시드 주간 반복'); return b ? { cls: b.className, h: !!b.querySelector('.wblock-resize') } : null;`);
  t.assert("반복 일정 = 이동·리사이즈 불가", rec && !rec.cls.includes("movable") && !rec.h, JSON.stringify(rec));

  // ⑤ 움직이지 않은 누름 → 클릭 = 편집기(기존 규약 유지).
  await step(`const b = __g.block('시드 겹침 타임드'); const r = b.getBoundingClientRect(); __g.fire('mousedown', r.left + 8, r.top + 8, b);
    __g.fire('mouseup', r.left + 8, r.top + 8, b); return __g.fire('click', r.left + 8, r.top + 8, b);`);
  await t.sleep(400);
  t.assert("제자리 누름 → 클릭 편집", (await t.state()).editor_open);
  await t.key("Escape");
  await t.sleep(200);

  // ⑥ 재기동 잔존 — DB 반영.
  await t.startApp({ dataDir: dir });
  await t.gotoDate("2026-09-16", "w");
  await t.evalJs(HELP);
  const again = await ev(`return __g.info('시드 단일 타임드');`);
  t.assert("재기동 후 9/18 15:00~17:15 유지", again && again.date === "2026-09-18" && Math.abs(again.height / 100 * 1440 - 135) < 0.5, JSON.stringify(again));
  await t.shot();
}
