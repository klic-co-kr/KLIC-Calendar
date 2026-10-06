// S56 생활 레일 미니 달력 — 레일 최상단 배치·42셀 그리드·납기 도트(bill색)·
// 월 탐색(◀ ▶ 세션 앵커)·셀 클릭 → 캘린더 모드 그 날짜 점프. 시드에 생활
// 데이터가 없어 납기 1건을 화면에서 만든다(실제 UI 경로 — dispatch_write).
export const title = "생활 미니 달력 — 도트·월 탐색·캘린더 점프";
export const boot = { fixture: "seed" };

const setVal = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;

// 오늘의 일(1~31) — 이번 달 납기 도트의 씨앗(due_day = 오늘의 일이면 이번 달 안).
const todayDay = `(() => String(new Date().getDate()))()`;
// 생일 = 오늘의 월/일(연도 2000 — 윤년 안전). 다음 생일 = 오늘 → 도트(bday).
const todayBday = `(() => { const n = new Date(); const p = (x) => String(x).padStart(2, '0');
  return '2000-' + p(n.getMonth() + 1) + '-' + p(n.getDate()); })()`;

const dotCount = `(() => document.querySelectorAll('[data-testid=life-minical] .life-mcal-dot').length)()`;
const calTitle = `(() => { const t = document.querySelector('[data-testid=life-minical] .life-minical-title'); return t ? t.textContent : null; })()`;

export async function run(t) {
  await t.click('[data-testid="sb-mode-life"]');
  t.assert("생활 대시보드 렌더", await t.evalJs("!!document.querySelector('[data-testid=life-root]')"));
  t.assert("미니 달력이 레일 최상단", await t.evalJs(`(() => { const rail = document.querySelector('.life-rail'); const first = rail && rail.firstElementChild; return !!first && first.dataset.testid === 'life-minical'; })()`));
  t.assert("요일 7칸", await t.evalJs("document.querySelectorAll('[data-testid=life-minical] .mini-dow').length") === 7);
  t.assert("6주 42셀", await t.evalJs("document.querySelectorAll('[data-testid=life-minical-day]').length") === 42);
  t.assert("오늘 강조 셀", await t.evalJs("!!document.querySelector('[data-testid=life-minical-day].today')"));
  t.assert("빈 데이터 도트 0", await t.evalJs(dotCount) === 0);

  // 납기 1건 — due_day = 오늘의 일 → 이번 달 도트(bill색) 1개.
  await t.click('[data-testid="life-sec-bill"] .life-add-btn');
  t.assert("납기 추가 팝오버", await t.evalJs("!!document.querySelector('[data-testid=life-bill-add]')"));
  t.assert("이름 입력", await t.evalJs(setVal('[data-testid="life-bill-add"] input[placeholder="납기 이름 · Enter"]', "도트납기")));
  t.assert("납기일 입력(오늘의 일)", await t.evalJs(setVal('[data-testid="life-bill-add"] input[aria-label="납기일"]', await t.evalJs(todayDay))));
  await t.click('.life-pop .btn.primary');
  await t.sleep(400);
  t.assert("납기 도트 1개", await t.evalJs(dotCount) === 1);
  t.assert("도트 색 bill", await t.evalJs(`(() => { const d = document.querySelector('[data-testid=life-minical] .life-mcal-dot'); return !!d && d.classList.contains('bill'); })()`));

  // 생일 사람 1명(생일 = 오늘) → 도트 2개(bill + bday) — 날짜 도트가 생일도 따른다.
  await t.click('[data-testid="life-sec-person"] .life-add-btn');
  t.assert("사람 추가 팝오버", await t.evalJs("!!document.querySelector('[data-testid=life-person-add]')"));
  t.assert("사람 이름 입력", await t.evalJs(setVal('[data-testid="life-person-add"] input[placeholder="이름 · Enter"]', "도트생일")));
  t.assert("생일 입력(오늘)", await t.evalJs(setVal('[data-testid="life-person-add"] input[aria-label="생일"]', await t.evalJs(todayBday))));
  await t.click('.life-pop .btn.primary');
  await t.sleep(400);
  t.assert("도트 2개(납기+생일)", await t.evalJs(dotCount) === 2);
  t.assert("두 번째 도트 bday", await t.evalJs(`(() => { const ds = document.querySelectorAll('[data-testid=life-minical] .life-mcal-dot'); return ds.length === 2 && ds[1].classList.contains('bday'); })()`));

  // 토글 상호작용 — 레일 생일 토글 off → bday 도트 소멸(칩 파이프라인 동일 소비).
  await t.click('[data-testid="life-cal-birthdays"]');
  await t.sleep(400);
  t.assert("생일 토글 off → 도트 1개", await t.evalJs(dotCount) === 1);
  await t.click('[data-testid="life-cal-birthdays"]');
  await t.sleep(400);
  t.assert("생일 토글 on → 도트 2개", await t.evalJs(dotCount) === 2);
  const title0 = await t.evalJs(calTitle);

  // 월 탐색 — ◀ 전월(제목 바뀜·셀수 유지), ▶ 복귀(도트 복원).
  await t.click('[data-testid="life-minical-prev"]');
  await t.sleep(200);
  const title1 = await t.evalJs(calTitle);
  t.assert("◀ 전월 제목 변경", title1 !== null && title0 !== null && title0 !== title1, `${title0} -> ${title1}`);
  t.assert("전월에도 42셀", await t.evalJs("document.querySelectorAll('[data-testid=life-minical-day]').length") === 42);
  await t.click('[data-testid="life-minical-next"]');
  await t.sleep(200);
  t.assert("▶ 복귀 제목", (await t.evalJs(calTitle)) === title0);
  t.assert("복귀 도트 2개", await t.evalJs(dotCount) === 2);

  // 셀 클릭 → 캘린더 모드 그 날짜 점프(life-root 소멸 + 앵커 = 오늘의 일).
  await t.shot();
  await t.evalJs(`(() => { const d = Array.from(document.querySelectorAll('[data-testid=life-minical-day]')).find(x => x.querySelector('.life-mcal-dot')); if (d) d.click(); return !!d; })()`);
  await t.sleep(400);
  t.assert("클릭 → 캘린더 전환", await t.evalJs("!document.querySelector('[data-testid=life-root]')"));
  const st = await t.state();
  t.assert("앵커 = 납기일(오늘의 일)", typeof st.anchor === "string" && Number(st.anchor.slice(8, 10)) === Number(await t.evalJs(todayDay)), st.anchor);
  await t.shot("s56-jump");
}
