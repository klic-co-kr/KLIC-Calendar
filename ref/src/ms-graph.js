// Microsoft 365 (Graph) 연동 (메인 프로세스 전용)
// - 데스크탑 OAuth 2.0 Authorization Code + PKCE (공개 클라이언트, 시크릿 불필요)
// - 127.0.0.1 루프백 리다이렉트, 토큰 영속화(electron-store) + 자동 갱신
// - /me/calendarView 조회, /me/events 생성·수정·삭제
//
// 사전 준비: Azure Portal → 앱 등록 → 플랫폼 "모바일 및 데스크톱 애플리케이션",
// 리디렉션 URI 에 http://localhost 추가. "공개 클라이언트 흐름 허용" 사용.
// 클라이언트 ID 를 아래 중 한 곳에 제공:
//   1) 환경변수 MS_CLIENT_ID (선택: MS_TENANT_ID, 기본 'common')
//   2) desktop-app/ms-credentials.json  ({ "client_id": "...", "tenant_id": "common" })

const fs = require('fs');
const os = require('os');
const path = require('path');
const http = require('http');
const crypto = require('crypto');
const { spawn } = require('child_process');
const { URL, URLSearchParams } = require('url');
const { shell } = require('electron');
const Store = require('electron-store');
const { isNetErr } = require('./net-error');

const store = new Store({ name: 'ms-auth' });

// MailboxSettings.ReadWrite: 카테고리(색) 목록 읽기/생성용.
// Calendars.ReadWrite.Shared: 내 하위 캘린더 + 공유 캘린더. Group.ReadWrite.All: M365 그룹 캘린더 읽기+쓰기(관리자 동의 필요; 미승인 시 그룹만 비활성).
// ※ 스코프 추가 시 기존 계정은 재연결(재로그인) 필요.
const SCOPE = 'openid profile email offline_access User.Read Calendars.ReadWrite Calendars.ReadWrite.Shared Group.ReadWrite.All MailboxSettings.ReadWrite';
const GRAPH = 'https://graph.microsoft.com/v1.0';
const TOKEN_KEY = 'tokens';
const EMAIL_KEY = 'email';

// ===== 다계정 저장소 =====  accounts: [{ id=email, email, tokens:{access_token,refresh_token,expires_at} }]
const ACCOUNTS_KEY = 'accounts';
function _migrateIfNeeded() {
  if (store.get(ACCOUNTS_KEY)) return;
  const oldTokens = store.get(TOKEN_KEY);
  if (oldTokens) {
    const email = store.get(EMAIL_KEY) || null;
    store.set(ACCOUNTS_KEY, [{ id: email || 'default', email, tokens: oldTokens }]);
    store.delete(TOKEN_KEY); store.delete(EMAIL_KEY);
  } else { store.set(ACCOUNTS_KEY, []); }
}
function loadAccounts() { _migrateIfNeeded(); return store.get(ACCOUNTS_KEY) || []; }
function saveAccounts(arr) { store.set(ACCOUNTS_KEY, arr); }
function _setAccountTokens(id, tokens) {
  const arr = loadAccounts(); const a = arr.find((x) => x.id === id);
  if (a) { a.tokens = tokens; saveAccounts(arr); }
}

const IS_WSL = process.platform === 'linux' && /microsoft/i.test(os.release());

function base64url(buf) {
  return buf.toString('base64').replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}
function makePkce() {
  const verifier = base64url(crypto.randomBytes(48));
  const challenge = base64url(crypto.createHash('sha256').update(verifier).digest());
  return { verifier, challenge };
}

/** clientId/tenant 자격증명 읽기 (환경변수 또는 ms-credentials.json: 개발 루트 + 패키징 resourcesPath). */
function readCfg() {
  const envId = process.env.MS_CLIENT_ID;
  if (envId) return { clientId: envId, tenant: process.env.MS_TENANT_ID || 'common' };
  const candidates = [path.join(__dirname, '..', 'ms-credentials.json')];
  if (process.resourcesPath) candidates.push(path.join(process.resourcesPath, 'ms-credentials.json'));
  const p = candidates.find((c) => fs.existsSync(c));
  if (p) {
    const j = JSON.parse(fs.readFileSync(p, 'utf8'));
    // tenant 기본값 'common' = 멀티테넌트(모든 조직 + 개인 계정) → 공개 배포에 적합
    if (j.client_id) return { clientId: j.client_id, tenant: j.tenant_id || 'common' };
  }
  return null;
}
function hasCredentials() {
  return readCfg() !== null;
}
function authBase() {
  const { tenant } = readCfg();
  return `https://login.microsoftonline.com/${tenant}/oauth2/v2.0`;
}

function localTimeZone() {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  } catch (_) {
    return 'UTC';
  }
}

/** 인증 URL을 기본 브라우저로 연다. WSL에서는 Windows 브라우저(PowerShell). */
function openAuthUrl(url) {
  if (IS_WSL) {
    try {
      spawn('powershell.exe', ['-NoProfile', '-Command', 'Start-Process', `'${url}'`], {
        detached: true,
        stdio: 'ignore',
      }).unref();
      return;
    } catch (_) {}
  }
  shell.openExternal(url);
}

/** OAuth 동의 흐름 실행 + 토큰 저장. */
function connect() {
  return new Promise((resolve, reject) => {
    if (!hasCredentials()) {
      reject(new Error('NO_CREDENTIALS'));
      return;
    }
    const { clientId } = readCfg();
    const { verifier, challenge } = makePkce();
    const server = http.createServer();
    server.on('error', reject);

    server.listen(0, '127.0.0.1', () => {
      const port = server.address().port;
      const redirectUri = `http://localhost:${port}`;
      const authUrl =
        `${authBase()}/authorize?` +
        new URLSearchParams({
          client_id: clientId,
          response_type: 'code',
          redirect_uri: redirectUri,
          response_mode: 'query',
          scope: SCOPE,
          prompt: 'select_account', // 다계정: 계정 선택기 표시
          code_challenge: challenge,
          code_challenge_method: 'S256',
        }).toString();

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
          const j = await exchangeCode(code, redirectUri, verifier, clientId);
          const tokens = {
            access_token: j.access_token,
            refresh_token: j.refresh_token,
            expires_at: Date.now() + (j.expires_in || 3600) * 1000,
          };

          // 새 토큰으로 /me 조회 → 계정 id(email)
          let email = null;
          try { const me = await graphGet('/me', tokens.access_token); email = me.mail || me.userPrincipalName || null; } catch (_) {}
          const id = email || ('acct_' + Date.now());

          // 같은 이메일이면 토큰 갱신, 아니면 새 계정 추가 (덮어쓰지 않음)
          const arr = loadAccounts();
          const existing = arr.find((x) => x.id === id);
          if (existing) { existing.tokens = tokens; existing.email = email; }
          else arr.push({ id, email, tokens });
          saveAccounts(arr);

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

async function exchangeCode(code, redirectUri, verifier, clientId) {
  const body = new URLSearchParams({
    client_id: clientId,
    grant_type: 'authorization_code',
    code,
    redirect_uri: redirectUri,
    code_verifier: verifier,
    scope: SCOPE,
  });
  const r = await fetch(`${authBase()}/token`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
    body,
  });
  const j = await r.json();
  if (!r.ok) throw new Error(j.error_description || j.error || 'token exchange failed');
  return j;
}

/** 유효한 access_token 반환 (만료 임박 시 계정별 refresh). */
async function getAccessTokenFor(id) {
  const arr = loadAccounts();
  const a = id ? arr.find((x) => x.id === id) : arr[0];
  if (!a || !a.tokens) throw new Error('NOT_CONNECTED');
  const t = a.tokens;
  if (Date.now() < t.expires_at - 60000) return t.access_token;
  const { clientId } = readCfg();
  const body = new URLSearchParams({
    client_id: clientId, grant_type: 'refresh_token', refresh_token: t.refresh_token, scope: SCOPE,
  });
  const r = await fetch(`${authBase()}/token`, {
    method: 'POST', headers: { 'Content-Type': 'application/x-www-form-urlencoded' }, body,
  });
  const j = await r.json();
  if (!r.ok) throw new Error(j.error_description || j.error || 'token refresh failed');
  const tokens = { access_token: j.access_token, refresh_token: j.refresh_token || t.refresh_token, expires_at: Date.now() + (j.expires_in || 3600) * 1000 };
  _setAccountTokens(a.id, tokens);
  return tokens.access_token;
}

/** 원시 토큰으로 GET (connect 직후 /me 조회용). */
async function graphGet(apiPath, accessToken) {
  const r = await fetch(`${GRAPH}${apiPath}`, { headers: { Authorization: `Bearer ${accessToken}` } });
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error((j.error && j.error.message) || `Graph 오류 ${r.status}`);
  return j;
}

/** 특정 계정으로 Graph API 호출. */
async function graphFetchFor(id, apiPath, opts = {}) {
  const token = await getAccessTokenFor(id);
  const headers = {
    Authorization: `Bearer ${token}`,
    'Content-Type': 'application/json',
    Prefer: `outlook.timezone="${localTimeZone()}"`,
    ...(opts.headers || {}),
  };
  const r = await fetch(`${GRAPH}${apiPath}`, { ...opts, headers });
  if (r.status === 204) return null; // No Content (삭제 등)
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error((j.error && j.error.message) || `Graph 오류 ${r.status}`);
  return j;
}

/** 계정 연결 해제. id 지정 시 그 계정만, 없으면 전체. */
function disconnect(id) {
  if (id) saveAccounts(loadAccounts().filter((a) => a.id !== id));
  else saveAccounts([]);
  const accounts = loadAccounts().map((a) => ({ id: a.id, email: a.email }));
  return { connected: accounts.length > 0, accounts };
}
function listAccounts() { return loadAccounts().map((a) => ({ id: a.id, email: a.email })); }
function getStatus() {
  const accounts = listAccounts();
  return {
    connected: accounts.length > 0,
    accounts,
    email: accounts[0] ? accounts[0].email : null,
    hasCredentials: hasCredentials(),
  };
}

// ---------- 다중 캘린더 (내 하위·공유·그룹) ----------
const MS_CAL_CONCURRENCY = 6;   // 캘린더 동시 조회 상한(429 스로틀 완화)
function stripGraph(url) { return (url && url.indexOf(GRAPH) === 0) ? url.slice(GRAPH.length) : url; }
function calHex(c) { return (c && /^#[0-9a-fA-F]{6}$/.test(c)) ? c : '#5B9BE5'; }
async function mapLimit(items, limit, fn) {
  const out = new Array(items.length); let i = 0;
  const worker = async () => { while (i < items.length) { const idx = i++; try { out[idx] = await fn(items[idx], idx); } catch (_) { out[idx] = null; } } };
  await Promise.all(Array.from({ length: Math.min(limit, items.length || 1) }, worker));
  return out;
}
// nextLink 페이지네이션 순회
async function pagedGet(accountId, path, onPage, guardMax) {
  let p = path, guard = 0;
  while (p && guard++ < (guardMax || 20)) { const j = await graphFetchFor(accountId, p); onPage(j); p = (j && j['@odata.nextLink']) ? stripGraph(j['@odata.nextLink']) : null; }
}

/** 계정의 캘린더 목록: 내/공유(/me/calendars) + M365 그룹(/me/memberOf). Group.ReadWrite.All 없으면 그룹만 스킵. */
async function listCalendars(accountId) {
  const out = [];
  try {
    await pagedGet(accountId, `/me/calendars?$select=id,name,color,hexColor,canEdit,isDefaultCalendar&$top=100`, (j) => {
      (j.value || []).forEach((c) => out.push({ id: c.id, name: c.name || '캘린더', color: calHex(c.hexColor), canEdit: c.canEdit !== false, kind: 'user', isDefault: !!c.isDefaultCalendar }));
    }, 10);
  } catch (e) { console.error('[ms] /me/calendars 오류:', e.message || e); }
  try {   // 그룹 캘린더(Unified 그룹만). 관리자 미승인 → 403 → 그룹만 스킵
    await pagedGet(accountId, `/me/memberOf/microsoft.graph.group?$select=id,displayName,groupTypes&$top=100`, (j) => {
      (j.value || []).forEach((g) => { if ((g.groupTypes || []).map(String).indexOf('Unified') >= 0) out.push({ id: g.id, name: g.displayName || '그룹', color: '#8A6FE0', canEdit: true, kind: 'group', groupId: g.id }); });
    }, 10);
  } catch (_) { /* Group.ReadWrite.All 없음/미승인 → 그룹 스킵 */ }
  return out;
}

/** 전 캘린더(내/공유/그룹) 이벤트 조회 → 정규화 배열. 캘린더별 병렬+페이지네이션, 개별 실패는 스킵. */
async function listEvents(opts = {}) {
  const accounts = loadAccounts();
  if (!accounts.length) throw new Error('NOT_CONNECTED');
  const targets = opts.accountId ? accounts.filter((a) => a.id === opts.accountId) : accounts;
  const qs = new URLSearchParams({
    startDateTime: opts.timeMin,
    endDateTime: opts.timeMax,
    $top: String(opts.maxResults || 250),
    $orderby: 'start/dateTime',
    $select: 'id,subject,location,start,end,isAllDay,webLink,responseStatus,type,isReminderOn,reminderMinutesBeforeStart,attendees,bodyPreview,organizer,onlineMeeting,onlineMeetingUrl,isOnlineMeeting,categories,showAs',
  }).toString();
  const all = [];
  let netErr = null; // 네트워크 단절은 전체 실패로 승격(캐시 보존) — mapLimit이 오류를 삼키므로 여기 모아 마지막에 던짐
  for (const acc of targets) {
    let cals = [];
    try { cals = await listCalendars(acc.id); } catch (e) { if (isNetErr(e)) netErr = e; cals = []; }
    if (!cals.length) {   // 폴백: 기본 캘린더만
      try { await pagedGet(acc.id, `/me/calendarView?${qs}`, (j) => { (j.value || []).forEach((ev) => { const n = normalizeEvent(ev, acc.id, { id: 'ms', name: '내 캘린더', color: '#5B9BE5', kind: 'user', canEdit: true }); if (n) all.push(n); }); }, 20000); } catch (e) { if (isNetErr(e)) netErr = e; }
      continue;
    }
    const perCal = await mapLimit(cals, MS_CAL_CONCURRENCY, async (cal) => {
      const base = cal.kind === 'group' ? `/groups/${cal.groupId}/calendarView` : `/me/calendars/${cal.id}/calendarView`;
      const evs = [];
      try { await pagedGet(acc.id, `${base}?${qs}`, (j) => { (j.value || []).forEach((ev) => { const n = normalizeEvent(ev, acc.id, cal); if (n) evs.push(n); }); }, 20000); } catch (e) { if (isNetErr(e)) netErr = e; /* 캘린더별 실패(403 등) 스킵 */ }
      return evs;
    });
    perCal.forEach((evs) => { if (evs) all.push(...evs); });
  }
  if (netErr) throw netErr;
  return all;
}

/** Graph 이벤트 → Google 모듈과 동일한 평탄 형태로 정규화. cal=소속 캘린더 정보(다중 캘린더). */
function normalizeEvent(ev, accountId, cal) {
  const allDay = !!ev.isAllDay;
  // Prefer 헤더로 로컬 타임존 기준 'YYYY-MM-DDTHH:mm:ss[.fff]' (오프셋 없음)
  const sdt = ev.start && ev.start.dateTime;
  const edt = ev.end && ev.end.dateTime;
  const resp = ev.responseStatus && ev.responseStatus.response; // none/organizer/accepted/declined/tentativelyAccepted
  const RSVP = { accepted: 'accepted', declined: 'declined', tentativelyAccepted: 'tentative' };
  return {
    id: ev.id,
    calendarId: cal ? cal.id : 'ms',
    calName: cal ? cal.name : '내 캘린더',
    calColor: cal ? cal.color : '#5B9BE5',
    msKind: cal ? cal.kind : 'user',            // 'user' | 'group' (쓰기 라우팅)
    msGroupId: (cal && cal.kind === 'group') ? cal.groupId : null,
    canEdit: cal ? cal.canEdit !== false : true,
    accountId: accountId || null,
    categories: Array.isArray(ev.categories) ? ev.categories : [], // 이벤트 색=카테고리(서버 정본, 단순형: 첫 카테고리)
    title: ev.subject || '(제목 없음)',
    location: (ev.location && ev.location.displayName) || '',
    description: ev.bodyPreview || '',
    organizer: ev.organizer && ev.organizer.emailAddress ? { name: ev.organizer.emailAddress.name || ev.organizer.emailAddress.address || '', email: ev.organizer.emailAddress.address || '' } : null,
    onlineUrl: (ev.onlineMeeting && ev.onlineMeeting.joinUrl) || ev.onlineMeetingUrl || '',
    allDay,
    start: allDay ? String(sdt).slice(0, 10) : sdt,
    end: allDay ? String(edt).slice(0, 10) : edt,
    showAs: ev.showAs || 'busy', // 'free'=한가함 / 그 외(busy·tentative·oof 등)=바쁨
    htmlLink: ev.webLink,
    canRsvp: !!(resp && resp !== 'none' && resp !== 'organizer'),
    responseStatus: RSVP[resp] || null,
    reminder: ev.isReminderOn === false ? 'none'
      : (typeof ev.reminderMinutesBeforeStart === 'number' ? String(ev.reminderMinutesBeforeStart) : 'default'),
    attendees: (ev.attendees || [])
      .filter((a) => a.type !== 'resource') // 회의실 등 리소스 제외
      .map((a) => ({
        name: (a.emailAddress && a.emailAddress.name) || (a.emailAddress && a.emailAddress.address) || '',
        email: (a.emailAddress && a.emailAddress.address) || '',
        responseStatus: RSVP[a.status && a.status.response] || null, // accepted/declined/tentative
      })),
  };
}

// 'YYYY-MM-DD' +1일 (종일 일정 end 는 배타적)
function nextDay(ymd) {
  const [y, m, d] = ymd.split('-').map(Number);
  const dt = new Date(Date.UTC(y, m - 1, d + 1));
  const p = (n) => String(n).padStart(2, '0');
  return `${dt.getUTCFullYear()}-${p(dt.getUTCMonth() + 1)}-${p(dt.getUTCDate())}`;
}

/** 폼 payload → Graph 이벤트 리소스. */
function buildBody(payload) {
  const tz = localTimeZone();
  const body = {
    subject: payload.title || '(제목 없음)',
    isAllDay: !!payload.allDay,
  };
  if (payload.location) body.location = { displayName: payload.location };
  if (payload.description) body.body = { contentType: 'text', content: payload.description };
  if (payload.allDay) {
    const end = payload.endDate || payload.date;
    body.start = { dateTime: `${payload.date}T00:00:00`, timeZone: tz };
    body.end = { dateTime: `${nextDay(end)}T00:00:00`, timeZone: tz };
  } else {
    const endDate = payload.endDate || payload.date;
    body.start = { dateTime: `${payload.date}T${payload.startTime}:00`, timeZone: tz };
    body.end = { dateTime: `${endDate}T${payload.endTime}:00`, timeZone: tz };
  }
  // 단순형: 이벤트 색 = 카테고리. payload.categories 를 통째로 교체([]이면 색 제거).
  if (Array.isArray(payload.categories)) body.categories = payload.categories;
  if (payload.reminder !== undefined) {
    if (payload.reminder === 'none') { body.isReminderOn = false; }
    else if (payload.reminder === 'default') { body.isReminderOn = true; body.reminderMinutesBeforeStart = 15; }
    else { const m = parseInt(payload.reminder, 10); if (!isNaN(m)) { body.isReminderOn = true; body.reminderMinutesBeforeStart = m; } }
  }
  if (Array.isArray(payload.attendees) && payload.attendees.length) {
    // 참석자 지정 시 Graph가 초대 메일을 자동 발송
    body.attendees = payload.attendees
      .filter((a) => a && a.email)
      .map((a) => ({ emailAddress: { address: a.email, name: a.name || a.email }, type: a.optional ? 'optional' : 'required' }));
  }
  return body;
}

// 쓰기 대상 → API 베이스 경로. target={ kind:'user'|'group', calId?, groupId? }.
// - group: /groups/{gid}/events (그룹 캘린더)
// - user/shared: 생성은 /me/calendars/{calId}/events(특정 하위 캘린더), 지정 없으면 /me/events(기본)
//   수정·삭제는 이벤트 id가 메일함 전역 유일 → /me/events/{id} (calId 불필요)
function msWriteBase(target, forCreate) {
  const t = target || {};
  if (t.kind === 'group' && t.groupId) return `/groups/${t.groupId}/events`;
  if (forCreate && t.calId) return `/me/calendars/${t.calId}/events`;
  return '/me/events';
}
async function createEvent(payload, accountId, target) {
  const j = await graphFetchFor(accountId, msWriteBase(target, true), { method: 'POST', body: JSON.stringify(buildBody(payload)) });
  const cal = target && target.kind === 'group' ? { id: target.groupId, name: target.calName || '그룹', color: '#8A6FE0', kind: 'group', groupId: target.groupId, canEdit: true }
    : (target && target.calId ? { id: target.calId, name: target.calName, color: null, kind: 'user', canEdit: true } : null);
  return normalizeEvent(j, accountId || (loadAccounts()[0] && loadAccounts()[0].id), cal);
}
async function updateEvent(id, payload, accountId, target) {
  const base = msWriteBase(target, false); // group → /groups/{gid}/events, 그 외 → /me/events
  const j = await graphFetchFor(accountId, `${base}/${id}`, { method: 'PATCH', body: JSON.stringify(buildBody(payload)) });
  return normalizeEvent(j, accountId);
}
async function deleteEvent(id, accountId, target) {
  const base = msWriteBase(target, false);
  await graphFetchFor(accountId, `${base}/${id}`, { method: 'DELETE' });
  return { ok: true };
}
/** RSVP 응답. response: 'accepted' | 'declined' | 'tentative'. */
async function respondEvent(id, response, accountId) {
  const action = { accepted: 'accept', declined: 'decline', tentative: 'tentativelyAccept' }[response];
  if (!action) throw new Error('잘못된 응답 값');
  await graphFetchFor(accountId, `/me/events/${id}/${action}`, {
    method: 'POST',
    body: JSON.stringify({ sendResponse: true }),
  });
  return { ok: true };
}

// Outlook 카테고리 preset 색 → 표시용 hex (Graph는 'presetN' 문자열만 주므로 매핑 필요).
const MS_PRESET_HEX = {
  preset0: '#E74C3C', preset1: '#E67E22', preset2: '#EAA76A', preset3: '#F1C40F',
  preset4: '#2ECC71', preset5: '#16A085', preset6: '#7F8C3A', preset7: '#3498DB',
  preset8: '#9B59B6', preset9: '#C0397B', preset10: '#7F8C8D', preset11: '#566573',
  preset12: '#95A5A6', preset13: '#5D6D7E', preset14: '#2C3E50', preset15: '#922B21',
  preset16: '#A04000', preset17: '#B9770E', preset18: '#9A7D0A', preset19: '#196F3D',
  preset20: '#0E6251', preset21: '#5F6A0F', preset22: '#1F618D', preset23: '#6C3483',
  preset24: '#7B241C',
};
function presetToHex(p) { return MS_PRESET_HEX[p] || null; }

/** 계정 카테고리 목록(팔레트). [{ id, name, preset, hex }] */
async function getCategories(accountId) {
  const j = await graphFetchFor(accountId, '/me/outlook/masterCategories');
  return (j.value || []).map((c) => ({ id: c.id, name: c.displayName, preset: c.color || null, hex: presetToHex(c.color) }));
}

/** 카테고리 생성(이름+preset 색). 이미 존재하면 Graph가 409를 던짐(호출부에서 무시). */
async function createCategory(accountId, displayName, color) {
  const j = await graphFetchFor(accountId, '/me/outlook/masterCategories', { method: 'POST', body: JSON.stringify({ displayName, color }) });
  return { id: j.id, name: j.displayName, preset: j.color || null, hex: presetToHex(j.color) };
}

/** 이벤트 색만 변경(단순형: categories 통째 교체). categories=[] 이면 색 제거. */
async function setEventColor(id, accountId, categories) {
  const j = await graphFetchFor(accountId, `/me/events/${id}`, { method: 'PATCH', body: JSON.stringify({ categories: Array.isArray(categories) ? categories : [] }) });
  return normalizeEvent(j, accountId);
}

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
  connect, disconnect, getStatus, listAccounts, hasCredentials,
  listEvents, listCalendars, createEvent, updateEvent, deleteEvent, respondEvent,
  getCategories, createCategory, setEventColor,
};
