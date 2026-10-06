#!/usr/bin/env node
// 계정 연동 검증용 로컬 모의 서버 — Google OAuth·Calendar API, 네이버식 CalDAV, ICS 피드.
// 실제 계정·네트워크 없이 연결 흐름 전체(인가 → 토큰 → 캘린더 목록 → 일정)를 재현한다.
//
//   node tools/mock-accounts/server.mjs [port]   (기본 8790)
//
// Google: CALENDAR_GOOGLE_BASE=http://127.0.0.1:8790 으로 앱이 endpoint를 재작성한다.
//   GET  /o/oauth2/v2/auth       → redirect_uri?code=…&state=…  (즉시 승인)
//   POST /token                  → access/refresh 토큰(PKCE verifier 검증)
//   GET  /oauth2/v2/userinfo     → email
//   GET  /calendar/v3/users/me/calendarList, /calendar/v3/calendars/{id}/events
// CalDAV: http://127.0.0.1:8790/dav/  (Basic tester:app-pass)  — calendar-query는 href+etag만(네이버 관측)
// ICS:    http://127.0.0.1:8790/feed.ics
import http from "node:http";
import crypto from "node:crypto";

const port = Number(process.argv[2]) || 8790;
const codes = new Map(); // code → challenge
const log = [];

const ICS_A = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:naver-a\r\nDTSTART;TZID=Asia/Seoul:20260916T140000\r\nDTEND;TZID=Asia/Seoul:20260916T150000\r\nSUMMARY:네이버 팀 회의\r\nLOCATION:그린팩토리\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
const ICS_B = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:naver-b\r\nDTSTART;VALUE=DATE:20260922\r\nDTEND;VALUE=DATE:20260923\r\nSUMMARY:네이버 종일 일정\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
const FEED = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:feed-1\r\nDTSTART;VALUE=DATE:20260918\r\nDTEND;VALUE=DATE:20260919\r\nSUMMARY:구독 피드 일정\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

const b64url = (buf) => buf.toString("base64").replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
const send = (res, status, body, type = "application/json") => {
  res.writeHead(status, { "Content-Type": type });
  res.end(typeof body === "string" ? body : JSON.stringify(body));
};

const googleEvents = {
  primary: [
    { id: "g1", status: "confirmed", summary: "구글 주간 회의", start: { dateTime: "2026-09-17T10:00:00+09:00", timeZone: "Asia/Seoul" }, end: { dateTime: "2026-09-17T11:00:00+09:00", timeZone: "Asia/Seoul" }, etag: '"1"' },
  ],
  "team@group.calendar.google.com": [
    { id: "g2", status: "confirmed", summary: "팀 워크숍", start: { date: "2026-09-24" }, end: { date: "2026-09-25" }, etag: '"2"' },
  ],
};

function davAuthOk(req) {
  return req.headers.authorization === "Basic " + Buffer.from("tester:app-pass").toString("base64");
}

const server = http.createServer((req, res) => {
  let body = "";
  req.on("data", (c) => (body += c));
  req.on("end", () => {
    const u = new URL(req.url, `http://127.0.0.1:${port}`);
    log.push(`${req.method} ${u.pathname}`);
    // ── 모의 서버 상태 ──
    if (u.pathname === "/_log") return send(res, 200, log);

    // ── Google OAuth ──
    if (u.pathname === "/o/oauth2/v2/auth") {
      const code = crypto.randomBytes(8).toString("hex");
      codes.set(code, u.searchParams.get("code_challenge"));
      const back = new URL(u.searchParams.get("redirect_uri"));
      back.searchParams.set("code", code);
      back.searchParams.set("state", u.searchParams.get("state"));
      res.writeHead(302, { Location: back.toString() });
      return res.end();
    }
    if (u.pathname === "/token" && req.method === "POST") {
      const p = new URLSearchParams(body);
      if (p.get("grant_type") === "authorization_code") {
        const ch = codes.get(p.get("code"));
        const calc = b64url(crypto.createHash("sha256").update(p.get("code_verifier") || "").digest());
        if (!ch || ch !== calc) return send(res, 400, { error: "invalid_grant" });
        codes.delete(p.get("code"));
      }
      return send(res, 200, {
        access_token: "at-" + crypto.randomBytes(6).toString("hex"),
        refresh_token: "rt-1",
        expires_in: 3600,
        scope: "https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/calendar.readonly https://www.googleapis.com/auth/userinfo.email",
      });
    }
    if (u.pathname === "/oauth2/v2/userinfo") {
      if (!(req.headers.authorization || "").startsWith("Bearer at-")) return send(res, 401, {});
      return send(res, 200, { email: "tester@gmail.com" });
    }
    if (u.pathname === "/calendar/v3/users/me/calendarList") {
      return send(res, 200, {
        items: [
          { id: "primary", summary: "tester@gmail.com", primary: true, backgroundColor: "#039BE5", accessRole: "owner" },
          { id: "team@group.calendar.google.com", summary: "팀 캘린더", backgroundColor: "#8E24AA", accessRole: "writer" },
        ],
      });
    }
    const m = u.pathname.match(/^\/calendar\/v3\/calendars\/([^/]+)\/events(?:\/([^/]+))?$/);
    if (m) {
      const cal = decodeURIComponent(m[1]);
      if (req.method === "GET" && !m[2]) return send(res, 200, { items: googleEvents[cal] || [], nextSyncToken: "sync-" + cal });
      if (req.method === "POST") {
        const ev = JSON.parse(body || "{}");
        const created = { ...ev, id: "gnew" + Date.now(), status: "confirmed", etag: '"9"' };
        (googleEvents[cal] ||= []).push(created);
        return send(res, 200, created);
      }
      if (req.method === "DELETE") return send(res, 204, "");
    }

    // ── CalDAV(네이버식) ──
    if (u.pathname.startsWith("/dav")) {
      if (!davAuthOk(req)) return send(res, 401, "", "text/plain");
      const ms = (inner) => send(res, 207, `<?xml version="1.0"?><D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">${inner}</D:multistatus>`, "application/xml");
      if (req.method === "PROPFIND" && body.includes("current-user-principal"))
        return ms(`<D:response><D:href>/dav/</D:href><D:propstat><D:prop><D:current-user-principal><D:href>/dav/principals/tester/</D:href></D:current-user-principal></D:prop></D:propstat></D:response>`);
      if (req.method === "PROPFIND" && body.includes("calendar-home-set"))
        return ms(`<D:response><D:href>/dav/principals/tester/</D:href><D:propstat><D:prop><C:calendar-home-set><D:href>/dav/calendars/tester/</D:href></C:calendar-home-set></D:prop></D:propstat></D:response>`);
      if (req.method === "PROPFIND")
        return ms(`<D:response><D:href>/dav/calendars/tester/default/</D:href><D:propstat><D:prop><D:displayname>내 캘린더</D:displayname><D:resourcetype><D:collection/><C:calendar/></D:resourcetype><C:supported-calendar-component-set><C:comp name="VEVENT"/></C:supported-calendar-component-set></D:prop></D:propstat></D:response>`);
      if (req.method === "REPORT" && body.includes("calendar-query"))
        return ms(`<D:response><D:href>/dav/calendars/tester/default/a.ics</D:href><D:propstat><D:prop><D:getetag>"e-a"</D:getetag></D:prop></D:propstat></D:response><D:response><D:href>/dav/calendars/tester/default/b.ics</D:href><D:propstat><D:prop><D:getetag>"e-b"</D:getetag></D:prop></D:propstat></D:response>`);
      if (req.method === "REPORT" && body.includes("calendar-multiget"))
        return ms(`<D:response><D:href>/dav/calendars/tester/default/a.ics</D:href><D:propstat><D:prop><D:getetag>"e-a"</D:getetag><C:calendar-data><![CDATA[${ICS_A}]]></C:calendar-data></D:prop></D:propstat></D:response><D:response><D:href>/dav/calendars/tester/default/b.ics</D:href><D:propstat><D:prop><D:getetag>"e-b"</D:getetag><C:calendar-data><![CDATA[${ICS_B}]]></C:calendar-data></D:prop></D:propstat></D:response>`);
    }
    if (u.pathname === "/feed.ics") return send(res, 200, FEED, "text/calendar");
    send(res, 404, { error: "not found", path: u.pathname });
  });
});
server.listen(port, "127.0.0.1", () => console.log(`mock-accounts on http://127.0.0.1:${port}`));
