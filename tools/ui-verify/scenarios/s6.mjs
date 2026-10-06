// S6 레거시 이관 E2E(맥) — 사전 설정 보존 + 이관 설정 적용 + todos 이관.
import { rmSync } from "node:fs";

export const boot = null;
export const title = "레거시 이관 E2E(설정 적용·기존 키 보존·todos)";

export async function run(t) {
  const dir = t.tempDir();
  try {
    // 1차 부팅(이관 없음) — 사용자가 신규 앱에서 먼저 바꾼 설정을 선주입.
    await t.startApp({ dataDir: dir });
    await t.api("/dispatch", { cmd: "update_setting", key: "t24", value: true });
    // 2차 부팅 — 내장 legacy fixture 루트 주입(app/src/ui_test.rs write_legacy_fixture).
    const st = await t.startApp({ dataDir: dir, fixture: "legacy" });
    const db = (await t.api("/db/settings")).settings || {};
    t.assert("이관 weekMon=false 적용(UI·DB)", st.settings.week_mon === false && db.weekMon === false,
      `ui=${st.settings.week_mon} db=${db.weekMon}`);
    t.assert("이관 showWeekNum=true 적용", st.settings.show_week_num === true && db.showWeekNum === true);
    t.assert("이관 overlapThreshold=42·defaultAlertMin=15 기록", db.overlapThreshold === 42 && db.defaultAlertMin === 15,
      `ot=${db.overlapThreshold} am=${db.defaultAlertMin}`);
    t.assert("기존 키 보존(t24 선주입 true ≠ 레거시 false)", db.t24 === true && st.settings.t24 === true, `db=${db.t24}`);
    const tasks = st.tasks.map((x) => `${x.title}:${x.done}`);
    t.assert("todos 3건 이관(gt: 미러 제외)", st.tasks.length === 3 && !tasks.some((x) => x.includes("구글 미러")), tasks.join(","));
    t.assert("완료 상태 보존", st.tasks.filter((x) => x.done).length === 1);
    const head = await t.evalJs("Array.from(document.querySelectorAll('.dowrow .dow:not(.wn)')).map(e => e.textContent.trim()).join('')");
    t.assert("첫 화면 렌더 반영(일요일 시작·주번호)", head === "일월화수목금토" &&
      (await t.evalJs("document.querySelectorAll('.weeknum').length")) === 6, head);
    await t.shot();
    // 3차 부팅 — 멱등(재이관 없음).
    const st3 = await t.startApp({ dataDir: dir, fixture: "legacy" });
    t.assert("재부팅 멱등(tasks 중복 없음)", st3.tasks.length === 3, `tasks=${st3.tasks.length}`);
  } finally {
    await t.stopApp();
    rmSync(dir, { recursive: true, force: true });
  }
}
