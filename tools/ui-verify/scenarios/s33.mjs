// S33 근무 시간 음영(thecarlhall/shady · gcal-work-hours) — 평일 앞뒤·주말 전일, 설정 변경 반영·끄기.
export const title = "근무 외 시간 음영(주·일 뷰)";
export const boot = { fixture: "seed" };

const bands = (date) => `Array.from(document.querySelectorAll('.wdaycol[data-date="${date}"] .offhours')).map(b => b.style.top + '/' + b.style.height)`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "w");
  let wed = await t.evalJs(bands("2026-09-16"));
  t.assert("평일 09–18 → 앞 37.5%·뒤 75%부터", JSON.stringify(wed) === JSON.stringify(["0%/37.5%", "75%/25%"]), JSON.stringify(wed));
  const sat = await t.evalJs(bands("2026-09-19"));
  t.assert("주말 전일 음영", JSON.stringify(sat) === JSON.stringify(["0%/100%"]), JSON.stringify(sat));
  const z = await t.evalJs(`(() => { const b = document.querySelector('.wblock'); const o = document.querySelector('.offhours');
    return b && o ? (b.compareDocumentPosition(o) & Node.DOCUMENT_POSITION_PRECEDING) > 0 : null; })()`);
  t.assert("음영은 블록 아래(DOM 선행)", z === true, String(z));
  await t.shot("s33-week");
  await t.key("j");
  t.assert("공휴일(추석 9/25 금) 전일 음영", JSON.stringify(await t.evalJs(bands("2026-09-25"))) === JSON.stringify(["0%/100%"]), JSON.stringify(await t.evalJs(bands("2026-09-25"))));
  await t.key("k");
  t.assert("전 주 복귀", (await t.state()).anchor === "2026-09-16", (await t.state()).anchor);
  // 설정 — 근무 10:00~19:00.
  t.assert("설정 열기", await t.click("button[title=설정]"));
  const set = (id, v) => `(() => { const el = document.querySelector('[data-testid=${id}]'); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, '${v}'); el.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`;
  await t.evalJs(set("set-work-start", "10:00"));
  await t.sleep(200);
  await t.evalJs(set("set-work-end", "19:00"));
  await t.sleep(300);
  const db = (await t.api("/db/settings")).settings || {};
  t.assert("workStart·workEnd 영속", db.workStart === "10:00" && db.workEnd === "19:00", JSON.stringify([db.workStart, db.workEnd]));
  const sc = await t.evalJs("(() => { const b = document.querySelector('.settings-body'); return [b.scrollHeight, b.clientHeight]; })()");
  t.assert("일반 탭 여전히 스크롤 없음", sc[0] <= sc[1] + 1, JSON.stringify(sc));
  await t.key("Escape");
  wed = await t.evalJs(bands("2026-09-16"));
  const f = (x) => parseFloat(x);
  t.assert("10–19 반영", wed.length === 2 && Math.abs(f(wed[0].split("/")[1]) - 41.6667) < 0.01 && Math.abs(f(wed[1].split("/")[0]) - 79.1667) < 0.01, JSON.stringify(wed));
  // 끄기.
  await t.click("button[title=설정]");
  await t.click("[data-testid=set-work-shade]");
  await t.key("Escape");
  await t.sleep(250);
  t.assert("끄면 음영 0", (await t.evalJs("document.querySelectorAll('.offhours').length")) === 0);

  // 기본 일정 길이(rust-calendar) — 30분 → 빈 칸 클릭 새 일정 09:00–09:30.
  await t.click("button[title=설정]");
  await t.evalJs(`(() => { const s = document.querySelector('[data-testid=set-default-duration]'); s.value = '30'; s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
  await t.sleep(300);
  const db2 = (await t.api("/db/settings")).settings || {};
  t.assert("defaultDuration 영속 30", db2.defaultDuration === 30, JSON.stringify(db2.defaultDuration));
  const sc2 = await t.evalJs("(() => { const b = document.querySelector('.settings-body'); return [b.scrollHeight, b.clientHeight]; })()");
  t.assert("일반 탭 스크롤 없음(항목 추가 후)", sc2[0] <= sc2[1] + 1, JSON.stringify(sc2));
  await t.key("Escape");
  await t.key("m");
  await t.click('.mcell[data-date="2026-09-16"]');
  await t.sleep(300);
  const times = await t.evalJs("Array.from(document.querySelectorAll('.editor input[type=time]')).map(e => e.value)");
  t.assert("새 일정 09:00–09:30", JSON.stringify(times) === JSON.stringify(["09:00", "09:30"]), JSON.stringify(times));
}
