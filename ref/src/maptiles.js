// Purpose: 이벤트 상세 지도용 래스터 타일(메인 프로세스). 렌더러 buildMapTiles가 256px 스킴이라 256 타일을 쓴다.
// 타일은 메모리(LRU) + 디스크에 캐시해 재방문·드래그·재실행 시 네트워크 없이 즉시 제공한다.
//
// PROVIDER 전환:
//  - 'carto'   : CARTO Voyager. 미리 구운 CDN이라 첫 로딩이 빠르고(~0.03~0.3초) API 키 불필요. (기본)
//  - 'maptiler': MapTiler. 스타일 다양하지만 요청 시 렌더라 첫 로딩이 느림(~1초), maptiler-credentials.json 키 필요.
const fs = require('fs');
const path = require('path');
const https = require('https');
const proxy = require('./proxy'); // 회사 프록시(있으면 agentFor가 프록시 Agent 반환)

const PROVIDER = 'carto';
// 앱 테마 연동 — 라이트/다크 지도 스타일 (dark 인자로 선택)
const CARTO_LIGHT = 'positron', CARTO_DARK = 'dark-matter';      // voyager | positron | dark-matter
const MAPTILER_LIGHT = 'bright-v2', MAPTILER_DARK = 'dataviz-dark'; // PROVIDER='maptiler'일 때만
// Carto 래스터 URL 경로는 스타일마다 다르다: voyager만 /rastertiles/, dark/positron은 루트(/dark_all,/light_all).
const CARTO_PATH = {
  voyager: 'rastertiles/voyager', 'dark-matter': 'dark_all', positron: 'light_all',
  // 라벨 없는 변형 — OS 토스트의 코스업(회전) 지도에서 지명이 옆으로 눕는 걸 피하려 사용.
  'dark-matter-nolabels': 'dark_nolabels', 'positron-nolabels': 'light_nolabels',
};
function styleFor(dark, noLabels) {
  if (PROVIDER === 'maptiler') return dark ? MAPTILER_DARK : MAPTILER_LIGHT; // maptiler는 nolabels 미지원 → 기본 유지
  const base = dark ? CARTO_DARK : CARTO_LIGHT;
  return noLabels ? base + '-nolabels' : base;
}

// TLS 핸드셰이크 재사용(타일 여러 장을 연속 요청하므로 keep-alive로 지연 감소).
const agent = new https.Agent({ keepAlive: true, maxSockets: 8 });

// 메모리 캐시(LRU): key "z/x/y" → dataUri. 삽입 순서로 오래된 것부터 제거.
const MEM_MAX = 300;
const mem = new Map();
function memGet(k) { const v = mem.get(k); if (v !== undefined) { mem.delete(k); mem.set(k, v); } return v; }
function memSet(k, v) { mem.set(k, v); if (mem.size > MEM_MAX) mem.delete(mem.keys().next().value); }

// 디스크 캐시 디렉터리(프로바이더·스타일별). electron 없으면(테스트 등) 비활성.
const _cacheDirs = {}; // style → path|'' (스타일별로 분리해 라이트/다크 섞이지 않게)
function cacheDir(style) {
  if (_cacheDirs[style] !== undefined) return _cacheDirs[style];
  try { const { app } = require('electron'); const d = path.join(app.getPath('userData'), 'tilecache', `${PROVIDER}_${style}`); fs.mkdirSync(d, { recursive: true }); _cacheDirs[style] = d; }
  catch (_) { _cacheDirs[style] = ''; }
  return _cacheDirs[style];
}
function diskFile(style, z, x, y) { const d = cacheDir(style); return d ? path.join(d, `${z}_${x}_${y}.png`) : ''; }

// 자격증명 파일 후보 경로: 개발(프로젝트 루트) + 패키징(resourcesPath)
function credentialPaths(fileName) {
  const list = [path.join(__dirname, '..', fileName)];
  if (process.resourcesPath) list.push(path.join(process.resourcesPath, fileName));
  return list;
}

/** (MapTiler 전용) maptiler-credentials.json 또는 환경변수 MAPTILER_KEY 에서 API 키를 읽는다. */
function loadKey() {
  const envKey = process.env.MAPTILER_KEY;
  if (envKey) return envKey;
  const credPath = credentialPaths('maptiler-credentials.json').find((p) => fs.existsSync(p));
  if (credPath) {
    try { return (JSON.parse(fs.readFileSync(credPath, 'utf8')) || {}).api_key || ''; } catch (_) { return ''; }
  }
  return '';
}

/** 스타일 기준 타일 요청 옵션. 키 없으면 null(호출부에서 에러 처리). */
function requestOptions(style, z, x, y) {
  if (PROVIDER === 'maptiler') {
    const key = loadKey();
    if (!key) return null;
    return { hostname: 'api.maptiler.com', path: `/maps/${style}/256/${z}/${x}/${y}.png?key=${encodeURIComponent(key)}`, method: 'GET', agent: proxy.agentFor(agent), headers: { 'User-Agent': 'PlanBCalendar/1.0 (+desktop app)' } };
  }
  // CARTO: 라이트=voyager(/rastertiles/) / 다크=dark_all(루트). 키 불필요.
  const seg = CARTO_PATH[style] || 'rastertiles/voyager';
  return { hostname: 'a.basemaps.cartocdn.com', path: `/${seg}/${z}/${x}/${y}.png`, method: 'GET', agent: proxy.agentFor(agent), headers: { 'User-Agent': 'PlanBCalendar/1.0 (+desktop app)' } };
}

/** 256px 타일 → data URI. dark=true면 다크 지도 스타일. 메모리·디스크 캐시 우선, 미스 시에만 네트워크. */
function tile(z, x, y, dark, noLabels) {
  const style = styleFor(!!dark, !!noLabels);
  const k = `${style}/${z}/${x}/${y}`;
  const hit = memGet(k);
  if (hit) return Promise.resolve({ ok: true, dataUri: hit, cache: 'mem' });
  const df = diskFile(style, z, x, y);
  if (df) {
    try { const b = fs.readFileSync(df); const uri = `data:image/png;base64,${b.toString('base64')}`; memSet(k, uri); return Promise.resolve({ ok: true, dataUri: uri, cache: 'disk' }); } catch (_) { /* 미스 → 네트워크 */ }
  }
  return new Promise((resolve) => {
    const options = requestOptions(style, z, x, y);
    if (!options) return resolve({ ok: false, error: 'MapTiler API 키가 없습니다. maptiler-credentials.json을 확인하세요.' });
    const req = https.request(options, (res) => {
      if (res.statusCode !== 200) { res.resume(); return resolve({ ok: false, status: res.statusCode }); }
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => {
        const b = Buffer.concat(chunks);
        const uri = `data:image/png;base64,${b.toString('base64')}`;
        memSet(k, uri);
        if (df) fs.writeFile(df, b, () => {}); // 디스크 캐시 비동기 기록(실패 무시)
        resolve({ ok: true, dataUri: uri });
      });
    });
    req.on('error', (e) => resolve({ ok: false, error: String(e.message || e) }));
    req.setTimeout(6000, () => { req.destroy(); resolve({ ok: false, error: 'timeout' }); });
    req.end();
  });
}

module.exports = { tile, loadKey };
