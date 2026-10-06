// S12 수동 배율 — Ctrl+= / − / 0, 상태바 버튼, 설정 영속·재기동 복원, 한계.
import { rmSync } from "node:fs";

export const title = "수동 배율(단축키·상태바 버튼·영속·한계)";
export const boot = null;

const probe = "(() => ({ w: innerWidth, label: document.querySelector('.sb-zval')?.textContent.trim(), fits: (() => { const c = document.querySelector('.content').getBoundingClientRect(); const m = document.querySelector('.monthview').getBoundingClientRect(); return m.bottom <= c.bottom + 0.5 && m.right <= c.right + 0.5; })() }))()";

export async function run(t) {
  const dir = t.tempDir();
  try {
    await t.startApp({ dataDir: dir });
    let p = await t.evalJs(probe);
    t.assert("기본 100%", p.label === "100%" && p.w === 1280, JSON.stringify(p));
    await t.key("=", true);
    await t.sleep(500);
    p = await t.evalJs(probe);
    t.assert("Ctrl+= → 110%·CSS 폭 축소", p.label === "110%" && p.w < 1280 && p.fits, JSON.stringify(p));
    await t.click('.sb-zbtn[aria-label="확대"]');
    await t.sleep(500);
    t.assert("상태바 + → 120%", (await t.evalJs(probe)).label === "120%");
    const db = (await t.api("/db/settings")).settings || {};
    t.assert("uiZoom 영속", db.uiZoom === 1.2, `db=${db.uiZoom}`);
    await t.startApp({ dataDir: dir });
    await t.sleep(500);
    p = await t.evalJs(probe);
    t.assert("재기동 후 120% 복원", p.label === "120%" && p.fits, JSON.stringify(p));
    await t.shot();
    for (let i = 0; i < 8; i++) await t.api("/key", { key: "=", ctrl: true });
    await t.sleep(600);
    t.assert("상한 150%", (await t.evalJs(probe)).label === "150%");
    for (let i = 0; i < 10; i++) await t.api("/key", { key: "-", ctrl: true });
    await t.sleep(600);
    p = await t.evalJs(probe);
    t.assert("하한 80%·그리드 들어맞음", p.label === "80%" && p.fits, JSON.stringify(p));
    await t.click(".sb-zval");
    await t.sleep(500);
    t.assert("배율 숫자 클릭 → 100% 초기화", (await t.evalJs(probe)).label === "100%");
  } finally {
    await t.stopApp();
    rmSync(dir, { recursive: true, force: true });
  }
}
