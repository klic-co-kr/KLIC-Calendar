// S2 월 그리드 배치 — 시드 칩이 제 날짜 셀에, 다일 바가 제 열 범위에,
// 스트레스 시드에서도 행·열이 흔들리지 않는다.
export const title = "월 그리드 배치(칩 셀 대응·다일 바 범위·레이아웃 무결성)";
export const boot = { fixture: "seed" };

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  // 제목 → 기대 날짜(단일일 칩). 시드 계약: app/src/ui_test.rs seed_fixture.
  const expect = { "시드 단일 타임드": "2026-09-16", "시드 겹침 타임드": "2026-09-16" };
  const place = await t.evalJs(`(() => {
    const cells = Array.from(document.querySelectorAll('.mcell[data-date]')).map(c => ({ d: c.dataset.date, r: c.getBoundingClientRect() }));
    const at = (x, y) => (cells.find(c => x >= c.r.left && x < c.r.right && y >= c.r.top && y < c.r.bottom) || {}).d || null;
    // 같은 제목(반복 회차)이 여럿이라 배열로 — [제목, 배치].
    return Array.from(document.querySelectorAll('.mlayer > *')).map(el => {
      const b = el.getBoundingClientRect();
      return [el.textContent.trim(), { start: at(b.left + 3, b.top + b.height / 2), end: at(b.right - 3, b.top + b.height / 2), bar: el.classList.contains('mbar') }];
    });
  })()`);
  for (const [titleTxt, date] of Object.entries(expect)) {
    const hit = place.find(([k]) => k.includes(titleTxt));
    t.assert(`칩 "${titleTxt}" → ${date} 셀`, hit && hit[1].start === date, JSON.stringify(hit?.[1] ?? null));
  }
  const bar = place.find(([k]) => k.includes("시드 다일 종일"));
  t.assert("다일 바 9/17~9/19 열 범위", bar && bar[1].bar && bar[1].start === "2026-09-17" && bar[1].end === "2026-09-19",
    JSON.stringify(bar?.[1] ?? null));
  const midnight = place.filter(([k]) => k.includes("시드 자정 넘김")).map(([, v]) => v);
  t.assert("자정 넘김 회차 = 9/18~9/19 바", midnight.some((v) => v.start === "2026-09-18" && v.end === "2026-09-19"),
    JSON.stringify(midnight));
  const rec = place.filter(([k]) => k.includes("시드 주간 반복")).map(([, v]) => v.start);
  t.assert("주간 반복 3회(9/14·9/21·9/28)", ["2026-09-14", "2026-09-21", "2026-09-28"].every((d) => rec.includes(d)),
    `dates=${rec}`);

  // 스트레스 — 밀집·긴 제목·다일 겹침.
  await t.api("/dispatch", { cmd: "seed_stress" });
  await t.sleep(600);
  const m = await t.evalJs(`(() => {
    const rows = Array.from(document.querySelectorAll('.mrow'));
    const hs = rows.map(r => Math.round(r.getBoundingClientRect().height));
    const ws = rows.map(r => { const w = Array.from(r.querySelectorAll('.mcell')).map(c => Math.round(c.getBoundingClientRect().width)); return Math.max(...w) - Math.min(...w); });
    let spill = 0;
    rows.forEach(r => { const rb = r.getBoundingClientRect(); r.querySelectorAll('.mlayer > *').forEach(el => { const b = el.getBoundingClientRect(); if (b.bottom > rb.bottom + 1 || b.right > rb.right + 1 || b.left < rb.left - 1) spill++; }); });
    return { hs, ws, spill, more: document.querySelectorAll('.mlayer .more').length };
  })()`);
  t.assert("월 행 높이 균일", new Set(m.hs).size === 1, `hs=${m.hs}`);
  t.assert("열 폭 균일(긴 제목이 열을 밀지 않음)", m.ws.every((d) => d <= 1), `spread=${m.ws}`);
  t.assert("슬롯이 행 밖으로 넘치지 않음", m.spill === 0, `spill=${m.spill}`);
  t.assert("밀집 셀 +N 표시", m.more >= 1, `more=${m.more}`);
  await t.shot();
}
