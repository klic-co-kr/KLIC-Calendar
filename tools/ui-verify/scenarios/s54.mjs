// S54 생활 대시보드 v14 스모크 — 저축 추가·입금(팝오버), 체크인 메모 팝오버(프리셋
// 즉시 기록), 구독 결제 팝오버(프리필·이력), 캘린더 생일 칩(월 뷰). 모든 쓰기는
// 실제 UI 경로(dispatch_write) — 시드는 생활 데이터가 없어 전부 화면에서 만든다.
export const title = "생활 v14 — 저축·체크인 메모·결제 팝오버·생일 칩";
export const boot = { fixture: "seed" };

const setVal = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;

// 생일 = 오늘의 월/일(연도 2000 — 윤년이라 2/29 실행일도 안전). 다음 생일이
// 오늘이 되어 D-Day 배지 + 월 뷰 당일 칩이 뜬다.
const todayIso = `(() => { const n = new Date(); const p = (x) => String(x).padStart(2, '0');
  return '2000-' + p(n.getMonth() + 1) + '-' + p(n.getDate()); })()`;

const rowText = (testid, needle) => `(() => { const r = Array.from(document.querySelectorAll('[data-testid=${JSON.stringify(testid)}]'))
  .find(x => x.textContent.includes(${JSON.stringify(needle)})); return r ? r.textContent : null; })()`;

const inRow = (testid, needle, sel) => `(() => { const r = Array.from(document.querySelectorAll('[data-testid=${JSON.stringify(testid)}]'))
  .find(x => x.textContent.includes(${JSON.stringify(needle)})); if (!r) return false;
  const b = r.querySelector(${JSON.stringify(sel)}); if (!b) return false; b.click(); return true; })()`;

export async function run(t) {
  // 생활 모드 진입.
  await t.click('[data-testid="sb-mode-life"]');
  t.assert("생활 대시보드 렌더", await t.evalJs("!!document.querySelector('[data-testid=life-root]')"));
  t.assert("저축 섹션(5번째) 존재", await t.evalJs("!!document.querySelector('[data-testid=life-sec-saving]')"));

  // 1) 사람 + 생일(오늘) — 추가 폼의 생일 date 입력.
  await t.click('[data-testid="life-sec-person"] .life-add-btn');
  t.assert("사람 추가 팝오버", await t.evalJs("!!document.querySelector('[data-testid=life-person-add]')"));
  t.assert("이름 입력", await t.evalJs(setVal('[data-testid="life-person-add"] input[placeholder="이름 · Enter"]', "생일이")));
  t.assert("생일 입력(오늘)", await t.evalJs(setVal('[data-testid="life-person-add"] input[aria-label="생일"]', await t.evalJs(todayIso))));
  await t.click('.life-pop .btn.primary');
  await t.sleep(400);
  t.assert("사람 행 추가", (await t.evalJs(rowText("life-person-row", "생일이"))) !== null);
  t.assert("생일 D-Day 배지", await t.evalJs(`(() => { const b = document.querySelector('[data-testid=life-person-bday]'); return !!b && b.textContent.trim() === 'D-Day'; })()`));

  // 2) 체크인 메모 팝오버 — 프리셋 통화는 즉시 기록.
  t.assert("체크인 버튼 클릭", await t.evalJs(inRow("life-person-row", "생일이", '[data-testid="life-checkin"]')));
  t.assert("체크인 팝오버 열림", await t.evalJs("!!document.querySelector('[data-testid=life-checkin-pop]')"));
  t.assert("프리셋 3종", await t.evalJs("document.querySelectorAll('[data-testid=life-checkin-preset]').length") === 3);
  t.assert("프리셋 통화 기록", await t.evalJs(`(() => { const b = Array.from(document.querySelectorAll('[data-testid=life-checkin-preset]')).find(x => x.textContent.trim() === '통화'); if (!b) return false; b.click(); return true; })()`));
  await t.sleep(400);
  t.assert("팝오버 닫힘(제출)", await t.evalJs("!document.querySelector('[data-testid=life-checkin-pop]')"));
  t.assert("당일 체크인 취소 버튼", await t.evalJs(`(() => { const r = Array.from(document.querySelectorAll('[data-testid=life-person-row]')).find(x => x.textContent.includes('생일이')); return !!r && !!r.querySelector('[data-testid=life-checkin-undo]'); })()`));

  // 3) 저축 목표 추가 + 입금(+/− 팝오버).
  await t.click('[data-testid="life-sec-saving"] .life-add-btn');
  t.assert("저축 추가 팝오버", await t.evalJs("!!document.querySelector('[data-testid=life-saving-add]')"));
  t.assert("이름 입력", await t.evalJs(setVal('[data-testid="life-saving-add"] input[placeholder="이름 · Enter"]', "여행")));
  t.assert("목표액 입력", await t.evalJs(setVal('[data-testid="life-saving-add"] input[aria-label="목표 금액"]', "1000000")));
  await t.click('.life-pop .btn.primary');
  await t.sleep(400);
  const saved0 = await t.evalJs(rowText("life-saving-row", "여행"));
  t.assert("저축 행 추가(₩0/₩1,000,000)", (saved0 || "").includes("₩0 / ₩1,000,000"), saved0 || "");
  t.assert("입금 팝오버 열림", await t.evalJs(inRow("life-saving-row", "여행", '[data-testid="life-saving-add-amt"]')));
  t.assert("입금 폼", await t.evalJs("!!document.querySelector('[data-testid=life-saving-amt-form]')"));
  t.assert("입금액 입력", await t.evalJs(setVal('[data-testid="life-saving-amt-input"]', "300000")));
  await t.click('.life-pop .btn.primary');
  await t.sleep(400);
  const saved1 = await t.evalJs(rowText("life-saving-row", "여행"));
  t.assert("입금 반영(₩300,000)", (saved1 || "").includes("₩300,000 / ₩1,000,000"), saved1 || "");
  t.assert("진행 막대 채움 30%", await t.evalJs(`(() => { const f = document.querySelector('[data-testid=life-saving-row] .life-save-fill'); if (!f) return false; const w = f.getBoundingClientRect().width, t2 = f.parentElement.getBoundingClientRect().width; return t2 > 0 && Math.abs(w / t2 - 0.3) < 0.02; })()`));

  // 4) 구독(직접 입력) + 결제 팝오버(프리필) + 이력.
  await t.click('[data-testid="life-sec-sub"] .life-add-btn');
  await t.click('[data-testid="life-tab-custom"]');
  t.assert("직접 입력 폼", await t.evalJs("!!document.querySelector('[data-testid=life-sub-add]')"));
  t.assert("구독 이름", await t.evalJs(setVal('[data-testid="life-sub-add"] input[placeholder="구독 이름 · Enter"]', "테스트구독")));
  t.assert("구독 금액", await t.evalJs(setVal('[data-testid="life-sub-add"] input[aria-label="결제 금액"]', "13500")));
  await t.click('.life-pop .btn.primary');
  await t.sleep(400);
  t.assert("구독 행 추가", (await t.evalJs(rowText("life-sub-row", "테스트구독"))) !== null);
  t.assert("결제 팝오버 열림", await t.evalJs(inRow("life-sub-row", "테스트구독", '[data-testid="life-sub-pay"]')));
  t.assert("결제 폼 + 금액 프리필", await t.evalJs(`(() => { const f = document.querySelector('[data-testid=life-sub-pay-form]'); const i = f && f.querySelector('input[aria-label="실납부액"]'); return !!i && i.value === '13500'; })()`));
  await t.click('.life-pop .btn.primary');
  await t.sleep(400);
  t.assert("결제 기록 후 팝오버 닫힘", await t.evalJs("!document.querySelector('[data-testid=life-sub-pay-form]')"));
  t.assert("가격 변동 배지 없음(금액 동일)", await t.evalJs("!document.querySelector('.life-badge.price')"));
  t.assert("이력 팝오버 열림", await t.evalJs(inRow("life-sub-row", "테스트구독", '[data-testid="life-sub-history"]')));
  t.assert("이력 1건 ₩13,500", await t.evalJs(`(() => { const h = document.querySelector('[data-testid=life-sub-hist]'); return !!h && h.textContent.includes('₩13,500') && h.textContent.includes('1건'); })()`));

  // 5) 캘린더 월 뷰 — 생일 칩(당일).
  await t.evalJs(`document.querySelectorAll('[data-testid=sb-mode] button')[0].click()`);
  await t.sleep(400);
  t.assert("월 뷰 생일 칩", await t.evalJs(`(() => { const c = document.querySelector('[data-testid=life-birthday-chip]'); return !!c && c.textContent.trim() === '생일이'; })()`));

  // 6) 생일 칩 토글(lifeCalBirthdays) — 끄면 소멸.
  await t.click('[data-testid="sb-mode-life"]');
  await t.sleep(300);
  t.assert("생일 토글 클릭", await t.evalJs(`(() => { const c = document.querySelector('[data-testid=life-cal-birthdays]'); if (!c) return false; c.click(); return true; })()`));
  await t.sleep(400);
  t.assert("생일 토글 해제", await t.evalJs(`(() => { const c = document.querySelector('[data-testid=life-cal-birthdays]'); return !!c && !c.checked; })()`));
  await t.evalJs(`document.querySelectorAll('[data-testid=sb-mode] button')[0].click()`);
  await t.sleep(400);
  t.assert("토글 꺼짐 → 생일 칩 없음", await t.evalJs("!document.querySelector('[data-testid=life-birthday-chip]')"));
}
