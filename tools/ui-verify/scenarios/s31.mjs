import { readFileSync } from "node:fs";
// S31 본체 투명도 — 창 불투명도 슬라이더·배경만 투명(글자·팝오버 선명)·마우스 올리면 선명하게.
export const title = "본체 창 투명도(배경만·창 알파·hover-reveal)";
export const boot = { fixture: "seed" };

const setRange = (id, v) => `(() => { const el = document.querySelector('[data-testid=${id}]'); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, '${v}');
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
const hover = (on) => `(() => { document.querySelector('.appwrap').dispatchEvent(new MouseEvent('${on ? "mouseenter" : "mouseleave"}')); return true; })()`;
const probe = `(() => { const w = document.querySelector('.appwrap');
  return { win: w.dataset.appAlpha, bg: w.dataset.appBgAlpha, body: getComputedStyle(document.body).backgroundColor,
    wrap: getComputedStyle(w).backgroundColor, editor: document.querySelector('.settings') ? getComputedStyle(document.querySelector('.settings')).backgroundColor : null }; })()`;

export async function run(t) {
  let p = await t.evalJs(probe);
  t.assert("기본 불투명(1.00)", p.win === "1.00" && p.bg === "1.00", JSON.stringify(p));
  t.assert("설정 열기", await t.click("button[title=설정]"));
  t.assert("테마 탭(창 투명도)", await t.clickText("테마", ".settings-tab"));
  t.assert("창 불투명도 50%", await t.evalJs(setRange("set-app-opacity", 50)));
  await t.sleep(300);
  const db = (await t.api("/db/settings")).settings || {};
  t.assert("appOpacity 영속 0.5", db.appOpacity === 0.5, JSON.stringify(db.appOpacity));
  // 커서가 창 위(기본) — hover-reveal로 선명 유지.
  p = await t.evalJs(probe);
  t.assert("창 위 커서 → 선명(1.00)", p.bg === "1.00", JSON.stringify(p));
  await t.evalJs(hover(false));
  await t.sleep(300);
  p = await t.evalJs(probe);
  t.assert("커서 이탈 → 배경만 0.50·창 1.00", p.bg === "0.50" && p.win === "1.00", JSON.stringify(p));
  t.assert("body 투명·앱 배경 반투명", p.body === "rgba(0, 0, 0, 0)" && /rgba\(.*0\.5\)|color\(srgb .* \/ 0\.5\)/.test(p.wrap), `${p.body} | ${p.wrap}`);
  t.assert("설정 모달은 불투명 유지", p.editor && !/\/ 0\.5|, 0\.5\)/.test(p.editor), p.editor);
  // 영역별 실효 불투명도(자신+조상 배경 알파 합성) — 모두 0.50이어야 한다
  // (안쪽 면까지 반투명이면 겹쳐 진해진다: 칸 0.83·사이드바 0.70 식).
  const eff = await t.evalJs(readFileSync(new URL("../lib/alpha_probe.js", import.meta.url), "utf8"));
  const vals = Object.values(eff);
  t.assert("사이드바·툴바·타이틀바·상태바·요일·칸 실효 투명도 동일(0.50)", vals.every((v) => v === 0.5), JSON.stringify(eff));
  await t.shot("s31-translucent");
  // 창 알파 모드.
  t.assert("배경만 투명 끄기", await t.click("[data-testid=set-app-bgonly]"));
  await t.sleep(300);
  p = await t.evalJs(probe);
  t.assert("창 알파 모드 → 창 0.50·배경 1.00", p.win === "0.50" && p.bg === "1.00", JSON.stringify(p));
  await t.evalJs(hover(true));
  await t.sleep(250);
  p = await t.evalJs(probe);
  t.assert("커서 복귀 → 창 1.00", p.win === "1.00", JSON.stringify(p));
  // hover-reveal 끄면 커서가 있어도 반투명.
  await t.click("[data-testid=set-app-hover]");
  await t.sleep(300);
  p = await t.evalJs(probe);
  t.assert("hover-reveal 끔 → 커서 위에서도 0.50", p.win === "0.50", JSON.stringify(p));
  // 원복(100%).
  await t.evalJs(setRange("set-app-opacity", 100));
  await t.sleep(300);
  p = await t.evalJs(probe);
  t.assert("100% → 불투명 복귀", p.win === "1.00" && p.bg === "1.00", JSON.stringify(p));
}
