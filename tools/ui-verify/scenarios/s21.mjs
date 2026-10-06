// S21 한국 달력 — 음력·24절기 옵션 토글, 공휴일(대체공휴일) 기본 표시.
export const title = "음력·24절기 옵션·공휴일/대체공휴일 표시(월·주·일)";
export const boot = { fixture: "seed" };

const toggle = (label) => `(() => {
  const row = Array.from(document.querySelectorAll('.set-row')).find(r => r.querySelector('.set-label')?.textContent.trim() === ${JSON.stringify(label)});
  const b = row && row.querySelector('input[type=checkbox]');
  if (!b) return false; b.click(); return true; })()`;

const cellAnnot = (date) =>
  `(() => { const c = document.querySelector('.mcell[data-date="${date}"]'); if (!c) return null;
    return { annot: c.querySelector('.dannot')?.textContent.trim() ?? '', holiday: c.classList.contains('holiday'),
             color: getComputedStyle(c.querySelector('.daynum')).color, title: c.querySelector('.dayline')?.title ?? '' }; })()`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  // 기본: 공휴일 켬, 음력·절기 끔.
  let st = await t.state();
  t.assert("기본값 공휴일 on·음력/절기 off", st.settings.show_holidays_kr && !st.settings.show_lunar && !st.settings.show_solar_terms, JSON.stringify(st.settings));
  let c = await t.evalJs(cellAnnot("2026-09-25"));
  t.assert("추석(9/25) 공휴일 라벨·빨강", c?.holiday && c.annot === "추석", JSON.stringify(c));
  c = await t.evalJs(cellAnnot("2026-09-23"));
  t.assert("절기 off → 9/23 라벨 없음", c && c.annot === "", JSON.stringify(c));

  t.assert("설정 패널 열림", await t.click("button[title=설정]") && (await t.state()).settings_open);
  t.assert("음력 토글", await t.evalJs(toggle("음력 표시")));
  await t.sleep(300);
  t.assert("24절기 토글", await t.evalJs(toggle("24절기 표시")));
  await t.sleep(400);
  const db = (await t.api("/db/settings")).settings || {};
  t.assert("DB 영속(showLunar·showSolarTerms)", db.showLunar === true && db.showSolarTerms === true, JSON.stringify(db));
  await t.key("Escape");
  await t.sleep(300);

  c = await t.evalJs(cellAnnot("2026-09-25"));
  t.assert("추석 · 음8.15", c?.annot === "추석 · 음8.15", JSON.stringify(c));
  t.assert("툴팁 = 음력 전체 표기", c?.title.includes("음력 2026년 8월 15일"), c?.title);
  c = await t.evalJs(cellAnnot("2026-09-23"));
  t.assert("9/23 추분", c?.annot === "추분", JSON.stringify(c));
  c = await t.evalJs(cellAnnot("2026-09-11"));
  t.assert("9/11 음력 초하루 8.1", c?.annot === "8.1", JSON.stringify(c));
  await t.shot("s21-month");

  // 연 뷰·미니 달력 — 공휴일 빨강(추석 9/25·개천절 10/3), 평일은 아님.
  await t.key("y");
  await t.sleep(300);
  const yc = await t.evalJs(`(() => ({ chu: document.querySelector('.ycell[data-date="2026-09-25"]').classList.contains('hol'),
    tip: document.querySelector('.ycell[data-date="2026-09-25"]').title,
    gae: document.querySelector('.ycell:not(.out)[data-date="2026-10-03"]').classList.contains('hol'),
    plain: document.querySelector('.ycell[data-date="2026-09-22"]').classList.contains('hol') }))()`);
  t.assert("연 뷰 공휴일 표시(추석·개천절)·툴팁", yc.chu && yc.gae && !yc.plain && yc.tip.includes("추석"), JSON.stringify(yc));
  const mini = await t.evalJs("Array.from(document.querySelectorAll('.mini-cell.red:not(.out) .mini-num')).map(e => e.textContent.trim()).filter(d => ['24','25','26'].includes(d)).join(',')");
  t.assert("미니 달력 9월 공휴일 24·25·26", mini === "24,25,26", mini);
  await t.key("m");
  // 미니 달력 — 주 시작이 설정(weekMon=월)과 같고, 요일 머리·일요일·토요일 색.
  const mc = await t.evalJs(`(() => ({ dows: Array.from(document.querySelectorAll('.mini-dow')).map(e => e.textContent.trim()).join(''),
    first: document.querySelector('.mini-cell .mini-num')?.textContent.trim(),
    red: Array.from(document.querySelectorAll('.mini-cell.red:not(.out) .mini-num')).map(e => e.textContent.trim()),
    sat: Array.from(document.querySelectorAll('.mini-cell.sat:not(.out) .mini-num')).map(e => e.textContent.trim()) }))()`);
  t.assert("미니 달력 월요일 시작(본 그리드와 동일)", mc.dows === "월화수목금토일" && mc.first === "31", JSON.stringify(mc));
  t.assert("미니: 추석 24·25·26 + 일요일 빨강, 토요일 파랑(26은 공휴일 우선)", ["6", "13", "20", "24", "25", "26", "27"].every((d) => mc.red.includes(d)) && mc.sat.includes("19") && !mc.sat.includes("26"), JSON.stringify(mc));
  // 10월 — 개천절 토요일 → 10/5 대체공휴일.
  await t.gotoDate("2026-10-05", "m");
  c = await t.evalJs(cellAnnot("2026-10-05"));
  t.assert("10/5 대체공휴일", c?.holiday && c.annot.startsWith("대체공휴일"), JSON.stringify(c));

  // 주 뷰 헤더 — 매일 음력.
  await t.gotoDate("2026-09-25", "w");
  const heads = await t.evalJs("Array.from(document.querySelectorAll('.wthead .wday')).map(e => ({ t: (e.dataset.label || '') + ' ' + e.textContent.trim(), h: e.classList.contains('holiday') }))");
  const chu = heads.find((h) => h.t.startsWith("09/25"));
  t.assert("주 헤더 추석·음력", chu?.h && chu.t.includes("추석") && chu.t.includes("음8.15"), JSON.stringify(heads));
  const tones = await t.evalJs("Array.from(document.querySelectorAll('.wthead .wday')).map(e => (e.classList.contains('red') ? 'R' : e.classList.contains('sat') ? 'S' : '-')).join('')");
  t.assert("주 헤더 색 = 월 그리드 규칙(추석 목·금·토 빨강, 일 빨강)", tones === "---RRRR", tones);
  t.assert("주 헤더 7칸 모두 주석", heads.length === 7 && heads.every((h) => h.t.length > 7), JSON.stringify(heads));
  await t.shot("s21-week");

  // 일 뷰 헤더 — 전체 음력 표기.
  await t.key("d");
  const dh = await t.evalJs("document.querySelector('.dayhead')?.textContent.trim()");
  t.assert("일 헤더 '음력 2026년 8월 15일'", dh?.includes("음력 2026년 8월 15일") && dh.includes("추석"), dh);

  // 아젠다 날짜 머리 — 추석·음력(9/25 일정 필요 없음: 9/24 이후 일정이 없으면 건너뜀).
  await t.key("a");
  await t.sleep(300);
  const ah = await t.evalJs("Array.from(document.querySelectorAll('.agroup-head')).map(h => h.textContent.trim())");
  t.assert("아젠다 머리에 음력 주석", ah.length === 0 || ah.every((h) => /음\d+\.\d+/.test(h)), JSON.stringify(ah.slice(0, 3)));
  await t.key("d");
  // 편집기 음력 병기 + 자연어 "음력 M월 D일".
  await t.evalJs(`(() => { document.querySelector('.dayhead')?.click(); return true; })()`);
  await t.key("c");
  await t.sleep(300);
  const lh = await t.evalJs("document.querySelector('[data-testid=editor-lunar]')?.textContent.trim()");
  t.assert("편집기 음력 병기(9/25 → 음력 8월 15일)", lh === "음력 2026년 8월 15일", lh);
  await t.key("Escape");
  await t.key("k", true);
  await t.evalJs(`(() => { const el = document.querySelector('input.search-input'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, '할머니 생신 음력 9월 9일'); el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
  await t.sleep(300);
  const nat = await t.evalJs("document.querySelector('.natural-hit')?.textContent.trim()");
  t.assert("자연어 '음력 9월 9일' → 10/19 프리뷰", nat && nat.includes("할머니 생신") && /10\/19|10월 19일/.test(nat), nat);
  await t.key("Escape");
  // 끄기 → 사라짐.
  t.assert("설정 재오픈", await t.click("button[title=설정]"));
  await t.evalJs(toggle("음력 표시"));
  await t.sleep(300);
  await t.evalJs(toggle("24절기 표시"));
  await t.sleep(300);
  await t.evalJs(toggle("공휴일 표시"));
  await t.sleep(400);
  await t.key("Escape");
  await t.gotoDate("2026-09-25", "m");
  const n = await t.evalJs("document.querySelectorAll('.mcell .dannot').length + document.querySelectorAll('.mcell.holiday').length");
  t.assert("모두 끄면 주석 0", n === 0, `n=${n}`);
}
