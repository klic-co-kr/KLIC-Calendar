// Google Calendar 연동 (메인 프로세스 전용)
// - 데스크탑 OAuth 2.0 인증 코드 흐름 (127.0.0.1 루프백 리다이렉트)
// - 토큰 영속화 (electron-store) + 자동 갱신
// - 기본 캘린더 일정 조회 (calendar.events.list)
//
// 사전 준비: Google Cloud Console에서 "데스크톱 앱" 유형 OAuth 클라이언트를 만들고
// client_id / client_secret 을 아래 중 한 곳에 제공하세요.
//   1) 환경변수 GOOGLE_CLIENT_ID / GOOGLE_CLIENT_SECRET
//   2) desktop-app/google-credentials.json  (콘솔에서 받은 JSON 그대로)

const fs = require('fs');
const os = require('os');
const path = require('path');
const http = require('http');
const { spawn } = require('child_process');
const { URL } = require('url');
const { shell } = require('electron');
const { google } = require('googleapis');
const Store = require('electron-store');
const { isNetErr } = require('./net-error');

const IS_WSL = process.platform === 'linux' && /microsoft/i.test(os.release());

/** 인증 URL을 기본 브라우저로 연다. WSL에서는 Windows 브라우저(PowerShell)로 연다. */
function openAuthUrl(url) {
  if (IS_WSL) {
    try {
      // PowerShell Start-Process: URL의 & 등 특수문자를 따옴표로 안전하게 전달
      spawn('powershell.exe', ['-NoProfile', '-Command', 'Start-Process', `'${url}'`], {
        detached: true,
        stdio: 'ignore',
      }).unref();
      return;
    } catch (_) {
      // 실패 시 아래 기본 경로로 폴백
    }
  }
  shell.openExternal(url);
}

const store = new Store({ name: 'google-auth' });

// ===== 다계정 저장소 =====
// accounts: [{ id, email, tokens }]  (id = email)
const ACCOUNTS_KEY = 'accounts';
const clients = new Map(); // id -> OAuth2 client (세션 캐시)

function _migrateIfNeeded() {
  if (store.get(ACCOUNTS_KEY)) return;
  const oldTokens = store.get('tokens');
  if (oldTokens) {
    const email = store.get('email') || null;
    store.set(ACCOUNTS_KEY, [{ id: email || 'default', email, tokens: oldTokens }]);
    store.delete('tokens');
    store.delete('email');
  } else {
    store.set(ACCOUNTS_KEY, []);
  }
}
function loadAccounts() { _migrateIfNeeded(); return store.get(ACCOUNTS_KEY) || []; }
function saveAccounts(arr) { store.set(ACCOUNTS_KEY, arr); }
function _updateAccountTokens(id, tokens) {
  const arr = loadAccounts(); const a = arr.find((x) => x.id === id);
  if (a) { a.tokens = { ...(a.tokens || {}), ...tokens }; saveAccounts(arr); }
}

// 일정 읽기/쓰기 스코프 (생성·수정·삭제 포함).
// ※ 기존에 readonly 로 연결한 사용자는 쓰기 권한이 없으므로 "다시 연결"해야 함.
const BASE_SCOPES = [
  'https://www.googleapis.com/auth/calendar.events',   // 일정 읽기/쓰기
  'https://www.googleapis.com/auth/calendar.readonly',  // 캘린더 목록(calendarList.list) 조회에 필요
  'https://www.googleapis.com/auth/userinfo.email',
];
// ⚠️ 할 일 스코프는 «옵트인»이다 — 기본 연결에 넣지 않는다.
//   auth/tasks 는 민감(sensitive) 범위라 별도 심사 대상이고, 심사 전에 넣어 두면
//   구글 계정을 연결하는 «모든» 사용자가 「확인되지 않은 앱」 경고를 본다.
//   할 일 연결 스위치를 켠 사용자만 이 범위를 요구받는다(TODO_ACCOUNT_SELECTION_DESIGN §2-옵트인).
const TASKS_SCOPE = 'https://www.googleapis.com/auth/tasks';
const SCOPES = BASE_SCOPES;   // 하위호환(외부 참조용)

function _scopeHasTasks(a) {
  return String((a && a.tokens && a.tokens.scope) || '').split(/\s+/).includes(TASKS_SCOPE);
}
/** 그 계정 토큰이 할 일 권한을 이미 갖고 있는지. */
function hasTasksScope(accountId) {
  const a = loadAccounts().find((x) => x.id === accountId);
  return !!a && _scopeHasTasks(a) && !a.tasksDenied;
}
/**
 * 서버가 「할 일 권한 없음」이라고 답했을 때 그 사실을 기록한다.
 * ⚠️ 저장된 토큰의 scope 문자열은 «발급 시점»의 것이라, 사용자가 나중에 구글에서 권한을 빼도
 *    그대로 남는다. 그 기록만 믿으면 앱은 「권한 있음」으로 알고 동의를 묻지 않는데 조회는 403 이라
 *    「스위치는 켜졌는데 아무것도 안 되는」 막다른 상태가 된다(실제 발생). 서버 응답이 정본이다.
 *    토큰 문자열을 고치지 않고 별도 플래그로 둔다 — 원본을 훼손하지 않기 위해서다.
 */
function markTasksDenied(accountId, denied) {
  const arr = loadAccounts(); const a = arr.find((x) => x.id === accountId);
  if (!a) return;
  if (denied) { if (a.tasksDenied) return; a.tasksDenied = true; }
  else { if (!a.tasksDenied) return; delete a.tasksDenied; }
  saveAccounts(arr);
}
const TOKEN_KEY = 'tokens';
const EMAIL_KEY = 'email';

let oAuthClient = null; // 현재 세션의 OAuth2 클라이언트 캐시

// 자격증명 파일 후보 경로: 개발(프로젝트 루트) + 패키징(resourcesPath)
function credentialPaths(fileName) {
  const list = [path.join(__dirname, '..', fileName)];
  if (process.resourcesPath) list.push(path.join(process.resourcesPath, fileName));
  return list;
}

/** google-credentials.json(개발/번들) 또는 환경변수에서 클라이언트 자격증명을 읽는다. */
function readCredentials() {
  const envId = process.env.GOOGLE_CLIENT_ID;
  const envSecret = process.env.GOOGLE_CLIENT_SECRET;
  if (envId && envSecret) {
    return { clientId: envId, clientSecret: envSecret };
  }
  const credPath = credentialPaths('google-credentials.json').find((p) => fs.existsSync(p));
  if (credPath) {
    const raw = JSON.parse(fs.readFileSync(credPath, 'utf8'));
    const node = raw.installed || raw.web || raw; // 콘솔 다운로드 형식 둘 다 허용
    if (node.client_id && node.client_secret) {
      return { clientId: node.client_id, clientSecret: node.client_secret };
    }
  }
  return null;
}

function hasCredentials() {
  return readCredentials() !== null;
}

/** 특정 계정 id 의 인증된 OAuth2 클라이언트를 반환. 없으면 null. */
function _clientFor(id) {
  const arr = loadAccounts();
  const a = id ? arr.find((x) => x.id === id) : arr[0];
  if (!a || !a.tokens) return null;
  if (clients.has(a.id)) return clients.get(a.id);
  const creds = readCredentials();
  if (!creds) throw new Error('Google OAuth 자격증명이 없습니다.');
  const client = new google.auth.OAuth2(creds.clientId, creds.clientSecret, 'http://127.0.0.1');
  client.setCredentials(a.tokens);
  // 토큰 갱신 시 해당 계정에 저장 (refresh_token 보존)
  client.on('tokens', (tokens) => _updateAccountTokens(a.id, tokens));
  clients.set(a.id, client);
  return client;
}
/** 첫 계정(또는 지정 계정) 클라이언트. 하나도 없으면 null. */
function getAuthorizedClient(id) { return _clientFor(id); }

/**
 * 브라우저 기반 OAuth 동의 흐름을 실행하고 토큰을 저장한다.
 * 임시 루프백 HTTP 서버를 띄워 리다이렉트의 ?code 를 받는다.
 */
/**
 * OAuth 연결. opts.withTasks=true 일 때만 할 일 범위를 «추가»로 요구한다.
 * @param {{withTasks?:boolean}} [opts]
 */
function connect(opts) {
  const withTasks = !!(opts && opts.withTasks);
  return new Promise((resolve, reject) => {
    if (!hasCredentials()) {
      reject(new Error('NO_CREDENTIALS'));
      return;
    }

    const server = http.createServer();
    server.on('error', reject);

    // 임의 포트 할당 후 그 포트를 redirect_uri 로 사용
    server.listen(0, '127.0.0.1', () => {
      const port = server.address().port;
      const redirectUri = `http://127.0.0.1:${port}`;
      const client = new google.auth.OAuth2(
        readCredentials().clientId,
        readCredentials().clientSecret,
        redirectUri
      );

      const authUrl = client.generateAuthUrl({
        access_type: 'offline', // refresh_token 수신
        prompt: 'select_account consent', // 다계정: 매번 계정 선택기 표시
        // 증분 동의: 나중에 할 일 범위를 «추가»로 요구할 때 이미 준 캘린더 권한을 다시 묻지 않는다.
        //   빠뜨리면 새 토큰이 tasks 만 갖게 되어 캘린더가 통째로 끊긴다.
        include_granted_scopes: true,
        scope: withTasks ? BASE_SCOPES.concat(TASKS_SCOPE) : BASE_SCOPES,
      });

      const cleanup = () => {
        try {
          server.close();
        } catch (_) {}
      };

      server.on('request', async (req, res) => {
        const send = (msg) => {
          res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
          res.end(htmlPage(msg));
        };
        try {
          const reqUrl = new URL(req.url, redirectUri);
          const code = reqUrl.searchParams.get('code');
          const err = reqUrl.searchParams.get('error');
          if (err) {
            send('인증이 취소되었습니다. 이 창을 닫아 주세요.');
            cleanup();
            reject(new Error(err));
            return;
          }
          if (!code) {
            send('잘못된 요청입니다.');
            return;
          }

          const { tokens } = await client.getToken(code);
          client.setCredentials(tokens);

          // 계정 이메일 조회 (계정 id로 사용)
          let email = null;
          try {
            const oauth2 = google.oauth2({ version: 'v2', auth: client });
            const me = await oauth2.userinfo.get();
            email = me.data.email || null;
          } catch (_) {}
          const id = email || ('acct_' + Date.now());

          // 같은 이메일이면 토큰 갱신, 아니면 새 계정 추가 (덮어쓰지 않음)
          const arr = loadAccounts();
          const existing = arr.find((x) => x.id === id);
          if (existing) { existing.tokens = { ...(existing.tokens || {}), ...tokens }; existing.email = email; }
          else arr.push({ id, email, tokens });
          // 방금 받은 동의가 정본이다 — 할 일 범위를 요구했으면 그 결과로 거부 기록을 갱신한다.
          //   (사용자가 동의 화면에서 할 일만 체크 해제하는 «세분화 동의»가 가능하다.)
          if (withTasks) {
            const cur = arr.find((x) => x.id === id);
            if (_scopeHasTasks(cur)) delete cur.tasksDenied; else cur.tasksDenied = true;
          }
          saveAccounts(arr);
          clients.delete(id); // 다음 사용 시 새 토큰으로 클라이언트 생성

          send('연결되었습니다! 이 창을 닫고 앱으로 돌아가세요.');
          cleanup();
          resolve({ connected: true, email, id, accounts: loadAccounts().map((a) => ({ id: a.id, email: a.email })) });
        } catch (e) {
          send('인증 처리 중 오류가 발생했습니다.');
          cleanup();
          reject(e);
        }
      });

      openAuthUrl(authUrl);
    });
  });
}

/** 계정 연결 해제. id 지정 시 그 계정만, 없으면 전체. */
function disconnect(id) {
  if (id) {
    saveAccounts(loadAccounts().filter((a) => a.id !== id));
    clients.delete(id);
  } else {
    saveAccounts([]);
    clients.clear();
  }
  const accounts = loadAccounts().map((a) => ({ id: a.id, email: a.email }));
  return { connected: accounts.length > 0, accounts };
}

/** 연결된 계정 목록. */
// tasks: 그 계정이 할 일 권한을 갖고 있는지 — 렌더러가 「스위치를 켜면 재동의가 필요한가」를 이걸로 판단한다.
//   발급 시점 scope 에 더해 «서버가 거부한 적 있는지»(tasksDenied)까지 본다.
function listAccounts() {
  return loadAccounts().map((a) => ({ id: a.id, email: a.email, tasks: _scopeHasTasks(a) && !a.tasksDenied }));
}

/** 현재 연결 상태 + 계정 목록 (email 은 첫 계정 — 하위호환). */
function getStatus() {
  const accounts = listAccounts();
  return {
    connected: accounts.length > 0,
    accounts,
    email: accounts[0] ? accounts[0].email : null,
    hasCredentials: hasCredentials(),
  };
}

/**
 * 기본(primary) 캘린더의 일정을 조회한다.
 * @param {{timeMin?:string, timeMax?:string, maxResults?:number}} opts ISO 문자열 범위
 * @returns 정규화된 일정 배열
 */
async function listEvents(opts = {}) {
  const accounts = loadAccounts();
  if (!accounts.length) throw new Error('NOT_CONNECTED');
  const targets = opts.accountId ? accounts.filter((a) => a.id === opts.accountId) : accounts;
  const all = await Promise.all(
    targets.map(async (acc) => {
      const client = _clientFor(acc.id);
      if (!client) return [];
      const calendar = google.calendar({ version: 'v3', auth: client });
      // 계정의 캘린더 목록 (실패 시 primary)
      let ids;
      try { const cl = await calendar.calendarList.list({ maxResults: 250 }); ids = (cl.data.items || []).map((c) => c.id); }
      catch (_) { ids = ['primary']; }
      if (!ids.length) ids = ['primary'];
      const perCal = await Promise.all(
        ids.map(async (calId) => {
          try {
            // 페이지네이션: nextPageToken 을 끝까지 따라가 전체 조회(과거엔 1페이지=250개만 가져와 일정 많은 캘린더가 잘림).
            const items = [];
            let pageToken; let pages = 0;
            do {
              const res = await calendar.events.list({
                calendarId: calId, timeMin: opts.timeMin, timeMax: opts.timeMax,
                maxResults: 2500, singleEvents: true, orderBy: 'startTime', pageToken,
              });
              (res.data.items || []).forEach((ev) => items.push(ev));
              pageToken = res.data.nextPageToken;
              pages += 1;
            } while (pageToken && pages < 5000); // 실질 무제한(2500×5000). 숫자는 API 오작동 시 무한루프만 방지
            return items.map((ev) => normalizeEvent(ev, calId, acc.id)).filter(Boolean);
          } catch (e) { if (isNetErr(e)) throw e; return []; } // 네트워크 단절은 전체 실패로 승격(캐시 보존) — 캘린더별 403 등만 스킵
        })
      );
      return perCal.flat();
    })
  );
  return all.flat();
}

/** 캘린더 목록(calendarList) 조회 — 전체 계정 집계(또는 지정 계정). 각 항목에 accountId 포함. */
async function listCalendars(accountId) {
  const accounts = loadAccounts();
  if (!accounts.length) throw new Error('NOT_CONNECTED');
  const targets = accountId ? accounts.filter((a) => a.id === accountId) : accounts;
  const all = await Promise.all(
    targets.map(async (acc) => {
      const client = _clientFor(acc.id);
      if (!client) return [];
      const calendar = google.calendar({ version: 'v3', auth: client });
      try {
        const res = await calendar.calendarList.list({ maxResults: 250 });
        return (res.data.items || []).map((c) => ({
          id: c.id, accountId: acc.id,
          summary: c.summaryOverride || c.summary || c.id,
          primary: !!c.primary,
          backgroundColor: c.backgroundColor || '#5AB98B',
          foregroundColor: c.foregroundColor || '#1D1D1D',
          accessRole: c.accessRole,
        }));
      } catch (_) { return []; }
    })
  );
  return all.flat();
}

/** 내 참석 응답(RSVP) 변경. response: 'accepted' | 'declined' | 'tentative'. */
async function respondEvent(calendarId, eventId, response, accountId) {
  const client = _clientFor(accountId);
  if (!client) throw new Error('NOT_CONNECTED');
  const calendar = google.calendar({ version: 'v3', auth: client });
  const cur = await calendar.events.get({ calendarId: calendarId || 'primary', eventId });
  const attendees = (cur.data.attendees || []).map((a) =>
    a.self ? { ...a, responseStatus: response } : a
  );
  const res = await calendar.events.patch({
    calendarId: calendarId || 'primary',
    eventId,
    requestBody: { attendees },
    sendUpdates: 'none',
  });
  return normalizeEvent(res.data, calendarId || 'primary', accountId);
}

// 로컬 타임존 (예: 'Asia/Seoul') — Google이 dateTime을 해석할 기준
function localTimeZone() {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  } catch (_) {
    return 'UTC';
  }
}

// 'YYYY-MM-DD' 에 하루 더한 문자열 (종일 일정의 end.date 는 배타적이므로 +1일)
function nextDay(ymd) {
  const [y, m, d] = ymd.split('-').map(Number);
  const dt = new Date(Date.UTC(y, m - 1, d + 1));
  const p = (n) => String(n).padStart(2, '0');
  return `${dt.getUTCFullYear()}-${p(dt.getUTCMonth() + 1)}-${p(dt.getUTCDate())}`;
}

/**
 * 렌더러가 보낸 평탄한 폼 데이터를 Google events 리소스(requestBody)로 변환.
 * payload: { title, location, description, allDay, date, endDate?, startTime, endTime }
 */
function buildRequestBody(payload, forPatch) {
  const body = {
    summary: payload.title || '(제목 없음)',
    location: payload.location || undefined,
    description: payload.description || undefined,
  };
  if (payload.allDay) {
    const start = payload.date;
    const end = payload.endDate || payload.date;
    body.start = { date: start };
    body.end = { date: nextDay(end) }; // 배타적 종료일
    // patch(수정)로 시간→종일 변환 시: 기존 dateTime/timeZone을 명시적으로 제거(안 하면 date와 공존 → "Invalid start time")
    if (forPatch) { body.start.dateTime = null; body.start.timeZone = null; body.end.dateTime = null; body.end.timeZone = null; }
  } else {
    const tz = localTimeZone();
    const endDate = payload.endDate || payload.date;
    body.start = { dateTime: `${payload.date}T${payload.startTime}:00`, timeZone: tz };
    body.end = { dateTime: `${endDate}T${payload.endTime}:00`, timeZone: tz };
    // patch로 종일→시간 변환 시: 기존 date를 제거(dateTime과 공존 방지)
    if (forPatch) { body.start.date = null; body.end.date = null; }
  }
  // 이벤트 색: '1'~'11' 지정, ''/null 이면 캘린더 기본색으로(colorId 제거).
  if (payload.colorId !== undefined) body.colorId = payload.colorId ? String(payload.colorId) : null;
  if (payload.reminder !== undefined) body.reminders = reminderBody(payload.reminder);
  if (Array.isArray(payload.attendees) && payload.attendees.length) {
    body.attendees = payload.attendees
      .filter((a) => a && a.email)
      .map((a) => ({ email: a.email, optional: !!a.optional }));
  }
  return body;
}
// 참석자가 있으면 초대/변경 메일 발송('all'), 없으면 'none'
function sendUpdatesFor(payload) {
  return (Array.isArray(payload.attendees) && payload.attendees.length) ? 'all' : 'none';
}

// 폼 reminder 값 → Google reminders 리소스. 'default'=캘린더 기본, 'none'=없음, 숫자=N분 전 팝업
function reminderBody(reminder) {
  if (reminder == null || reminder === 'default') return { useDefault: true };
  if (reminder === 'none') return { useDefault: false, overrides: [] };
  const m = parseInt(reminder, 10);
  if (isNaN(m)) return { useDefault: true };
  return { useDefault: false, overrides: [{ method: 'popup', minutes: m }] };
}

/** 일정 생성 (기본 primary). 생성된 일정을 정규화해 반환. */
async function createEvent(payload, calendarId, accountId) {
  const client = _clientFor(accountId);
  if (!client) throw new Error('NOT_CONNECTED');
  const calendar = google.calendar({ version: 'v3', auth: client });
  const calId = calendarId || 'primary';
  const res = await calendar.events.insert({
    calendarId: calId,
    sendUpdates: sendUpdatesFor(payload),
    requestBody: buildRequestBody(payload),
  });
  return normalizeEvent(res.data, calId, accountId || (loadAccounts()[0] && loadAccounts()[0].id));
}

/** 기존 일정 수정 (patch). 수정된 일정을 정규화해 반환. */
async function updateEvent(id, payload, calendarId, accountId) {
  const client = _clientFor(accountId);
  if (!client) throw new Error('NOT_CONNECTED');
  const calendar = google.calendar({ version: 'v3', auth: client });
  const calId = calendarId || 'primary';
  const res = await calendar.events.patch({
    calendarId: calId,
    eventId: id,
    sendUpdates: sendUpdatesFor(payload),
    requestBody: buildRequestBody(payload, true),
  });
  return normalizeEvent(res.data, calId, accountId);
}

/** 이벤트 색 팔레트(서버 정본). { '1': {background, foreground}, ... } — 하드코딩 대신 실측값 사용. */
async function getColors(accountId) {
  const client = _clientFor(accountId);
  if (!client) throw new Error('NOT_CONNECTED');
  const calendar = google.calendar({ version: 'v3', auth: client });
  const res = await calendar.colors.get();
  return res.data.event || {};
}

/** 이벤트 색만 변경(colorId patch). colorId ''/null 이면 캘린더 기본색으로. */
async function setEventColor(id, calendarId, accountId, colorId) {
  const client = _clientFor(accountId);
  if (!client) throw new Error('NOT_CONNECTED');
  const calendar = google.calendar({ version: 'v3', auth: client });
  const calId = calendarId || 'primary';
  const res = await calendar.events.patch({
    calendarId: calId, eventId: id,
    requestBody: { colorId: colorId ? String(colorId) : null },
  });
  return normalizeEvent(res.data, calId, accountId);
}

/** 일정 삭제. */
async function deleteEvent(id, calendarId, accountId) {
  const client = _clientFor(accountId);
  if (!client) throw new Error('NOT_CONNECTED');
  const calendar = google.calendar({ version: 'v3', auth: client });
  await calendar.events.delete({ calendarId: calendarId || 'primary', eventId: id });
  return { ok: true };
}

/** Google 일정 → 렌더러가 쓰기 쉬운 평탄한 형태로 변환. */
function normalizeEvent(ev, calendarId, accountId) {
  const start = ev.start || {};
  const end = ev.end || {};
  const allDay = !!start.date && !start.dateTime; // 종일 일정은 date 만 존재
  const me = (ev.attendees || []).find((a) => a.self); // 내 참석 정보
  return {
    id: ev.id,
    calendarId: calendarId || 'primary',
    accountId: accountId || null,
    colorId: ev.colorId || null, // 이벤트 색(1~11, 서버 정본). 없으면 캘린더 기본색
    title: ev.summary || '(제목 없음)',
    location: ev.location || '',
    description: ev.description || '',
    organizer: ev.organizer ? { name: ev.organizer.displayName || ev.organizer.email || '', email: ev.organizer.email || '' } : null,
    allDay,
    // 종일: 'YYYY-MM-DD', 시간: ISO 8601 (오프셋 포함)
    start: allDay ? start.date : start.dateTime,
    end: allDay ? end.date : end.dateTime,
    transparency: ev.transparency || 'opaque', // 'transparent'=한가함(free) / 'opaque'(기본)=바쁨
    status: ev.status,
    htmlLink: ev.htmlLink,
    canRsvp: !!me, // 내가 참석자로 포함된 일정만 RSVP 가능
    responseStatus: me ? me.responseStatus : null, // accepted/declined/tentative/needsAction
    reminder: normalizeReminder(ev.reminders),
    attendees: (ev.attendees || [])
      .filter((a) => !a.resource) // 회의실 등 리소스 제외
      .map((a) => ({
        name: a.displayName || a.email || '',
        email: a.email || '',
        responseStatus: a.responseStatus || null, // accepted/declined/tentative/needsAction
        self: !!a.self,
        organizer: !!a.organizer,
      })),
  };
}

// Google reminders → 폼 reminder 값
function normalizeReminder(r) {
  if (!r) return 'default';
  if (r.overrides && r.overrides.length) return String(r.overrides[0].minutes);
  if (r.useDefault === false) return 'none';
  return 'default';
}

/** 루프백 리다이렉트에 응답할 간단한 안내 페이지. (헤더는 res.writeHead 에서 처리) */
function htmlPage(message) {
  return (
    `<!doctype html><html lang="ko"><head><meta charset="utf-8"><title>PlanB Calendar</title>` +
    `<style>body{font-family:system-ui,'Pretendard',sans-serif;background:#F4F6FB;color:#2A2E3D;` +
    `display:flex;align-items:center;justify-content:center;height:100vh;margin:0}` +
    `.card{background:#fff;padding:32px 40px;border-radius:16px;box-shadow:0 6px 16px -10px rgba(48,54,90,.3);` +
    `font-size:15px;font-weight:600}</style></head>` +
    `<body><div class="card">${message}</div></body></html>`
  );
}

module.exports = {
  connect, disconnect, getStatus, listAccounts, listEvents, hasCredentials, hasTasksScope, markTasksDenied,
  createEvent, updateEvent, deleteEvent,
  listCalendars, respondEvent, getColors, setEventColor,
  clientFor: _clientFor, // google-tasks.js 가 같은 계정 OAuth 클라이언트를 재사용
};
