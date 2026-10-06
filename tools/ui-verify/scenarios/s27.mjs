// S27 할 일 이월(Deskcal) — 지난 마감 경고·오늘로 옮기기·월 셀 할 일 배지.
export const title = "지난 할 일 오늘로 옮기기·월 셀 할 일 배지";
export const boot = { fixture: "seed" };

const badge = (date) => `document.querySelector('.mcell[data-date="${date}"] [data-testid=mtask]')?.textContent.trim() ?? null`;

export async function run(t) {
  const today = (await t.state()).anchor; // 부팅 앵커 = 오늘
  await t.gotoDate("2026-09-16", "m");
  // 시드 할 일 마감 9/18(미완료 2·완료 1).
  t.assert("9/18 셀 배지 ☐ 2(완료 제외)", (await t.evalJs(badge("2026-09-18"))) === "☐ 2");
  const dues = await t.evalJs("Array.from(document.querySelectorAll('.task-due')).map(e => e.textContent.trim() + (e.classList.contains('overdue') ? '!' : ''))");
  const past = today > "2026-09-18";
  t.assert("지난 마감 빨강(완료 행 제외)", !past || dues.filter((x) => x.endsWith("!")).length === 2, dues.join(","));
  if (!past) return;
  const banner = await t.evalJs("document.querySelector('[data-testid=task-rollover]')?.textContent.trim()");
  t.assert("이월 배너 '지난 할 일 2개'", banner?.startsWith("지난 할 일 2개"), banner);
  t.assert("오늘로 옮기기", await t.clickText("오늘로 옮기기", ".task-rollover-btn"));
  await t.sleep(500);
  const st = await t.state();
  t.assert("알림 바", /지난 할 일 2개를 오늘로/.test(st.notice || ""), st.notice);
  t.assert("배너 사라짐", !(await t.evalJs("!!document.querySelector('[data-testid=task-rollover]')")));
  const dues2 = await t.evalJs("Array.from(document.querySelectorAll('.task-due')).map(e => e.textContent.trim())");
  t.assert("미완료 마감 = 오늘, 완료는 09/18 유지", dues2.filter((x) => x === "오늘").length === 2 && dues2.includes("09/18"), dues2.join(","));
  await t.key("t");
  await t.sleep(300);
  t.assert("월 셀 배지 이동(9/18 없음·오늘 ☐ 2)", (await t.evalJs(badge("2026-09-18"))) === null && (await t.evalJs(badge(today))) === "☐ 2");
  await t.shot("s27-rollover");
  // 배지 클릭 → 그 날 일 뷰.
  await t.click(`.mcell[data-date="${today}"] [data-testid=mtask]`);
  const s2 = await t.state();
  t.assert("배지 클릭 → 일 뷰·그 날", s2.view === "Day" && s2.anchor === today && !s2.editor_open, `${s2.view} ${s2.anchor} ${s2.editor_open}`);
}
