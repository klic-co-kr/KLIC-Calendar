// S41 계정 연동 E2E — 로컬 모의 서버(tools/mock-accounts)로 네이버 CalDAV·ICS 구독·Google OAuth(PKCE) 연결 →
// 일정 수신 → 목록·사이드바 → 동기화 → 해제(로컬 사본 삭제). 실제 계정·네트워크 없음.
import { spawn } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

export const title = "계정 연동(네이버 CalDAV·ICS·Google OAuth) E2E";
export const boot = { fixture: "seed" };

const HERE = dirname(fileURLToPath(import.meta.url));
const MOCK = "http://127.0.0.1:8790";
const setVal = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
const status = "document.querySelector('[data-testid=acct-status]')?.textContent.trim() ?? null";
const rows = "Array.from(document.querySelectorAll('[data-testid=acct-row]')).map(r => r.textContent.trim())";

async function waitDone(t, ms = 15000) {
  let s = null;
  for (let i = 0; i < ms / 250; i++) {
    await t.sleep(250);
    s = await t.evalJs(status);
    if (s && !s.startsWith("⏳")) return s;
  }
  return s;
}

export async function run(t) {
  const mock = spawn("node", [join(HERE, "../../mock-accounts/server.mjs"), "8790"], { stdio: "ignore" });
  try {
    for (let i = 0; i < 40; i++) { try { if ((await fetch(`${MOCK}/_log`)).ok) break; } catch {} await t.sleep(100); }
    t.assert("설정 열기", await t.click("button[title=설정]"));
    t.assert("계정 탭", await t.clickText("계정", ".settings-tab"));
    await t.sleep(200);
    t.assert("빈 목록 안내", (await t.evalJs("document.querySelector('[data-testid=acct-panel]')?.textContent")).includes("연결된 계정이 없습니다"));

    // ── 네이버(CalDAV) — 잘못된 비밀번호 → 인증 오류 문구.
    await t.click("[data-testid=acct-add-naver]");
    await t.evalJs(setVal("[data-testid=acct-c-server]", `${MOCK}/dav/`));
    await t.evalJs(setVal("[data-testid=acct-c-user]", "tester"));
    await t.evalJs(setVal("[data-testid=acct-c-pass]", "wrong"));
    await t.click("[data-testid=acct-c-connect]");
    let s = await waitDone(t);
    t.assert("틀린 비밀번호 → '인증 실패' 안내", s?.startsWith("⚠") && s.includes("인증 실패"), s);
    await t.evalJs(setVal("[data-testid=acct-c-pass]", "app pass".replace(" ", "-")));
    await t.click("[data-testid=acct-c-connect]");
    s = await waitDone(t);
    t.assert("네이버 연결 → 캘린더 1개·일정 2개", s === "✓ 캘린더 1개 연결 · 일정 2개 동기화", s);
    let r = await t.evalJs(rows);
    t.assert("목록: '네이버 · tester'? (모의 서버라 tester) · CalDAV", r.length === 1 && r[0].includes("tester") && r[0].includes("CalDAV") && r[0].includes("내 캘린더"), JSON.stringify(r));

    // ── ICS 구독.
    await t.click("[data-testid=acct-add-ics]");
    await t.evalJs(setVal("[data-testid=acct-i-url]", `${MOCK}/feed.ics`));
    await t.evalJs(setVal("[data-testid=acct-i-name]", "팀 공용 일정"));
    await t.click("[data-testid=acct-i-connect]");
    s = await waitDone(t);
    t.assert("ICS 구독 → 일정 1개", s === "✓ 일정 1개 동기화", s);

    // ── Google — OAuth(PKCE) 루프백 → 토큰 → email → 캘린더 2개 → 일정.
    await t.click("[data-testid=acct-add-google]");
    await t.evalJs(setVal("[data-testid=acct-g-client]", "test-client.apps.googleusercontent.com"));
    await t.click("[data-testid=acct-g-connect]");
    s = await waitDone(t, 20000);
    t.assert("Google 연결 → 캘린더 2개·일정 2개", s === "✓ 캘린더 2개 연결 · 일정 2개 동기화", s);
    r = await t.evalJs(rows);
    t.assert("목록 3개(CalDAV·ICS·Google tester@gmail.com)", r.length === 3 && r.some((x) => x.includes("tester@gmail.com") && x.includes("팀 캘린더")), JSON.stringify(r));
    const mockLog = await (await fetch(`${MOCK}/_log`)).json();
    t.assert("OAuth 흐름: 인가 → 토큰 → userinfo → calendarList → events", ["GET /o/oauth2/v2/auth", "POST /token", "GET /oauth2/v2/userinfo", "GET /calendar/v3/users/me/calendarList"].every((x) => mockLog.includes(x)) && mockLog.some((x) => x.startsWith("GET /calendar/v3/calendars/")), JSON.stringify(mockLog.slice(-8)));
    await t.shot("s41-accounts");

    // ── 화면 반영 — 9월 월 그리드에 원격 일정.
    await t.key("Escape");
    await t.gotoDate("2026-09-16", "m");
    const titles = await t.evalJs("Array.from(document.querySelectorAll('.mlayer .chip, .mlayer .mbar')).map(c => c.textContent)");
    const want = ["네이버 팀 회의", "네이버 종일 일정", "구독 피드 일정", "구글 주간 회의", "팀 워크숍"];
    t.assert("월 그리드에 원격 일정 5개", want.every((w) => titles.some((x) => x.includes(w))), JSON.stringify(titles.filter((x) => !x.includes("시드"))));
    const side = await t.evalJs("Array.from(document.querySelectorAll('.side-cal-name')).map(e => e.textContent.trim())");
    t.assert("사이드바 캘린더에 원격 캘린더", side.includes("내 캘린더") && side.includes("팀 캘린더") && side.includes("팀 공용 일정"), JSON.stringify(side));
    await t.shot("s41-month");

    // ── 해제(네이버) → 그 일정만 사라짐.
    t.assert("설정 재오픈", await t.click("button[title=설정]"));
    await t.clickText("계정", ".settings-tab");
    await t.sleep(200);
    await t.evalJs("(() => { const r = Array.from(document.querySelectorAll('[data-testid=acct-row]')).find(x => x.textContent.includes('CalDAV')); r.querySelector('[data-testid=acct-disconnect]').click(); return true; })()");
    await t.sleep(150);
    await t.evalJs("(() => { document.querySelector('[data-testid=acct-disconnect-confirm]').click(); return true; })()");
    s = await waitDone(t);
    t.assert("해제 완료 문구", s?.startsWith("✓ 연결을 해제했습니다"), s);
    t.assert("목록 2개", (await t.evalJs(rows)).length === 2);
    await t.key("Escape");
    await t.sleep(300);
    const after = await t.evalJs("Array.from(document.querySelectorAll('.mlayer .chip, .mlayer .mbar')).map(c => c.textContent)");
    t.assert("네이버 일정 사라짐·구글/ICS 유지", !after.some((x) => x.includes("네이버")) && after.some((x) => x.includes("구글 주간 회의")) && after.some((x) => x.includes("구독 피드 일정")), JSON.stringify(after.filter((x) => !x.includes("시드"))));
    // 시크릿은 settings에 없다.
    const db = (await t.api("/db/settings")).settings || {};
    const dump = JSON.stringify(db);
    t.assert("linkedAccounts는 저장·비밀번호/토큰은 없음", Array.isArray(db.linkedAccounts) && db.linkedAccounts.length === 2 && !dump.includes("app-pass") && !dump.includes("\"at-") && !dump.includes("rt-1") && !dump.includes("feed.ics"), dump.slice(0, 200));
  } finally {
    mock.kill();
  }
}
