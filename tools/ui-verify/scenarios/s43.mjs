// S43 테마 탭 — KLIC-Todak 외관 이식: 일반 탭에서 분리 · 모드(라이트/다크/시스템) ·
// 디자인 테마 4종 · 강조색 · 컬러 테마 · 글꼴(번들) → :root 토큰·DB·렌더.
export const title = "테마 탭(모드·디자인 테마·강조색·컬러 테마·글꼴)";
export const boot = { fixture: "seed" };

const cssVar = (n) => `getComputedStyle(document.documentElement).getPropertyValue('${n}').trim()`;
const db = async (t) => (await t.api("/db/settings")).settings || {};
// 주요 면의 계산 배경 — 다크에서 흰 면(255,255,255)이 남으면 회귀.
const surfaces = `(() => ['.sidebar', '.topbar', '.titlebar', '.statusbar', '.monthview', '.dowrow', '.settings']
  .map(s => { const e = document.querySelector(s); return e ? [s, getComputedStyle(e).backgroundColor] : [s, null]; }))()`;
// 톱바 버튼·사이드바 글자 대비(WCAG) — 글자색 vs 가장 가까운 불투명 조상 배경.
const contrastProbe = `(() => {
  const rgb = (c) => { const m = c.match(/[\\d.]+/g); if (!m) return [0,0,0,0]; const v = m.slice(0, 4).map(Number);
    return c.startsWith('color(') ? [v[0] * 255, v[1] * 255, v[2] * 255, v[3] ?? 1] : v; };
  const lum = ([r, g, b]) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; };
    return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
  const bgOf = (el) => { for (; el; el = el.parentElement) { const c = rgb(getComputedStyle(el).backgroundColor);
    if ((c[3] ?? 1) > 0.5 || c.length === 3) return c; } return [255, 255, 255]; };
  const out = [];
  for (const sel of ['.topbar .btn', '.side-cal-name', '.tb-title', '.dow', '.chip-title', '.mbar']) {
    const e = document.querySelector(sel); if (!e) continue;
    const a = lum(rgb(getComputedStyle(e).color)), b = lum(bgOf(e));
    out.push([sel, Math.round(((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)) * 10) / 10]);
  }
  return out; })()`;

async function openTab(t) {
  if (!(await t.state()).settings_open) await t.click("button[title=설정]");
  return t.clickText("테마", ".settings-tab");
}
async function closeSettings(t) {
  await t.click(".settings-close");
  await t.sleep(250);
}

export async function run(t) {
  t.assert("설정 열기", await t.click("button[title=설정]"));
  const tabs = await t.evalJs("Array.from(document.querySelectorAll('.settings-tab')).map(e => e.textContent.trim())");
  t.assert("탭 순서: 일반 다음 테마", tabs[0] === "일반" && tabs[1] === "테마", tabs.join(","));
  const general = await t.evalJs("document.querySelector('.settings-body').textContent");
  t.assert("일반 탭에서 모양(테마·강조색·디자인·불투명도) 제거",
    !/디자인 테마|강조색|창 불투명도/.test(general), general.slice(0, 120));

  t.assert("테마 탭 열기", await openTab(t));
  const counts = await t.evalJs(`({ mode: document.querySelectorAll('.mode-card').length,
    design: document.querySelectorAll('.design-card').length, accent: document.querySelectorAll('.accent-swatches > .accent-swatch').length,
    ct: document.querySelectorAll('.ct-card').length, font: document.querySelectorAll('.font-card').length,
    opacity: !!document.querySelector('[data-testid=set-app-opacity]') })`);
  t.assert("모드3·디자인4·강조13·컬러20·글꼴10·창 투명도", counts.mode === 3 && counts.design === 4 && counts.accent === 13
    && counts.ct === 20 && counts.font === 10 && counts.opacity, JSON.stringify(counts));
  const aria = await t.evalJs("Array.from(document.querySelectorAll('.design-card')).every(b => b.getAttribute('aria-label') && b.hasAttribute('aria-pressed'))");
  t.assert("디자인 카드 접근성 이름·aria-pressed", aria === true);
  await t.shot("s43-tab-light");

  // 번들 글꼴 — asset handler 응답(fetch)·@font-face 로드.
  await t.evalJs("(() => { window.__font = null; fetch('/fonts/paperlogy-regular.woff2').then(r => r.arrayBuffer().then(b => { window.__font = [r.status, r.headers.get('content-type'), b.byteLength]; })).catch(e => { window.__font = String(e); }); return true; })()");
  await t.sleep(600);
  const font = await t.evalJs("window.__font");
  t.assert("번들 글꼴 응답 200·font/woff2", Array.isArray(font) && font[0] === 200 && font[1] === "font/woff2" && font[2] > 100000, JSON.stringify(font));

  // 디자인 테마 4종 × 라이트/다크 — 토큰·글꼴·흰 면·대비.
  const want = {
    default: { radius: "6px", font: "Pretendard GOV", bg: "#f8f9fa" },
    toss: { radius: "12px", font: "Spoqa Han Sans Neo", bg: "#f9fafb" },
    notion: { radius: "8px", font: "Freesentation", bg: "#f6f5f4" },
    klic: { radius: "14px", font: "Paperlogy", bg: "#F4F6FA" },
  };
  for (const mode of ["light", "dark"]) {
    await openTab(t);
    t.assert(`모드 ${mode}`, await t.click(`[data-testid=theme-mode-${mode}]`));
    for (const [id, w] of Object.entries(want)) {
      await openTab(t);
      t.assert(`디자인 ${id} 클릭(${mode})`, await t.click(`[data-testid=design-${id}]`));
      await t.sleep(400);
      const v = await t.evalJs(`({ radius: ${cssVar("--radius")}, bg: ${cssVar("--bg")}, font: getComputedStyle(document.body).fontFamily,
        scheme: getComputedStyle(document.documentElement).colorScheme, pressed: document.querySelector('[data-testid=design-${id}]').getAttribute('aria-pressed') })`);
      const d = await db(t);
      t.assert(`${id}/${mode}: radius·글꼴·DB`, v.radius === w.radius && v.font.includes(w.font) && d.designTheme === id && v.pressed === "true",
        JSON.stringify(v));
      t.assert(`${id}/${mode}: 배경 토큰·color-scheme`, mode === "light" ? v.bg === w.bg && v.scheme.includes("light")
        : v.bg === "#0D1117" && v.scheme.includes("dark"), JSON.stringify(v));
      await closeSettings(t);
      await t.sleep(700); // 글꼴 로드
      const loaded = await t.evalJs(`document.fonts.check('12px "${w.font}"')`);
      t.assert(`${id}/${mode}: 기본 글꼴 로드됨`, loaded === true);
      if (mode === "dark") {
        const s = await t.evalJs(surfaces);
        const white = s.filter(([, c]) => c && /rgb\(255, 255, 255\)/.test(c));
        t.assert(`${id}/dark: 흰 면 없음`, white.length === 0, JSON.stringify(white));
      }
      const c = await t.evalJs(contrastProbe);
      const low = c.filter(([sel, r]) => r < (sel === ".dow" ? 3 : 4.5));
      t.assert(`${id}/${mode}: 글자 대비(본문 4.5·요일 3)`, low.length === 0, JSON.stringify(c));
      await t.shot(`s43-${id}-${mode}`);
    }
  }

  // system 모드 — 미디어 쿼리 블록 존재 + DB.
  await openTab(t);
  t.assert("시스템 모드", await t.click("[data-testid=theme-mode-system]"));
  await t.sleep(300);
  const sys = await t.evalJs("Array.from(document.querySelectorAll('style')).some(s => s.textContent.includes('@media (prefers-color-scheme: dark)'))");
  t.assert("system: prefers-color-scheme 블록·DB", sys === true && (await db(t)).theme === "system");
  await t.click("[data-testid=theme-mode-light]");

  // 모서리 — 0px(각지게)·20px·테마 기본, 파생 토큰·실제 렌더·디자인 변경 시 리셋.
  await openTab(t);
  await t.click("[data-testid=design-klic]");
  await openTab(t);
  t.assert("모서리 카드 8개", (await t.evalJs("document.querySelectorAll('.radius-card').length")) === 8);
  t.assert("모서리 0px", await t.click("[data-testid=radius-0]"));
  await t.sleep(300);
  let rr = await t.evalJs(`({ r: ${cssVar("--radius")}, month: getComputedStyle(document.querySelector('.monthview')).borderTopLeftRadius,
    modal: getComputedStyle(document.querySelector('.settings')).borderTopLeftRadius, btn: getComputedStyle(document.querySelector('.topbar .btn')).borderTopLeftRadius })`);
  t.assert("0px → 월 카드·모달·버튼 모두 0·DB", rr.r === "0px" && rr.month === "0px" && rr.modal === "0px" && rr.btn === "0px"
    && (await db(t)).radius === "0", JSON.stringify(rr));
  await closeSettings(t);
  await t.shot("s43-radius-0");
  await openTab(t);
  t.assert("모서리 20px", await t.click("[data-testid=radius-20]"));
  await t.sleep(300);
  rr = await t.evalJs(`({ r: ${cssVar("--radius")}, month: getComputedStyle(document.querySelector('.monthview')).borderTopLeftRadius,
    modal: getComputedStyle(document.querySelector('.settings')).borderTopLeftRadius })`);
  t.assert("20px → 월 카드 20·모달 24", rr.r === "20px" && rr.month === "20px" && rr.modal === "24px", JSON.stringify(rr));
  await closeSettings(t);
  await t.shot("s43-radius-20");
  await openTab(t);
  await t.click("[data-testid=design-toss]");
  await t.sleep(300);
  t.assert("디자인 변경 → 모서리 테마 기본(12px)", (await t.evalJs(cssVar("--radius"))) === "12px" && (await db(t)).radius === "");
  await openTab(t);
  await t.click("[data-testid=radius-8]");
  await t.click("[data-testid=radius-theme]");
  await t.sleep(300);
  t.assert("테마 기본 버튼 → 12px", (await t.evalJs(cssVar("--radius"))) === "12px");
  await t.click("[data-testid=design-klic]");

  // 강조색 — 프리셋·on-accent 대비.
  await openTab(t);
  await t.click("[data-testid=design-klic]");
  await openTab(t);
  t.assert("강조색 바이올렛", await t.click("[data-testid=accent-violet]"));
  await t.sleep(300);
  let a = await t.evalJs(`({ accent: ${cssVar("--accent")}, on: ${cssVar("--on-accent")} })`);
  t.assert("violet → --accent #6F42C1·DB", a.accent === "#6F42C1" && (await db(t)).accent === "violet", JSON.stringify(a));
  await t.click("[data-testid=accent-amber]");
  await t.sleep(300);
  a = await t.evalJs(`({ accent: ${cssVar("--accent")}, on: ${cssVar("--on-accent")} })`);
  t.assert("amber → 글자색 어둡게(on-accent)", a.accent === "#F59E0B" && a.on === "#0D1117", JSON.stringify(a));
  await t.click("[data-testid=accent-theme]");

  // 컬러 테마 — 전체 팔레트·명암 전환·해제.
  await openTab(t);
  t.assert("컬러 테마 Dracula", await t.click("[data-testid=ct-dracula]"));
  await t.sleep(400);
  let ct = await t.evalJs(`({ bg: ${cssVar("--bg")}, accent: ${cssVar("--accent")}, radius: ${cssVar("--radius")}, scheme: getComputedStyle(document.documentElement).colorScheme })`);
  t.assert("dracula: 팔레트·다크·디자인 radius 유지·DB", ct.bg === "#21222c" && ct.accent === "#bd93f9" && ct.radius === "14px"
    && ct.scheme.includes("dark") && (await db(t)).colorTheme === "dracula", JSON.stringify(ct));
  await closeSettings(t);
  await t.shot("s43-ct-dracula");
  await openTab(t);
  await t.click("[data-testid=ct-solarized-light]");
  await t.sleep(300);
  ct = await t.evalJs(`({ bg: ${cssVar("--bg")}, scheme: getComputedStyle(document.documentElement).colorScheme })`);
  t.assert("solarized-light: 라이트 팔레트", ct.bg === "#eee8d5" && ct.scheme.includes("light"), JSON.stringify(ct));
  t.assert("기본으로 복원", await t.click("[data-testid=ct-clear]"));
  await t.sleep(300);
  t.assert("컬러 테마 해제 → klic 팔레트", (await t.evalJs(cssVar("--bg"))) === "#F4F6FA" && (await db(t)).colorTheme === "");

  // 글꼴 — 개별 선택 → 테마 변경 시 테마 기본으로.
  await openTab(t);
  const gm = await t.evalJs("Array.from(document.querySelectorAll('.font-card')).findIndex(b => b.textContent.includes('Gmarket'))");
  t.assert("Gmarket Sans 선택", await t.click(`.font-card:nth-child(${gm + 1})`));
  await t.sleep(700);
  t.assert("font=Gmarket Sans → body 글꼴·로드·DB", (await t.evalJs("getComputedStyle(document.body).fontFamily")).startsWith("\"Gmarket Sans\"")
    && (await t.evalJs(`document.fonts.check('12px "Gmarket Sans"')`)) === true && (await db(t)).font === "Gmarket Sans");
  await t.click("[data-testid=design-toss]");
  await t.sleep(300);
  t.assert("디자인 변경 → 글꼴 테마 기본(Spoqa)", (await t.evalJs("getComputedStyle(document.body).fontFamily")).includes("Spoqa") && (await db(t)).font === "");
  await t.click("[data-testid=design-klic]");

  // 재기동 영속 — 다크·강조색 유지.
  await openTab(t);
  await t.click("[data-testid=theme-mode-dark]");
  await t.click("[data-testid=accent-teal]");
  await t.sleep(300);
  const st = (await t.state()).settings;
  t.assert("signal 반영(dark·teal)", st.theme === "dark" && st.accent === "teal", JSON.stringify({ theme: st.theme, accent: st.accent }));
}
