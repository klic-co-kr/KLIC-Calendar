// Purpose: Kakao Local place search + geocoding (REST) and JS SDK key provider for the map feature (main process).
const fs = require('fs');
const path = require('path');
const https = require('https');
const proxy = require('./proxy'); // 회사 프록시(있으면 agentFor가 프록시 Agent 반환)

// 자격증명 파일 후보 경로: 개발(프로젝트 루트) + 패키징(resourcesPath)
function credentialPaths(fileName) {
  const list = [path.join(__dirname, '..', fileName)];
  if (process.resourcesPath) list.push(path.join(process.resourcesPath, fileName));
  return list;
}

/** kakao-credentials.json 또는 환경변수에서 키를 읽는다. { javascript_key, rest_api_key } */
function loadKeys() {
  const envJs = process.env.KAKAO_JS_KEY;
  const envRest = process.env.KAKAO_REST_KEY;
  let fileKeys = {};
  const credPath = credentialPaths('kakao-credentials.json').find((p) => fs.existsSync(p));
  if (credPath) {
    try { fileKeys = JSON.parse(fs.readFileSync(credPath, 'utf8')) || {}; } catch (_) { fileKeys = {}; }
  }
  return {
    javascript_key: envJs || fileKeys.javascript_key || '',
    rest_api_key: envRest || fileKeys.rest_api_key || '',
  };
}

/** Kakao Local REST GET → JSON. Authorization: KakaoAK {REST_KEY} */
function kakaoGet(endpoint, params) {
  const { rest_api_key } = loadKeys();
  if (!rest_api_key) return Promise.reject(new Error('카카오 REST API 키가 없습니다. kakao-credentials.json을 확인하세요.'));
  const qs = new URLSearchParams(params).toString();
  const options = {
    hostname: 'dapi.kakao.com',
    path: `${endpoint}?${qs}`,
    method: 'GET',
    agent: proxy.agentFor(),
    headers: { Authorization: `KakaoAK ${rest_api_key}` },
  };
  return new Promise((resolve, reject) => {
    const req = https.request(options, (res) => {
      let body = '';
      res.on('data', (c) => { body += c; });
      res.on('end', () => {
        if (res.statusCode < 200 || res.statusCode >= 300) {
          return reject(new Error(`카카오 API 오류 ${res.statusCode}: ${body.slice(0, 200)}`));
        }
        try { resolve(JSON.parse(body)); } catch (e) { reject(new Error('카카오 응답 파싱 실패')); }
      });
    });
    req.on('error', reject);
    req.setTimeout(8000, () => { req.destroy(new Error('카카오 API 시간 초과')); });
    req.end();
  });
}

/** 문서 한 건 → 표준 형태로 정규화. x=경도(lng), y=위도(lat). */
function normalizeDoc(d) {
  return {
    name: d.place_name || d.address_name || '',
    address: d.road_address_name || d.address_name || '',
    lat: parseFloat(d.y),
    lng: parseFloat(d.x),
    category: d.category_group_name || '',
    id: d.id || null,
  };
}

/** 키워드 검색(자동완성용) → 상위 N개 후보 배열. */
async function search(query, size = 8) {
  const q = String(query || '').trim();
  if (!q) return { results: [] };
  const j = await kakaoGet('/v2/local/search/keyword.json', { query: q, size: Math.min(15, size) });
  const results = (j.documents || []).map(normalizeDoc).filter((r) => !isNaN(r.lat) && !isNaN(r.lng));
  return { results };
}

/**
 * 복합 장소 문자열 → 카카오가 풀 만한 검색 후보들을 우선순위로.
 * 구글/아웃룩은 장소를 "성심당 본점, 대전광역시 중구 대종로480번길 15"처럼
 * '장소명, 전체주소'로 정규화해 저장하는데, 이 통짜 문자열은 키워드·주소 검색이 모두 실패한다.
 * → 콤마/개행으로 쪼개 장소명(맨 앞)·한글 주소 세그먼트를 각각 시도하도록 후보를 만든다.
 */
function geoCandidates(q) {
  const out = [];
  const push = (s) => { const t = String(s || '').trim(); if (t && !out.includes(t)) out.push(t); };
  push(q); // 원문 우선(단순 상호·주소는 그대로 맞음)
  const segs = q.split(/[,\n]/).map((s) => s.trim()).filter(Boolean);
  if (segs.length > 1) {
    // 한글이 포함된 세그먼트만 추가(구글 place_name·한글 주소). 'South Korea'·'Jung-gu'
    // 같은 짧은 영문 조각은 서울 유명지로 오매칭되기 쉬워 제외 → 영문 주소는 원문 실패 시 지도 없음(오지도 방지).
    for (const s of segs) { if (/[가-힣]/.test(s)) push(s); }
  }
  return out;
}

/** 장소명/주소 → 좌표(첫 결과). 후보별로 키워드 우선, 없으면 주소 검색 폴백. */
async function geocode(query) {
  const q0 = String(query || '').trim();
  if (!q0) return { ok: false, error: '빈 장소' };
  try {
    const cands = geoCandidates(q0);
    for (const q of cands) {
      const j = await kakaoGet('/v2/local/search/keyword.json', { query: q, size: 1 });
      const doc = (j.documents || [])[0];
      if (doc) return { ok: true, ...normalizeDoc(doc) };
    }
    for (const q of cands) {
      const j = await kakaoGet('/v2/local/search/address.json', { query: q, size: 1 });
      const doc = (j.documents || [])[0];
      if (doc) return { ok: true, ...normalizeDoc(doc) };
    }
    return { ok: false, error: '검색 결과 없음' };
  } catch (e) {
    return { ok: false, error: String(e.message || e) };
  }
}

/** 렌더러가 지도 SDK 로드에 쓸 JavaScript 키. */
function jsKey() { return loadKeys().javascript_key || ''; }

/**
 * 카카오 모빌리티 자동차 길찾기. 좌표는 위경도(lat/lng)로 받아 API 형식(경도,위도)으로 변환.
 * → { ok, distance(m), duration(s), taxi(원), toll(원), path:[{lat,lng}...] }
 * 자동차 전용 API라 택시 시간은 자동차와 동일하게 보고, 요금(fare.taxi)만 별도로 제공된다.
 */
function route(oLat, oLng, dLat, dLng) {
  return new Promise((resolve) => {
    const { rest_api_key } = loadKeys();
    if (!rest_api_key) return resolve({ ok: false, error: '카카오 REST API 키가 없습니다.' });
    if ([oLat, oLng, dLat, dLng].some((n) => n == null || isNaN(n))) return resolve({ ok: false, error: '좌표가 올바르지 않습니다.' });
    const qs = new URLSearchParams({ origin: `${oLng},${oLat}`, destination: `${dLng},${dLat}`, priority: 'RECOMMEND' }).toString();
    const options = {
      hostname: 'apis-navi.kakaomobility.com',
      path: `/v1/directions?${qs}`,
      method: 'GET',
      agent: proxy.agentFor(),
      headers: { Authorization: `KakaoAK ${rest_api_key}` },
    };
    const req = https.request(options, (res) => {
      let body = '';
      res.on('data', (c) => { body += c; });
      res.on('end', () => {
        if (res.statusCode < 200 || res.statusCode >= 300) return resolve({ ok: false, status: res.statusCode, error: body.slice(0, 200) });
        try { resolve(parseRoute(JSON.parse(body))); } catch (_) { resolve({ ok: false, error: '경로 응답 파싱 실패' }); }
      });
    });
    req.on('error', (e) => resolve({ ok: false, error: String(e.message || e) }));
    req.setTimeout(8000, () => { req.destroy(); resolve({ ok: false, error: 'timeout' }); });
    req.end();
  });
}

/** 카카오 길찾기 응답 → 경로 좌표 배열 + 요약. vertexes는 [경도,위도,경도,위도...] 평면 배열. */
function parseRoute(j) {
  const rt = (j.routes || [])[0];
  if (!rt || rt.result_code !== 0) return { ok: false, error: (rt && rt.result_msg) || '경로를 찾지 못했습니다.' };
  const s = rt.summary || {};
  const path = [];
  const roadsGeo = []; // 도로 구간별 좌표 + 교통 혼잡도(traffic_state). 지도 색칠·혼잡 바 공용.
  (rt.sections || []).forEach((sec) => (sec.roads || []).forEach((rd) => {
    const v = rd.vertexes || [];
    const pts = [];
    for (let i = 0; i + 1 < v.length; i += 2) { const p = { lng: v[i], lat: v[i + 1] }; path.push(p); pts.push(p); }
    if (pts.length) roadsGeo.push({ state: (rd.traffic_state != null ? rd.traffic_state : 0), distance: rd.distance || 0, duration: rd.duration || 0, name: rd.name || '', pts });
  }));
  return {
    ok: true,
    distance: s.distance || 0,
    duration: s.duration || 0,
    taxi: (s.fare && s.fare.taxi) || null,
    toll: (s.fare && s.fare.toll) || null,
    path,
    roadsGeo,
  };
}

module.exports = { search, geocode, jsKey, route };
