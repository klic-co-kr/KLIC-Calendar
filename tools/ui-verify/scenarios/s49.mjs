// S49 전역 빠른 추가(Fantastical mini window) — 다른 앱이 앞에 있어도 Ctrl+Option+Space →
// 앱 팔레트 열림. 설정 끄면 무반응. 검증 빌드는 Shift를 더한 조합(본 앱 간섭 방지). System Events 키 주입(보조 기능 권한 필요 — S7과 같음).
import { execFileSync } from "node:child_process";
export const title = "전역 빠른 추가(Ctrl+Alt+Space)";
export const boot = { fixture: "seed" };

function hotkey() {
  execFileSync("osascript", ["-e", 'tell application "Finder" to activate', "-e", "delay 0.4",
    "-e", 'tell application "System Events" to key code 49 using {control down, option down, shift down}']);
}

export async function run(t) {
  t.assert("처음엔 팔레트 닫힘", (await t.state()).search_open === false);
  try { hotkey(); } catch (e) { t.assert("osascript 키 주입", false, String(e).slice(0, 120)); return; }
  await t.sleep(1200);
  t.assert("다른 앱 앞 → Ctrl+Alt+Space → 팔레트 열림", (await t.state()).search_open === true);
  await t.key("Escape");
  await t.api("/dispatch", { cmd: "update_setting", key: "globalQuickAdd", value: false });
  await t.sleep(300);
  hotkey();
  await t.sleep(1200);
  t.assert("설정 끔 → 무반응", (await t.state()).search_open === false);
}
