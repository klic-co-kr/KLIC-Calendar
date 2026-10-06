export const title = "알림 바 자동 닫힘·경로 정리";
export const boot = { fixture: "seed" };
const setVal = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
export async function run(t) {
  await t.key("k", true);
  await t.evalJs(setVal("input.search-input", "csv"));
  await t.sleep(300);
  await t.evalJs("(() => { const c = Array.from(document.querySelectorAll('.cmd-hit')).find(x => x.textContent.includes('CSV')); c && c.click(); return !!c; })()");
  await t.sleep(400);
  const shown = await t.evalJs("document.querySelector('.noticebar span')?.textContent || ''");
  t.assert("화면 문구는 파일 이름만(임시 경로 숨김)", /calendar-\d{8}-\d{4}\.csv$/.test(shown) && !shown.includes("/var/folders"), shown);
  await t.sleep(7500);
  t.assert("7초 뒤 저절로 닫힘", (await t.evalJs("!!document.querySelector('.noticebar')")) === false && (await t.state()).notice === null);
}
