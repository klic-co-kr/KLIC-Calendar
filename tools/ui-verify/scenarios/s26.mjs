// S26 ICS 내보내기(Obsidian Full Calendar 관례) — 팔레트 → .ics 파일 → 내용·반복 1건·알림 바.
import { readFileSync } from "node:fs";
export const title = "ICS 파일로 내보내기";
export const boot = { fixture: "seed" };

const setVal = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;

export async function run(t) {
  await t.key("k", true);
  await t.evalJs(setVal("input.search-input", "내보내기"));
  await t.sleep(300);
  t.assert("팔레트 'ICS 파일로 내보내기'", await t.evalJs(`(() => { const c = Array.from(document.querySelectorAll('.cmd-hit')).find(x => x.textContent.includes('ICS 파일로 내보내기')); if (!c) return false; c.click(); return true; })()`));
  await t.sleep(500);
  const st = await t.state();
  const m = /일정 (\d+)개를 내보냈습니다 — (.+\.ics)$/.exec(st.notice || "");
  t.assert("알림 바: 개수·경로", !!m, st.notice);
  if (!m) return;
  const ics = readFileSync(m[2], "utf8");
  t.assert("VCALENDAR 문서·CRLF", ics.startsWith("BEGIN:VCALENDAR\r\n") && ics.trimEnd().endsWith("END:VCALENDAR"));
  const vevents = (ics.match(/BEGIN:VEVENT/g) || []).length;
  t.assert("시드 5건 = VEVENT 5(주간 반복은 1건)", Number(m[1]) === 5 && vevents === 5, `n=${m[1]} vevent=${vevents}`);
  t.assert("반복 RRULE", /RRULE:FREQ=WEEKLY/.test(ics));
  t.assert("원본 존 TZID·종일 DATE", ics.includes("DTSTART;TZID=Asia/Seoul:20260916T100000") && ics.includes("DTSTART;VALUE=DATE:20260917"));
  t.assert("제목", ics.includes("SUMMARY:시드 단일 타임드"));
}
