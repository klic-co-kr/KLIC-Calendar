// S3 설정 토글 E2E — UI 클릭 → signal → DB 원본 → 렌더 전체 왕복.
export const title = "설정 토글 E2E(weekMon·showWeekNum·showWeekend·theme)";

const toggle = (label) => `(() => {
  const row = Array.from(document.querySelectorAll('.set-row')).find(r => r.querySelector('.set-label')?.textContent.trim() === ${JSON.stringify(label)});
  const b = row && row.querySelector('input[type=checkbox]');
  if (!b) return false; b.click(); return true; })()`;

async function roundTrip(t, label, dbKey, field, check) {
  const before = (await t.state()).settings[field];
  t.assert(`"${label}" 토글 발견·클릭`, await t.evalJs(toggle(label)) === true);
  await t.sleep(400);
  const after = (await t.state()).settings[field];
  t.assert(`${dbKey}: UI → signal 반전`, after === !before, `${before}→${after}`);
  const db = (await t.api("/db/settings")).settings || {};
  t.assert(`${dbKey}: DB 원본 반영`, db[dbKey] === after, `db=${db[dbKey]} ui=${after}`);
  await check(after);
}

export async function run(t) {
  t.assert("설정 패널 열림", await t.click("button[title=설정]") && (await t.state()).settings_open);
  await roundTrip(t, "월요일에 주 시작", "weekMon", "week_mon", async (on) => {
    const head = await t.evalJs("Array.from(document.querySelectorAll('.dowrow .dow:not(.wn)')).map(e => e.textContent.trim()).join('')");
    t.assert("헤더 순서 반영", head === (on ? "월화수목금토일" : "일월화수목금토"), `head=${head}`);
  });
  await roundTrip(t, "주 번호 표시", "showWeekNum", "show_week_num", async (on) => {
    const n = await t.evalJs("document.querySelectorAll('.weeknum').length");
    t.assert("주번호 열 렌더", n === (on ? 6 : 0), `weeknum=${n}`);
  });
  await roundTrip(t, "주말 표시", "showWeekend", "show_weekend", async (on) => {
    const n = await t.evalJs("document.querySelectorAll('.mrow:first-child .mcell').length");
    t.assert("주말 열 수 반영", n === (on ? 7 : 5), `cells=${n}`);
  });
  // 테마 — 테마 탭 모드 카드 클릭 → :root 배경 토큰(정본 .dark bg-main #0D1117).
  t.assert("테마 탭", await t.clickText("테마", ".settings-tab"));
  t.assert("다크 모드 카드", await t.click("[data-testid=theme-mode-dark]"));
  await t.sleep(500);
  const bg = await t.evalJs("getComputedStyle(document.documentElement).getPropertyValue('--bg').trim()");
  const db = (await t.api("/db/settings")).settings || {};
  t.assert("theme=dark: :root --bg 토큰·DB 원본", bg === "#0D1117" && db.theme === "dark",
    `bg=${bg} db=${db.theme}`);
  const light = await t.evalJs(`(() => {
    const panel = getComputedStyle(document.querySelector('.settings')).backgroundColor;
    const input = getComputedStyle(document.querySelector('.settings .set-input')).backgroundColor;
    return [panel, input]; })()`);
  t.assert("다크: 패널·입력칸에 흰 표면 없음", !light.includes("rgb(255, 255, 255)"), JSON.stringify(light));
  // 다크 가독성 회귀 핀 — 톱바 버튼·탭 글자가 표면과 대비(검은 글자 금지).
  const ink = await t.evalJs(`(() => Array.from(document.querySelectorAll('.topbar .btn:not(.primary), .topbar .tab:not(.active)'))
    .map(e => getComputedStyle(e).color).filter(c => { const [r, g, b] = c.match(/\\d+/g).map(Number); return r + g + b < 200; }))()`);
  t.assert("다크: 톱바 버튼·탭 글자 밝음", ink.length === 0, ink.join(","));
  t.assert("다크: color-scheme dark(네이티브 컨트롤)", (await t.evalJs("getComputedStyle(document.documentElement).colorScheme")).includes("dark"));
  await t.shot();
}
