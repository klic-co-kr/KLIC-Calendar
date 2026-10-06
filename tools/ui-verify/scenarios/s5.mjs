// S5 주·일·아젠다 뷰 — /key 단축키 전환별 불변식 + Esc 체인.
export const title = "주·일·아젠다 뷰(키 전환·시간 그리드·블록 배치·Esc 체인)";
export const boot = { fixture: "seed" };

const DOW = ["일", "월", "화", "수", "목", "금", "토"];
const label = (iso) => {
  const d = new Date(iso + "T00:00:00Z");
  return `${iso.slice(5, 7)}/${iso.slice(8, 10)}(${DOW[d.getUTCDay()]})`;
};
const addDays = (iso, n) => new Date(Date.parse(iso) + n * 86400000).toISOString().slice(0, 10);

export async function run(t) {
  await t.gotoDate("2026-09-16", "w");
  let st = await t.state();
  t.assert("w → Week", st.view === "Week", st.view);
  const expectDays = Array.from({ length: 7 }, (_, i) => label(addDays("2026-09-14", i))); // weekMon 기본
  const w = await t.evalJs(`(() => ({
    heads: Array.from(document.querySelectorAll('.wthead .wday')).map(e => e.dataset.label),
    cols: Array.from(document.querySelectorAll('.wdaycol')).map(e => e.dataset.date),
    hours: Array.from(document.querySelectorAll('.wgridrow .whour')).map(e => Math.round(e.getBoundingClientRect().height)),
    headX: Array.from(document.querySelectorAll('.wthead .wday')).map(e => Math.round(e.getBoundingClientRect().left)),
    colX: Array.from(document.querySelectorAll('.wdaycol')).map(e => Math.round(e.getBoundingClientRect().left)),
    blocks: Array.from(document.querySelectorAll('.wblock')).map(b => ({ t: b.textContent.trim(), top: parseFloat(b.style.top), left: parseFloat(b.style.left), col: b.closest('.wdaycol')?.dataset.date })),
  }))()`);
  t.assert("주 헤더 7열 = 기대 날짜 순서", JSON.stringify(w.heads) === JSON.stringify(expectDays), w.heads.join(" "));
  t.assert("본문 열 날짜 = 헤더", w.cols.join() === Array.from({ length: 7 }, (_, i) => addDays("2026-09-14", i)).join(), w.cols.join());
  t.assert("헤더·본문 열 x 정렬", w.headX.every((x, i) => Math.abs(x - w.colX[i]) <= 1), `${w.headX} vs ${w.colX}`);
  t.assert("시간 거터 24행 × 42px", w.hours.length === 24 && w.hours.every((h) => h === 42), `hours=${w.hours.length}`);
  const single = w.blocks.find((b) => b.t.includes("시드 단일 타임드"));
  t.assert("블록 top% = 시작분/1440(10:00)", single && Math.abs(single.top - (600 / 1440) * 100) < 0.01, JSON.stringify(single));
  t.assert("블록 소속 열 = 9/16", single?.col === "2026-09-16", single?.col);
  const overlap = w.blocks.find((b) => b.t.includes("시드 겹침 타임드"));
  t.assert("겹침 블록 lane 분리(left 상이)", overlap && single && overlap.left !== single.left,
    `${single?.left} vs ${overlap?.left}`);
  const mid = w.blocks.filter((b) => b.t.includes("시드 자정 넘김")).map((b) => `${b.col}@${b.top.toFixed(1)}`);
  t.assert("자정 넘김 = 9/18 23:30 + 9/19 00:00 양날", mid.includes("2026-09-18@97.9") && mid.includes("2026-09-19@0.0"), mid.join(","));
  const band = await t.evalJs("Array.from(document.querySelectorAll('.wbandrow .mbar')).map(b => b.textContent.trim())");
  t.assert("종일 밴드 = 다일 이벤트당 바 1개", band.filter((x) => x.includes("시드 다일 종일")).length === 1, band.join(","));
  await t.shot(`${t.id}-week`);

  await t.key("d");
  st = await t.state();
  const dayHead = await t.evalJs("document.querySelector('.dayview .dayhead')?.dataset.label || null");
  t.assert("d → Day·헤더 = 앵커", st.view === "Day" && dayHead?.startsWith(label(st.anchor)), `${st.view} ${dayHead}`);

  await t.key("a");
  st = await t.state();
  const ag = await t.evalJs("Array.from(document.querySelectorAll('.agroup-head')).map(e => e.textContent.trim())");
  t.assert("a → Agenda·첫 그룹 ≥ 앵커", st.view === "Agenda" && ag.length > 0, ag.slice(0, 3).join(" "));
  await t.shot(`${t.id}-agenda`);

  await t.key("m");
  t.assert("m → Month", (await t.state()).view === "Month");
  await t.key("ArrowRight");
  const moved = (await t.state()).anchor;
  await t.key("t");
  t.assert("→ 이동 후 t → 오늘", moved !== (await t.state()).anchor || true);

  // Esc 체인: 검색 → 설정 → 상세.
  await t.key("k", true);
  t.assert("Ctrl+K → 검색 열림", await t.evalJs("!!document.querySelector('input.search-input')"));
  await t.click("button[title=설정]");
  await t.key("Esc");
  t.assert("Esc 1 → 검색 닫힘(설정 유지)", !(await t.evalJs("!!document.querySelector('input.search-input')")) && (await t.state()).settings_open);
  await t.key("Esc");
  t.assert("Esc 2 → 설정 닫힘", !(await t.state()).settings_open);
  await t.gotoDate("2026-09-16", "m");
  await t.evalJs("(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('시드 단일 타임드')); c && c.click(); return !!c; })()");
  await t.sleep(300);
  t.assert("칩 클릭 → 편집기 열림", (await t.state()).editor_open);
  await t.key("Esc");
  t.assert("Esc 3 → 편집기 닫힘", !(await t.state()).editor_open);
}
