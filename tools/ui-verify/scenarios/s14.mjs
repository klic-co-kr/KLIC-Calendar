// S14 일정 호버 상세 카드 + 클릭 편집 — 월 칩·다일 바·주 블록·아젠다.
export const title = "호버 상세 카드·클릭 편집(월·주·아젠다)";
export const boot = { fixture: "seed" };

const hover = (sel, text) => `(() => { const el = Array.from(document.querySelectorAll(${JSON.stringify(sel)})).find(x => x.textContent.includes(${JSON.stringify(text)}));
  if (!el) return null; const r = el.getBoundingClientRect(); const o = { bubbles: false, clientX: r.left + 20, clientY: r.top + 6 };
  el.dispatchEvent(new MouseEvent('mouseenter', o)); return [r.left + 20, r.top + 6]; })()`;
const leave = (sel, text) => `(() => { const el = Array.from(document.querySelectorAll(${JSON.stringify(sel)})).find(x => x.textContent.includes(${JSON.stringify(text)})); el && el.dispatchEvent(new MouseEvent('mouseleave', { bubbles: false })); return !!el; })()`;
const card = "(() => { const h = document.querySelector('.hovercard'); if (!h) return null; const r = h.getBoundingClientRect(); return { text: h.innerText, l: r.left, t: r.top, r: r.right, b: r.bottom, pe: getComputedStyle(h).pointerEvents, vw: innerWidth, vh: innerHeight }; })()";

async function check(t, where, sel, text, expectLine) {
  const pt = await t.evalJs(hover(sel, text));
  await t.sleep(300);
  const c = await t.evalJs(card);
  t.assert(`${where}: 호버 → 상세 카드`, pt && c && c.text.includes(text) && c.text.includes(expectLine), JSON.stringify(c));
  t.assert(`${where}: 카드는 포인터 옆·화면 안`, c && c.l >= 0 && c.t >= 0 && c.r <= c.vw && c.b <= c.vh && Math.abs(c.l - pt[0]) < 300, JSON.stringify({ pt, c }));
  t.assert(`${where}: 카드가 클릭을 가로채지 않음`, c?.pe === "none");
  await t.evalJs(leave(sel, text));
  await t.sleep(200);
  t.assert(`${where}: 벗어나면 카드 사라짐`, (await t.evalJs(card)) === null);
}

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  await check(t, "월 칩", ".mlayer .chip", "시드 단일 타임드", "10:00");
  await check(t, "월 다일 바", ".mlayer .mbar", "시드 다일 종일", "종일");
  await t.evalJs(hover(".mlayer .chip", "시드 단일 타임드"));
  await t.sleep(300);
  await t.shot();
  // 클릭 → 편집기(제목 프리필), 카드 닫힘.
  await t.evalJs("(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('시드 단일 타임드')); c.click(); return true; })()");
  await t.sleep(400);
  const title = await t.evalJs("document.querySelector('.editor input.editor-input')?.value ?? null");
  const head = await t.evalJs("document.querySelector('.editor .editor-head strong')?.textContent ?? null");
  t.assert("클릭 → 일정 편집 열림(제목 프리필)", (await t.state()).editor_open && title === "시드 단일 타임드" && head === "일정 편집", `${head} ${title}`);
  t.assert("편집 열리면 카드 닫힘", (await t.evalJs(card)) === null);
  await t.key("Esc");
  t.assert("Esc → 편집기 닫힘", !(await t.state()).editor_open);

  await t.key("w");
  await check(t, "주 블록", ".wblock", "시드 겹침 타임드", "10:30");
  // 색 스트라이프(좌측 두꺼운 보더) 금지 — 면 음영으로 입체감(사용자 결정 2026-09-30).
  const stripe = await t.evalJs(`(() => { const b = document.querySelector('.wblock'); const cs = getComputedStyle(b);
    return { left: cs.borderLeftWidth, right: cs.borderRightWidth, inset: cs.boxShadow.includes('inset'), trans: cs.transitionTimingFunction }; })()`);
  t.assert("주 블록: 좌측 스트라이프 없음·우측 안쪽 음영", stripe.left === stripe.right && stripe.inset, JSON.stringify(stripe));
  t.assert("주 블록: 스프링 모션(오버슈트 베지어)", stripe.trans.includes("1.56"), stripe.trans);
  await t.evalJs(hover(".wblock", "시드 겹침 타임드"));
  await t.sleep(400);
  const hc = await t.evalJs("(() => { const cs = getComputedStyle(document.querySelector('.hovercard')); return { l: cs.borderLeftWidth, r: cs.borderRightWidth, inset: cs.boxShadow.includes('inset'), tf: cs.transform }; })()");
  t.assert("호버 카드: 균일 보더·우측 음영·진입 완료", hc.l === hc.r && hc.inset && hc.tf === "none", JSON.stringify(hc));
  await t.evalJs(leave(".wblock", "시드 겹침 타임드"));
  await t.key("a");
  await t.gotoDate("2026-09-16", "a");
  await check(t, "아젠다 행", ".arow", "시드 단일 타임드", "10:00");
  await t.evalJs("(() => { document.querySelector('.arow').click(); return true; })()");
  await t.sleep(300);
  t.assert("아젠다 클릭 → 편집기", (await t.state()).editor_open);
}
