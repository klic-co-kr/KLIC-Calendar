// S53 할 일 보드(칸반 3칸)·하위 할 일(한 단계)·타임블로킹 드래그(미리보기·편집기·마감 동기화).
export const title = "할 일 보드·하위 할 일·타임블로킹 드래그";
export const boot = { fixture: "seed" };

const setVal = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
const enter = (sel) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  el.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true })); return true; })()`;
const HELP = `window.__m = {
  fire(el, type, x, y) { el.dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0, buttons: type === 'mouseup' ? 0 : 1 })); },
  mid(el) { const r = el.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; },
  card(t) { return Array.from(document.querySelectorAll('.bcard')).find(c => c.dataset.task === t); },
  col(id) { return document.querySelector('.board-col[data-col="' + id + '"]'); },
  row(t) { return Array.from(document.querySelectorAll('.task-row')).find(r => r.dataset.task === t); },
}; true`;
const task = async (t, title) => (await t.state()).tasks.find((x) => x.title === title);

export async function run(t) {
  // ── 보드 ──
  await t.key("b");
  await t.sleep(500);
  t.assert("B 키 → 보드 뷰", (await t.state()).view === "board" || (await t.evalJs("!!document.querySelector('[data-testid=task-board]')")));
  const cols = await t.evalJs("Array.from(document.querySelectorAll('.board-col')).map(c => c.dataset.col + ':' + c.querySelectorAll('.bcard').length)");
  t.assert("3칸·시드 배치(할 일 2 / 진행 0 / 완료 1)", JSON.stringify(cols) === JSON.stringify(["todo:2", "doing:0", "done:1"]), JSON.stringify(cols));
  t.assert("제목 '할 일 보드'", (await t.evalJs("document.body.textContent.includes('할 일 보드')")) === true);

  // 진행 중 칸에서 바로 추가.
  await t.evalJs(setVal("[data-testid=board-add-doing]", "S53 진행 새 일"));
  await t.evalJs(enter("[data-testid=board-add-doing]"));
  await t.sleep(400);
  t.assert("진행 중 칸 추가 → doing", (await task(t, "S53 진행 새 일"))?.doing === true);

  // 마우스로 끌어 옮기기: 할 일 → 진행 중.
  await t.evalJs(HELP);
  await t.evalJs("(() => { const c = __m.card('시드 할 일 1'), p = __m.mid(c); __m.fire(c, 'mousedown', p.x, p.y); return true; })()");
  await t.sleep(150);
  t.assert("붙잡은 카드 들림(.lifted)", (await t.evalJs("__m.card('시드 할 일 1').classList.contains('lifted')")) === true);
  await t.evalJs("(() => { const c = __m.col('doing'), p = __m.mid(c); __m.fire(c, 'mouseover', p.x, p.y); __m.fire(c, 'mousemove', p.x, p.y); return true; })()");
  await t.sleep(150);
  t.assert("대상 칸 강조(.drop-on)", (await t.evalJs("__m.col('doing').classList.contains('drop-on')")) === true);
  await t.shot("s53-board-drag");
  await t.evalJs("(() => { const c = __m.col('doing'), p = __m.mid(c); __m.fire(c, 'mouseup', p.x, p.y); return true; })()");
  await t.sleep(400);
  t.assert("끌어 놓기 → 진행 중", (await task(t, "시드 할 일 1"))?.doing === true);
  t.assert("놓은 뒤 강조 해제", (await t.evalJs("document.querySelectorAll('.drop-on, .lifted').length")) === 0);

  // ▶ 버튼(키보드 경로): 진행 중 → 완료, 완료 → ◀ 진행 중.
  await t.evalJs("(() => { const b = __m.card('시드 할 일 1').querySelector('.bcard-move[aria-label^=\"완료\"]'); b.click(); return !!b; })()");
  await t.sleep(400);
  let s1 = await task(t, "시드 할 일 1");
  t.assert("▶ → 완료(진행 중 표식 꺼짐)", s1?.done === true && s1?.doing === false, JSON.stringify(s1));
  await t.evalJs(HELP);
  await t.evalJs("(() => { const b = __m.card('시드 할 일 1').querySelector('.bcard-move[aria-label^=\"진행 중\"]'); b.click(); return !!b; })()");
  await t.sleep(400);
  s1 = await task(t, "시드 할 일 1");
  t.assert("◀ → 진행 중(완료 해제)", s1?.done === false && s1?.doing === true, JSON.stringify(s1));

  // 하위 할 일: 카드의 + 하위.
  await t.evalJs(HELP);
  await t.evalJs("(() => { const b = __m.card('시드 할 일 2').querySelector('[data-testid=bcard-sub-btn]'); b.click(); return !!b; })()");
  await t.sleep(250);
  for (const sub of ["S53 하위 A", "S53 하위 B"]) {
    await t.evalJs(setVal("[data-testid=bcard-sub-input]", sub));
    await t.evalJs(enter("[data-testid=bcard-sub-input]"));
    await t.sleep(350);
  }
  t.assert("하위 2개 → parent 연결", (await task(t, "S53 하위 A"))?.parent === "시드 할 일 2" && (await task(t, "S53 하위 B"))?.parent === "시드 할 일 2");
  t.assert("하위는 카드가 아닌 카드 안 목록", (await t.evalJs("__m.card('S53 하위 A') === undefined && __m.card('시드 할 일 2').querySelectorAll('.bcard-sub').length === 2")) === true);
  await t.evalJs("(() => { const i = __m.card('시드 할 일 2').querySelector('.bcard-sub input'); i.click(); return true; })()");
  await t.sleep(400);
  await t.evalJs(HELP);
  t.assert("하위 체크 → 진행률 1/2", (await t.evalJs("__m.card('시드 할 일 2').querySelector('.bcard-frac')?.textContent")) === "1/2");
  await t.shot("s53-board");
  // 사이드바 트리: 상위 아래 들여 쓴 하위.
  const tree = await t.evalJs("Array.from(document.querySelectorAll('.taskpanel .task-row')).map(r => (r.classList.contains('sub') ? '  ' : '') + r.dataset.task)");
  const iP = tree.indexOf("시드 할 일 2");
  t.assert("사이드바: 상위 바로 아래 하위", iP >= 0 && tree[iP + 1]?.trim().startsWith("S53 하위") && tree[iP + 1].startsWith("  "), JSON.stringify(tree));

  // 다크 보드.
  await t.api("/dispatch", { cmd: "update_setting", key: "theme", value: "dark" });
  await t.sleep(400);
  await t.shot("s53-board-dark");
  await t.api("/dispatch", { cmd: "update_setting", key: "theme", value: "light" });

  // 상위 삭제 → 하위도 삭제.
  await t.evalJs(HELP);
  await t.evalJs("(() => { const b = __m.card('시드 할 일 2').querySelector('.bcard-del'); b.click(); return true; })()");
  await t.sleep(400);
  const left = (await t.state()).tasks.map((x) => x.title);
  t.assert("상위 삭제 → 하위 함께 삭제", !left.includes("시드 할 일 2") && !left.includes("S53 하위 A") && !left.includes("S53 하위 B"), JSON.stringify(left));

  // ── 타임블로킹: 사이드바 행 → 주 보기 시간 그리드 ──
  await t.gotoDate("2026-09-16", "w");
  await t.sleep(400);
  await t.evalJs(HELP);
  await t.evalJs("(() => { const r = __m.row('S53 진행 새 일'), p = __m.mid(r); __m.fire(r, 'mousedown', p.x, p.y); return true; })()");
  await t.sleep(150);
  t.assert("행 붙잡음(.dragging)·네이티브 draggable 없음", (await t.evalJs("__m.row('S53 진행 새 일').classList.contains('dragging') && !__m.row('S53 진행 새 일').hasAttribute('draggable')")) === true);
  const gridJs = (min, type) => `(() => { const g = document.querySelector('.wdaycol[data-date="2026-09-18"] .wtimegrid'); const r = g.getBoundingClientRect();
    const y = r.top + ${min} / 1440 * r.height, x = r.left + r.width / 2; const el = document.elementFromPoint(x, y); __m.fire(el, '${type}', x, y); return el.className; })()`;
  // 10:00 블록(시드) 위를 지나가도 좌표가 그리드 기준이어야 한다(블록은 포인터 통과).
  const dbgView = await t.evalJs("({ view: document.querySelector('.content')?.firstElementChild?.className, grids: document.querySelectorAll('.wtimegrid').length, cols: Array.from(document.querySelectorAll('.wdaycol')).map(c => c.dataset.date).join(',') })");
  t.assert("주 보기 시간 그리드 존재", dbgView.grids > 0, JSON.stringify(dbgView));
  const over = await t.evalJs(gridJs(14 * 60 + 20, "mousemove"));
  t.assert("그리드 위 대상은 wtimegrid(블록 통과)", String(over).includes("wtimegrid"), over);
  await t.sleep(200);
  const ghost = await t.evalJs("document.querySelector('.wdaycol[data-date=\"2026-09-18\"] .taskghost')?.textContent || null");
  t.assert("미리보기 14:00 – 15:00 + 제목", ghost && ghost.includes("14:00 – 15:00") && ghost.includes("S53 진행 새 일"), ghost);
  await t.shot("s53-timeblock-ghost");
  await t.evalJs(gridJs(14 * 60 + 20, "mouseup"));
  await t.sleep(500);
  const ed = await t.evalJs(`(() => { const e = document.querySelector('.editor'); if (!e) return null;
    return { title: e.querySelector('input[placeholder="제목"]')?.value, times: Array.from(e.querySelectorAll('input[type=time]')).map(i => i.value) }; })()`);
  t.assert("놓기 → 편집기(제목·14:00~15:00)", ed && ed.title === "S53 진행 새 일" && ed.times[0] === "14:00" && ed.times[1] === "15:00", JSON.stringify(ed));
  t.assert("미리보기 사라짐", (await t.evalJs("document.querySelectorAll('.taskghost').length")) === 0);
  await t.evalJs("(() => { const b = Array.from(document.querySelectorAll('.editor .btn.primary')).find(x => x.textContent.trim() === '저장'); b && b.click(); return !!b; })()");
  await t.sleep(600);
  const ev = await t.api("/db/events");
  t.assert("일정 생성", ev.titles.includes("S53 진행 새 일"), JSON.stringify(ev.titles));
  t.assert("할 일 마감 → 9/18", (await task(t, "S53 진행 새 일"))?.due === "2026-09-18");
  t.assert("알림 '배치했습니다'", String((await t.state()).notice || "").includes("배치했습니다"), (await t.state()).notice);

  // ── 월 칸에 놓기 → 마감만 이동 ──
  await t.gotoDate("2026-09-16", "m");
  await t.sleep(400);
  await t.evalJs(HELP);
  await t.evalJs("(() => { const r = __m.row('시드 할 일 1'), p = __m.mid(r); __m.fire(r, 'mousedown', p.x, p.y); return true; })()");
  await t.sleep(120);
  const ok = await t.evalJs(`(() => { const c = Array.from(document.querySelectorAll('.mcell')).find(x => x.querySelector('.daynum')?.textContent.trim() === '24'); if (!c) return false;
    const p = __m.mid(c); __m.fire(c, 'mouseup', p.x, p.y); return true; })()`);
  await t.sleep(400);
  t.assert("월 칸 놓기 → 마감 9/24", ok && (await task(t, "시드 할 일 1"))?.due === "2026-09-24", JSON.stringify(await task(t, "시드 할 일 1")));
  t.assert("월 칸 놓기는 편집기를 열지 않음", (await t.state()).editor_open === false);
}
