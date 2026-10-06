// S28 ICS 가져오기(calcurse import — 네이버 웹 내보내기 경로) — 경로 주입 → 로컬 캘린더 생성·중복 건너뜀.
import { writeFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
export const title = "ICS 파일 가져오기(중복 건너뜀)";
export const boot = { fixture: "seed" };

const ICS = [
  "BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:Naver Calendar",
  "BEGIN:VEVENT", "UID:n1", "DTSTART;TZID=Asia/Seoul:20260916T140000", "DTEND;TZID=Asia/Seoul:20260916T150000",
  "SUMMARY:S28 네이버 회의", "LOCATION:그린팩토리", "DESCRIPTION:안건\\n예산", "END:VEVENT",
  "BEGIN:VEVENT", "UID:n2", "DTSTART;VALUE=DATE:20260922", "DTEND;VALUE=DATE:20260923", "SUMMARY:S28 종일", "END:VEVENT",
  "BEGIN:VEVENT", "UID:n3", "SUMMARY:시작 없음", "END:VEVENT",
  "END:VCALENDAR", ""].join("\r\n");

export async function run(t) {
  const dir = mkdtempSync(join(tmpdir(), "s28-"));
  const file = join(dir, "naver.ics");
  writeFileSync(file, ICS);
  const before = (await t.api("/db/events")).count;
  await t.api("/dispatch", { cmd: "import_ics", path: file });
  await t.sleep(500);
  let st = await t.state();
  t.assert("알림: 2개 가져옴·해석 실패 1", /일정 2개를 가져왔습니다/.test(st.notice || "") && /해석 실패 1개/.test(st.notice || ""), st.notice);
  t.assert("DB +2", (await t.api("/db/events")).count === before + 2);
  await t.gotoDate("2026-09-16", "m");
  const chips = await t.evalJs("Array.from(document.querySelectorAll('.mlayer .chip, .mlayer .mbar')).map(c => c.textContent).filter(x => x.includes('S28')).length");
  t.assert("월 그리드에 2건 표시", chips === 2, `n=${chips}`);
  // 메모·장소 보존.
  await t.evalJs(`(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('S28 네이버 회의')); c.click(); return true; })()`);
  await t.sleep(400);
  const f = await t.evalJs("({ loc: document.querySelector('[data-testid=editor-location]')?.value, memo: document.querySelector('[data-testid=editor-memo]')?.value })");
  t.assert("장소·메모 보존", f.loc === "그린팩토리" && f.memo === "안건\n예산", JSON.stringify(f));
  await t.key("Escape");
  // 재가져오기 → 중복 2개 건너뜀.
  await t.api("/dispatch", { cmd: "import_ics", path: file });
  await t.sleep(500);
  st = await t.state();
  t.assert("재가져오기 = '이미 모두 있습니다 — 중복 2개'", /이미 모두 있습니다 — 중복 2개 건너뜀/.test(st.notice || ""), st.notice);
  t.assert("DB 변화 없음", (await t.api("/db/events")).count === before + 2);
  // 팔레트 명령 존재.
  await t.key("k", true);
  await t.evalJs(`(() => { const el = document.querySelector('input.search-input'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, '가져오기'); el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
  await t.sleep(300);
  // 메모 전문 검색(rust-calendar) — "예산"은 제목에 없고 메모에만.
  await t.evalJs(`(() => { const el = document.querySelector('input.search-input'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, '예산'); el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
  await t.sleep(400);
  const hit = await t.evalJs("Array.from(document.querySelectorAll('.search-hit')).map(h => h.textContent.trim())");
  t.assert("메모 검색 → 'S28 네이버 회의' + 📝 발췌", hit.length === 1 && hit[0].includes("S28 네이버 회의") && hit[0].includes("📝") && hit[0].includes("예산"), JSON.stringify(hit));
  await t.evalJs(`(() => { const el = document.querySelector('input.search-input'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, '가져오기'); el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
  await t.sleep(300);
  t.assert("팔레트 'ICS 파일 가져오기'", await t.evalJs("Array.from(document.querySelectorAll('.cmd-hit')).some(x => x.textContent.includes('ICS 파일 가져오기'))"));
}
