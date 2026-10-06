// S97 콘솔 오류 탐침 — 클릭 경로 전반에서 webview console.error/warn·window.onerror·
// unhandledrejection을 모아 0건인지 본다(클릭 시 로그가 생기면 결함).
export const title = "클릭 경로 콘솔 오류 0건";
export const boot = { fixture: "seed" };

const hook = `(() => { if (window.__errs) return true; window.__errs = [];
  const push = (k, a) => window.__errs.push(k + ': ' + Array.from(a).map(x => { try { return typeof x === 'string' ? x : (x && x.message) || JSON.stringify(x); } catch { return String(x); } }).join(' ').slice(0, 300));
  const oe = console.error, ow = console.warn;
  console.error = function () { push('error', arguments); return oe.apply(console, arguments); };
  console.warn = function () { push('warn', arguments); return ow.apply(console, arguments); };
  window.addEventListener('error', e => window.__errs.push('onerror: ' + (e.message || e.type) + ' @' + (e.filename || '') + ':' + (e.lineno || '')), true);
  window.addEventListener('unhandledrejection', e => window.__errs.push('rejection: ' + String(e.reason).slice(0, 300)));
  return true; })()`;
const errs = () => "window.__errs || []";
const clickAll = (sel, max = 12) => `(() => { const els = Array.from(document.querySelectorAll(${JSON.stringify(sel)})).slice(0, ${max}); els.forEach(e => e.click()); return els.length; })()`;

export async function run(t) {
  t.assert("훅 설치", await t.evalJs(hook));
  await t.gotoDate("2026-09-16", "m");
  // 뷰 전환·이동.
  for (const k of ["w", "d", "a", "y", "q", "m", "ArrowRight", "ArrowLeft", "t", "g"]) { await t.key(k); await t.sleep(150); }
  await t.key("Escape");
  // 월 칸·칩·바·더보기·미니 달력.
  await t.evalJs(clickAll(".mini-cell", 3)); await t.sleep(200);
  await t.gotoDate("2026-09-16", "m");
  await t.evalJs("(() => { const c = document.querySelector('.chip'); c && c.click(); return !!c; })()"); await t.sleep(300);
  await t.evalJs(clickAll(".editor .cal-color", 3)); await t.sleep(150);
  await t.key("Escape");
  await t.evalJs("(() => { const b = document.querySelector('.mbar'); b && b.click(); return !!b; })()"); await t.sleep(300);
  await t.key("Escape");
  // 호버 카드.
  await t.evalJs("(() => { const c = document.querySelector('.chip'); c && c.dispatchEvent(new MouseEvent('mouseenter', { bubbles: true, clientX: 400, clientY: 400 })); return true; })()");
  await t.sleep(300);
  await t.evalJs("(() => { const c = document.querySelector('.chip'); c && c.dispatchEvent(new MouseEvent('mouseleave', { bubbles: true })); return true; })()");
  // 팔레트·도움말.
  await t.key("k", true); await t.sleep(300); await t.key("Escape");
  await t.key("?"); await t.sleep(300); await t.key("Escape");
  // 설정 모든 탭 + 테마 탭 카드들.
  await t.click("button[title=설정]"); await t.sleep(300);
  const tabs = await t.evalJs("Array.from(document.querySelectorAll('.settings-tab')).map(e => e.textContent.trim())");
  for (const tab of tabs) { await t.clickText(tab, ".settings-tab"); await t.sleep(250); }
  await t.clickText("테마", ".settings-tab");
  for (const sel of ["[data-testid=design-toss]", "[data-testid=theme-mode-dark]", "[data-testid=accent-violet]", "[data-testid=radius-20]",
    "[data-testid=ct-dracula]", "[data-testid=ct-clear]", "[data-testid=font-4]", "[data-testid=font-theme]", "[data-testid=theme-mode-light]",
    "[data-testid=accent-theme]", "[data-testid=radius-theme]", "[data-testid=design-klic]"]) {
    await t.click(sel); await t.sleep(200);
  }
  await t.click(".settings-close"); await t.sleep(200);
  // 사이드바·상태바·타이틀바 버튼.
  await t.evalJs("(() => { const b = document.querySelector('.sb-quick'); b && b.click(); return true; })()"); await t.sleep(200);
  await t.evalJs("(() => { const b = document.querySelector('.sbq-item'); b && b.click(); return true; })()"); await t.sleep(300);
  await t.key("Escape");
  await t.evalJs("(() => { const b = document.querySelector('.tb-icon.bell'); b && b.click(); return true; })()"); await t.sleep(200);
  await t.evalJs("(() => { const b = document.querySelector('.bell-backdrop'); b && b.click(); return true; })()");
  // 주·일 그리드 빈 칸 클릭.
  await t.key("w"); await t.sleep(300);
  await t.evalJs("(() => { const g = document.querySelector('.wtimegrid'); if (!g) return false; const r = g.getBoundingClientRect(); const o = { bubbles: true, clientX: r.left + 20, clientY: r.top + 200, button: 0 }; g.dispatchEvent(new MouseEvent('mousedown', { ...o, buttons: 1 })); g.dispatchEvent(new MouseEvent('mouseup', o)); g.dispatchEvent(new MouseEvent('click', o)); return true; })()");
  await t.sleep(300); await t.key("Escape"); await t.key("m");
  await t.sleep(400);
  const list = await t.evalJs(errs());
  t.assert("콘솔 error/warn/onerror 0건", list.length === 0, JSON.stringify(list).slice(0, 1500));
}
