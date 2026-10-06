// 회사 프록시 지원 (System Proxy Auto-Detection + 수동 오버라이드)
// 설계 문서: desktop-app/PROXY_SUPPORT_DESIGN.md
//
// 목적: 회사망(방화벽/프록시)에서 Google·MS·Notion·CalDAV·Kakao·지도 연동이
//       ETIMEDOUT으로 실패하는 문제 해결.
// 구조: 이 모듈 하나가 프록시 URL을 1회 결정해 3개 HTTP 엔진에 적용한다.
//   - gaxios(googleapis)      → HTTPS_PROXY 환경변수 (자동 인식)
//   - 전역 fetch(undici)      → ProxyAgent를 전역 fetch에 주입(MS·Notion)
//   - node https.request      → agentFor()가 https-proxy-agent 반환(CalDAV·Kakao·지도)
// 프록시 URL 우선순위: 수동 설정(설정>프록시) > OS/PAC 자동 탐지 > 없으면 DIRECT.
// 수동 값이 비어 있으면 자동 감지로 폴백. 프록시가 없으면 아무 변경도 안 함.
// (HTTPS_PROXY 환경변수는 '소스'로 읽지 않는다 — gaxios 적용용으로 '쓰기'만 함. 아래 주석 참고.)
'use strict';

let log;
try { log = require('electron-log'); } catch (_) { log = console; }
const _log = {
  info: (...a) => { try { (log.info || log.log).call(log, ...a); } catch (_) {} },
  warn: (...a) => { try { (log.warn || log.log).call(log, ...a); } catch (_) {} },
  error: (...a) => { try { (log.error || log.log).call(log, ...a); } catch (_) {} },
};

let _dispatcher = null; // undici ProxyAgent 인스턴스 (전역 fetch용)
let _httpsAgent = null; // https-proxy-agent 인스턴스 (node https.request용)
let _applied = null;    // 적용된 프록시 URL(없으면 null)
let _source = 'direct'; // 적용 출처: 'manual' | 'env' | 'system' | 'direct'
let _store = null;      // electron-store('proxy') 지연 초기화

// 주의: applyAll()이 gaxios 적용을 위해 process.env.HTTPS_PROXY에 '쓰기'를 한다. 하지만 프록시
// URL 결정(computeProxyUrl)에서는 이 환경변수를 '소스'로 '읽지' 않는다 — 읽으면 수동 설정값이
// env로 오염돼 수동을 지워도 되살아나는 leak이 생기고, 사용자가 UI에서 프록시를 끌 수 없게 된다.
// 소스는 오직 '수동 설정 > OS/PAC 자동 탐지' 두 가지.

// ---------- 수동 설정 저장소 ----------
function store() {
  if (_store) return _store;
  try { const Store = require('electron-store'); _store = new Store({ name: 'proxy' }); }
  catch (_) { _store = null; }
  return _store;
}
/** 사용자가 설정>프록시에 직접 입력한 URL(없으면 ''). */
function manualUrl() {
  const s = store();
  const v = s ? s.get('url') : '';
  return (typeof v === 'string' ? v : '').trim();
}
function setManualUrl(url) {
  const s = store();
  if (s) s.set('url', (url == null ? '' : String(url)).trim());
}

/**
 * Chromium resolveProxy 결과 문자열을 undici/gaxios가 쓰는 URL로 변환.
 * 형식: "DIRECT" | "PROXY host:port" | "PROXY h:p; PROXY ...; DIRECT" | "HTTPS h:p" | "SOCKS ..."
 * 첫 번째 지원 가능한 프록시를 반환. SOCKS/DIRECT만 있으면 null.
 */
function parseProxy(resolveResult) {
  if (!resolveResult || typeof resolveResult !== 'string') return null;
  for (const part of resolveResult.split(';')) {
    const t = part.trim();
    if (!t || t === 'DIRECT') continue;
    // PROXY host:port  또는  HTTPS host:port
    const m = t.match(/^(PROXY|HTTPS)\s+([^\s:]+):(\d+)$/i);
    if (m) {
      const scheme = m[1].toUpperCase() === 'HTTPS' ? 'https' : 'http';
      return `${scheme}://${m[2]}:${m[3]}`;
    }
    // SOCKS/SOCKS5 등은 undici ProxyAgent 미지원 → 다음 후보로
  }
  return null;
}

/** 입력 URL을 http(s)://host:port로 정규화. host:port만 오면 http:// 보정. 유효 안 하면 null. */
function normalizeUrl(raw) {
  const s = String(raw == null ? '' : raw).trim();
  if (!s) return null;
  const withScheme = /^https?:\/\//i.test(s) ? s : ('http://' + s);
  try {
    const u = new URL(withScheme);
    if (!u.hostname) return null;
    const port = u.port || (u.protocol === 'https:' ? '443' : '80');
    return `${u.protocol}//${u.hostname}:${port}`;
  } catch (_) { return null; }
}

/** 주어진 URL에 대해 OS/PAC 프록시를 조회해 URL 문자열(또는 null) 반환. */
async function resolve(url) {
  let session;
  try { ({ session } = require('electron')); } catch (_) { return null; }
  try {
    const ses = session.defaultSession;
    const res = await ses.resolveProxy(url);
    return parseProxy(res);
  } catch (e) {
    _log.warn('[proxy] resolveProxy 실패:', (e && e.message) || e);
    return null;
  }
}

/** 우선순위(수동>env>system)로 사용할 프록시 URL과 출처를 결정. */
async function computeProxyUrl() {
  const manual = normalizeUrl(manualUrl());
  if (manual) return { url: manual, source: 'manual' };
  const sys = await resolve('https://oauth2.googleapis.com');
  if (sys) return { url: sys, source: 'system' };
  return { url: null, source: 'direct' };
}

/** 전역 fetch(undici)에 ProxyAgent를 주입한다(1회 래핑). _dispatcher가 null이면 통과(직접 연결). */
function applyToFetch(proxyUrl) {
  const { ProxyAgent } = require('undici'); // 없으면 throw → 호출측에서 catch
  _dispatcher = proxyUrl ? new ProxyAgent(proxyUrl) : null;
  const orig = globalThis.fetch;
  if (typeof orig !== 'function') { _log.warn('[proxy] 전역 fetch 없음 — 주입 생략'); return; }
  if (orig.__planbProxyWrapped) { return; } // 재적용 시 이중 래핑 방지(_dispatcher는 클로저로 최신값 참조)
  const wrapped = (input, opts) => {
    const o = opts || {};
    // 호출측 dispatcher 명시 or 프록시 없음 → 그대로, 아니면 프록시 dispatcher 주입
    return orig(input, (o.dispatcher || !_dispatcher) ? o : Object.assign({}, o, { dispatcher: _dispatcher }));
  };
  wrapped.__planbProxyWrapped = true;
  globalThis.fetch = wrapped;
}

/** node https.request 계열용 프록시 Agent를 만든다. proxyUrl 없으면 null(직접 연결). */
function buildHttpsAgent(proxyUrl) {
  if (!proxyUrl) { _httpsAgent = null; return null; }
  const mod = require('https-proxy-agent'); // 없으면 throw → 호출측 catch
  const HttpsProxyAgent = mod.HttpsProxyAgent || mod;
  _httpsAgent = new HttpsProxyAgent(proxyUrl);
  return _httpsAgent;
}

/** 결정된 proxyUrl(또는 null)을 3개 엔진에 적용. null이면 프록시 해제(직접 연결). */
function applyAll(proxyUrl) {
  if (proxyUrl) {
    process.env.HTTPS_PROXY = proxyUrl;
    process.env.HTTP_PROXY = proxyUrl;
    if (!process.env.NO_PROXY) process.env.NO_PROXY = 'localhost,127.0.0.1';
  } else {
    delete process.env.HTTPS_PROXY;
    delete process.env.HTTP_PROXY;
  }
  try { applyToFetch(proxyUrl); } catch (e) { _log.error('[proxy] fetch 적용 실패(undici 확인):', (e && e.message) || e); }
  try { buildHttpsAgent(proxyUrl); } catch (e) { _log.error('[proxy] https-proxy-agent 준비 실패:', (e && e.message) || e); }
  _applied = proxyUrl;
}

/**
 * 앱 시작 시 1회 호출. 프록시 URL을 결정해 3개 엔진에 적용한다.
 * 프록시가 없으면(DIRECT) 아무 변경도 하지 않는다(무프록시 유저 무영향).
 * @returns {Promise<string|null>} 적용된 프록시 URL 또는 null
 */
async function init() {
  const { url, source } = await computeProxyUrl();
  _source = source;
  if (!url) {
    _applied = null;
    _log.info('[proxy] DIRECT — 프록시 없음, 기존 동작 유지');
    return null;
  }
  applyAll(url);
  _log.info(`[proxy] 적용됨(${source}) → ${url}`);
  return url;
}

/**
 * node https.request 옵션에 넣을 agent를 반환.
 * 프록시 적용 상태면 프록시 Agent, 아니면 fallback(있으면) 또는 undefined(=Node 기본 agent).
 * 사용: https.request({ ..., agent: proxy.agentFor(기존agent) })
 */
function agentFor(fallback) {
  return _httpsAgent || fallback;
}

// ---------- 설정 UI 연동(IPC) ----------
/** 현재 설정/상태 조회. { url(수동값), applied(실제적용), source, active } */
function getConfig() {
  return { url: manualUrl(), applied: _applied, source: _source, active: !!_applied };
}

/** 수동 URL 저장 후 재적용. 반환은 getConfig() + 정규화 결과. */
async function setConfig(cfg) {
  const raw = cfg && typeof cfg === 'object' ? cfg.url : cfg;
  const norm = normalizeUrl(raw); // 빈 값이면 null → 자동 감지로 폴백
  setManualUrl(raw); // 사용자가 입력한 원문을 저장(비었으면 '')
  const { url, source } = await computeProxyUrl();
  _source = source;
  applyAll(url); // url이 null이면 프록시 해제
  const invalid = !!(String(raw || '').trim()) && !norm; // 입력은 있는데 파싱 실패
  _log.info(`[proxy] 설정 변경 → ${url || 'DIRECT'} (${source})`);
  return { ...getConfig(), invalid };
}

/**
 * 주어진 URL(없으면 현재 적용값)로 프록시 연결 가능 여부 테스트.
 * oauth2.googleapis.com에 프록시 경유로 접속 시도 → 터널 수립(=응답 수신)되면 성공.
 * @returns {Promise<{ok:boolean, ms?:number, status?:number, error?:string}>}
 */
function testProxy(rawUrl) {
  return new Promise((resolve2) => {
    const target = normalizeUrl(rawUrl) || _applied;
    if (!target) return resolve2({ ok: false, error: '테스트할 프록시 주소가 없습니다.' });
    let https, agent;
    try {
      https = require('https');
      const mod = require('https-proxy-agent');
      const HttpsProxyAgent = mod.HttpsProxyAgent || mod;
      agent = new HttpsProxyAgent(target);
    } catch (e) { return resolve2({ ok: false, error: 'https-proxy-agent 로드 실패: ' + ((e && e.message) || e) }); }
    const started = Date.now();
    let done = false;
    const finish = (r) => { if (done) return; done = true; try { req.destroy(); } catch (_) {} resolve2(r); };
    const req = https.request(
      { hostname: 'oauth2.googleapis.com', port: 443, path: '/', method: 'HEAD', agent, timeout: 8000 },
      (res) => { res.resume(); finish({ ok: true, ms: Date.now() - started, status: res.statusCode }); }
    );
    req.on('error', (e) => finish({ ok: false, error: String((e && e.message) || e) }));
    req.on('timeout', () => finish({ ok: false, error: '시간 초과(8초) — 프록시 주소·포트를 확인하세요.' }));
    req.end();
  });
}

module.exports = {
  init,
  resolve,
  agentFor,
  getConfig,
  setConfig,
  testProxy,
  getDispatcher: () => _dispatcher,
  getHttpsAgent: () => _httpsAgent,
  getApplied: () => _applied,
  // 테스트용 내부 노출
  _parseProxy: parseProxy,
  _normalizeUrl: normalizeUrl,
  _applyToFetch: applyToFetch,
  _buildHttpsAgent: buildHttpsAgent,
};
