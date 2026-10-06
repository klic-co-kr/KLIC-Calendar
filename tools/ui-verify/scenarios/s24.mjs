// S24 편집기 팝오버 위치(클릭 지점 옆) + 일정 메모(저장·재오픈·호버 카드).
export const title = "새 일정 팝오버가 클릭 칸 옆에·메모 영속";
export const boot = { fixture: "seed" };

// 실제 마우스 순서(mousedown → mouseup → click)를 칸 중심 좌표로 재현.
const realClick = (sel) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return null;
  const r = el.getBoundingClientRect(); const x = r.left + r.width / 2, y = r.top + r.height / 2;
  for (const t of ['mousedown', 'mouseup', 'click']) el.dispatchEvent(new MouseEvent(t, { bubbles: true, clientX: x, clientY: y, button: 0 }));
  return { x, y }; })()`;
const editorRect = `(() => { const e = document.querySelector('.editor'); if (!e) return null; const r = e.getBoundingClientRect();
  return { l: r.left, t: r.top, r: r.right, b: r.bottom, w: innerWidth, h: innerHeight }; })()`;
const setVal = (sel, v, proto = "HTMLInputElement") => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(${proto}.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  // 왼쪽 칸(월요일) → 편집기가 칸 오른쪽에.
  let p = await t.evalJs(realClick('.mcell[data-date="2026-09-07"]'));
  await t.sleep(400);
  let r = await t.evalJs(editorRect);
  t.assert("왼쪽 칸 클릭 → 편집기가 클릭 지점 오른쪽 옆", r && r.l >= p.x && r.l - p.x < 40 && Math.abs(r.t - (p.y - 40)) < 60, JSON.stringify({ p, r }));
  t.assert("편집기 창 안", r.r <= r.w && r.b <= r.h && r.t >= 0, JSON.stringify(r));
  await t.shot("s24-left");
  await t.key("Escape");
  await t.sleep(200);

  // 오른쪽 끝 칸(일요일) → 넘치면 왼쪽으로 뒤집힘.
  p = await t.evalJs(realClick('.mcell[data-date="2026-09-27"]'));
  await t.sleep(400);
  r = await t.evalJs(editorRect);
  t.assert("오른쪽 칸 클릭 → 편집기가 클릭 지점 왼쪽으로 뒤집힘", r && r.r <= p.x && p.x - r.r < 40, JSON.stringify({ p, r }));
  let d = await t.evalJs("document.querySelector('.editor input[type=date]')?.value");
  t.assert("날짜 프리필 = 클릭 칸", d === "2026-09-27", d);

  // 다른 칸 클릭 → 편집기 이동·날짜 교체(재마운트).
  p = await t.evalJs(realClick('.mcell[data-date="2026-09-09"]'));
  await t.sleep(400);
  r = await t.evalJs(editorRect);
  d = await t.evalJs("document.querySelector('.editor input[type=date]')?.value");
  t.assert("다른 칸 클릭 → 새 위치·새 날짜", d === "2026-09-09" && r.l >= p.x, JSON.stringify({ d, p, r }));

  // 편집기가 떠 있는 상태에서 바로 옆 칸(가려지지 않은 쪽) 클릭 → 그 칸으로 교체.
  p = await t.evalJs(realClick('.mcell[data-date="2026-09-08"]'));
  await t.sleep(400);
  d = await t.evalJs("document.querySelector('.editor input[type=date]')?.value");
  t.assert("열린 상태에서 옆 칸 클릭 → 그 칸 편집기로 교체", d === "2026-09-08", d);
  // 바깥(툴바 제목) 클릭 → 닫힘.
  await t.evalJs(realClick(".topbar h1, .topbar .title, .view-title, .topbar"));
  await t.sleep(300);
  t.assert("바깥 클릭 → 편집기 닫힘", !(await t.evalJs("!!document.querySelector('.editor')")) && !(await t.state()).editor_open);
  // 편집기 안 클릭은 유지.
  await t.evalJs(realClick('.mcell[data-date="2026-09-09"]'));
  await t.sleep(400);
  await t.evalJs(realClick('.editor .editor-head'));
  await t.sleep(300);
  t.assert("편집기 안 클릭 → 유지", await t.evalJs("!!document.querySelector('.editor')"));

  // 메모 입력·저장.
  await t.evalJs(setVal('.editor input.editor-input[placeholder="제목"]', "S24 메모 일정"));
  t.assert("메모 칸", await t.evalJs(setVal("[data-testid=editor-memo]", "준비물: 노트북\n회의실 3층", "HTMLTextAreaElement")));
  await t.sleep(200);
  t.assert("저장", await t.clickText("저장", ".editor button"));
  await t.sleep(500);

  // 호버 카드 메모.
  await t.evalJs(`(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('S24 메모 일정'));
    const r = c.getBoundingClientRect(); c.dispatchEvent(new MouseEvent('mouseenter', { bubbles: true, clientX: r.left + 5, clientY: r.top + 5 })); return true; })()`);
  await t.sleep(300);
  const hc = await t.evalJs("document.querySelector('.hovercard .hc-memo')?.textContent");
  t.assert("호버 카드 메모 표시", hc && hc.includes("준비물: 노트북") && hc.includes("회의실 3층"), hc);

  // 재오픈 → 메모 유지.
  await t.evalJs(`(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('S24 메모 일정')); c.click(); return true; })()`);
  await t.sleep(400);
  const memo = await t.evalJs("document.querySelector('[data-testid=editor-memo]')?.value");
  t.assert("재오픈 시 메모 영속(DB)", memo === "준비물: 노트북\n회의실 3층", JSON.stringify(memo));
  await t.shot("s24-memo");

  // 키보드 C → 기본 위치(우상단).
  await t.key("Escape");
  await t.sleep(1700);
  await t.key("c");
  await t.sleep(400);
  r = await t.evalJs(editorRect);
  t.assert("키보드로 연 편집기는 우상단 고정", r && r.w - r.r < 40 && r.t < 120, JSON.stringify(r));
}
