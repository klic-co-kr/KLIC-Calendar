// S1 부팅 무결성 — 하이드레이트 = DB 원본, CSS 주입, 월 그리드 구조.
import { rmSync } from "node:fs";

export const boot = null;
export const title = "부팅 무결성(하이드레이트·CSS·그리드 구조)";

// DB 키 → /state.settings 필드.
const MAP = {
  weekMon: "week_mon", t24: "t24", showWeekend: "show_weekend",
  showWeekNum: "show_week_num", theme: "theme", designTheme: "design_theme",
};

export async function run(t) {
  // 1) 설정을 DB에 기록 → 재기동 → 하이드레이트가 원본과 같아야 한다.
  const dir = t.tempDir();
  try {
    await t.startApp({ dataDir: dir });
    for (const [key, value] of [["t24", false], ["showWeekNum", true], ["weekMon", false]]) {
      await t.api("/dispatch", { cmd: "update_setting", key, value });
    }
    const st = await t.startApp({ dataDir: dir });
    const db = (await t.api("/db/settings")).settings || {};
    const mism = Object.entries(MAP)
      .filter(([k]) => k in db)
      .filter(([k, f]) => st.settings[f] !== db[k])
      .map(([k, f]) => `${k}: db=${JSON.stringify(db[k])} ui=${JSON.stringify(st.settings[f])}`);
    t.assert("하이드레이트 = /db/settings 원본(재기동)", mism.length === 0 && "t24" in db,
      mism.join("; ") || `keys=${Object.keys(db).join(",")}`);

    const rules = await t.evalJs(
      "Array.from(document.styleSheets).reduce((n, s) => { try { return n + s.cssRules.length } catch { return n } }, 0)");
    t.assert("스타일시트 파싱 룰 > 200(CSS 미주입 회귀 핀)", rules > 200, `rules=${rules}`);

    const g = await t.evalJs(`(() => {
      const rs = Array.from(document.querySelectorAll('.mrow'));
      return { rows: rs.length,
        tracks: rs.map(r => getComputedStyle(r).gridTemplateColumns.split(' ').length),
        cells: rs.map(r => r.querySelectorAll('.mcell').length),
        weeknums: document.querySelectorAll('.weeknum').length,
        head: Array.from(document.querySelectorAll('.dowrow .dow:not(.wn)')).map(e => e.textContent.trim()).join('') };
    })()`);
    t.assert("월 그리드 6행·각 7셀", g.rows === 6 && g.cells.every((c) => c === 7), `cells=${g.cells}`);
    t.assert("행 트랙 = 8(주번호 열 포함)", g.tracks.every((n) => n === 8), `tracks=${g.tracks}`);
    t.assert("주번호 6개·헤더 일요일 시작", g.weeknums === 6 && g.head === "일월화수목금토",
      `weeknums=${g.weeknums} head=${g.head}`);
    const layer = await t.evalJs(
      "(() => { const el = document.querySelector('.mlayer'); return el ? getComputedStyle(el).position : 'absent'; })()");
    t.assert("lane 레이어 absent 또는 absolute", layer === "absent" || layer === "absolute", `pos=${layer}`);
    await t.shot();
  } finally {
    await t.stopApp();
    rmSync(dir, { recursive: true, force: true });
  }
}
