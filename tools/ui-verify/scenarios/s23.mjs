// S23 유료 캘린더 인사이트 #7·#8·#9 — 회의 참가 버튼(상태바·편집기)·빈 시간 복사·보조 시간대 거터.
export const title = "회의 참가 링크·빈 시간 복사·보조 시간대";
export const boot = { fixture: "seed" };

const setInput = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;

const MEET = "https://meet.google.com/abc-defg-hij";

export async function run(t) {
  // #7 상태바 참가 — 5분 뒤 시작, 장소에 Meet 링크.
  await t.api("/dispatch", { cmd: "event_in", minutes: 5, duration: 30, title: `S23 스탠드업 | ${MEET}` });
  let join = null;
  for (let i = 0; i < 20 && !join; i++) {
    await t.sleep(250);
    join = await t.evalJs("(() => { const b = document.querySelector('[data-testid=sb-join]'); return b ? { text: b.textContent.trim(), title: b.title } : null; })()");
  }
  t.assert("상태바 '참가' 버튼(시작 15분 이내·Meet 링크)", join?.text === "참가" && join.title.includes("Google Meet"), JSON.stringify(join));
  await t.click("[data-testid=sb-join]");
  let st = await t.state();
  t.assert("참가 클릭 → 링크 열기 요청", st.last_opened === MEET, st.last_opened);

  // #7 편집기 — 장소 입력 → 'Zoom 참가' 버튼, 저장 후 재오픈 시 장소 유지.
  await t.gotoDate("2026-09-16", "m");
  await t.click('.mcell[data-date="2026-09-22"]');
  await t.sleep(300);
  await t.evalJs(setInput('.editor input.editor-input[placeholder="제목"]', "S23 줌 미팅"));
  t.assert("장소 입력칸", await t.evalJs(setInput("[data-testid=editor-location]", "https://us02web.zoom.us/j/42")));
  await t.sleep(300);
  const ej = await t.evalJs("document.querySelector('[data-testid=editor-join]')?.textContent.trim()");
  t.assert("편집기 'Zoom 참가' 버튼", ej === "Zoom 참가", ej);
  t.assert("저장", await t.clickText("저장", ".editor button"));
  await t.sleep(500);
  const opened = await t.evalJs(`(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('S23 줌 미팅')); if (!c) return false; c.click(); return true; })()`);
  await t.sleep(400);
  const loc = await t.evalJs("document.querySelector('[data-testid=editor-location]')?.value");
  t.assert("재오픈 시 장소 영속", opened && loc === "https://us02web.zoom.us/j/42", `${opened} ${loc}`);
  await t.key("Escape");
  await t.sleep(200);

  // #9 보조 시간대 — 설정 select → 주 뷰 거터 2열.
  t.assert("설정 열기", await t.click("button[title=설정]"));
  const sel = await t.evalJs(`(() => { const s = document.querySelector('[data-testid=set-secondary-tz]'); if (!s) return null;
    s.value = 'America/New_York'; s.dispatchEvent(new Event('change', { bubbles: true })); return s.value; })()`);
  await t.sleep(400);
  const db = (await t.api("/db/settings")).settings || {};
  t.assert("secondaryTz 영속", sel === "America/New_York" && db.secondaryTz === "America/New_York", JSON.stringify(db.secondaryTz));
  await t.key("Escape");
  await t.gotoDate("2026-09-16", "w");
  const g = await t.evalJs(`(() => ({ sec: Array.from(document.querySelectorAll('.weekview .whour-sec')).map(e => e.textContent.trim()),
    head: document.querySelector('.weekview .wgutter-head')?.textContent.trim(),
    w: document.querySelector('.weekview .wgridrow .wgutter')?.getBoundingClientRect().width,
    headW: document.querySelector('.weekview .wgutter-head')?.getBoundingClientRect().width }))()`);
  t.assert("보조 라벨 24개·KST 00시 = EDT 전날 11시", g.sec.length === 24 && g.sec[0] === "11 -1" && g.sec[13] === "00", g.sec.slice(0, 14).join(","));
  t.assert("거터 헤드 EDT·KST", g.head === "EDTKST", g.head);
  t.assert("거터 폭 96px·헤드와 정렬", Math.abs(g.w - 96) < 1 && Math.abs(g.headW - g.w) < 1, `${g.w}/${g.headW}`);
  await t.shot("s23-week-tz");
  await t.key("d");
  const dsec = await t.evalJs("document.querySelectorAll('.dayview .whour-sec').length");
  t.assert("일 뷰도 보조 거터", dsec === 24, `n=${dsec}`);

  // #8 빈 시간 복사 — 팔레트 명령 → 클립보드 텍스트(보조 시간대 병기)·알림.
  await t.key("k", true);
  await t.evalJs(setInput("input.search-input", "빈 시간"));
  await t.sleep(300);
  t.assert("팔레트 '빈 시간 복사' 명령", await t.evalJs(`(() => { const c = Array.from(document.querySelectorAll('.cmd-hit')).find(x => x.textContent.includes('빈 시간 복사')); if (!c) return false; c.click(); return true; })()`));
  await t.sleep(400);
  st = await t.state();
  const lines = (st.last_copied || "").split("\n");
  const ok = lines.length > 0 && (lines.every((l) => /^\d+월 \d+일 \(.\) \d\d:\d\d – \d\d:\d\d \(EDT \d\d:\d\d – \d\d:\d\d(\(\+1\))?\)$/.test(l)) || /빈 시간이 없습니다/.test(lines[0]));
  t.assert("복사 텍스트 형식(보조 시간대 병기)", ok, JSON.stringify(lines.slice(0, 3)));
  t.assert("알림 바 표시", /클립보드에 복사/.test(st.notice || "") && (await t.evalJs("!!document.querySelector('.noticebar')")), st.notice);
  await t.shot("s23-notice");
}
