// S20 Google 관례 단축키(wigolo 조사) — J/K 기간 이동·C 새 일정·입력 중 억제.
export const title = "J/K 기간 이동·C 새 일정(입력 중 억제)";
export const boot = { fixture: "seed" };

export async function run(t) {
  await t.gotoDate("2026-09-16", "w");
  await t.key("j");
  let st = await t.state();
  t.assert("J = 다음 주", st.anchor === "2026-09-23", st.anchor);
  await t.key("k");
  await t.key("k");
  st = await t.state();
  t.assert("K×2 = 전 주", st.anchor === "2026-09-09", st.anchor);
  await t.key("c");
  await t.sleep(300);
  st = await t.state();
  const d = await t.evalJs("document.querySelector('.editor input[type=date]')?.value");
  t.assert("C → 새 일정 에디터(앵커 날짜)", st.editor_open && d === "2026-09-09", d);
  // 제목 입력 중 'j'는 이동이 아니다.
  await t.evalJs("(() => { const el = document.querySelector('.editor input.editor-input[placeholder=\"제목\"]'); el.focus(); el.dispatchEvent(new FocusEvent('focus')); return true; })()");
  await t.sleep(150);
  await t.key("j");
  st = await t.state();
  t.assert("입력 중 J 억제", st.anchor === "2026-09-09" && st.editor_open, st.anchor);

  await t.key("Escape");
  await t.key("Escape");
  await t.sleep(200);
  // Deskcal 관례 — PgDn/PgUp 기간 이동·Home 오늘·`/` 검색.
  await t.gotoDate("2026-09-16", "w");
  await t.key("PageDown");
  st = await t.state();
  t.assert("PgDn = 다음 주", st.anchor === "2026-09-23", st.anchor);
  await t.key("PageUp");
  await t.key("PageUp");
  st = await t.state();
  t.assert("PgUp×2 = 전 주", st.anchor === "2026-09-09", st.anchor);
  await t.key("Home");
  const today = new Date(Date.now() + 9 * 3600e3).toISOString().slice(0, 10);
  st = await t.state();
  t.assert("Home = 오늘", st.anchor === today, st.anchor);
  await t.key("/");
  await t.sleep(250);
  t.assert("/ = 검색 열림", await t.evalJs("!!document.querySelector('.search-box')"));
  await t.key("Escape");
  await t.key("?");
  await t.sleep(200);
  const help = await t.evalJs("document.querySelector('.help')?.textContent || ''");
  t.assert("? = 도움말(PgUp·Home·/ 표기)", help.includes("PgUp") && help.includes("Home") && help.includes("/"), help.slice(0, 80));
}
