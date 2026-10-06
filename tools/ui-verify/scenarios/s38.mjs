// S38 분기 뷰(rust-calendar Quarter · Fantastical) — Q 키·탭·3개월·일정 제목·공휴일·이동.
export const title = "분기(3개월) 뷰";
export const boot = { fixture: "seed" };

export async function run(t) {
  await t.gotoDate("2026-09-16", "q");
  let st = await t.state();
  t.assert("Q → 분기 뷰", st.view === "Quarter", st.view);
  const p = await t.evalJs(`(() => ({ title: document.querySelector('.topbar')?.textContent.includes('2026년 3분기'),
    months: Array.from(document.querySelectorAll('.qmonth-title')).map(e => e.textContent.trim()),
    tabs: Array.from(document.querySelectorAll('.topbar button')).map(b => b.textContent.trim()).filter(x => x.length <= 3),
    ev16: Array.from(document.querySelectorAll('.qcell[data-date="2026-09-16"] .qev')).map(e => e.title),
    chu: document.querySelector('.qcell[data-date="2026-09-25"]')?.classList.contains('red') }))()`);
  t.assert("제목 '2026년 3분기'·7·8·9월", p.title && p.months.join(",") === "7월,8월,9월", JSON.stringify(p));
  t.assert("분기 탭 존재", p.tabs.includes("분기"), JSON.stringify(p.tabs));
  t.assert("9/16 일정 막대 2개(툴팁 제목)", p.ev16.length === 2 && p.ev16.includes("시드 단일 타임드"), JSON.stringify(p.ev16));
  t.assert("추석 9/25 빨강", p.chu === true);
  await t.shot("s38-quarter");
  await t.key("j");
  st = await t.state();
  t.assert("J → 다음 분기", (await t.evalJs("Array.from(document.querySelectorAll('.qmonth-title')).map(e => e.textContent.trim()).join(',')")) === "10월,11월,12월");
  await t.key("k");
  await t.click('.qcell[data-date="2026-09-16"]');
  st = await t.state();
  t.assert("날짜 클릭 → 일 뷰", st.view === "Day" && st.anchor === "2026-09-16", `${st.view} ${st.anchor}`);
}
