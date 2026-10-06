// S11 상태바·단축키 도움말·현재 시각선.
export const title = "하단 상태바(다음 일정·진행 중)·단축키 도움말·현재 시각선";
export const boot = { fixture: "seed" };

const bar = "(() => { const b = document.querySelector('.statusbar'); return b ? { h: Math.round(b.getBoundingClientRect().height), text: b.innerText.replace(/\\n/g, ' | '), next: document.querySelector('.sb-next')?.className || null } : null; })()";

export async function run(t) {
  let b = await t.evalJs(bar);
  t.assert("상태바 22px 렌더", b && b.h === 22, JSON.stringify(b));
  t.assert("예정 없음 문구(시드는 과거)", b.text.includes("7일 안에 예정된 일정 없음"), b.text);
  t.assert("저장 상태·시계 표시", b.text.includes("저장됨") && /\d\d:\d\d/.test(b.text), b.text);

  await t.api("/dispatch", { cmd: "event_in", minutes: 8, duration: 30, title: "S11 곧 시작" });
  await t.sleep(600);
  b = await t.evalJs(bar);
  t.assert("다음 일정 카운트다운(8분 후)", /[78]분 후/.test(b.text) && b.text.includes("S11 곧 시작"), b.text);
  t.assert("10분 이내 = soon 강조", b.next?.includes("soon"), b.next);

  await t.api("/dispatch", { cmd: "event_in", minutes: -5, duration: 30, title: "S11 진행 중" });
  await t.sleep(600);
  b = await t.evalJs(bar);
  t.assert("진행 중 우선 표시", b.text.includes("진행 중") && b.text.includes("S11 진행 중") && b.next?.includes("ongoing"), b.text);
  await t.click(".sb-next");
  t.assert("상태바 일정 클릭 → 편집기", (await t.state()).editor_open);
  await t.key("Esc");

  // 도움말 — ? 키·상태바 버튼·Esc.
  await t.key("?");
  t.assert("? → 도움말 열림", await t.evalJs("!!document.querySelector('.help')"));
  const rows = await t.evalJs("document.querySelectorAll('.help-row').length");
  t.assert("도움말 단축키 25행(분기·실행 취소·날짜 이동·삭제·세트·전역 추가·팔레트 명령 포함)", rows === 25, `rows=${rows}`);
  await t.key("Esc");
  t.assert("Esc → 도움말 닫힘", !(await t.evalJs("!!document.querySelector('.help')")));
  await t.click(".sb-help");
  t.assert("상태바 ? 버튼 → 도움말", await t.evalJs("!!document.querySelector('.help')"));
  await t.click(".modal-overlay");
  t.assert("바깥 클릭 → 닫힘", !(await t.evalJs("!!document.querySelector('.help')")));

  // 현재 시각선 — 오늘 열에만 1개, top% = 현재 분/1440.
  await t.key("t");
  await t.key("w");
  await t.sleep(500);
  const nl = await t.evalJs(`(() => { const l = document.querySelectorAll('.nowline'); if (l.length !== 1) return { n: l.length };
    const d = new Date(); const now = (d.getHours() * 60 + d.getMinutes()) / 1440 * 100;
    return { n: 1, col: l[0].closest('.wdaycol').classList.contains('today'), diff: Math.abs(parseFloat(l[0].style.top) - now) }; })()`);
  t.assert("시각선 = 오늘 열 1개·현재 시각", nl.n === 1 && nl.col && nl.diff < 0.2, JSON.stringify(nl));
  await t.shot();
  await t.key("ArrowRight");
  t.assert("다음 주엔 시각선 없음", (await t.evalJs("document.querySelectorAll('.nowline').length")) === 0);
}
