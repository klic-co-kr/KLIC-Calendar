// Purpose: 대한민국 공휴일 데이터 내재화 (메인 프로세스 전용)
// - 출처: hyunbinseo/holidays-kr (MIT) — 우주항공청 월력요항 기반, 대체공휴일·선거일 포함.
//   앱 내 출처 표기 필수(설정 화면): SOURCE 참조.
// - 번들 스냅샷(src/holidays-kr-snapshot.json, 2018~) + 주 1회 원격 갱신(basic.json, 프록시 경유)
//   + userData 캐시 → 오프라인·호스팅 중단에도 항상 동작. 임시공휴일 지정은 원격 갱신으로 반영.
const fs = require('fs');
const path = require('path');
const { isNetErr } = require('./net-error');

const REMOTE_URL = 'https://holidays.hyunbin.page/basic.json';
const REFRESH_MS = 7 * 24 * 3600 * 1000; // 주 1회(호스팅 트래픽 예의)
const SOURCE = {
  name: '대한민국의 공휴일 (holidays-kr)',
  repo: 'https://github.com/hyunbinseo/holidays-kr',
  page: 'https://holidays.hyunbin.page',
  license: 'MIT',
};

let _snapshot = null;
function snapshot() {
  if (_snapshot) return _snapshot;
  try { _snapshot = require('./holidays-kr-snapshot.json'); } catch (_) { _snapshot = {}; }
  return _snapshot;
}

function cacheFile() {
  try { const { app } = require('electron'); return path.join(app.getPath('userData'), 'holidays-kr.json'); }
  catch (_) { return ''; }
}
function readCache() {
  try { const j = JSON.parse(fs.readFileSync(cacheFile(), 'utf8')); return (j && j.data && typeof j.data === 'object') ? j : null; }
  catch (_) { return null; }
}

/** {연도:{'YYYY-MM-DD':[이름,...]}} 를 평탄화한 {'YYYY-MM-DD':[이름,...]} 로. */
function flatten(byYear) {
  const out = {};
  for (const y of Object.keys(byYear || {})) {
    const days = byYear[y];
    if (!days || typeof days !== 'object') continue;
    for (const d of Object.keys(days)) { if (Array.isArray(days[d])) out[d] = days[d]; }
  }
  return out;
}

/** 스냅샷 ⊕ 캐시(연도 단위로 캐시 우선) 병합본. */
function getAll() {
  const snap = snapshot();
  const cache = readCache();
  const merged = { ...snap, ...((cache && cache.data) || {}) };
  return { holidays: flatten(merged), source: SOURCE };
}

/** 원격 basic.json 모양 검증 — 연도 키 + 날짜별 이름 배열. 빈/이상 응답이 캐시를 덮지 않게. */
function _looksValid(j) {
  if (!j || typeof j !== 'object') return false;
  const years = Object.keys(j).filter((k) => /^\d{4}$/.test(k));
  if (years.length < 3) return false;
  return years.every((y) => j[y] && typeof j[y] === 'object');
}

let _refreshing = null;
/** 캐시가 오래됐으면(주 1회) 원격 갱신. 성공 시 true. 세션 중 중복 호출은 1회로 합침. */
async function refreshIfStale() {
  if (_refreshing) return _refreshing;
  const cache = readCache();
  if (cache && cache.fetchedAt && (Date.now() - cache.fetchedAt) < REFRESH_MS) return false;
  _refreshing = (async () => {
    try {
      const res = await fetch(REMOTE_URL, { headers: { 'User-Agent': 'PlanBCalendar (+https://planb-calendar.co.kr)' } });
      if (!res.ok) throw new Error('HTTP ' + res.status);
      const j = await res.json();
      if (!_looksValid(j)) throw new Error('unexpected shape');
      const f = cacheFile();
      if (f) { const tmp = f + '.tmp'; fs.writeFileSync(tmp, JSON.stringify({ fetchedAt: Date.now(), data: j }), 'utf8'); fs.renameSync(tmp, f); }
      return true;
    } catch (e) {
      if (!isNetErr(e)) console.error('[holidays] 갱신 실패:', String((e && e.message) || e)); // 오프라인은 정상 상황이라 조용히
      return false;
    } finally { _refreshing = null; }
  })();
  return _refreshing;
}

module.exports = { getAll, refreshIfStale, SOURCE };
