// 익명 업데이트 통계 비컨 (nginx 비컨 방식).
// PII 없음 — 설치본마다 랜덤 UUID 1개 + 버전/OS/arch만 전송한다.
// 정확 카운터의 핵심: "새 버전으로 처음 켜진 순간"(updated) = 설치 성공 + 실제 구동.
// 서버(정적 nginx)는 GET 쿼리스트링을 전용 telemetry.log에 남기고 204를 반환한다.
// 상태 파일: userData/telemetry.json  (업데이트해도 유지되어 ID가 살아남음)
const { app, net } = require('electron');
const fs = require('fs');
const path = require('path');
const os = require('os');
const crypto = require('crypto');

const BEACON = 'http://124.111.183.194/planb-calendar/telemetry';
const MAX_PENDING = 50;

function statePath() { return path.join(app.getPath('userData'), 'telemetry.json'); }
function loadState() { try { return JSON.parse(fs.readFileSync(statePath(), 'utf8')); } catch (_) { return {}; } }
function saveState(s) { try { fs.writeFileSync(statePath(), JSON.stringify(s)); } catch (_) {} }

function getInstallId(s) { if (!s.id) { s.id = crypto.randomUUID(); saveState(s); } return s.id; }

// win-10 / mac-23 / linux-6 등 대략적 OS 태그(정밀 구분 불필요)
function osTag() {
  const p = process.platform === 'win32' ? 'win' : process.platform === 'darwin' ? 'mac' : String(process.platform);
  return p + '-' + (String(os.release()).split('.')[0] || '');
}

function buildUrl(id, item) {
  const { n, event, ...extra } = item; // n(내부 nonce)은 전송하지 않음
  const q = new URLSearchParams({ id, event, os: osTag(), arch: process.arch });
  Object.keys(extra).forEach((k) => { if (extra[k] != null && extra[k] !== '') q.set(k, String(extra[k])); });
  return BEACON + '?' + q.toString();
}

// 단일 비컨 전송. 2xx면 true.
function fire(url) {
  return new Promise((resolve) => {
    try {
      const req = net.request(url);
      req.setHeader('User-Agent', 'planb-telemetry');
      req.on('response', (res) => { res.on('data', () => {}); res.on('end', () => resolve(res.statusCode >= 200 && res.statusCode < 300)); });
      req.on('error', () => resolve(false));
      req.end();
    } catch (_) { resolve(false); }
  });
}

let flushing = false;
// pending 큐를 순서대로 전송, 성공분만 파일에서 제거(전송 중 추가된 항목은 nonce로 보존).
async function flush() {
  if (flushing) return; flushing = true;
  try {
    const s = loadState();
    if (s.optOut) return;
    const id = getInstallId(s);
    const queue = (s.pending || []).slice();
    const sent = new Set();
    for (const item of queue) {
      const ok = await fire(buildUrl(id, item));
      if (ok) sent.add(item.n);
    }
    const s2 = loadState();
    s2.pending = (s2.pending || []).filter((it) => !sent.has(it.n));
    saveState(s2);
  } catch (_) {} finally { flushing = false; }
}

// 이벤트 큐잉 + 전송 시도.
function enqueue(event, extra) {
  if (!app.isPackaged) return;            // 개발 실행 제외
  const s = loadState();
  if (s.optOut) return;
  getInstallId(s);
  const s1 = loadState();
  s1.pending = s1.pending || [];
  s1.pending.push({ n: crypto.randomUUID(), event, ...(extra || {}) });
  if (s1.pending.length > MAX_PENDING) s1.pending = s1.pending.slice(-MAX_PENDING);
  saveState(s1);
  flush();
}

// 앱 시작 시 1회: firstrun 판정(updated/install) 또는 활성 체크인 + 이전 미전송분 flush.
function reportStartup() {
  if (!app.isPackaged) return;
  const s = loadState();
  if (s.optOut) return;
  const cur = app.getVersion();
  const last = s.lastVer;
  if (!last) enqueue('install', { to: cur });            // 최초 실행(신규 설치)
  else if (last !== cur) enqueue('updated', { from: last, to: cur }); // ✅ 업데이트 성공
  else enqueue('checkin', { ver: cur });                 // 동일 버전 재실행(활성 파악)
  const s2 = loadState(); s2.lastVer = cur; saveState(s2);
  flush();                                                // 오프라인이던 이전 pending도 함께 전송
}

function reportDownloaded(from, to) { enqueue('downloaded', { from: from || '', to: to || '' }); }
function reportError(msg) { enqueue('error', { msg: String(msg || '').slice(0, 80) }); }

module.exports = { reportStartup, reportDownloaded, reportError, flush };
