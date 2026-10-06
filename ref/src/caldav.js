// CalDAV(Apple iCloud) 연동 — Phase 1: 읽기 전용.
// Apple은 캘린더 OAuth/REST가 없어 CalDAV + 앱 암호(Basic)가 유일한 경로다.
// 설계: CALDAV_ICLOUD_DESIGN.md. 무의존성 유지 — Node https + 소형 multistatus 파서 자작,
// iCalendar 파싱·반복 전개는 ical.js. 앱 암호는 safeStorage로 암호화 저장.
const https = require('https');
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { URL } = require('url');
const Store = require('electron-store');
const ICAL = require('ical.js');   // 반복 전개·타임존·개별수정(override) 정확 처리
const proxy = require('./proxy');  // 회사 프록시(있으면 agentFor가 프록시 Agent 반환)

const store = new Store({ name: 'caldav-accounts' });
const KEY = 'accounts';
const DEFAULT_SERVER = 'https://caldav.icloud.com/';
const PALETTE = ['#3A82F7', '#5AB98B', '#E0AE5A', '#8A78E0', '#E0686B', '#4FB0C0', '#E87FA0', '#94701F'];

// ---------- safeStorage(앱 암호 암호화) ----------
function safe() { try { return require('electron').safeStorage; } catch (_) { return null; } }
function encAvailable() { const s = safe(); try { return !!(s && s.isEncryptionAvailable()); } catch (_) { return false; } }
function encryptPw(pw) {
  const s = safe();
  if (s && encAvailable()) { try { return { enc: s.encryptString(String(pw)).toString('base64') }; } catch (_) {} }
  return { plain: String(pw) }; // 폴백(리눅스 basic_text 등) — 렌더러엔 절대 노출 안 함
}
function decryptPw(acc) {
  if (acc && acc.enc) { const s = safe(); try { return s.decryptString(Buffer.from(acc.enc, 'base64')); } catch (_) { return ''; } }
  return (acc && acc.plain) || '';
}

// ---------- 영속화 ----------
function rawAccounts() { return store.get(KEY) || []; }
function saveAccounts(a) { store.set(KEY, a); }
function genId() { return 'dav_' + Math.random().toString(36).slice(2, 10); }
// 렌더러로 반환할 안전한 형태(비밀 제거)
function publicAccount(a) {
  return {
    id: a.id, email: a.email, name: a.name || a.email,
    provider: a.provider || 'apple', serverBase: a.serverBase || DEFAULT_SERVER,
    encrypted: !!a.enc, homeUrl: a.homeUrl,
    calendars: (a.calendars || []).map((c) => ({ url: c.url, name: c.name, color: c.color, ctag: c.ctag })),
  };
}
function listAccounts() { return rawAccounts().map(publicAccount); }

// ---------- DAV HTTP ----------
function davRequest(method, urlStr, { username, password, headers = {}, body = '', redirects = 0 } = {}) {
  return new Promise((resolve, reject) => {
    if (redirects > 5) return reject(new Error('리다이렉트가 너무 많습니다'));
    let u;
    try { u = new URL(urlStr); } catch (_) { return reject(new Error('잘못된 URL: ' + urlStr)); }
    const auth = 'Basic ' + Buffer.from(username + ':' + password).toString('base64');
    const opts = {
      method, hostname: u.hostname, port: u.port || 443, path: u.pathname + u.search,
      agent: proxy.agentFor(),
      headers: {
        Authorization: auth,
        'Content-Type': 'application/xml; charset=utf-8',
        'User-Agent': 'PlanBCalendar/1.0 (+desktop app)',
        'Content-Length': Buffer.byteLength(body || ''),
        ...headers,
      },
    };
    const req = https.request(opts, (res) => {
      // 리다이렉트: 같은 메서드/바디 유지(PROPFIND/REPORT 307/308 및 301/302 모두 재시도)
      if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
        res.resume();
        const next = new URL(res.headers.location, urlStr).toString();
        return resolve(davRequest(method, next, { username, password, headers, body, redirects: redirects + 1 }));
      }
      let data = '';
      res.setEncoding('utf8');
      res.on('data', (c) => (data += c));
      res.on('end', () => resolve({ status: res.statusCode, headers: res.headers, text: data, url: urlStr }));
    });
    req.on('error', reject);
    req.setTimeout(60000, () => req.destroy(new Error('요청 시간 초과')));
    if (body) req.write(body);
    req.end();
  });
}

// ---------- 소형 multistatus 파서 ----------
// 네임스페이스 접두사(d:, D:, cal:, cs: 등)를 무시하고 태그 이름만 매칭.
function tagRe(tag) { return new RegExp('<(?:[\\w-]+:)?' + tag + '(?:\\s[^>]*)?>([\\s\\S]*?)</(?:[\\w-]+:)?' + tag + '>', 'i'); }
function pick(xml, tag) { const m = String(xml).match(tagRe(tag)); return m ? m[1] : null; }
function xmlUnescape(s) {
  return String(s).replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#(\d+);/g, (_, n) => String.fromCharCode(+n)).replace(/&amp;/g, '&');
}
// 네이버는 displayname·calendar-color를 <![CDATA[..]]>로 감싸서 반환(애플은 안 그럼) → 벗겨냄.
function stripCdata(s) { const m = String(s).match(/^\s*<!\[CDATA\[([\s\S]*?)\]\]>\s*$/); return m ? m[1] : String(s); }
// <response> 블록들 추출
function responses(xml) {
  const out = [];
  const re = /<(?:[\w-]+:)?response(?:\s[^>]*)?>([\s\S]*?)<\/(?:[\w-]+:)?response>/gi;
  let m;
  while ((m = re.exec(xml))) out.push(m[1]);
  return out;
}
function hrefOf(block) { const h = pick(block, 'href'); return h ? xmlUnescape(h.trim()) : null; }
// 컨테이너 태그 안의 첫 href (current-user-principal, calendar-home-set 용)
function hrefInside(xml, containerTag) {
  const inner = pick(xml, containerTag);
  return inner ? hrefOf(inner) : null;
}
function absUrl(href, baseUrl) { try { return new URL(href, baseUrl).toString(); } catch (_) { return null; } }

// ---------- 탐색(Discovery) ----------
const BODY_PRINCIPAL = '<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/></d:prop></d:propfind>';
const BODY_HOME = '<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><c:calendar-home-set/></d:prop></d:propfind>';
const BODY_CALS = '<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:cs="http://calendarserver.org/ns/" xmlns:ic="http://apple.com/ns/ical/"><d:prop><d:displayname/><d:resourcetype/><cs:getctag/><c:supported-calendar-component-set/><ic:calendar-color/></d:prop></d:propfind>';

async function discover(username, password, serverUrl) {
  const server = serverUrl || DEFAULT_SERVER;
  // 1) current-user-principal
  const r1 = await davRequest('PROPFIND', server, { username, password, headers: { Depth: '0' }, body: BODY_PRINCIPAL });
  if (r1.status === 401) throw new Error('401 인증 실패 — 앱 암호가 올바르지 않거나 만료되었습니다.');
  if (r1.status >= 400) throw new Error('탐색 실패(principal): HTTP ' + r1.status);
  const principalHref = hrefInside(r1.text, 'current-user-principal');
  if (!principalHref) throw new Error('principal을 찾지 못했습니다.');
  const principalUrl = absUrl(principalHref, r1.url);
  // 2) calendar-home-set
  const r2 = await davRequest('PROPFIND', principalUrl, { username, password, headers: { Depth: '0' }, body: BODY_HOME });
  if (r2.status >= 400) throw new Error('탐색 실패(home): HTTP ' + r2.status);
  const homeHref = hrefInside(r2.text, 'calendar-home-set');
  if (!homeHref) throw new Error('calendar-home-set을 찾지 못했습니다.');
  const homeUrl = absUrl(homeHref, r2.url);
  // 3) 캘린더 목록 — 실제 VEVENT 캘린더만(notification/inbox/outbox 등 특수 컬렉션·VTODO 전용 제외)
  const r3 = await davRequest('PROPFIND', homeUrl, { username, password, headers: { Depth: '1' }, body: BODY_CALS });
  if (r3.status >= 400) throw new Error('탐색 실패(calendars): HTTP ' + r3.status);
  const calendars = [];
  for (const block of responses(r3.text)) {
    const href = hrefOf(block);
    const rtype = pick(block, 'resourcetype') || '';
    if (!href) continue;
    if (/\/(notification|inbox|outbox|dropbox)s?\/?$/i.test(href)) continue;   // 특수 컬렉션 제외
    if (!/<(?:[\w-]+:)?calendar[\s/>]/i.test(rtype)) continue;                  // resourcetype에 <calendar/> 있는 실제 캘린더만
    const comps = pick(block, 'supported-calendar-component-set') || '';
    if (comps && !/VEVENT/i.test(comps)) continue;                             // VEVENT 지원만(VTODO 전용 제외)
    const url = absUrl(href, homeUrl);
    const name = xmlUnescape(stripCdata((pick(block, 'displayname') || '').trim())) || '캘린더';
    const ctag = (pick(block, 'getctag') || '').trim();
    let color = stripCdata((pick(block, 'calendar-color') || '').trim());
    if (/^[0-9a-f]{6}$/i.test(color)) color = '#' + color;                                 // 네이버: # 없이 6자리로 오는 경우
    if (/^#?[0-9a-f]{8}$/i.test(color)) color = '#' + color.replace('#', '').slice(0, 6); // #RRGGBBAA → #RRGGBB
    if (!/^#[0-9a-f]{6}$/i.test(color)) color = PALETTE[calendars.length % PALETTE.length];
    calendars.push({ url, name, color, ctag });
  }
  return { principalUrl, homeUrl, calendars };
}

// ---------- 계정 CRUD ----------
async function addAccount({ email, appPassword, serverUrl, provider } = {}) {
  const username = String(email || '').trim();
  const password = String(appPassword || '').replace(/\s+/g, ''); // xxxx-xxxx-xxxx-xxxx 공백 제거
  const prov = provider || 'apple';
  if (!username || !password) throw new Error(prov === 'works' ? '웍스 이메일과 앱 비밀번호를 입력하세요.' : prov === 'naver' ? '네이버 아이디와 앱 비밀번호를 입력하세요.' : 'Apple ID 이메일과 앱 암호를 입력하세요.');
  const server = String(serverUrl || DEFAULT_SERVER).trim() || DEFAULT_SERVER;
  const info = await discover(username, password, server);
  if (!info.calendars.length) throw new Error('표시할 캘린더를 찾지 못했습니다.');
  const accounts = rawAccounts();
  if (accounts.some((a) => a.email.toLowerCase() === username.toLowerCase() && (a.provider || 'apple') === prov)) {
    throw new Error('이미 연결된 계정입니다: ' + username);
  }
  const acc = {
    id: genId(), email: username, name: username, provider: prov, serverBase: server,
    principalUrl: info.principalUrl, homeUrl: info.homeUrl, calendars: info.calendars,
    ...encryptPw(password),
  };
  accounts.push(acc);
  saveAccounts(accounts);
  return { account: publicAccount(acc), encrypted: !!acc.enc };
}

function removeAccount(id) {
  saveAccounts(rawAccounts().filter((a) => a.id !== id));
  return { ok: true };
}

// 계정 별명, 또는 특정 캘린더의 name/color 패치
function updateAccount(id, patch = {}) {
  const accounts = rawAccounts();
  const a = accounts.find((x) => x.id === id);
  if (!a) return { ok: false };
  if (typeof patch.name === 'string') a.name = patch.name;
  if (patch.calUrl && (typeof patch.calName === 'string' || typeof patch.calColor === 'string')) {
    const c = (a.calendars || []).find((x) => x.url === patch.calUrl);
    if (c) {
      if (typeof patch.calName === 'string') c.name = patch.calName;
      if (typeof patch.calColor === 'string') c.color = patch.calColor;
    }
  }
  saveAccounts(accounts);
  return { ok: true, account: publicAccount(a) };
}

// ---------- 이벤트 조회 ----------
// iCloud의 calendar-query time-range(서버 기간필터)가 빈 결과를 반환하는 특성이 있어,
// time-range 없이 전체 VEVENT를 받아 클라이언트(ical.js expandICal)에서 기간 필터·반복 전개한다.
// 대형 캘린더(수천 건) 대비: getctag(변경감지)로 미변경 시 재다운로드를 생략한다.
const BODY_CTAG = '<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:" xmlns:cs="http://calendarserver.org/ns/"><d:prop><cs:getctag/></d:prop></d:propfind>';
const BODY_ALL_VEVENTS = '<?xml version="1.0" encoding="utf-8"?><c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop><c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"/></c:comp-filter></c:filter></c:calendar-query>';
// 네이버는 calendar-query가 href+etag만 주고 calendar-data(본문)를 인라인으로 안 준다(iCloud는 줌).
// → 본문 없는 href는 calendar-multiget으로 일괄 재요청. 요청 크기 제한 대비 배치 분할.
const MULTIGET_BATCH = 80;
function buildMultiget(hrefs) {
  return '<?xml version="1.0" encoding="utf-8"?><c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop>' +
    hrefs.map((h) => '<d:href>' + String(h).replace(/&/g, '&amp;') + '</d:href>').join('') + '</c:calendar-multiget>';
}

// calUrl → { ctag, items:[{href,etag,ical,comp}] } — 파싱된 ICAL.Component 메모리 캐시(세션 내 재사용)
const _rawCache = {};
// 디스크 캐시: 재시작 후에도 ctag 미변경이면 네트워크 없이 로컬에서 즉시 로드(대형 캘린더 속도 개선)
function diskCacheFile(calUrl) {
  try { const { app } = require('electron'); const d = path.join(app.getPath('userData'), 'caldav-cache'); fs.mkdirSync(d, { recursive: true }); return path.join(d, crypto.createHash('md5').update(calUrl).digest('hex') + '.json'); }
  catch (_) { return ''; }
}
// iCloud는 calendar-data를 <![CDATA[...]]> 로 감싸 준다(내용은 리터럴, 엔티티 없음).
// ical.js는 엄격 파서라 CDATA 래퍼가 있으면 파싱 실패 → 반드시 벗겨야 한다.
function extractCalData(raw) {
  const m = String(raw).match(/^\s*<!\[CDATA\[([\s\S]*?)\]\]>\s*$/);
  return m ? m[1] : xmlUnescape(raw);   // CDATA면 내용 그대로, 아니면 XML 엔티티 언이스케이프
}
// 원본 iCal 텍스트 → { href, etag, ical, comp(ICAL.Component) }. 개별 파싱 실패는 건너뜀.
function parseTexts(texts) {
  const items = [];
  for (const t of (texts || [])) {
    try {
      let ical = t.ical || '';
      const m = ical.match(/^\s*<!\[CDATA\[([\s\S]*?)\]\]>\s*$/); if (m) ical = m[1];   // 구 디스크캐시(CDATA 포함) 방어
      items.push({ href: t.href, etag: t.etag, ical, comp: new ICAL.Component(ICAL.parse(ical)) });
    } catch (_) {}
  }
  return items;
}

async function fetchCalendarRaw(a, cal, password) {
  let ctag = '';
  try { const pf = await davRequest('PROPFIND', cal.url, { username: a.email, password, headers: { Depth: '0' }, body: BODY_CTAG }); ctag = (pick(pf.text, 'getctag') || '').trim(); } catch (_) {}
  const c = _rawCache[cal.url];
  if (c && c.ctag && ctag && c.ctag === ctag) return c.items;   // 메모리 캐시(세션 내) — 변경 없음
  const df = diskCacheFile(cal.url);
  // 이전 캐시 확보: ctag 일치하면 그대로 반환, 불일치면 etag 차등 조회의 기준(prior)으로 사용.
  let prior = (c && c.items) || null;
  if (!prior && df) {
    try {
      const disk = JSON.parse(fs.readFileSync(df, 'utf8'));
      if (disk && Array.isArray(disk.texts)) {
        const items = parseTexts(disk.texts);
        if (disk.ctag && ctag && disk.ctag === ctag) { _rawCache[cal.url] = { ctag, items }; return items; } // 디스크 캐시 히트
        prior = items;
      }
    } catch (_) {}
  }
  const priorMap = {};
  for (const it of (prior || [])) { if (it && it.href) priorMap[it.href] = it; }

  const r = await davRequest('REPORT', cal.url, { username: a.email, password, headers: { Depth: '1' }, body: BODY_ALL_VEVENTS });
  if (r.status === 401) throw new Error('401 인증 실패(앱 암호 만료?)');
  if (r.status >= 400) throw new Error('HTTP ' + r.status);
  // etag 차등: 이전과 etag 동일한 일정은 재사용, 신규/변경만 새로 파싱(iCloud=인라인 본문)·multiget(네이버).
  const reusedItems = [], reusedTexts = [], newTexts = [], needData = [], pendingMeta = {};
  let blockCount = 0;
  for (const block of responses(r.text)) {
    const href = hrefOf(block); if (!href) continue;
    blockCount += 1;
    const etag = (pick(block, 'getetag') || '').replace(/"/g, '').trim();
    const p = priorMap[href];
    if (p && etag && p.etag === etag) { reusedItems.push(p); reusedTexts.push({ href: p.href, etag: p.etag, ical: p.ical }); continue; }
    const raw = pick(block, 'calendar-data');
    if (raw) newTexts.push({ href, etag, ical: extractCalData(raw) });   // 본문 인라인(iCloud)
    else { needData.push(href); pendingMeta[href] = etag; }              // 본문 없음(네이버) → multiget
  }
  // 일정이 있던 캘린더가 갑자기 0건 응답이면 서버 일시 오류로 간주하고 실패 처리.
  //   (응답에 없는 항목="삭제됨" 해석이라, 빈 응답을 믿으면 캘린더 전체가 조용히 지워지고 캐시까지 오염됨)
  if (!blockCount && (prior || []).length) throw new Error('빈 응답(기존 ' + prior.length + '건) — 일시 오류로 간주');
  // 신규/변경분만 calendar-multiget으로 본문 조회
  for (let i = 0; i < needData.length; i += MULTIGET_BATCH) {
    try {
      const mg = await davRequest('REPORT', cal.url, { username: a.email, password, headers: { Depth: '1' }, body: buildMultiget(needData.slice(i, i + MULTIGET_BATCH)) });
      if (mg.status >= 400) continue;
      for (const block of responses(mg.text)) {
        const raw = pick(block, 'calendar-data'); if (!raw) continue;
        const href = hrefOf(block);
        const etag = (pick(block, 'getetag') || '').replace(/"/g, '').trim() || (pendingMeta[href] || '');
        newTexts.push({ href, etag, ical: extractCalData(raw) });
      }
    } catch (_) {}
  }
  // multiget이 본문을 못 준 항목(부분 실패): 서버에 존재하는 일정이므로 삭제로 오인하면 안 됨.
  //   이전 본문이 있으면 재사용, 없으면 이번 결과를 불완전으로 표시(ctag 미저장→다음 라운드 재조회).
  const gotHrefs = new Set(newTexts.map((t) => t.href));
  const missing = needData.filter((h) => !gotHrefs.has(h));
  let incomplete = false;
  for (const h of missing) {
    const p = priorMap[h];
    if (p) { reusedItems.push(p); reusedTexts.push({ href: p.href, etag: p.etag, ical: p.ical }); }
    else incomplete = true;
  }
  const items = reusedItems.concat(parseTexts(newTexts));   // 삭제된 일정은 응답에 없어 자연 제외
  const texts = reusedTexts.concat(newTexts);
  _rawCache[cal.url] = { ctag: incomplete ? '' : ctag, items };
  if (df && ctag && !incomplete) { try { fs.writeFile(df, JSON.stringify({ ctag, texts }), () => {}); } catch (_) {} }
  return items;
}

// ---------- ical.js로 VEVENT 전개(창 범위 내 occurrence) ----------
function _pad2(n) { return String(n).padStart(2, '0'); }
function _ymd(d) { return d.getFullYear() + '-' + _pad2(d.getMonth() + 1) + '-' + _pad2(d.getDate()); }
// 바쁨/한가함: iCalendar TRANSP(TRANSPARENT=한가함/OPAQUE=바쁨). 없으면 바쁨(기본). MS 확장(X-MICROSOFT-CDO-BUSYSTATUS=FREE)도 인정.
function _isFree(item) {
  try {
    const c = item && item.component; if (!c) return false;
    if (String(c.getFirstPropertyValue('transp') || '').toUpperCase() === 'TRANSPARENT') return true;
    return String(c.getFirstPropertyValue('x-microsoft-cdo-busystatus') || '').toUpperCase() === 'FREE';
  } catch (_) { return false; }
}
// VALARM 트리거 → '시작 몇 분 전'(분). 상대(-PT48H)와 절대(DATE-TIME) 둘 다 지원. VALARM 없으면 null(=알림 없음).
// 절대 트리거는 이 발생(occurrence) 시작(startJs) 대비 분으로 환산 — 계정 무관(구글/MS/애플/네이버 웹캘 공통).
function _alarmMinutes(item, startJs) {
  try {
    const comp = item && item.component; if (!comp) return null;
    const alarms = comp.getAllSubcomponents('valarm'); if (!alarms || !alarms.length) return null;
    for (const al of alarms) {
      const trig = al.getFirstProperty('trigger'); if (!trig) continue;
      const v = trig.getFirstValue();
      if (v instanceof ICAL.Duration) return Math.max(0, Math.round(-v.toSeconds() / 60)); // 음수 duration=이전
      if (v instanceof ICAL.Time && startJs) {                                              // 절대시각 트리거
        const min = Math.round((startJs.getTime() - v.toJSDate().getTime()) / 60000);
        if (min >= 0) return min;
      }
    }
    return null;
  } catch (_) { return null; }
}
// ATTENDEE 라인 → 참석자 배열({email,name,responseStatus,optional}). PARTSTAT→앱 상태로 매핑.
const _PARTSTAT = { ACCEPTED: 'accepted', DECLINED: 'declined', TENTATIVE: 'tentative', 'NEEDS-ACTION': 'needsAction' };
function _attendees(item) {
  try {
    const c = item && item.component; if (!c) return [];
    return c.getAllProperties('attendee').map((p) => {
      const email = String(p.getFirstValue() || '').replace(/^mailto:/i, '').trim();
      const cn = p.getParameter('cn'); const ps = p.getParameter('partstat'); const role = p.getParameter('role');
      return { email, name: cn ? String(cn) : '', responseStatus: _PARTSTAT[String(ps || '').toUpperCase()] || 'needsAction', optional: /OPT-PARTICIPANT/i.test(String(role || '')), self: false };
    }).filter((a) => a.email || a.name);
  } catch (_) { return []; }
}
function _organizer(item) {
  try {
    const c = item && item.component; if (!c) return null;
    const p = c.getFirstProperty('organizer'); if (!p) return null;
    const email = String(p.getFirstValue() || '').replace(/^mailto:/i, '').trim();
    const cn = p.getParameter('cn');
    if (!email && !cn) return null;
    return { email, name: cn ? String(cn) : '' };
  } catch (_) { return null; }
}
function _normOcc(uid, item, allDay, startJs, endJs, recurring, recurrenceId, isOverride) {
  return {
    id: (uid || 'dav') + '_' + startJs.getTime(),
    uid: uid || '',
    title: (item && item.summary) || '(제목 없음)',
    location: (item && item.location) || '',
    description: (item && item.description) || '',
    allDay: !!allDay,
    start: allDay ? _ymd(startJs) : startJs.toISOString(),
    end: allDay ? _ymd(endJs) : endJs.toISOString(),
    free: _isFree(item),
    reminder: _alarmMinutes(item, startJs),   // 분(number, 상대·절대 트리거) 또는 null(알림 없음)
    attendees: _attendees(item), organizer: _organizer(item),   // 참석자/주최자(네이버·애플·웍스 웹캘에서 수신)
    recurring: !!recurring, recurrenceId: recurrenceId || null, isOverride: !!isOverride,
  };
}
// comp(VCALENDAR) → 창 범위 내 정규화 이벤트 배열. 반복(RRULE/EXDATE/RECURRENCE-ID) 정확 처리.
function expandICal(comp, winStart, winEnd) {
  let vevents;
  try { vevents = comp.getAllSubcomponents('vevent'); } catch (_) { return []; }
  if (!vevents || !vevents.length) return [];
  const master = vevents.find((v) => !v.hasProperty('recurrence-id')) || vevents[0];
  let event;
  try { event = new ICAL.Event(master); } catch (_) { return []; }
  vevents.filter((v) => v.hasProperty('recurrence-id')).forEach((v) => { try { event.relateException(new ICAL.Event(v)); } catch (_) {} });
  let recurring = false; try { recurring = event.isRecurring(); } catch (_) {}
  const out = [];
  if (!recurring) {
    let s, e, allDay;
    try { s = event.startDate.toJSDate(); e = event.endDate.toJSDate(); allDay = !!event.startDate.isDate; } catch (_) { return []; }
    if (e < winStart || s > winEnd) return [];
    out.push(_normOcc(event.uid, event, allDay, s, e, false, null, false));
    return out;
  }
  let it; try { it = event.iterator(); } catch (_) { return []; }
  let next, guard = 0;
  while (guard++ < 3000) {
    try { next = it.next(); } catch (_) { break; }
    if (!next) break;
    let startJs; try { startJs = next.toJSDate(); } catch (_) { continue; }
    if (startJs > winEnd) break;
    let det; try { det = event.getOccurrenceDetails(next); } catch (_) { continue; }
    let s, e, allDay; try { s = det.startDate.toJSDate(); e = det.endDate.toJSDate(); allDay = !!det.startDate.isDate; } catch (_) { continue; }
    if (e < winStart) continue;
    const isOv = det.item && det.item !== event;
    let recId = null; try { recId = (det.recurrenceId || next).toString(); } catch (_) {}
    out.push(_normOcc(event.uid, det.item || event, allDay, s, e, true, recId, isOv));
  }
  return out;
}

async function eventsForRange({ timeMin, timeMax } = {}) {
  const winStart = timeMin ? new Date(timeMin) : new Date(Date.now() - 120 * 864e5);
  const winEnd = timeMax ? new Date(timeMax) : new Date(Date.now() + 120 * 864e5);
  const results = [];
  for (const a of rawAccounts()) {
    const password = decryptPw(a);
    // 계정 내 캘린더들은 병렬로 조회(순차 대기 제거).
    const perCal = await Promise.all((a.calendars || []).map(async (cal) => {
      try {
        const cached = await fetchCalendarRaw(a, cal, password);
        const events = [];
        for (const it of cached) {
          for (const o of expandICal(it.comp, winStart, winEnd)) {
            events.push({ ...o, accountId: a.id, calUrl: cal.url, calName: cal.name, color: cal.color, href: it.href, etag: it.etag });
          }
        }
        return { accountId: a.id, calUrl: cal.url, calName: cal.name, ok: true, count: events.length, events };
      } catch (e) {
        console.error('[caldav] 조회 오류', cal.name, String((e && e.message) || e));
        return { accountId: a.id, calUrl: cal.url, calName: cal.name, ok: false, error: String((e && e.message) || e), events: [] };
      }
    }));
    results.push(...perCal);
  }
  return results;
}

// ---------- 쓰기 (Phase 2) ----------
function joinUrl(base, name) { return base.replace(/\/?$/, '/') + name; }
// DTSTAMP/LAST-MODIFIED는 UTC(Z) 필수. icalNowUTC()는 floating(Z 없음)이라 네이버가 400으로 거부 → UTC로 생성.
function icalNowUTC() { return ICAL.Time.fromJSDate(new Date(), true); }
function icalDateVal(ymdStr) { const t = ICAL.Time.fromDateString(ymdStr); t.isDate = true; return t; }
function nextDayYmd(ymdStr) { const [y, m, d] = ymdStr.split('-').map(Number); const dt = new Date(y, m - 1, d); dt.setDate(dt.getDate() + 1); return _ymd(dt); }
// spec: { title, allDay, startISO?, endISO?, startDate?, endDate?, location, description }
const _PARTSTAT_OUT = { accepted: 'ACCEPTED', declined: 'DECLINED', tentative: 'TENTATIVE', needsaction: 'NEEDS-ACTION' };
function applyEventFields(ve, spec, organizerEmail) {
  ve.updatePropertyWithValue('summary', spec.title || '(제목 없음)');
  ve.removeProperty('dtstart'); ve.removeProperty('dtend');
  if (spec.allDay) {
    ve.addPropertyWithValue('dtstart', icalDateVal(spec.startDate));
    ve.addPropertyWithValue('dtend', icalDateVal(nextDayYmd(spec.endDate || spec.startDate)));   // DTEND 배타적(+1일)
  } else {
    ve.addPropertyWithValue('dtstart', ICAL.Time.fromJSDate(new Date(spec.startISO), true));       // UTC
    ve.addPropertyWithValue('dtend', ICAL.Time.fromJSDate(new Date(spec.endISO), true));
  }
  ve.removeProperty('location'); if (spec.location) ve.updatePropertyWithValue('location', spec.location);
  ve.removeProperty('description'); if (spec.description) ve.updatePropertyWithValue('description', spec.description);
  // 참석자(ATTENDEE). spec.attendees가 배열일 때만 손댐(undefined면 원본 보존). 폼/이동 payload는 항상 전량을 담아옴.
  if (Array.isArray(spec.attendees)) {
    ve.removeAllProperties('attendee');
    for (const at of spec.attendees) {
      const email = String((at && at.email) || '').trim(); if (!email) continue;
      const p = new ICAL.Property('attendee'); p.setValue('mailto:' + email);
      if (at.name) p.setParameter('cn', String(at.name));
      p.setParameter('role', at.optional ? 'OPT-PARTICIPANT' : 'REQ-PARTICIPANT');
      p.setParameter('partstat', _PARTSTAT_OUT[String(at.responseStatus || '').toLowerCase()] || 'NEEDS-ACTION');
      p.setParameter('rsvp', 'TRUE'); p.setParameter('cutype', 'INDIVIDUAL');
      ve.addProperty(p);
    }
    // 참석자가 있으면 ORGANIZER 필요. 원본에 이미 있으면 보존, 없으면 계정 주소로 설정(iMIP 요건).
    if (spec.attendees.length && !ve.hasProperty('organizer') && organizerEmail) {
      const org = new ICAL.Property('organizer'); org.setValue('mailto:' + organizerEmail); ve.addProperty(org);
    }
  }
  // 알림(VALARM). reminderMin: number(분 전)=기록 / null=제거 / undefined=원본 보존. 앱 알림 → 네이버·웍스 자체 푸시.
  if (spec.reminderMin !== undefined) {
    ve.removeAllSubcomponents('valarm');
    if (spec.reminderMin !== null && spec.reminderMin >= 0) {
      const al = new ICAL.Component('valarm');
      al.updatePropertyWithValue('action', 'DISPLAY');
      al.updatePropertyWithValue('description', spec.title || '알림');
      al.updatePropertyWithValue('trigger', ICAL.Duration.fromSeconds(-(spec.reminderMin * 60))); // 음수=시작 이전
      ve.addSubcomponent(al);
    }
  }
}
function invalidateCache(calUrl) { if (calUrl && _rawCache[calUrl]) delete _rawCache[calUrl]; }
// 수정 시 원본 iCal 확보(캐시 우선, 없으면 GET) — 미지 속성 보존용
async function getOrigIcal(a, password, calUrl, href) {
  const c = _rawCache[calUrl];
  if (c && c.items) { const it = c.items.find((x) => x.href === href); if (it && it.ical) return it.ical; }
  const r = await davRequest('GET', new URL(href, calUrl).toString(), { username: a.email, password });
  if (r.status >= 400) throw new Error('원본 조회 실패 HTTP ' + r.status);
  return r.text;
}

// 생성/수정. opts.mode='create'|'update'. update는 href/etag/calUrl 필요.
async function putEvent(accountId, calUrl, spec, opts = {}) {
  const a = rawAccounts().find((x) => x.id === accountId);
  if (!a) throw new Error('계정을 찾을 수 없습니다.');
  const password = decryptPw(a);
  const orgEmail = (a.provider === 'naver' && !/@/.test(a.email)) ? a.email + '@naver.com' : a.email; // ORGANIZER용 정식 주소
  let comp, resourceUrl, ifHeader, uid;
  if (opts.mode === 'update' && opts.href) {
    const orig = await getOrigIcal(a, password, calUrl, opts.href);
    comp = new ICAL.Component(ICAL.parse(orig));
    const vevents = comp.getAllSubcomponents('vevent');
    const ve = vevents.find((v) => !v.hasProperty('recurrence-id')) || vevents[0];
    if (ve.hasProperty('rrule') || vevents.length > 1) throw new Error('반복 일정 수정은 아직 지원하지 않습니다(M3).');
    applyEventFields(ve, spec, orgEmail);
    ve.updatePropertyWithValue('sequence', Number(ve.getFirstPropertyValue('sequence') || 0) + 1);
    ve.updatePropertyWithValue('last-modified', icalNowUTC());
    uid = ve.getFirstPropertyValue('uid');
    resourceUrl = new URL(opts.href, calUrl).toString();
    ifHeader = opts.etag ? { 'If-Match': opts.etag } : {};
  } else {
    uid = 'planb-' + Math.random().toString(36).slice(2, 10) + Date.now().toString(36) + '@planb';
    comp = new ICAL.Component('vcalendar');
    comp.updatePropertyWithValue('prodid', '-//PlanB Calendar//KO'); comp.updatePropertyWithValue('version', '2.0');
    const ve = new ICAL.Component('vevent');
    ve.updatePropertyWithValue('uid', uid);
    ve.updatePropertyWithValue('dtstamp', icalNowUTC());
    ve.updatePropertyWithValue('sequence', 0);
    applyEventFields(ve, spec, orgEmail);
    comp.addSubcomponent(ve);
    resourceUrl = joinUrl(calUrl, encodeURIComponent(uid) + '.ics');
    ifHeader = { 'If-None-Match': '*' };
  }
  const body = comp.toString();
  const r = await davRequest('PUT', resourceUrl, { username: a.email, password, headers: { 'Content-Type': 'text/calendar; charset=utf-8', ...ifHeader }, body });
  if (r.status === 412) throw new Error('충돌 — 다른 기기에서 변경되었습니다. 새로고침 후 다시 시도하세요.');
  if (r.status === 401) throw new Error('401 인증 실패(앱 암호 만료?)');
  if (r.status >= 400) throw new Error('HTTP ' + r.status);
  invalidateCache(calUrl);
  return { ok: true, href: resourceUrl, etag: (r.headers.etag || '').replace(/"/g, ''), uid };
}

async function deleteEvent(accountId, calUrl, href, etag) {
  const a = rawAccounts().find((x) => x.id === accountId);
  if (!a) throw new Error('계정을 찾을 수 없습니다.');
  const password = decryptPw(a);
  const url = new URL(href, calUrl).toString();
  const r = await davRequest('DELETE', url, { username: a.email, password, headers: etag ? { 'If-Match': etag } : {} });
  if (r.status === 412) throw new Error('충돌 — 다른 기기에서 변경되었습니다.');
  if (r.status >= 400 && r.status !== 404) throw new Error('HTTP ' + r.status);
  invalidateCache(calUrl);
  return { ok: true };
}

// 캘린더 색 양방향(PROPPATCH) — 아이폰/웹 반영
async function setCalendarColor(accountId, calUrl, hex) {
  const accounts = rawAccounts();
  const a = accounts.find((x) => x.id === accountId);
  if (!a) throw new Error('계정을 찾을 수 없습니다.');
  const password = decryptPw(a);
  const hex6 = '#' + String(hex).replace('#', '').slice(0, 6);
  const color = hex6.toUpperCase() + 'FF';
  const body = '<?xml version="1.0" encoding="utf-8"?><d:propertyupdate xmlns:d="DAV:" xmlns:ic="http://apple.com/ns/ical/"><d:set><d:prop><ic:calendar-color>' + color + '</ic:calendar-color></d:prop></d:set></d:propertyupdate>';
  const r = await davRequest('PROPPATCH', calUrl, { username: a.email, password, body });
  if (r.status >= 400) throw new Error('HTTP ' + r.status);
  const cal = (a.calendars || []).find((c) => c.url === calUrl); if (cal) { cal.color = hex6; saveAccounts(accounts); }
  return { ok: true, color: hex6 };
}

// 저장된 계정들의 캘린더 목록을 재탐색해 갱신(추가/삭제/URL 변경 반영). 색/이름 오버라이드는 유지.
async function rediscoverAll() {
  const accounts = rawAccounts();
  for (const a of accounts) {
    try {
      const pw = decryptPw(a);
      const info = await discover(a.email, pw, a.serverBase || DEFAULT_SERVER);
      const prev = {}; for (const c of a.calendars || []) prev[c.url] = c;
      // 이름은 fresh(웹) 반영 — 로컬 rename UI 없음 → 웹 캘린더명 변경 동기화. 색은 로컬 보존(우리 앱에서 편집·네이버 PROPPATCH 미보장).
      a.calendars = info.calendars.map((c) => prev[c.url] ? { ...c, color: prev[c.url].color } : c);
      a.principalUrl = info.principalUrl; a.homeUrl = info.homeUrl;
    } catch (e) { console.error('[caldav] rediscover 실패', a.email, String((e && e.message) || e)); }
  }
  saveAccounts(accounts);
  return listAccounts();
}

// 참석 응답(RSVP) — 내 ATTENDEE PARTSTAT 변경 후 PUT. 스케줄링 서버(네이버·웍스·iCloud)는 주최자에게 REPLY 자동 발송.
const _PARTSTAT_RSVP = { accepted: 'ACCEPTED', tentative: 'TENTATIVE', declined: 'DECLINED' };
async function respondEvent(accountId, calUrl, href, etag, status) {
  const a = rawAccounts().find((x) => x.id === accountId);
  if (!a) throw new Error('계정을 찾을 수 없습니다.');
  const partstat = _PARTSTAT_RSVP[status];
  if (!partstat) throw new Error('알 수 없는 응답: ' + status);
  const password = decryptPw(a);
  const selfAddr = ((a.provider === 'naver' && !/@/.test(a.email)) ? a.email + '@naver.com' : a.email).toLowerCase();
  const orig = await getOrigIcal(a, password, calUrl, href);
  const comp = new ICAL.Component(ICAL.parse(orig));
  const vevents = comp.getAllSubcomponents('vevent');
  const ve = vevents.find((v) => !v.hasProperty('recurrence-id')) || vevents[0];
  if (ve.hasProperty('rrule') || vevents.length > 1) throw new Error('반복 일정 참석 응답은 아직 지원하지 않습니다.');
  let mine = null;
  for (const p of ve.getAllProperties('attendee')) {
    const email = String(p.getFirstValue() || '').replace(/^mailto:/i, '').trim().toLowerCase();
    if (email === selfAddr) { mine = p; break; }
  }
  if (!mine) throw new Error('참석자 목록에서 내 계정을 찾을 수 없습니다.');
  mine.setParameter('partstat', partstat);
  try { mine.removeParameter('rsvp'); } catch (_) {}   // 응답 완료 → RSVP 요청 해제
  ve.updatePropertyWithValue('last-modified', icalNowUTC());   // SEQUENCE는 건드리지 않음(주최자 소유)
  const resourceUrl = new URL(href, calUrl).toString();
  const r = await davRequest('PUT', resourceUrl, { username: a.email, password, headers: { 'Content-Type': 'text/calendar; charset=utf-8', ...(etag ? { 'If-Match': etag } : {}) }, body: comp.toString() });
  if (r.status === 412) throw new Error('충돌 — 새로고침 후 다시 시도하세요.');
  if (r.status === 401) throw new Error('401 인증 실패(앱 암호 만료?)');
  if (r.status >= 400) throw new Error('HTTP ' + r.status);
  invalidateCache(calUrl);
  return { ok: true, status, etag: (r.headers.etag || '').replace(/"/g, '') };
}

module.exports = { listAccounts, addAccount, removeAccount, updateAccount, eventsForRange, encAvailable, rediscoverAll, putEvent, deleteEvent, respondEvent, setCalendarColor };
