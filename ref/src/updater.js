// 자동 업데이트 (electron-updater · NSIS generic provider).
// 흐름: 시작 시/주기적 체크 → 새 버전이면 백그라운드 다운로드 → 앱 종료 시 설치(카톡 방식).
// 개발 실행(electron ., 비패키지)에선 app-update.yml이 없어 오류가 나므로 스킵한다.
const { app, ipcMain } = require('electron');

// 릴리스 본문(markdown)에서 "## 새 기능" 섹션의 상위 불릿을 뽑아 왓츠뉴 토스트용 짧은 배열로.
// GitHub Releases 본문을 단일 소스로 쓰되, 토스트는 이 섹션 앞 3개만·각 한 줄로 보여준다(더 자세히는 웹).
// 릴리스노트는 RELEASE.md 템플릿상 항상 "## 새 기능" 제목을 유지 → 그걸 앵커로 파싱.
function parseNewFeatures(releaseNotes) {
  try {
    let body = releaseNotes;
    if (Array.isArray(body)) body = body.map((x) => (x && x.note) || '').join('\n'); // fullChangelog 배열 형태 대비
    if (!body || typeof body !== 'string') return [];
    const out = [];
    let inSec = false;
    for (const raw of body.split(/\r?\n/)) {
      const line = raw.trim();
      if (/^#{1,6}\s/.test(line)) { inSec = /새\s*기능/.test(line); continue; } // 헤딩 만나면 '새 기능' 섹션인지 갱신
      if (!inSec) continue;
      const m = line.match(/^[-*]\s+(.+)/); // 불릿만
      if (!m) continue;
      let t = m[1].replace(/\*\*/g, '').replace(/`/g, '').replace(/\[([^\]]+)\]\([^)]*\)/g, '$1').trim(); // 볼드·코드·링크 정리
      if (!t) continue;
      const head = t.split(/\s*[—–]\s*/); // '제목 — 설명' 형태면 제목만(em/en 대시 기준). 대시 없으면 전체 유지.
      if (head.length > 1 && head[0].trim()) t = head[0].trim();
      if (t.length > 40) t = t.slice(0, 40).trim() + '…'; // 그래도 길면 토스트 한 줄 안전 컷
      out.push(t);
      if (out.length >= 3) break;
    }
    return out;
  } catch (_) { return []; }
}

// getWin: 현재 메인 윈도우를 돌려주는 함수(렌더러로 이벤트 전달용).
function initAutoUpdate(getWin) {
  const winSend = (ch, ...a) => { try { const w = typeof getWin === 'function' ? getWin() : null; if (w && !w.isDestroyed()) w.webContents.send(ch, ...a); } catch (_) {} };

  if (!app.isPackaged) return; // 개발 모드에선 비활성

  let autoUpdater;
  try { ({ autoUpdater } = require('electron-updater')); }
  catch (e) { console.error('[updater] load 실패:', (e && e.message) || e); return; }

  // 진단용 로그 파일: %APPDATA%\PlanB Calendar\logs\main.log
  try { autoUpdater.logger = require('electron-log'); autoUpdater.logger.transports.file.level = 'info'; autoUpdater.logger.info('[updater] 초기화 · 현재 v' + app.getVersion()); } catch (_) {}

  autoUpdater.autoDownload = true;            // 새 버전 자동 다운로드
  autoUpdater.autoInstallOnAppQuit = true;    // 종료 시 조용히 설치(정상 종료 경로) — 안내창 "나중에" 시에도 다음 종료에 적용

  autoUpdater.on('checking-for-update', () => console.log('[updater] 확인 중…'));
  autoUpdater.on('update-available',    (i) => console.log('[updater] 새 버전 발견:', i && i.version));
  autoUpdater.on('update-not-available',()  => console.log('[updater] 최신 버전'));
  autoUpdater.on('download-progress',   (p) => console.log('[updater] 다운로드', Math.round(p.percent) + '%'));
  autoUpdater.on('update-downloaded',   (i) => { console.log('[updater] 다운로드 완료 — 재시작 시 설치:', i && i.version); winSend('update:downloaded', (i && i.version) || '');
    // 새 버전 릴리스노트에서 '새 기능' 상위 3개를 뽑아 렌더러로 전달 → 다음 실행(설치 후) 왓츠뉴 토스트가 표시.
    try { const hl = parseNewFeatures(i && i.releaseNotes); if (hl.length) winSend('whatsnew:notes', { version: (i && i.version) || '', highlights: hl }); } catch (_) {}
    try { require('./telemetry').reportDownloaded(app.getVersion(), (i && i.version) || ''); } catch (_) {} });
  autoUpdater.on('error',               (e) => { console.error('[updater] 오류:', (e && e.message) || e); try { require('./telemetry').reportError((e && e.message) || e); } catch (_) {} });

  // 렌더러 안내창 "지금 재시작" → 즉시 설치
  ipcMain.handle('update:install', () => { try { autoUpdater.quitAndInstall(); } catch (e) { console.error('[updater] install 오류:', (e && e.message) || e); } });

  const check = () => autoUpdater.checkForUpdates().catch((e) => console.error('[updater] 체크 실패:', (e && e.message) || e));
  check();                                    // 시작 직후 1회
  setInterval(check, 6 * 60 * 60 * 1000);     // 이후 6시간마다
}

module.exports = { initAutoUpdate };
