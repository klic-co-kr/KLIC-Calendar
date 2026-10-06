// S7 위젯·오버레이 — SetOverlayMode(Widget) → 위젯 창 생성, Disabled → 소멸.
// 창 수는 System Events(보조 기능 권한 필요)로 센다 — 권한이 없으면 실패로 보고.
import { execFileSync } from "node:child_process";

export const title = "위젯·오버레이(창 생성·소멸·설정 반영)";
export const boot = { fixture: "seed" };

function windowCount() {
  const out = execFileSync("osascript", ["-e",
    `tell application "System Events" to count (windows of (every process whose unix id is ${pid()}))`],
    { encoding: "utf8" }).trim();
  return Number(out.split(",")[0]);
}
let pidCache = null;
function pid() {
  if (pidCache) return pidCache;
  pidCache = execFileSync("pgrep", ["-f", "calendar --ui-test"], { encoding: "utf8" }).trim().split("\n")[0];
  return pidCache;
}

export async function run(t) {
  pidCache = null;
  let base;
  try {
    base = windowCount();
  } catch (e) {
    t.assert("창 수 조회(System Events 권한)", false, e.message);
    return;
  }
  const r = await t.api("/dispatch", { cmd: "set_overlay", mode: "Widget" });
  t.assert("SetOverlayMode(Widget) dispatch", r.ok === true, JSON.stringify(r));
  let after = base;
  for (let i = 0; i < 15 && after <= base; i++) { await t.sleep(300); after = windowCount(); }
  t.assert("위젯 창 생성(창 수 +1)", after === base + 1, `${base}→${after}`);
  const db = (await t.api("/db/settings")).settings || {};
  t.assert("메인 창 생존·설정 조회", typeof db === "object");
  await t.shot();
  const r2 = await t.api("/dispatch", { cmd: "set_overlay", mode: "Disabled" });
  let gone = after;
  for (let i = 0; i < 15 && gone > base; i++) { await t.sleep(300); gone = windowCount(); }
  t.assert("Disabled → 위젯 창 소멸", r2.ok === true && gone === base, `${after}→${gone}`);
  t.assert("메인 /state 생존", !!(await t.state()).settings);
}
