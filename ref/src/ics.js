// ICS(iCalendar) 구독 — 읽기 전용.
// 외부 캘린더(네이버 캘린더 ICS 공유 URL, 한국 공휴일 ICS 등)를 구독해 일정을 가져온다.
// 네이버 캘린더 공식 API는 일정 "생성"만 지원하고 조회 API가 없어, ICS 구독으로 읽기 전용 표시.
const https = require('https');
const http = require('http');
const Store = require('electron-store');

const store = new Store({ name: 'ics-subscriptions' });
const KEY = 'subs';
const PALETTE = ['#E0686B', '#E0AE5A', '#5AB98B', '#4FB0C0', '#8A78E0', '#E87FA0', '#5B9BE5', '#94701F'];

// ---------- 구독 목록 영속화 ----------
function listSubs() {
  return store.get(KEY) || [];
}
function saveSubs(s) {
  store.set(KEY, s);
}
function genId() {
  return 'ics_' + Math.random().toString(36).slice(2, 10);
}

function addSub({ url, name } = {}) {
  let u = String(url || '').trim();
  if (/^webcal:\/\//i.test(u)) u = u.replace(/^webcal:\/\//i, 'https://');
  if (!/^https?:\/\//i.test(u)) throw new Error('유효한 URL이 아닙니다 (http/https/webcal로 시작해야 합니다).');
  const subs = listSubs();
  const sub = {
    id: genId(),
    url: u,
    name: String(name || '').trim() || 'ICS 구독',
    color: PALETTE[subs.length % PALETTE.length],
  };
  subs.push(sub);
  saveSubs(subs);
  return sub;
}

function removeSub(id) {
  saveSubs(listSubs().filter((s) => s.id !== id));
  return { ok: true };
}

function updateSub(id, patch = {}) {
  const subs = listSubs();
  const s = subs.find((x) => x.id === id);
  if (!s) return { ok: false };
  if (typeof patch.name === 'string') s.name = patch.name;
  if (typeof patch.color === 'string') s.color = patch.color;
  saveSubs(subs);
  return { ok: true, sub: s };
}

// ---------- URL → 텍스트 (리다이렉트 추적, 타임아웃) ----------
function fetchText(url, redirects = 0) {
  return new Promise((resolve, reject) => {
    if (redirects > 5) return reject(new Error('리다이렉트가 너무 많습니다'));
    let parsed;
    try { parsed = new URL(url); } catch (_) { return reject(new Error('잘못된 URL')); }
    const lib = parsed.protocol === 'https:' ? https : http;
    const req = lib.get(
      parsed,
      { headers: { 'User-Agent': 'PlanCalendar/1.0', Accept: 'text/calendar, text/plain, */*' } },
      (res) => {
        if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
          res.resume();
          const next = new URL(res.headers.location, url).toString();
          return resolve(fetchText(next, redirects + 1));
        }
        if (res.statusCode !== 200) {
          res.resume();
          return reject(new Error('HTTP ' + res.statusCode));
        }
        let data = '';
        res.setEncoding('utf8');
        res.on('data', (c) => (data += c));
        res.on('end', () => resolve(data));
      }
    );
    req.on('error', reject);
    req.setTimeout(15000, () => req.destroy(new Error('요청 시간 초과')));
  });
}

// ---------- iCalendar 파싱 ----------
function unfold(text) {
  // RFC5545 라인 폴딩: 개행 다음 공백/탭은 이전 줄의 연속
  return String(text).replace(/\r\n/g, '\n').replace(/\r/g, '\n').replace(/\n[ \t]/g, '');
}
function unescapeText(s) {
  return String(s).replace(/\\n/gi, '\n').replace(/\\,/g, ',').replace(/\\;/g, ';').replace(/\\\\/g, '\\');
}

// 'YYYYMMDD' 또는 'YYYYMMDDTHHMMSS[Z]' → { date, allDay }
function parseDt(val, params = {}) {
  const v = String(val).trim();
  if (params.VALUE === 'DATE' || /^\d{8}$/.test(v)) {
    const y = +v.slice(0, 4), m = +v.slice(4, 6), d = +v.slice(6, 8);
    return { date: new Date(y, m - 1, d), allDay: true };
  }
  const mt = v.match(/^(\d{4})(\d{2})(\d{2})T(\d{2})(\d{2})(\d{2})(Z)?$/);
  if (mt) {
    const [, y, mo, d, h, mi, s, z] = mt;
    if (z) return { date: new Date(Date.UTC(+y, +mo - 1, +d, +h, +mi, +s)), allDay: false };
    // TZID는 정밀 변환하지 않고 로컬 시각으로 간주(대부분 Asia/Seoul 환경)
    return { date: new Date(+y, +mo - 1, +d, +h, +mi, +s), allDay: false };
  }
  const dt = new Date(v);
  return { date: isNaN(dt) ? null : dt, allDay: false };
}

function parseICS(text) {
  const lines = unfold(text).split('\n');
  const events = [];
  let cur = null;
  for (const raw of lines) {
    const line = raw.trim();
    if (line === 'BEGIN:VEVENT') { cur = {}; continue; }
    if (line === 'END:VEVENT') { if (cur) events.push(cur); cur = null; continue; }
    if (!cur) continue;
    const ci = line.indexOf(':');
    if (ci < 0) continue;
    const left = line.slice(0, ci);
    const val = line.slice(ci + 1);
    const semi = left.indexOf(';');
    let name = left;
    const params = {};
    if (semi >= 0) {
      name = left.slice(0, semi);
      left.slice(semi + 1).split(';').forEach((p) => {
        const e = p.indexOf('=');
        if (e >= 0) params[p.slice(0, e).toUpperCase()] = p.slice(e + 1);
      });
    }
    name = name.toUpperCase();
    if (name === 'DTSTART') cur._start = parseDt(val, params);
    else if (name === 'DTEND') cur._end = parseDt(val, params);
    else if (name === 'SUMMARY') cur.title = unescapeText(val);
    else if (name === 'LOCATION') cur.location = unescapeText(val);
    else if (name === 'DESCRIPTION') cur.description = unescapeText(val);
    else if (name === 'UID') cur.uid = val;
    else if (name === 'RRULE') cur._rrule = val;
  }
  return events;
}

// ---------- 정규화/전개 ----------
function pad(n) { return String(n).padStart(2, '0'); }
function ymd(d) { return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`; }

function normalizeOut(ev, s, e, allDay) {
  return {
    id: (ev.uid || 'ics') + '_' + s.getTime(),
    title: ev.title || '(제목 없음)',
    location: ev.location || '',
    description: ev.description || '',
    allDay: !!allDay,
    start: allDay ? ymd(s) : s.toISOString(),
    end: allDay ? ymd(e) : e.toISOString(),
  };
}

function durationMs(ev, allDay) {
  if (ev._end && ev._end.date) {
    const d = ev._end.date - ev._start.date;
    if (d > 0) return d;
  }
  return allDay ? 24 * 3600 * 1000 : 3600 * 1000;
}

const DAY = { SU: 0, MO: 1, TU: 2, WE: 3, TH: 4, FR: 5, SA: 6 };

function expandRRule(ev, durMs, allDay, winStart, winEnd) {
  const rule = {};
  String(ev._rrule).split(';').forEach((p) => {
    const e = p.indexOf('=');
    if (e >= 0) rule[p.slice(0, e).toUpperCase()] = p.slice(e + 1);
  });
  const freq = (rule.FREQ || '').toUpperCase();
  const interval = Math.max(1, parseInt(rule.INTERVAL || '1', 10) || 1);
  const count = rule.COUNT ? parseInt(rule.COUNT, 10) : null;
  const until = rule.UNTIL ? parseDt(rule.UNTIL).date : null;
  const byday = rule.BYDAY ? rule.BYDAY.split(',').map((x) => x.trim().toUpperCase()) : null;
  const start0 = ev._start.date;
  const out = [];
  let occ = 0;
  let guard = 0;
  const cursor = new Date(start0);
  const push = (d) => {
    out.push(normalizeOut(ev, new Date(d), new Date(d.getTime() + durMs), allDay));
  };
  while (guard++ < 2000) {
    if (until && cursor > until) break;
    if (count != null && occ >= count) break;
    if (cursor > winEnd) break;
    let dates = [new Date(cursor)];
    if (freq === 'WEEKLY' && byday) {
      const wsun = new Date(cursor);
      wsun.setDate(wsun.getDate() - wsun.getDay()); // 그 주 일요일
      dates = byday
        .map((bd) => {
          const wd = DAY[bd.replace(/^[+-]?\d+/, '')];
          if (wd == null) return null;
          const d = new Date(wsun);
          d.setDate(d.getDate() + wd);
          return d;
        })
        .filter(Boolean);
    }
    for (const d of dates) {
      if (count != null && occ >= count) break;
      if (d < start0) continue;
      if (until && d > until) continue;
      occ++;
      if (d >= winStart && d <= winEnd) push(d);
    }
    if (freq === 'DAILY') cursor.setDate(cursor.getDate() + interval);
    else if (freq === 'WEEKLY') cursor.setDate(cursor.getDate() + 7 * interval);
    else if (freq === 'MONTHLY') cursor.setMonth(cursor.getMonth() + interval);
    else if (freq === 'YEARLY') cursor.setFullYear(cursor.getFullYear() + interval);
    else break; // 미지원 FREQ → 첫 발생만
  }
  return out;
}

function expand(ev, winStart, winEnd) {
  if (!ev._start || !ev._start.date) return [];
  const allDay = ev._start.allDay;
  const durMs = durationMs(ev, allDay);
  if (ev._rrule) return expandRRule(ev, durMs, allDay, winStart, winEnd);
  const s = ev._start.date;
  const e = new Date(s.getTime() + durMs);
  if (e < winStart || s > winEnd) return [];
  return [normalizeOut(ev, s, e, allDay)];
}

// ---------- 범위별 전체 구독 조회 ----------
async function eventsForRange({ timeMin, timeMax } = {}) {
  const winStart = timeMin ? new Date(timeMin) : new Date(Date.now() - 120 * 864e5);
  const winEnd = timeMax ? new Date(timeMax) : new Date(Date.now() + 120 * 864e5);
  const subs = listSubs();
  const results = [];
  for (const sub of subs) {
    try {
      const text = await fetchText(sub.url);
      const parsed = parseICS(text);
      const events = [];
      for (const ev of parsed) {
        for (const o of expand(ev, winStart, winEnd)) {
          events.push({ ...o, subId: sub.id, calName: sub.name, color: sub.color });
        }
      }
      results.push({ subId: sub.id, ok: true, count: events.length, events });
    } catch (e) {
      results.push({ subId: sub.id, ok: false, error: String((e && e.message) || e), events: [] });
    }
  }
  return results;
}

// parseICS/expand 는 CalDAV(caldav.js)에서 iCalendar 본문 파싱을 재사용하기 위해 함께 export.
module.exports = { listSubs, addSub, removeSub, updateSub, eventsForRange, parseICS, expand };
