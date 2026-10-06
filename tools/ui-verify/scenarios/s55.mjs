// S55 생활 v15 스모크 — 체험 배지(warn 톤)·카테고리 폼+합계 칩·6개월 추이·월
// 리포트·타임라인 토글·CSV/JSON 내보내기 버튼. 시드에 생활 데이터가 없어 전부
// 화면에서 만든다(실제 UI 경로 — dispatch_write). 결제 1건을 남겨 추이 블록을
// 띄운다(모든 칸 0원이면 숨는 규약).
export const title = "생활 v15 — 체험 배지·카테고리 칩·6개월 추이·토글·내보내기";
export const boot = { fixture: "seed" };

const setVal = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;

// select 값 주입 — HTMLSelectElement setter + change 이벤트(dioxus onchange).
const setSel = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`;

// 오늘 + n일 ISO(월 경계 안전 — Date가 계산).
const isoPlus = (n) => `(() => { const d = new Date(); d.setDate(d.getDate() + ${n});
  const p = (x) => String(x).padStart(2, '0'); return d.getFullYear() + '-' + p(d.getMonth() + 1) + '-' + p(d.getDate()); })()`;

const rowText = (testid, needle) => `(() => { const r = Array.from(document.querySelectorAll('[data-testid=${JSON.stringify(testid)}]'))
  .find(x => x.textContent.includes(${JSON.stringify(needle)})); return r ? r.textContent : null; })()`;

const inRow = (testid, needle, sel) => `(() => { const r = Array.from(document.querySelectorAll('[data-testid=${JSON.stringify(testid)}]'))
  .find(x => x.textContent.includes(${JSON.stringify(needle)})); if (!r) return false;
  const b = r.querySelector(${JSON.stringify(sel)}); if (!b) return false; b.click(); return true; })()`;

// 알림 바 텍스트 — 생활(무사이드바 셸)은 .errorbar.notice로 렌더된다(두 표기 모두 잡기).
const noticeText = () => `(() => { const n = document.querySelector('.noticebar, .errorbar.notice, [role=status]'); return n ? n.textContent : null; })()`;

export async function run(t) {
  await t.click('[data-testid="sb-mode-life"]');
  t.assert("생활 대시보드 렌더", await t.evalJs("!!document.querySelector('[data-testid=life-root]')"));

  // 1) 구독(직접 입력) — 체험 종료일(오늘+2 = 임박 → warn)·카테고리 스트리밍.
  await t.click('[data-testid="life-sec-sub"] .life-add-btn');
  await t.click('[data-testid="life-tab-custom"]');
  t.assert("직접 입력 폼", await t.evalJs("!!document.querySelector('[data-testid=life-sub-add]')"));
  t.assert("체험 종료일 입력 존재", await t.evalJs("!!document.querySelector('[data-testid=life-sub-trial-input]')"));
  t.assert("카테고리 select 존재", await t.evalJs("!!document.querySelector('[data-testid=life-sub-cat]')"));
  t.assert("구독 이름", await t.evalJs(setVal('[data-testid="life-sub-add"] input[placeholder="구독 이름 · Enter"]', "체험구독")));
  t.assert("구독 금액", await t.evalJs(setVal('[data-testid="life-sub-add"] input[aria-label="결제 금액"]', "9900")));
  // 기준일 = 오늘 − 27일 — next_due(엄밀히 오늘 이후 첫 회차)가 3~4일 뒤가
  // 되도록(7일 창 안 · 어떤 날짜에 실행해도 성립).
  t.assert("기준일(오늘−27)", await t.evalJs(setVal('[data-testid="life-sub-add"] input[aria-label="기준일"]', await t.evalJs(isoPlus(-27)))));
  t.assert("체험 종료일(오늘+2)", await t.evalJs(setVal('[data-testid="life-sub-add"] input[aria-label="체험 종료일"]', await t.evalJs(isoPlus(2)))));
  t.assert("카테고리 스트리밍", await t.evalJs(setSel('[data-testid="life-sub-add"] select[aria-label="카테고리"]', "스트리밍")));
  await t.click('.life-pop .btn.primary');
  await t.sleep(400);
  t.assert(
    "체험 배지(warn · D-2 취소 요망)",
    await t.evalJs(`(() => { const b = document.querySelector('[data-testid=life-sub-trial]'); return !!b && b.classList.contains('trial-warn') && b.textContent.includes('체험 D-2 취소 요망'); })()`)
  );
  const chips = await t.evalJs(`(() => { const c = document.querySelector('[data-testid=life-cat-chips]'); return c ? c.textContent : null; })()`);
  t.assert("카테고리 합계 칩(스트리밍 + 합계)", (chips || "").includes("스트리밍") && (chips || "").includes("합계"), chips || "");

  // 2) 결제 1건 — 6개월 추이·월 리포트 블록의 원료.
  t.assert("결제 팝오버", await t.evalJs(inRow("life-sub-row", "체험구독", '[data-testid="life-sub-pay"]')));
  await t.click('.life-pop .btn.primary');
  await t.sleep(400);
  t.assert(
    "6개월 추이 블록 + 막대 6칸",
    await t.evalJs(`(() => { const b = document.querySelector('[data-testid=life-trend-card]'); return !!b && b.querySelectorAll('.life-trend-track').length === 6; })()`)
  );
  t.assert(
    "월 리포트 한 줄(지난달 0 → 증감 없음)",
    await t.evalJs(`(() => { const r = document.querySelector('[data-testid=life-month-report]'); return !!r && r.textContent.includes('지난달 ₩0') && r.textContent.includes('이번달 ₩9,900'); })()`)
  );

  // 3) 타임라인 토글 — 기준일 덕에 7일 목록에 회차가 있다(next_due = 오늘+3~4).
  t.assert(
    "토글 존재 + 7일 on + 행 1개 이상",
    await t.evalJs(`(() => { const s = document.querySelector('[data-testid=life-upcoming-toggle]'); if (!s) return false;
      const b = s.querySelectorAll('button'); const rows = document.querySelectorAll('[data-testid=life-upcoming] .life-up-row');
      return b[0].classList.contains('on') && !b[1].classList.contains('on') && rows.length >= 1; })()`)
  );
  t.assert("이번 달 전환", await t.evalJs(`(() => { const b = document.querySelectorAll('[data-testid=life-upcoming-toggle] button')[1]; if (!b) return false; b.click(); return true; })()`));
  await t.sleep(200);
  t.assert(
    "이번 달 on + 블록 유지(월말 실행은 빈 문구)",
    await t.evalJs(`(() => { const b = document.querySelectorAll('[data-testid=life-upcoming-toggle] button');
      const blk = document.querySelector('[data-testid=life-upcoming]');
      return !b[0].classList.contains('on') && b[1].classList.contains('on') && !!blk; })()`)
  );

  // 4) 내보내기 버튼 3종 렌더 + CSV/JSON 클릭 → noticebar 경로 안내.
  t.assert("CSV 버튼", await t.evalJs("!!document.querySelector('[data-testid=life-export-csv]')"));
  t.assert("JSON 버튼", await t.evalJs("!!document.querySelector('[data-testid=life-export-json]')"));
  t.assert("가져오기 버튼", await t.evalJs("!!document.querySelector('[data-testid=life-import]')"));
  await t.click('[data-testid="life-export-csv"]');
  await t.sleep(300);
  const csvNotice = await t.evalJs(noticeText());
  t.assert("CSV 내보내기 안내", (csvNotice || "").includes("CSV 내보냈습니다"), csvNotice || "");
  await t.click('[data-testid="life-export-json"]');
  await t.sleep(300);
  const jsonNotice = await t.evalJs(noticeText());
  t.assert("JSON 백업 안내", (jsonNotice || "").includes("JSON 백업했습니다"), jsonNotice || "");

  // 5) 편집 폼에도 체험 종료일·카테고리가 프리필된다.
  t.assert("편집 팝오버", await t.evalJs(inRow("life-sub-row", "체험구독", '.life-amount.clickable')));
  t.assert(
    "편집 폼 프리필(체험 종료일·카테고리)",
    await t.evalJs(`(() => { const f = document.querySelector('[data-testid=life-sub-edit]'); const d = f && f.querySelector('[data-testid=life-sub-trial-input]'); const s = f && f.querySelector('[data-testid=life-sub-cat]'); return !!d && !!d.value && !!s && s.value === '스트리밍'; })()`)
  );
}
