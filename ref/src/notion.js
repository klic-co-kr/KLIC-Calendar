// Purpose: Notion(데이터베이스) 연동 메인 프로세스 모듈 — Phase 1(OAuth·토큰·발견).
// - 공개 OAuth 2.0 인증 코드 흐름 (고정 포트 8973 루프백 리다이렉트, Notion은 랜덤포트 불가)
// - 토큰 영속화 (electron-store 'notion-auth') + refresh_token 로테이션 갱신
// - 워크스페이스의 data source(=구 database 행 컨테이너) 발견 + 날짜/제목 속성 추출
// 최신 API 기준: Notion-Version 2025-09-03 (database=컨테이너, 실제 키는 data_source_id).
//
// 사전 준비: Notion 개발자 포털(public integration)에서 client_id/client_secret 발급 후
//   1) 환경변수 NOTION_CLIENT_ID / NOTION_CLIENT_SECRET, 또는
//   2) desktop-app/notion-credentials.json 에 제공.
// 리디렉션 URI는 포털에 http://localhost:8973/callback 로 사전 등록되어 있어야 한다(정확히 일치).

const fs = require('fs');
const os = require('os');
const path = require('path');
const http = require('http');
const crypto = require('crypto');
const { spawn } = require('child_process');
const { URL } = require('url');
const { shell } = require('electron');
const Store = require('electron-store');
const { isNetErr } = require('./net-error');

const IS_WSL = process.platform === 'linux' && /microsoft/i.test(os.release());

// ===== 상수 (설계 §2 준수) =====
const NOTION_VERSION = '2025-09-03';
const API_BASE = 'https://api.notion.com';
const AUTHORIZE_URL = `${API_BASE}/v1/oauth/authorize`;
const TOKEN_URL = `${API_BASE}/v1/oauth/token`;
// 고정 포트: 포털 등록값과 정확히 일치해야 함. 흔한 개발 포트(3000/8080 등) 회피.
const REDIRECT_PORT = 8973;
const REDIRECT_URI = `http://localhost:${REDIRECT_PORT}/callback`;

/** 인증 URL을 기본 브라우저로 연다. WSL에서는 Windows 브라우저(PowerShell)로 연다. (Google 모듈과 동일) */
function openAuthUrl(url) {
  if (IS_WSL) {
    try {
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

const store = new Store({ name: 'notion-auth' });

// ===== 다워크스페이스 저장소 =====
// accounts: [{ id:'ntn:'+workspaceId, workspaceId, workspaceName, workspaceIcon, botId, tokens:{access_token, refresh_token} }]
const ACCOUNTS_KEY = 'accounts';

function loadAccounts() { return store.get(ACCOUNTS_KEY) || []; }
function saveAccounts(arr) { store.set(ACCOUNTS_KEY, arr); }
function _updateAccountTokens(id, tokens) {
  const arr = loadAccounts(); const a = arr.find((x) => x.id === id);
  if (a) { a.tokens = { ...(a.tokens || {}), ...tokens }; saveAccounts(arr); }
}

// ===== 자격증명 =====
// 자격증명 파일 후보 경로: 개발(프로젝트 루트) + 패키징(resourcesPath). (Google credentialPaths 패턴)
function credentialPaths(fileName) {
  const list = [path.join(__dirname, '..', fileName)];
  if (process.resourcesPath) list.push(path.join(process.resourcesPath, fileName));
  return list;
}

/** notion-credentials.json(개발/번들) 또는 환경변수에서 클라이언트 자격증명을 읽는다. */
function readCredentials() {
  const envId = process.env.NOTION_CLIENT_ID;
  const envSecret = process.env.NOTION_CLIENT_SECRET;
  if (envId && envSecret) return { clientId: envId, clientSecret: envSecret };
  const credPath = credentialPaths('notion-credentials.json').find((p) => fs.existsSync(p));
  if (credPath) {
    const raw = JSON.parse(fs.readFileSync(credPath, 'utf8'));
    if (raw.client_id && raw.client_secret) {
      return { clientId: raw.client_id, clientSecret: raw.client_secret };
    }
  }
  return null;
}

function hasCredentials() { return readCredentials() !== null; }

/** client_id:client_secret 을 Basic 인증 헤더로 인코딩. */
function basicAuthHeader() {
  const { clientId, clientSecret } = readCredentials();
  return 'Basic ' + Buffer.from(`${clientId}:${clientSecret}`).toString('base64');
}

// ===== OAuth 연결 =====
/**
 * 브라우저 기반 OAuth 동의 흐름을 실행하고 토큰을 저장한다.
 * 고정 포트(8973) 루프백 HTTP 서버로 리다이렉트의 ?code 를 받는다. state 로 CSRF 방지.
 */
function connect() {
  return new Promise((resolve, reject) => {
    if (!hasCredentials()) { reject(new Error('NO_CREDENTIALS')); return; }
    const { clientId } = readCredentials();
    const state = crypto.randomBytes(16).toString('hex');

    const server = http.createServer();
    server.on('error', (e) => {
      // 고정 포트라 이미 점유돼 있으면 연결 불가 — 명확한 에러 코드로 전달.
      reject(e && e.code === 'EADDRINUSE' ? new Error('PORT_IN_USE') : e);
    });

    server.listen(REDIRECT_PORT, '127.0.0.1', () => {
      const authUrl = `${AUTHORIZE_URL}?` + new URLSearchParams({
        client_id: clientId,
        redirect_uri: REDIRECT_URI,
        response_type: 'code',
        owner: 'user',
        state,
      }).toString();

      const cleanup = () => { try { server.close(); } catch (_) {} };

      server.on('request', async (req, res) => {
        const send = (msg) => {
          res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
          res.end(htmlPage(msg));
        };
        try {
          const reqUrl = new URL(req.url, REDIRECT_URI);
          if (reqUrl.pathname !== '/callback') { res.writeHead(404); res.end(); return; }
          const code = reqUrl.searchParams.get('code');
          const err = reqUrl.searchParams.get('error');
          const gotState = reqUrl.searchParams.get('state');
          if (err) { send('인증이 취소되었습니다. 이 창을 닫아 주세요.'); cleanup(); reject(new Error(err)); return; }
          if (gotState !== state) { send('보안 검증에 실패했습니다(state 불일치).'); cleanup(); reject(new Error('STATE_MISMATCH')); return; }
          if (!code) { send('잘못된 요청입니다.'); return; }

          const tok = await exchangeCode(code);
          const account = saveTokenResponse(tok);

          send('연결되었습니다! 이 창을 닫고 앱으로 돌아가세요.');
          cleanup();
          resolve({ connected: true, id: account.id, workspaceName: account.workspaceName, accounts: listAccounts() });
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

/** 인가 코드 → 토큰 교환 (Basic 인증 + JSON 바디). */
async function exchangeCode(code) {
  const res = await fetch(TOKEN_URL, {
    method: 'POST',
    headers: {
      Authorization: basicAuthHeader(),
      'Content-Type': 'application/json',
      'Notion-Version': NOTION_VERSION,
    },
    body: JSON.stringify({ grant_type: 'authorization_code', code, redirect_uri: REDIRECT_URI }),
  });
  if (!res.ok) throw new Error(`TOKEN_EXCHANGE_FAILED ${res.status}: ${await res.text()}`);
  return res.json();
}

/** 토큰 응답을 계정으로 저장. 같은 workspaceId 면 갱신, 아니면 추가(다워크스페이스). */
function saveTokenResponse(tok) {
  const id = 'ntn:' + tok.workspace_id;
  const arr = loadAccounts();
  const tokens = { access_token: tok.access_token, refresh_token: tok.refresh_token || null };
  const existing = arr.find((x) => x.id === id);
  const fields = {
    workspaceId: tok.workspace_id,
    workspaceName: tok.workspace_name || null,
    workspaceIcon: tok.workspace_icon || null,
    botId: tok.bot_id || null,
  };
  let account;
  if (existing) {
    Object.assign(existing, fields);
    existing.tokens = { ...(existing.tokens || {}), ...tokens };
    // refresh_token 이 새 응답에 없으면 기존 값 보존(구형 비만료 토큰 대비).
    if (!tokens.refresh_token && existing.tokens) existing.tokens.refresh_token = existing.tokens.refresh_token || null;
    account = existing;
  } else {
    account = { id, ...fields, tokens };
    arr.push(account);
  }
  saveAccounts(arr);
  return account;
}

/** refresh_token 으로 access_token 재발급(로테이션). 저장까지 수행. */
async function refreshAccessToken(account) {
  const rt = account.tokens && account.tokens.refresh_token;
  if (!rt) throw new Error('NO_REFRESH_TOKEN'); // 구형 비만료 토큰: 갱신 불가 → 기존 토큰 그대로 사용
  const res = await fetch(TOKEN_URL, {
    method: 'POST',
    headers: {
      Authorization: basicAuthHeader(),
      'Content-Type': 'application/json',
      'Notion-Version': NOTION_VERSION,
    },
    body: JSON.stringify({ grant_type: 'refresh_token', refresh_token: rt }),
  });
  if (!res.ok) throw new Error(`TOKEN_REFRESH_FAILED ${res.status}: ${await res.text()}`);
  const tok = await res.json();
  _updateAccountTokens(account.id, {
    access_token: tok.access_token,
    refresh_token: tok.refresh_token || rt, // 새 refresh_token 없으면 기존 유지
  });
  return tok.access_token;
}

/** 연결 해제. id 지정 시 그 워크스페이스만, 없으면 전체. 해당 계정의 매핑도 함께 제거. */
function disconnect(id) {
  if (id) {
    saveAccounts(loadAccounts().filter((a) => a.id !== id));
    saveSources(loadSources().filter((s) => s.accountId !== id));
  } else {
    saveAccounts([]);
    saveSources([]);
  }
  return { connected: loadAccounts().length > 0, accounts: listAccounts() };
}

/** 연결된 워크스페이스 목록. */
function listAccounts() {
  return loadAccounts().map((a) => ({ id: a.id, workspaceName: a.workspaceName, workspaceIcon: a.workspaceIcon }));
}

/** 현재 연결 상태 + 목록. */
function getStatus() {
  const accounts = listAccounts();
  return { connected: accounts.length > 0, accounts, hasCredentials: hasCredentials() };
}

// ===== 인증 요청 헬퍼 =====
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * 인증된 Notion API 호출. 401 시 refresh 후 1회 재시도, 429 시 Retry-After 백오프.
 * @param {string} accountId
 * @param {string} apiPath  예: '/v1/search'
 * @param {object} options  fetch 옵션(method/body 등)
 */
async function apiFetch(accountId, apiPath, options = {}, _retried = false) {
  const arr = loadAccounts();
  const account = accountId ? arr.find((x) => x.id === accountId) : arr[0];
  if (!account) throw new Error('NOT_CONNECTED');
  const token = account.tokens && account.tokens.access_token;

  const res = await fetch(API_BASE + apiPath, {
    ...options,
    headers: {
      Authorization: `Bearer ${token}`,
      'Notion-Version': NOTION_VERSION,
      'Content-Type': 'application/json',
      ...(options.headers || {}),
    },
  });

  if (res.status === 429) {
    const wait = parseInt(res.headers.get('Retry-After') || '1', 10);
    await sleep((isNaN(wait) ? 1 : wait) * 1000);
    return apiFetch(accountId, apiPath, options, _retried);
  }
  if (res.status === 401 && !_retried) {
    try { await refreshAccessToken(account); } catch (_) { throw new Error('UNAUTHORIZED'); }
    return apiFetch(accountId, apiPath, options, true);
  }
  if (!res.ok) throw new Error(`NOTION_API_${res.status}: ${await res.text()}`);
  return res.json();
}

// ===== 발견(discovery) =====
/**
 * 연결된(또는 지정) 워크스페이스의 data source 목록 + 각 속성 스키마를 반환.
 * 설계 §6: POST /v1/search(filter object=data_source) → 페이지네이션. data_source_id 가 정본 키.
 */
async function listDatabases(accountId) {
  const accounts = loadAccounts();
  if (!accounts.length) throw new Error('NOT_CONNECTED');
  const targets = accountId ? accounts.filter((a) => a.id === accountId) : accounts;

  const all = await Promise.all(targets.map(async (acc) => {
    const results = [];
    let cursor;
    do {
      const body = { filter: { property: 'object', value: 'data_source' }, page_size: 100 };
      if (cursor) body.start_cursor = cursor;
      const page = await apiFetch(acc.id, '/v1/search', { method: 'POST', body: JSON.stringify(body) });
      for (const ds of page.results || []) results.push(normalizeDataSource(ds, acc.id));
      cursor = page.has_more ? page.next_cursor : null;
    } while (cursor);
    return results;
  }));
  return all.flat();
}

// 날짜로 쓸 수 있는 속성 타입. date=사용자 지정(쓰기 가능), created_time/last_edited_time=시스템(읽기 전용).
const DATE_TYPES = { date: 1, created_time: 1, last_edited_time: 1 };
// 장소로 쓸 수 있는 속성 타입(텍스트류) + 이름 기반 자동추천 정규식.
const LOC_TYPES = { rich_text: 1, select: 1, url: 1 };
const LOC_NAME_RE = /(장소|위치|주소|location|place|address|venue|where)/i;
function extractLocValue(p) {
  if (!p || !p.type) return '';
  switch (p.type) {
    case 'rich_text': return (p.rich_text || []).map((t) => t.plain_text || '').join('').trim();
    case 'title': return (p.title || []).map((t) => t.plain_text || '').join('').trim();
    case 'select': return (p.select && p.select.name) || '';
    case 'url': return String(p.url || '').trim();
    case 'phone_number': return String(p.phone_number || '').trim();
    default: return '';
  }
}
// map.loc 미설정 시 이름 휴리스틱으로 장소 속성 자동 추천(page.properties 기준).
function guessLocProp(props) {
  for (const [name, p] of Object.entries(props || {})) {
    if (p && p.type && LOC_TYPES[p.type] && LOC_NAME_RE.test(name)) return name;
  }
  return null;
}

/** data source 객체 → 발견 뷰(정본 키 dataSourceId + 날짜/제목 속성 후보). */
function normalizeDataSource(ds, accountId) {
  const props = ds.properties || {};
  const dateProps = [];
  const locProps = [];
  let titleProp = null;
  let locSuggest = null;
  for (const [name, p] of Object.entries(props)) {
    if (!p || !p.type) continue;
    if (DATE_TYPES[p.type]) dateProps.push({ id: p.id || name, name, type: p.type });
    else if (p.type === 'title') titleProp = { id: p.id || name, name };
    if (LOC_TYPES[p.type]) { locProps.push({ id: p.id || name, name, type: p.type }); if (!locSuggest && LOC_NAME_RE.test(name)) locSuggest = name; }
  }
  return {
    accountId,
    dataSourceId: ds.id,
    databaseId: (ds.parent && ds.parent.database_id) || null,
    title: plainTitle(ds),
    dateProps,   // 매핑 UI '날짜 ▾' 후보 [{id,name,type}]
    titleProp,   // DB당 1개(자동)
    locProps,    // 매핑 UI '장소 ▾' 후보(텍스트류)
    locSuggest,  // 이름 기반 자동추천 기본값(없으면 null)
    writable: true, // OAuth capabilities 로 정밀화는 후속(Phase3)
  };
}

/** data source 의 표시용 제목 추출(title 리치텍스트 배열 또는 name 문자열). */
function plainTitle(ds) {
  if (Array.isArray(ds.title) && ds.title.length) {
    return ds.title.map((t) => (t && t.plain_text) || '').join('').trim() || '(제목 없음)';
  }
  if (typeof ds.name === 'string' && ds.name.trim()) return ds.name.trim();
  return '(제목 없음)';
}

// ===== 연동 대상(하위 캘린더) 매핑 저장 (설계 §5.1) =====
// sources: [{ accountId, databaseId, dataSourceId, title, map:{date,title}, enabled, writable }]
// map.date / map.title 은 속성 '이름'(page.properties 키·필터 property 값과 동일)을 저장한다.
const SOURCES_KEY = 'sources';
function loadSources() { return store.get(SOURCES_KEY) || []; }
function saveSources(arr) { store.set(SOURCES_KEY, arr); }

/** 저장된 매핑 목록(계정 지정 시 필터). */
function getSources(accountId) {
  const arr = loadSources();
  return accountId ? arr.filter((s) => s.accountId === accountId) : arr;
}

/** 매핑 upsert(dataSourceId 기준). 반환: 저장된 소스. */
function saveMapping(src) {
  if (!src || !src.dataSourceId || !src.accountId) throw new Error('INVALID_SOURCE');
  const arr = loadSources();
  const i = arr.findIndex((s) => s.dataSourceId === src.dataSourceId);
  const dateType = (src.map && src.map.dateType) || 'date';
  const merged = {
    accountId: src.accountId,
    databaseId: src.databaseId || null,
    dataSourceId: src.dataSourceId,
    title: src.title || '(제목 없음)',
    map: { date: (src.map && src.map.date) || null, dateType, title: (src.map && src.map.title) || null, loc: (src.map && src.map.loc) }, // loc: undefined=자동추천 / ''=없음 / 이름=사용
    enabled: src.enabled !== false,
    // created_time/last_edited_time 은 값을 바꿀 수 없어 날짜 이동 불가 → 읽기 전용.
    writable: src.writable !== false && dateType === 'date',
  };
  if (i >= 0) arr[i] = merged; else arr.push(merged);
  saveSources(arr);
  return merged;
}

/** 매핑 제거(하위 캘린더 연동 해제). */
function removeSource(dataSourceId) {
  saveSources(loadSources().filter((s) => s.dataSourceId !== dataSourceId));
  return { ok: true };
}

// ===== 이벤트 조회 (설계 §6.3) =====
// 'YYYY-MM-DD' 에 하루 더한 문자열. 종일 종료일을 배타적으로 맞춘다(Google 규칙과 통일).
function nextDay(ymd) {
  const [y, m, d] = ymd.split('-').map(Number);
  const dt = new Date(Date.UTC(y, m - 1, d + 1));
  const p = (n) => String(n).padStart(2, '0');
  return `${dt.getUTCFullYear()}-${p(dt.getUTCMonth() + 1)}-${p(dt.getUTCDate())}`;
}

/**
 * 매핑된 각 data source 를 표시 기간으로 질의해 정규화된 이벤트를 반환.
 * @param {{timeMin?:string, timeMax?:string, accountId?:string}} range ISO(또는 YYYY-MM-DD) 범위
 */
async function listEvents(range = {}) {
  const sources = getSources(range.accountId).filter((s) => s.map && s.map.date);
  const all = await Promise.all(sources.map(async (s) => {
    try { return await queryDataSource(s, range); }
    catch (e) { if (isNetErr(e)) throw e; return []; } // 한 소스 실패가 전체를 막지 않도록(Google 패턴) — 단 네트워크 단절은 전체 실패로 승격(캐시 보존)
  }));
  return all.flat();
}

/** 단일 data source 질의(페이지네이션) → 정규화 이벤트 배열. */
async function queryDataSource(s, range) {
  const dateProp = s.map.date;
  const dateType = s.map.dateType || 'date';
  // 속성 타입별로 필터 조건 키가 다르다(date | created_time | last_edited_time).
  // ★ Notion 은 한 조건 객체에 on_or_after+on_or_before 를 같이 넣으면 하한을 무시한다.
  //   반드시 and[] 로 두 조건을 분리해야 범위가 정확히 걸린다(실측 확인).
  const conds = [];
  if (range.timeMin) conds.push({ property: dateProp, [dateType]: { on_or_after: range.timeMin } });
  if (range.timeMax) conds.push({ property: dateProp, [dateType]: { on_or_before: range.timeMax } });
  const filter = conds.length === 2 ? { and: conds } : conds[0];
  const out = [];
  let cursor;
  do {
    const body = { page_size: 100 };
    if (range.timeMin || range.timeMax) body.filter = filter;
    if (cursor) body.start_cursor = cursor;
    const page = await apiFetch(s.accountId, `/v1/data_sources/${s.dataSourceId}/query`,
      { method: 'POST', body: JSON.stringify(body) });
    for (const pg of page.results || []) {
      const ev = normalizePage(pg, s);
      if (ev) out.push(ev);
    }
    cursor = page.has_more ? page.next_cursor : null;
  } while (cursor);
  return out;
}

/** Notion page → 앱 이벤트(설계 §5.2 / §5.4). 날짜 속성 없으면 null. */
function normalizePage(pg, s) {
  const props = pg.properties || {};
  const dateType = s.map.dateType || 'date';
  const dp = props[s.map.date];
  // date 타입은 {start,end,time_zone}, created_time/last_edited_time 은 ISO 문자열.
  let start, end, allDay;
  if (dateType === 'date') {
    const dateVal = dp && dp.date;
    if (!dateVal || !dateVal.start) return null; // 날짜 없는 행은 표시 불가
    allDay = !/T/.test(dateVal.start);
    start = dateVal.start;
    // Notion end 는 포함(inclusive) → 배타적(+1일)로 변환해 Google 표시 규칙과 통일.
    end = allDay ? nextDay(dateVal.end || dateVal.start) : (dateVal.end || dateVal.start);
  } else {
    const iso = dp && dp[dateType]; // created_time / last_edited_time 값(ISO)
    if (!iso) return null;
    allDay = false; // 시스템 타임스탬프는 항상 시각 포함
    start = iso;
    end = iso;
  }

  const tp = s.map.title ? props[s.map.title] : null;
  const title = (tp && Array.isArray(tp.title) ? tp.title.map((t) => t.plain_text || '').join('') : '').trim();
  // 장소: map.loc 지정 시 그 속성, 미설정(undefined)이면 이름 휴리스틱 자동추천, ''이면 없음.
  const locName = (s.map && s.map.loc !== undefined) ? s.map.loc : guessLocProp(props);
  const loc = locName ? extractLocValue(props[locName]) : '';

  return {
    id: pg.id, gid: pg.id,
    source: 'notion', writable: s.writable !== false,
    accountId: s.accountId, calendarId: s.dataSourceId, calName: s.title,
    title: title || '(제목 없음)',
    start, end, allDay,
    notes: '', loc,                     // loc: 매핑된 장소 속성값(출발 알림·상세 표시)
    url: pg.url || null,                // Notion 페이지 링크(상세에서 "Notion에서 열기")
    lastEdited: pg.last_edited_time || null, // 충돌 감지(last-write-wins)
    canRsvp: false, colorId: null,
  };
}

// ===== 쓰기 모듈 (양방향, 설계 §5.3 / §5.4 / §7) =====
// 로컬 타임존(예: 'Asia/Seoul') — Notion 이 시간형 날짜를 해석할 기준.
function localTimeZone() {
  try { return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC'; } catch (_) { return 'UTC'; }
}

/**
 * 앱 폼 payload → Notion properties(역매핑). title/date 만 씀(§5.3).
 * payload: { title?, allDay, date, endDate?, startTime, endTime }
 * title 은 payload.title 이 있을 때만 씀(드래그 이동은 날짜만 보내므로 제목 보존).
 */
function buildProperties(payload, s) {
  const props = {};
  if (s.map.title && payload.title != null) {
    props[s.map.title] = { title: [{ text: { content: payload.title || '(제목 없음)' } }] };
  }
  // created_time/last_edited_time 은 값을 못 바꾼다 → date 타입만 씀.
  if (s.map.date && (s.map.dateType || 'date') === 'date') {
    let dateObj;
    if (payload.allDay) {
      dateObj = { start: payload.date };
      const end = payload.endDate || payload.date;
      if (end && end !== payload.date) dateObj.end = end; // Notion end 는 포함(inclusive) — 폼의 마지막 날 그대로
    } else {
      const endDate = payload.endDate || payload.date;
      dateObj = {
        start: `${payload.date}T${payload.startTime}:00`,
        end: `${endDate}T${payload.endTime}:00`,
        time_zone: localTimeZone(),
      };
    }
    props[s.map.date] = { date: dateObj };
  }
  return props;
}

/** 메모 텍스트 → paragraph 블록 배열(빈 텍스트면 []). 줄바꿈마다 문단. */
function buildBodyBlocks(text) {
  if (!text || !String(text).trim()) return [];
  return String(text).replace(/\n+$/, '').split('\n').map((line) => ({ // 끝 빈 줄 제거(뒤 빈 문단 방지)
    object: 'block', type: 'paragraph',
    paragraph: { rich_text: line ? [{ type: 'text', text: { content: line } }] : [] },
  }));
}

/** 페이지 본문 교체: 기존 최상위 블록 전부 삭제 후 새 문단 추가. (메모 저장은 본문에 반영) */
async function _replacePageBody(pageId, text, accountId) {
  let cursor;
  do {
    const qs = '?page_size=100' + (cursor ? '&start_cursor=' + encodeURIComponent(cursor) : '');
    const page = await apiFetch(accountId, `/v1/blocks/${pageId}/children${qs}`, { method: 'GET' });
    for (const b of page.results || []) {
      try { await apiFetch(accountId, `/v1/blocks/${b.id}`, { method: 'DELETE' }); } catch (_) {}
    }
    cursor = page.has_more ? page.next_cursor : null;
  } while (cursor);
  const blocks = buildBodyBlocks(text);
  if (blocks.length) await apiFetch(accountId, `/v1/blocks/${pageId}/children`, { method: 'PATCH', body: JSON.stringify({ children: blocks }) });
}

/** 쓰기 대상 소스 조회(dataSourceId 기준). 없거나 읽기전용이면 throw. */
function _writableSource(dataSourceId) {
  const s = loadSources().find((x) => x.dataSourceId === dataSourceId);
  if (!s) throw new Error('NO_SOURCE');
  if (s.writable === false) throw new Error('READ_ONLY');
  return s;
}

/** 일정 생성 → POST /v1/pages (parent=data_source_id). 메모는 본문 블록으로. 생성 page 정규화 반환. */
async function createEvent(payload, dataSourceId, accountId) {
  const s = _writableSource(dataSourceId);
  const body = { parent: { type: 'data_source_id', data_source_id: dataSourceId }, properties: buildProperties(payload, s) };
  const children = buildBodyBlocks(payload.description);
  if (children.length) body.children = children;
  const pg = await apiFetch(s.accountId, '/v1/pages', { method: 'POST', body: JSON.stringify(body) });
  return normalizePage(pg, s);
}

/**
 * 일정 수정 → PATCH /v1/pages/{id}. 드래그 이동/리사이즈도 이 경로(날짜만 갱신).
 * payload.bodyEdit 이 true 일 때만 본문(메모)을 교체 — 드래그 이동은 본문 안 건드림.
 */
async function updateEvent(pageId, payload, dataSourceId, accountId) {
  const s = _writableSource(dataSourceId);
  const pg = await apiFetch(s.accountId, `/v1/pages/${pageId}`, { method: 'PATCH', body: JSON.stringify({ properties: buildProperties(payload, s) }) });
  if (payload.bodyEdit) await _replacePageBody(pageId, payload.description || '', s.accountId);
  return normalizePage(pg, s);
}

/** 일정 삭제 = 아카이브 → PATCH /v1/pages/{id} { archived:true }. (복구 가능) */
async function deleteEvent(pageId, accountId) {
  const acct = accountId || (loadAccounts()[0] && loadAccounts()[0].id);
  await apiFetch(acct, `/v1/pages/${pageId}`, { method: 'PATCH', body: JSON.stringify({ archived: true }) });
  return { ok: true };
}

// ===== 페이지 본문 조회 (상세 열 때 지연 로드) =====
/** 블록 1개 → 사람이 읽는 한 줄(지원 안 하는 타입은 null). */
function blockText(b) {
  const t = b && b.type; const node = t && b[t];
  if (!node) return null;
  if (t === 'divider') return '———';
  const rt = node.rich_text;
  if (!Array.isArray(rt)) return null;
  const txt = rt.map((x) => (x && x.plain_text) || '').join('');
  if (t === 'to_do') return (node.checked ? '☑ ' : '☐ ') + txt;
  if (t === 'bulleted_list_item') return '• ' + txt;
  if (t === 'numbered_list_item') return '– ' + txt;
  if (t === 'quote') return '❝ ' + txt;
  return txt; // paragraph, heading_1~3, callout, toggle 등
}

/** 페이지(=행)의 본문 블록을 조회해 plain text 로 이어붙여 반환. */
async function getPageContent(pageId, accountId) {
  const lines = [];
  let cursor;
  do {
    const qs = '?page_size=100' + (cursor ? '&start_cursor=' + encodeURIComponent(cursor) : '');
    const page = await apiFetch(accountId, `/v1/blocks/${pageId}/children${qs}`, { method: 'GET' });
    for (const b of page.results || []) { const t = blockText(b); if (t != null) lines.push(t); }
    cursor = page.has_more ? page.next_cursor : null;
  } while (cursor);
  return lines.join('\n').trim();
}

/** 루프백 리다이렉트에 응답할 간단한 안내 페이지. (Google 모듈과 동일 톤) */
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
  listDatabases,
  getSources, saveMapping, removeSource, listEvents, getPageContent,
  createEvent, updateEvent, deleteEvent,
  // 내부 노출(테스트/후속 Phase 용): apiFetch 는 Phase3 쓰기에서 재사용
  apiFetch,
};
