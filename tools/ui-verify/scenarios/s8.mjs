// S8 크래시 방어 회귀 — 에디터·설정 반복 개폐, 새로고침 키 DOM 주입 후 생존.
// 판정 기록: 네이티브 F5/⌘R/⌘⇧I는 OS 합성 키가 WKWebView에 닿지 않아
// (계획 판정 1) 주입 불가 — 여기서는 웹뷰 측 키 이벤트가 reload를 유발하지
// 않는지(백지 방어)와 반복 개폐 경합(44a3ee0 포커스 경합 크래시)만 핀한다.
export const title = "크래시 방어(에디터·설정 20회 개폐·reload 키 무해)";
export const boot = { fixture: "seed" };

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  let editorOk = 0;
  for (let i = 0; i < 20; i++) {
    const d = `2026-09-${String(14 + (i % 7)).padStart(2, "0")}`;
    await t.api("/click", { sel: `.mcell[data-date="${d}"]` });
    await t.sleep(60);
    const open = (await t.state()).editor_open;
    // 절반은 ✕, 절반은 Esc 체인 밖(✕만 에디터를 닫는다 — 상세와 별개).
    await t.api("/click", { sel: ".editor .detail-close" });
    await t.sleep(60);
    if (open && !(await t.state()).editor_open) editorOk++;
  }
  t.assert("에디터 20회 개폐", editorOk === 20, `ok=${editorOk}/20`);
  let settingsOk = 0;
  for (let i = 0; i < 20; i++) {
    await t.api("/click", { sel: "button[title=설정]" });
    await t.sleep(40);
    const open = (await t.state()).settings_open;
    await t.api("/key", { key: "Esc" });
    await t.sleep(40);
    if (open && !(await t.state()).settings_open) settingsOk++;
  }
  t.assert("설정 20회 개폐(Esc)", settingsOk === 20, `ok=${settingsOk}/20`);
  // 웹뷰 측 reload 계열 키 이벤트 — 앱 JS가 reload로 번역하지 않아야 한다.
  const marker = await t.evalJs(`(() => {
    window.__s8 = 's8-alive';
    for (const init of [{ key: 'F5' }, { key: 'r', metaKey: true }, { key: 'R', ctrlKey: true }]) {
      document.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, ...init }));
    }
    return window.__s8; })()`);
  await t.sleep(800);
  const still = await t.evalJs("window.__s8 || null");
  t.assert("reload 키 이벤트 후 페이지 유지(백지 없음)", marker === "s8-alive" && still === "s8-alive", `still=${still}`);
  const st = await t.state();
  const grid = await t.evalJs("document.querySelectorAll('.mrow').length");
  t.assert("/state·월 그리드 생존", !!st.settings && grid === 6, `rows=${grid}`);
  t.assert("오류 배너 없음", !(await t.evalJs("!!document.querySelector('.errorbar')")));
  await t.shot();
}
