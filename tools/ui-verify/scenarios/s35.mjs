// S35 근무 주(rust-calendar Work Week) — 주말 표시 끄면 주 뷰도 월~금 5열, 종일 바 클리핑.
export const title = "주 뷰 근무 주(주말 숨김)";
export const boot = { fixture: "seed" };

const probe = `(() => ({ heads: Array.from(document.querySelectorAll('.wthead .wday')).map(e => (e.dataset.label || '').slice(0, 9)),
  cols: document.querySelectorAll('.wgridrow .wdaycol').length,
  bar: (() => { const b = Array.from(document.querySelectorAll('.wbandrow .mbar')).find(x => x.textContent.includes('시드 다일 종일')); return b ? b.style.gridColumn : null; })(),
  headW: (() => { const h = document.querySelectorAll('.wthead .wday'); const c = document.querySelectorAll('.wgridrow .wdaycol'); return h.length && c.length ? [Math.round(h[0].getBoundingClientRect().width), Math.round(c[0].getBoundingClientRect().width)] : null; })() }))()`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "w");
  let p = await t.evalJs(probe);
  t.assert("기본 7열", p.heads.length === 7 && p.cols === 7, JSON.stringify(p));
  t.assert("다일 종일 9/17–19 = 목~토 3칸", p.bar === "5 / 8", p.bar);
  t.assert("설정 열기", await t.click("button[title=설정]"));
  await t.evalJs(`(() => { const t = Array.from(document.querySelectorAll('.set-tile')).find(x => x.textContent.includes('주말 표시')); t.querySelector('input').click(); return true; })()`);
  await t.sleep(300);
  await t.key("Escape");
  await t.sleep(300);
  p = await t.evalJs(probe);
  t.assert("근무 주 5열(월~금)", p.heads.length === 5 && p.cols === 5 && p.heads[0].startsWith("09/14(월)") && p.heads[4].startsWith("09/18(금)"), JSON.stringify(p.heads));
  t.assert("종일 바 클리핑 = 목~금 2칸(5/7)", p.bar === "5 / 7", p.bar);
  const caps = await t.evalJs("(() => { const b = Array.from(document.querySelectorAll('.wbandrow .mbar')).find(x => x.textContent.includes('시드 다일 종일')); return [b.classList.contains('cap-start'), b.classList.contains('cap-end')]; })()");
  t.assert("잘린 끝(토)은 캡 없음·시작(목)은 캡", caps[0] === true && caps[1] === false, JSON.stringify(caps));
  t.assert("헤더·열 폭 정렬", p.headW && Math.abs(p.headW[0] - p.headW[1]) <= 1, JSON.stringify(p.headW));
  await t.shot("s35-workweek");
  // 주 번호 표시 켜면 주 뷰 제목에 ISO 주(9/14 주 = 38주).
  await t.click("button[title=설정]");
  await t.evalJs(`(() => { const t = Array.from(document.querySelectorAll('.set-tile')).find(x => x.textContent.includes('주 번호 표시')); t.querySelector('input').click(); return true; })()`);
  await t.sleep(300);
  await t.key("Escape");
  const title = await t.evalJs("document.querySelector('.topbar')?.textContent");
  t.assert("주 뷰 제목 '· 38주'", title?.includes("2026년 9월 · 38주"), title?.slice(0, 40));
}
