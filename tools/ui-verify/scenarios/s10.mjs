// S10 창 리사이즈 적응 — 배율·좁은 창 서랍·월 lane·툴바 무줄바꿈·넘침 없음.
// 창 크기 변경은 System Events(보조 기능 권한 필요).
import { execFileSync } from "node:child_process";

export const title = "리사이즈 적응(배율·서랍 사이드바·월 lane·넘침 없음)";
export const boot = { fixture: "seed" };

function resize(w, h) {
  const pid = execFileSync("pgrep", ["-f", "calendar --ui-test"], { encoding: "utf8" }).trim().split("\n")[0];
  execFileSync("osascript", ["-e",
    `tell application "System Events" to tell (first window of (first process whose unix id is ${pid}) whose name is "Calendar") to set {position, size} to {{20, 40}, {${w}, ${h}}}`]);
}

const probe = `(() => {
  const c = document.querySelector('.content'), cb = c.getBoundingClientRect();
  const mv = document.querySelector('.monthview')?.getBoundingClientRect();
  return {
    css: [innerWidth, innerHeight],
    narrow: document.querySelector('.appwrap').classList.contains('narrow'),
    sidebar: !!document.querySelector('.app > .sidebar'),
    fits: !!mv && mv.bottom <= cb.bottom + 0.5 && mv.right <= cb.right + 0.5,
    hscroll: c.scrollWidth > c.clientWidth,
    wrapped: Array.from(document.querySelectorAll('.topbar .btn, .topbar .tab, .tb-title')).filter(e => e.getBoundingClientRect().height > 44).map(e => e.textContent.trim()),
    rowMin: getComputedStyle(document.querySelector('.mgrid')).getPropertyValue('--mrow-min').trim(),
  }; })()`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  const cases = [
    { w: 720, h: 520, narrow: true, zoomed: true },
    { w: 1000, h: 680, narrow: false, zoomed: true },
    { w: 1280, h: 820, narrow: false, zoomed: false },
    { w: 1600, h: 1000, narrow: false, zoomed: true },
  ];
  const seen = [];
  for (const c of cases) {
    try { resize(c.w, c.h); } catch (e) { t.assert("창 크기 변경(System Events 권한)", false, e.message); return; }
    await t.sleep(900);
    const p = await t.evalJs(probe);
    const tag = `${c.w}×${c.h}`;
    const scaled = Math.abs(p.css[0] - c.w) > 2;
    t.assert(`${tag}: 배율 ${c.zoomed ? "적용" : "100%"}`, scaled === c.zoomed, `css=${p.css}`);
    t.assert(`${tag}: ${c.narrow ? "서랍 사이드바" : "고정 사이드바"}`, p.narrow === c.narrow && p.sidebar === !c.narrow,
      `narrow=${p.narrow} sidebar=${p.sidebar}`);
    t.assert(`${tag}: 월 그리드가 창 안에 맞음`, p.fits && !p.hscroll, JSON.stringify(p));
    t.assert(`${tag}: 툴바 줄바꿈 없음`, p.wrapped.length === 0, p.wrapped.join(","));
    seen.push(p.rowMin);
    if (c.narrow) {
      await t.click('button[title="사이드바 표시/숨김"]');
      t.assert(`${tag}: ☰ → 서랍 열림`, await t.evalJs("!!document.querySelector('.drawer .sidebar')"));
      await t.shot(`${t.id}-narrow`);
      await t.click(".drawer-backdrop");
      t.assert(`${tag}: 배경 클릭 → 서랍 닫힘`, !(await t.evalJs("!!document.querySelector('.drawer')")));
    }
  }
  t.assert("창 높이에 따라 월 lane 수 변화", new Set(seen).size >= 2, seen.join(","));
  // 최소 창 크기 — 더 작게 요청해도 720×520 CSS 이상이 유지된다.
  resize(500, 360);
  await t.sleep(900);
  const p = await t.evalJs(probe);
  t.assert("최소 창 크기 계약(720×520)", p.fits && p.css[0] >= 720 / 0.85 - 2, `css=${p.css}`);
  resize(1280, 820);
  await t.sleep(700);
}
