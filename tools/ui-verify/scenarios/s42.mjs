// S42 알림·설정 버튼 타이틀바 이동 — 창 버튼 왼쪽, 클릭 동작, 드래그/더블클릭(최대화) 비전파.
export const title = "타이틀바 알림·설정 버튼";
export const boot = { fixture: "seed" };

const dbl = (sel) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); const r = el.getBoundingClientRect();
  const o = { bubbles: true, clientX: r.left + 5, clientY: r.top + 5, button: 0, detail: 2 };
  el.dispatchEvent(new MouseEvent('mousedown', o)); el.dispatchEvent(new MouseEvent('mouseup', o));
  el.dispatchEvent(new MouseEvent('click', o)); el.dispatchEvent(new MouseEvent('dblclick', o)); return true; })()`;

export async function run(t) {
  const lay = await t.evalJs(`(() => { const tb = document.querySelector('.titlebar');
    const q = (s) => tb.querySelector(s)?.getBoundingClientRect();
    const bell = q('button[title=알림]'), set = q('button[title=설정]'), min = q('button[title=최소화]');
    return { inTitle: !!bell && !!set, inTop: !!document.querySelector('.topbar button[title=설정], .topbar button[title=알림]'),
      order: bell && set && min ? bell.right <= set.left + 1 && set.right < min.left : false,
      sameRow: bell && min ? Math.abs((bell.top + bell.bottom) / 2 - (min.top + min.bottom) / 2) < 2 : false,
      h: tb.getBoundingClientRect().height }; })()`);
  t.assert("알림·설정이 타이틀바에(툴바에서는 제거)", lay.inTitle && !lay.inTop, JSON.stringify(lay));
  t.assert("순서: 알림 · 설정 | 최소화 — 같은 줄", lay.order && lay.sameRow, JSON.stringify(lay));
  t.assert("타이틀바 높이 유지(34px)", lay.h === 34, `h=${lay.h}`);
  // 설정 클릭 → 패널.
  t.assert("설정 클릭 → 설정 창", (await t.click(".titlebar button[title=설정]")) && (await t.state()).settings_open);
  await t.key("Escape");
  // 알림 클릭 → 드롭다운(창 안·본문 위).
  await t.click(".titlebar button[title=알림]");
  const bp = await t.evalJs(`(() => { const p = document.querySelector('.bell-panel'); if (!p) return null; const r = p.getBoundingClientRect();
    const top = document.elementFromPoint(r.left + r.width / 2, r.top + 20); return { right: r.right <= innerWidth, onTop: !!top?.closest('.bell-panel') }; })()`);
  t.assert("알림 드롭다운 — 창 안·다른 요소 위", bp?.right && bp.onTop, JSON.stringify(bp));
  await t.evalJs("(() => { document.querySelector('.bell-backdrop')?.click(); return true; })()");
  // 더블클릭이 창 최대화로 번지지 않음(타이틀바 ondoubleclick 비전파).
  const w0 = await t.evalJs("[window.innerWidth, window.innerHeight]");
  await t.evalJs(dbl(".titlebar button[title=설정]"));
  await t.sleep(500);
  await t.key("Escape");
  const w1 = await t.evalJs("[window.innerWidth, window.innerHeight]");
  t.assert("설정 버튼 더블클릭 → 창 크기 그대로(최대화 안 함)", JSON.stringify(w0) === JSON.stringify(w1), `${w0} → ${w1}`);
  // 대조군 — 타이틀바 빈 곳 더블클릭은 최대화(핸들러가 살아 있음을 증명), 다시 더블클릭으로 복원.
  await t.evalJs(dbl(".titlebar .tbar-name"));
  let w2 = w1;
  for (let i = 0; i < 10 && JSON.stringify(w2) === JSON.stringify(w1); i++) { await t.sleep(200); w2 = await t.evalJs("[window.innerWidth, window.innerHeight]"); }
  t.assert("대조: 빈 타이틀바 더블클릭 → 최대화(크기 변화)", JSON.stringify(w2) !== JSON.stringify(w1), `${w1} → ${w2}`);
  await t.evalJs(dbl(".titlebar .tbar-name"));
  await t.sleep(800);
  await t.shot("s42-titlebar");
}
