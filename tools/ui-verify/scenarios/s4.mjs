// S4 일정 등록 E2E — 빈 셀 클릭 → 에디터 → 저장 → DB +1 → 칩 → 재기동 잔존.
import { rmSync } from "node:fs";

export const boot = null;
export const title = "일정 등록 E2E(에디터·DB·렌더·영속성)";

const TITLE = "S4 등록 검증 일정";

export async function run(t) {
  const dir = t.tempDir();
  try {
    await t.startApp({ dataDir: dir, fixture: "seed" });
    await t.gotoDate("2026-09-16", "m");
    const before = await t.api("/db/events");
    const opened = await t.click('.mcell[data-date="2026-09-23"]');
    t.assert("빈 셀 클릭 → 에디터 열림", opened && (await t.state()).editor_open);
    const filled = await t.evalJs(`(() => {
      const el = document.querySelector('.editor input.editor-input');
      if (!el) return false;
      const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
      set.call(el, ${JSON.stringify(TITLE)});
      el.dispatchEvent(new Event('input', { bubbles: true }));
      return el.value; })()`);
    t.assert("제목 입력", filled === TITLE, `value=${filled}`);
    await t.sleep(200);
    t.assert("저장 클릭", await t.clickText("저장", ".editor button"));
    await t.sleep(500);
    const after = await t.api("/db/events");
    t.assert("DB events +1", after.count === before.count + 1 && after.titles.includes(TITLE),
      `${before.count}→${after.count}`);
    const st = await t.state();
    t.assert("에디터 닫힘", !st.editor_open);
    const chip = await t.evalJs(`(() => {
      const el = Array.from(document.querySelectorAll('.mlayer .chip')).find(c => c.textContent.includes(${JSON.stringify(TITLE)}));
      if (!el) return null;
      const b = el.getBoundingClientRect();
      const cell = document.querySelector('.mcell[data-date="2026-09-23"]').getBoundingClientRect();
      return b.left >= cell.left - 1 && b.right <= cell.right + 1; })()`);
    t.assert("칩이 9/23 셀 안에 렌더", chip === true, `inCell=${chip}`);
    // 같은 주 다른 행이 깨지지 않았는지(“등록하면 주 깨짐” 회귀 핀).
    const hs = await t.evalJs("Array.from(document.querySelectorAll('.mrow')).map(r => Math.round(r.getBoundingClientRect().height))");
    t.assert("등록 후 행 높이 균일", new Set(hs).size === 1, `hs=${hs}`);
    await t.shot();

    // 영속성 — 같은 data-dir 재기동(시드 마커로 재적재 없음).
    let st2 = await t.startApp({ dataDir: dir, fixture: "seed" });
    // 첫 조회는 READY 직후 비동기로 온다(~0.3초) — 설정 쓰기는 더 이상 재조회를 부르지 않는다.
    for (let i = 0; i < 20 && !(st2.items || []).length; i++) {
      await t.sleep(150);
      st2 = await t.state();
    }
    const titles = (st2.items || []).map((i) => i.title);
    t.assert("재기동 후 /state 잔존", titles.includes(TITLE), `items=${titles.length}`);
    t.assert("재기동 시드 중복 없음", (await t.api("/db/events")).count === after.count);
  } finally {
    await t.stopApp();
    rmSync(dir, { recursive: true, force: true });
  }
}
