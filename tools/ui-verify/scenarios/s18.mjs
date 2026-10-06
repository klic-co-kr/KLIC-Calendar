// S18 연 뷰(oss-insights #5) — Y 전환·12개월·일정 수 음영·날짜 클릭 → 일 뷰·달 제목 → 월 뷰·←/→ 연 단위.
export const title = "연 뷰(12개월·음영·클릭 이동·연 단위 이동)";
export const boot = { fixture: "seed" };

export async function run(t) {
  await t.gotoDate("2026-09-16", "y");
  let st = await t.state();
  t.assert("y → Year", st.view === "Year", st.view);
  const g = await t.evalJs(`(() => ({
    months: document.querySelectorAll('.ymonth').length,
    title: document.querySelector('.topbar')?.textContent.includes('2026년') && !document.querySelector('.topbar')?.textContent.includes('2026년 9월'),
    cell16: document.querySelector('.ycell[data-date="2026-09-16"]')?.className,
    cell15: document.querySelector('.ycell[data-date="2026-09-15"]')?.className,
    tip: document.querySelector('.ycell[data-date="2026-09-16"]')?.title,
    tab: document.querySelector('.tab.active')?.textContent.trim() }))()`);
  t.assert("12개월 그리드", g.months === 12, g.months);
  t.assert("제목 = 2026년", g.title);
  t.assert("탭 활성 = 연", g.tab === "연", g.tab);
  t.assert("9/16 (시드 2건) = h2 음영", g.cell16?.includes("h2"), g.cell16);
  t.assert("9/15 (일정 없음) = h0", g.cell15?.includes("h0"), g.cell15);
  t.assert("툴팁 = 일정 수", g.tip?.includes("일정 2개"), g.tip);
  await t.shot();

  await t.key("ArrowLeft");
  await t.sleep(300);
  st = await t.state();
  t.assert("← = 한 해 전", st.anchor.startsWith("2025-"), st.anchor);
  await t.key("ArrowRight");
  await t.sleep(300);

  await t.click('.ycell[data-date="2026-09-16"]');
  await t.sleep(300);
  st = await t.state();
  t.assert("날짜 클릭 → 일 뷰·9/16", st.view === "Day" && st.anchor === "2026-09-16", `${st.view} ${st.anchor}`);

  await t.key("y");
  await t.sleep(300);
  await t.evalJs("(() => { const b = Array.from(document.querySelectorAll('.ymonth-title')).find(x => x.textContent.trim() === '3월'); b.click(); return true; })()");
  await t.sleep(300);
  st = await t.state();
  t.assert("달 제목 → 월 뷰·3월", st.view === "Month" && st.anchor.startsWith("2026-03"), `${st.view} ${st.anchor}`);
}
