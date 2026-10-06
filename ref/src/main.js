// Purpose: Boot the PlanB Calendar Electron main process, runtime paths, tray, notifications, and IPC bridges.
const { app, BrowserWindow, ipcMain, Tray, Menu, nativeImage, Notification, screen, shell } = require('electron');
const fs = require('fs');
const path = require('path');
const os = require('os');

// ══ 런타임 경로 — ⚠️ provider 모듈 require «보다 먼저» 확정해야 한다 ══
//   google-calendar·ms-graph·notion·caldav·ics·widgets 는 «모듈 최상단»에서 new Store() 를
//   만드는데, electron-store 는 그 시점의 app.getPath('userData') 를 붙잡는다(defaultCwd).
//   예전에는 configureRuntimePaths() 가 이 require 들 «뒤»에 있어서 토큰·구독 파일만 기본
//   경로(Roaming/planb-calendar)에 남고 나머지(ui-settings·app-data·event-cache)는 새 경로
//   (Roaming/PlanB Calendar)로 가 «두 폴더로 갈렸다». 순서를 바꾸는 것이 수정의 전부다.
const RUNTIME_APP_DIR = 'PlanB Calendar';
function ensureDir(p) { fs.mkdirSync(p, { recursive: true }); return p; }

// 순서를 바로잡으면 위 파일들의 «읽는 위치»가 옮겨간다 — 그대로 두면 연결해 둔 계정이
//   전부 사라진 것처럼 보인다. 남아 있는 파일을 새 경로로 한 번 복사해 온다.
//   ⚠️ 원본은 지우지 않는다 — 구버전으로 되돌려도 그대로 동작해야 한다.
//   ⚠️ 대상에 이미 있으면 건너뛴다 — 새 경로가 항상 정본이다(옛 파일이 최신을 덮으면 안 된다).
const LEGACY_STORE_FILES = ['google-auth.json', 'ms-auth.json', 'notion-auth.json',
  'caldav-accounts.json', 'ics-subscriptions.json', 'widgets.json', 'app-data.json'];
function migrateLegacyStores(legacyRoot, roamingRoot) {
  if (!legacyRoot || path.resolve(legacyRoot) === path.resolve(roamingRoot)) return;
  for (const f of LEGACY_STORE_FILES) {
    const src = path.join(legacyRoot, f), dst = path.join(roamingRoot, f);
    try {
      if (!fs.existsSync(src) || fs.existsSync(dst)) continue;
      fs.copyFileSync(src, dst);
      console.log(`[runtime-paths] 이관: ${f} → ${roamingRoot}`);
    } catch (err) {
      console.error(`[runtime-paths] ${f} 이관 실패:`, err && err.message ? err.message : err);
    }
  }
}

function configureRuntimePaths() {
  if (process.platform !== 'win32') return;
  try {
    // setPath «전»에 읽어야 기본 경로다 — 이름을 추측하지 않고 실제 값을 쓴다.
    let legacyRoot = null;
    try { legacyRoot = app.getPath('userData'); } catch (_) { legacyRoot = null; }
    const roamingRoot = ensureDir(path.join(app.getPath('appData'), RUNTIME_APP_DIR));
    const localBase = process.env.LOCALAPPDATA || app.getPath('appData');
    const localRoot = ensureDir(path.join(localBase, RUNTIME_APP_DIR));
    app.setPath('userData', roamingRoot);
    app.setPath('sessionData', ensureDir(path.join(localRoot, 'session-data')));
    app.setPath('cache', ensureDir(path.join(localRoot, 'cache')));
    migrateLegacyStores(legacyRoot, roamingRoot);
  } catch (err) {
    console.error('[runtime-paths] Windows runtime path configuration failed:', err && err.message ? err.message : err);
  }
}
configureRuntimePaths();

// ── provider 모듈: 최상단에서 electron-store 를 만들므로 «위 setPath 뒤»에 와야 한다 ──
const googleCalendar = require('./google-calendar');
const googleTasks = require('./google-tasks');
const notion = require('./notion');
const msGraph = require('./ms-graph');
const ics = require('./ics');
const caldav = require('./caldav');
const kakao = require('./kakao');
const maptiles = require('./maptiles');
const widgets = require('./widgets');

const Store = require('electron-store');
const dataStore = new Store({ name: 'app-data' }); // 메인↔위젯 공유 데이터(할 일 등)
// 렌더러 UI 설정(테마·색·보기·밀도 등) 미러 저장소. 원본을 로밍 userData 로 두어
// 로컬 AppData 초기화/정리 후에도 유지되게 한다(토큰과 동일 영속성). 값은 localStorage
// 에 넣을 문자열 그대로를 key→string 맵(kv)으로 보관한다.
const settingsStore = new Store({ name: 'ui-settings' });

// 진단 로그는 PLAN_DEBUG=1 일 때만 출력. 오류(console.error)는 항상 출력.
const DEBUG = process.env.PLAN_DEBUG === '1';
const dlog = (...a) => { if (DEBUG) console.log(...a); };
// 개발 모드 CSP 보안 경고 숨김 (배포 빌드에선 원래 안 나옴)
process.env.ELECTRON_DISABLE_SECURITY_WARNINGS = 'true';

// WSL(WSLg) 보정:
//  - GPU 초기화 오류가 잦으므로 하드웨어 가속 비활성화
//  - Wayland 백엔드에서는 프레임리스 창이 보이지 않는 문제가 있어 X11 백엔드로 강제
const IS_WSL = process.platform === 'linux' && /microsoft/i.test(os.release());
if (IS_WSL) {
  app.disableHardwareAcceleration();
  app.commandLine.appendSwitch('ozone-platform', 'x11');
}

let mainWindow = null;
let tray = null;
app.isQuitting = false; // 트레이 '종료'로만 실제 종료
// 로그인 자동 시작(--hidden)으로 켜졌으면 창 없이 트레이로만 조용히 시작
const START_HIDDEN = process.argv.includes('--hidden')
  || (() => { try { const s = app.getLoginItemSettings(); return !!(s.wasOpenedAtLogin || s.wasOpenedAsHidden); } catch (_) { return false; } })();

function createWindow() {
  mainWindow = new BrowserWindow({
    width: 1360,
    height: 880,
    minWidth: 1100,
    minHeight: 700,
    icon: path.join(__dirname, '..', 'renderer', 'app-icon.png'), // 창/작업표시줄 아이콘
    frame: false,                 // 커스텀 타이틀바 사용 (프레임리스)
    titleBarStyle: 'hidden',
    backgroundColor: '#E4E8F5',   // 첫 페인트 깜빡임 방지 (데스크탑 배경 톤)
    show: false,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      backgroundThrottling: false, // 트레이로 숨겨도 1분 알림 체크 유지
      sandbox: false
    }
  });

  mainWindow.loadFile(path.join(__dirname, '..', 'renderer', 'app.dc.html'));

  mainWindow.once('ready-to-show', () => {
    if (START_HIDDEN) { dlog('[main] 자동 시작(--hidden) → 트레이로만 시작'); return; }
    dlog('[main] ready-to-show → 창 표시');
    mainWindow.show();
  });

  // WSLg/Wayland에서 ready-to-show 가 늦거나 안 오는 경우를 대비한 강제 표시 폴백
  setTimeout(() => {
    if (!START_HIDDEN && mainWindow && !mainWindow.isVisible()) {
      dlog('[main] 폴백 타이머 → 창 강제 표시');
      mainWindow.show();
    }
  }, 2500);

  // 렌더러 진단 로그 (PLAN_DEBUG=1 일 때만, 크래시는 항상)
  const wc = mainWindow.webContents;
  wc.on('did-finish-load', () => dlog('[renderer] 로드 완료'));
  wc.on('did-fail-load', (_e, code, desc, url) =>
    console.error(`[renderer] 로드 실패 code=${code} desc=${desc} url=${url}`)
  );
  wc.on('render-process-gone', (_e, details) =>
    console.error('[renderer] 렌더 프로세스 종료:', JSON.stringify(details))
  );

  // 외부 링크(지도·웹미팅 등 window.open / target=_blank)는 앱 내부 빈 팝업 대신
  // 유저의 기본 브라우저로 연다. 로그인·확장·세션을 그대로 쓸 수 있어 데스크탑 앱에 자연스럽다.
  wc.setWindowOpenHandler(({ url }) => {
    if (/^(https?|mailto):/i.test(url)) { try { shell.openExternal(url); } catch (_) {} }
    return { action: 'deny' }; // 앱 내부 새 창은 만들지 않음
  });
  // 렌더러가 스스로 외부 URL로 이동하려는 경우도 기본 브라우저로(앱 화면은 그대로 유지).
  wc.on('will-navigate', (e, url) => {
    if (url !== wc.getURL() && /^https?:/i.test(url)) { e.preventDefault(); try { shell.openExternal(url); } catch (_) {} }
  });
  if (DEBUG) {
    wc.on('console-message', (_e, level, message, line, sourceId) => {
      const tag = ['LOG', 'WARN', 'ERROR'][level] || 'LOG';
      if (level >= 2) console.log(`[renderer:${tag}] ${message} (${sourceId}:${line})`);
    });
  }

  // 창 X(또는 win:close) → 종료 대신 트레이로 숨김(백그라운드 알림 유지). 실제 종료는 트레이 '종료'.
  mainWindow.on('close', (e) => {
    if (!app.isQuitting) {
      e.preventDefault();
      mainWindow.hide();
      if (process.platform === 'win32') app.setAppUserModelId('com.planb.calendar');
      _notifyTrayOnce();
    }
  });
  mainWindow.on('closed', () => { mainWindow = null; });

  // 개발 중 콘솔 확인이 필요하면 아래 주석 해제
  // mainWindow.webContents.openDevTools({ mode: 'detach' });
}

// 시스템 트레이 생성 — 창을 닫아도 백그라운드 상주 + 알림
function createTray() {
  if (tray) return;
  const trayDir = path.join(__dirname, '..', 'renderer', 'tray');
  let img;
  try {
    if (process.platform === 'darwin') {
      // macOS: 템플릿(흑백+알파) 이미지 우선, 없으면 컬러 에셋
      const tmpl = nativeImage.createFromPath(path.join(trayDir, 'trayTemplate.png'));
      if (!tmpl.isEmpty()) { tmpl.setTemplateImage(true); img = tmpl; }
      else { img = nativeImage.createFromPath(path.join(trayDir, 'tray.png')); }
    } else {
      // Windows/Linux: 전용 16px 에셋(+@2x 32px 자동 로드) — 런타임 리사이즈 없이 선명하게
      img = nativeImage.createFromPath(path.join(trayDir, 'tray.png'));
    }
    // 폴백: 전용 에셋이 없으면 기존 방식(앱 아이콘 16px 리사이즈)
    if (!img || img.isEmpty()) {
      img = nativeImage.createFromPath(path.join(__dirname, '..', 'renderer', 'app-icon.png')).resize({ width: 16, height: 16 });
    }
  } catch (_) { img = nativeImage.createEmpty(); }
  tray = new Tray(img);
  tray.setToolTip('PlanB Calendar');
  const menu = Menu.buildFromTemplate([
    { label: '열기', click: () => showMainThen(() => {}) },
    { label: '새 일정', click: () => showMainThen((w) => w.webContents.send('open:create', null)) },
    { type: 'separator' },
    { label: '종료', click: () => { app.isQuitting = true; app.quit(); } },
  ]);
  tray.setContextMenu(menu);
  // 좌클릭(더블클릭 포함)으로 열기/포커스
  tray.on('click', () => showMainThen(() => {}));
  tray.on('double-click', () => showMainThen(() => {}));
}

// 트레이로 숨길 때 안내 balloon — 사용자 요청으로 비활성화(호출부는 그대로, no-op).
let _trayHinted = false;
function _notifyTrayOnce() { /* 안내 토스트 표시 안 함 */ }

// 메인 창을 표시(없으면 생성)하고 로드 후 콜백 실행 — 위젯에서 호출 시 사용
function showMainThen(send) {
  if (mainWindow && !mainWindow.isDestroyed()) {
    if (mainWindow.isMinimized()) mainWindow.restore();
    mainWindow.show(); mainWindow.focus(); send(mainWindow);
  } else {
    createWindow();
    mainWindow.webContents.once('did-finish-load', () => { mainWindow.show(); mainWindow.focus(); send(mainWindow); });
  }
}

// ----- 커스텀 타이틀바 창 컨트롤 (preload → IPC) -----
ipcMain.on('win:minimize', () => mainWindow && mainWindow.minimize());
ipcMain.on('win:maximize', () => {
  if (!mainWindow) return;
  mainWindow.isMaximized() ? mainWindow.unmaximize() : mainWindow.maximize();
});
ipcMain.on('win:close', () => mainWindow && mainWindow.close());

// ----- OS 네이티브 토스트 (브랜드 아이콘 포함) -----
// 렌더러가 비포커스일 때 알림을 main에서 띄움. 클릭하면 창 표시 후 해당 일정 열기.
let _notifIcon = null;
function notifIcon() {
  if (_notifIcon) return _notifIcon;
  // 256px 브랜드 PNG (48/32로 다운스케일돼도 또렷). renderer/ 는 패키징에 포함됨.
  for (const p of [
    path.join(__dirname, '..', 'renderer', 'notify-icon.png'),   // 256px (패키징 포함)
    path.join(__dirname, '..', 'build', 'png', 'icon_256.png'),  // 개발 실행 폴백
    path.join(__dirname, '..', 'renderer', 'app-icon.png'),      // 512px 폴백
  ]) {
    try { const img = nativeImage.createFromPath(p); if (img && !img.isEmpty()) { _notifIcon = img; break; } } catch (_) {}
  }
  return _notifIcon;
}
// 네이티브 토스트 = 최후 폴백 (커스텀 창을 못 띄우는 환경에서만)
function nativeNotify(payload) {
  try {
    if (!Notification.isSupported()) return false;
    const { title, when, whenLabel, body, eventId, silent } = payload || {};
    const n = new Notification({
      title: title || '일정',
      body: whenLabel || when || body || '',
      icon: notifIcon() || undefined,
      silent: !!silent,
      urgency: 'normal',
      timeoutType: 'default',
    });
    n.on('click', () => {
      if (eventId != null) showMainThen((w) => w.webContents.send('open:event', eventId));
      else showMainThen(() => {});
    });
    n.show();
    return true;
  } catch (err) {
    console.error('[notify] native toast failed:', err && err.message ? err.message : err);
    return false;
  }
}

// ----- ⓓ 커스텀 알림 창 (frameless·transparent·alwaysOnTop, 백그라운드 토스트) -----
let toastWin = null;
let toastItems = []; // [{ id, eventId, kind, emoji, fill, accent, statusLabel, title, when, videoLink, autoMs }]

function ensureToastWin() {
  if (toastWin && !toastWin.isDestroyed()) return toastWin;
  toastWin = new BrowserWindow({
    width: 420, height: 160, show: false,
    frame: false, transparent: true, resizable: false, movable: false,
    // focusable:true 필수 — Windows(Electron)에서 focusable:false 프레임리스 창은 마우스 클릭을
    // 못 받아 닫기/미루기가 먹통이 된다. showInactive()로 띄우므로 포커스는 안 뺏는다.
    alwaysOnTop: true, skipTaskbar: true, focusable: true, hasShadow: false,
    webPreferences: {
      preload: path.join(__dirname, 'toast-preload.js'),
      contextIsolation: true, nodeIntegration: false, sandbox: false,
      backgroundThrottling: false,
    },
  });
  try { toastWin.setAlwaysOnTop(true, 'screen-saver'); } catch (_) {}
  try { toastWin.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true }); } catch (_) {}
  toastWin.loadFile(path.join(__dirname, '..', 'renderer', 'toast.html'));
  toastWin.webContents.once('did-finish-load', () => sendToasts());
  toastWin.on('closed', () => { toastWin = null; });
  return toastWin;
}
function positionToastWin(height) {
  if (!toastWin || toastWin.isDestroyed()) return;
  const wa = screen.getPrimaryDisplay().workArea;
  // 창을 카드보다 크게 잡아 CSS box-shadow(그림자)가 창 경계에 잘리지 않게 한다.
  // 여백은 toast.html #stack 패딩과 반드시 일치: 카드 360 + 좌우 30씩 = 420, 하단 46.
  const PADR = 30, PADB = 46, W = 420;
  const H = Math.max(70, Math.min(Math.ceil(height || 140), wa.height - 24));
  // 우/하 여백만큼 x/y 보정 → 카드(그림자 제외)는 화면 코너에서 6px에 유지.
  toastWin.setBounds({ width: W, height: H, x: wa.x + wa.width - W - 6 + PADR, y: wa.y + wa.height - H - 6 + PADB });
}
function sendToasts() {
  if (toastWin && !toastWin.isDestroyed()) toastWin.webContents.send('toasts', toastItems);
}
function removeToast(id) {
  toastItems = toastItems.filter((t) => t.id !== id);
  if (!toastItems.length) { if (toastWin && !toastWin.isDestroyed()) toastWin.hide(); }
  else sendToasts();
}
function pushToast(payload) {
  if (!payload || payload.id == null) return;
  toastItems = [payload, ...toastItems.filter((t) => t.id !== payload.id)];
  const w = ensureToastWin();
  if (!w.isVisible()) w.showInactive();
  sendToasts();
}

ipcMain.on('notify', (_e, payload) => {
  let pushed = false;
  try { pushToast(payload); pushed = true; }
  catch (err) { console.error('[notify] custom toast failed:', String(err && err.message ? err.message : err)); }
  // 커스텀 토스트(디자인)가 성공하면 그걸 쓰고, 실패했을 때만 네이티브로 폴백.
  if (!pushed) nativeNotify(payload);
});
ipcMain.on('toast:action', (_e, p) => {
  const { type, id, min, height } = p || {};
  if (type === 'resize') { positionToastWin(height); if (toastWin && !toastWin.isVisible() && toastItems.length) toastWin.showInactive(); return; }
  const item = toastItems.find((t) => t.id === id);
  if (type === 'navigate') {
    if (item && item.navUrl) { try { shell.openExternal(item.navUrl); } catch (_) {} }
    removeToast(id);
  } else if (type === 'open' || type === 'join') {
    if (type === 'join' && item && item.videoLink) { try { shell.openExternal(item.videoLink); } catch (_) {} }
    if (item && item.eventId != null) showMainThen((w) => w.webContents.send('open:event', item.eventId));
    else showMainThen(() => {});
    removeToast(id);
  } else if (type === 'snooze') {
    if (item && mainWindow && !mainWindow.isDestroyed()) mainWindow.webContents.send('toast:snooze', { eventId: item.eventId, min, kind: item.kind });
    removeToast(id);
  } else if (type === 'close') {
    removeToast(id);
  } else if (type === 'closeAll') {
    toastItems = []; sendToasts(); if (toastWin && !toastWin.isDestroyed()) toastWin.hide();
  }
});

// ----- Google 캘린더 연동 (renderer → invoke/handle) -----
// 에러는 { error: code } 형태로 직렬화해 렌더러에서 분기 처리.
ipcMain.handle('google:connect', async (_e, opts) => {
  try {
    return await googleCalendar.connect(opts);
  } catch (e) {
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('google:disconnect', (_e, accountId) => googleCalendar.disconnect(accountId));
ipcMain.handle('google:status', () => googleCalendar.getStatus());
ipcMain.handle('google:accounts', () => { try { return { accounts: googleCalendar.listAccounts() }; } catch (e) { return { error: String(e.message || e) }; } });
ipcMain.handle('google:listEvents', async (_e, range) => {
  try {
    const events = await googleCalendar.listEvents(range || {});
    dlog(`[google] listEvents → ${events.length}건 조회 (범위 ${range && range.timeMin} ~ ${range && range.timeMax})`);
    if (events[0]) dlog('[google] 첫 일정 예시:', JSON.stringify(events[0]));
    return { events };
  } catch (e) {
    console.error('[google] listEvents 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('google:createEvent', async (_e, { payload, calendarId, accountId }) => {
  try {
    const event = await googleCalendar.createEvent(payload || {}, calendarId, accountId);
    dlog('[google] createEvent →', event.id);
    return { event };
  } catch (e) {
    console.error('[google] createEvent 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('google:updateEvent', async (_e, { id, payload, calendarId, accountId }) => {
  try {
    const event = await googleCalendar.updateEvent(id, payload || {}, calendarId, accountId);
    dlog('[google] updateEvent →', event.id);
    return { event };
  } catch (e) {
    console.error('[google] updateEvent 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('google:deleteEvent', async (_e, { id, calendarId, accountId }) => {
  try {
    await googleCalendar.deleteEvent(id, calendarId, accountId);
    dlog('[google] deleteEvent →', id);
    return { ok: true };
  } catch (e) {
    console.error('[google] deleteEvent 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
// ----- 공휴일(내재화)·음력 — 달력 장식 데이터(일정 파이프라인과 무관) -----
ipcMain.handle('holidays:get', async () => {
  try {
    const holidays = require('./holidays');
    // 로컬 최선본을 즉시 반환하고, 오래됐으면 백그라운드 갱신 → 완료 시 브로드캐스트
    holidays.refreshIfStale().then((updated) => {
      if (!updated) return;
      const fresh = holidays.getAll();
      BrowserWindow.getAllWindows().forEach((w) => { try { w.webContents.send('holidays:updated', fresh); } catch (_) {} });
    }).catch(() => {});
    return holidays.getAll();
  } catch (e) { return { error: String((e && e.message) || e) }; }
});
ipcMain.handle('lunar:range', (_e, p) => {
  try { return { lunar: require('./lunar').lunarRange(p || {}) }; }
  catch (e) { return { error: String((e && e.message) || e) }; }
});

// ----- Google Tasks(할 일) — 기존 계정 토큰에 tasks 권한 없으면 NEED_RECONSENT 로 정규화 -----
// 스코프 부족과 토큰 사망(invalid_grant)은 원인은 달라도 «사용자가 할 일»이 같다 — 계정 다시 연결.
//   같은 배너로 안내한다. 이걸 일반 오류로 흘리면 「할 일이 없습니다」로만 보여 원인을 알 수 없다.
const _gtErr = (e) => ({ error: (googleTasks.isScopeErr(e) || googleTasks.isAuthErr(e)) ? 'NEED_RECONSENT' : String((e && e.message) || e) });
ipcMain.handle('gtasks:all', async (_e, p) => {
  try { const r = await googleTasks.listAll(p && p.accountId); dlog(`[gtasks] all → 목록 ${r.lists.length}·할일 ${r.tasks.length}`); return r; }
  catch (e) { console.error('[gtasks] all 오류:', e.message || e); return _gtErr(e); }
});
ipcMain.handle('gtasks:insert', async (_e, p) => {
  try { return await googleTasks.insertTask(p || {}); }
  catch (e) { console.error('[gtasks] insert 오류:', e.message || e); return _gtErr(e); }
});
ipcMain.handle('gtasks:patch', async (_e, p) => {
  try { return await googleTasks.patchTask(p || {}); }
  catch (e) { console.error('[gtasks] patch 오류:', e.message || e); return _gtErr(e); }
});
ipcMain.handle('gtasks:delete', async (_e, p) => {
  try { return await googleTasks.deleteTask(p || {}); }
  catch (e) { console.error('[gtasks] delete 오류:', e.message || e); return _gtErr(e); }
});
ipcMain.handle('gtasks:listCreate', async (_e, p) => {
  try { return await googleTasks.insertList(p || {}); }
  catch (e) { console.error('[gtasks] listCreate 오류:', e.message || e); return _gtErr(e); }
});
ipcMain.handle('gtasks:listRename', async (_e, p) => {
  try { return await googleTasks.patchList(p || {}); }
  catch (e) { console.error('[gtasks] listRename 오류:', e.message || e); return _gtErr(e); }
});

ipcMain.handle('google:listCalendars', async (_e, accountId) => {
  try {
    const calendars = await googleCalendar.listCalendars(accountId);
    dlog(`[google] listCalendars → ${calendars.length}개`);
    return { calendars };
  } catch (e) {
    console.error('[google] listCalendars 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('google:getColors', async (_e, accountId) => {
  try { return { colors: await googleCalendar.getColors(accountId) }; }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('google:setEventColor', async (_e, { id, calendarId, accountId, colorId }) => {
  try { return { event: await googleCalendar.setEventColor(id, calendarId, accountId, colorId) }; }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('google:respondEvent', async (_e, { calendarId, eventId, response, accountId }) => {
  try {
    const event = await googleCalendar.respondEvent(calendarId, eventId, response, accountId);
    dlog('[google] respondEvent →', eventId, response);
    return { event };
  } catch (e) {
    console.error('[google] respondEvent 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});

// ----- Notion 연동 (renderer → invoke/handle) — Phase 1: 인증 + 발견 -----
// 에러는 { error: code } 형태로 직렬화해 렌더러에서 분기 처리(google 블록과 동일 패턴).
ipcMain.handle('notion:connect', async () => {
  try {
    return await notion.connect();
  } catch (e) {
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('notion:disconnect', (_e, accountId) => notion.disconnect(accountId));
ipcMain.handle('notion:status', () => notion.getStatus());
ipcMain.handle('notion:accounts', () => { try { return { accounts: notion.listAccounts() }; } catch (e) { return { error: String(e.message || e) }; } });
ipcMain.handle('notion:listDatabases', async (_e, accountId) => {
  try {
    const databases = await notion.listDatabases(accountId);
    dlog(`[notion] listDatabases → ${databases.length}개 data source`);
    if (databases[0]) dlog('[notion] 첫 data source 예시:', JSON.stringify(databases[0]));
    return { databases };
  } catch (e) {
    console.error('[notion] listDatabases 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('notion:pageContent', async (_e, { pageId, accountId }) => {
  try { return { content: await notion.getPageContent(pageId, accountId) }; }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('notion:createEvent', async (_e, { payload, dataSourceId, accountId }) => {
  try {
    const event = await notion.createEvent(payload || {}, dataSourceId, accountId);
    dlog('[notion] createEvent →', event.id);
    return { event };
  } catch (e) {
    console.error('[notion] createEvent 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('notion:updateEvent', async (_e, { id, payload, dataSourceId, accountId }) => {
  try {
    const event = await notion.updateEvent(id, payload || {}, dataSourceId, accountId);
    dlog('[notion] updateEvent →', event.id);
    return { event };
  } catch (e) {
    console.error('[notion] updateEvent 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('notion:deleteEvent', async (_e, { id, accountId }) => {
  try {
    await notion.deleteEvent(id, accountId);
    dlog('[notion] deleteEvent(archive) →', id);
    return { ok: true };
  } catch (e) {
    console.error('[notion] deleteEvent 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('notion:sources', (_e, accountId) => { try { return { sources: notion.getSources(accountId) }; } catch (e) { return { error: String(e.message || e) }; } });
ipcMain.handle('notion:saveMapping', (_e, source) => { try { return { source: notion.saveMapping(source) }; } catch (e) { return { error: String(e.message || e) }; } });
ipcMain.handle('notion:removeSource', (_e, dataSourceId) => { try { return notion.removeSource(dataSourceId); } catch (e) { return { error: String(e.message || e) }; } });
ipcMain.handle('notion:listEvents', async (_e, range) => {
  try {
    const events = await notion.listEvents(range || {});
    dlog(`[notion] listEvents → ${events.length}건 조회 (범위 ${range && range.timeMin} ~ ${range && range.timeMax})`);
    if (events[0]) dlog('[notion] 첫 일정 예시:', JSON.stringify(events[0]));
    return { events };
  } catch (e) {
    console.error('[notion] listEvents 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});

// ----- Microsoft 365 (Graph) 연동 -----
ipcMain.handle('ms:connect', async () => {
  try {
    return await msGraph.connect();
  } catch (e) {
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('ms:disconnect', (_e, accountId) => msGraph.disconnect(accountId));
ipcMain.handle('ms:status', () => msGraph.getStatus());
ipcMain.handle('ms:accounts', () => { try { return { accounts: msGraph.listAccounts() }; } catch (e) { return { error: String(e.message || e) }; } });
ipcMain.handle('ms:listEvents', async (_e, range) => {
  try {
    const events = await msGraph.listEvents(range || {});
    dlog(`[ms] listEvents → ${events.length}건`);
    return { events };
  } catch (e) {
    console.error('[ms] listEvents 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('ms:listCalendars', async (_e, accountId) => {
  try { return { calendars: await msGraph.listCalendars(accountId) }; }
  catch (e) { return { error: e.message || String(e), calendars: [] }; }
});
ipcMain.handle('ms:createEvent', async (_e, { payload, accountId, target }) => {
  try {
    return { event: await msGraph.createEvent(payload || {}, accountId, target) };
  } catch (e) {
    console.error('[ms] createEvent 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('ms:updateEvent', async (_e, { id, payload, accountId, target }) => {
  try {
    return { event: await msGraph.updateEvent(id, payload || {}, accountId, target) };
  } catch (e) {
    console.error('[ms] updateEvent 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('ms:deleteEvent', async (_e, { id, accountId, target }) => {
  try {
    await msGraph.deleteEvent(id, accountId, target);
    return { ok: true };
  } catch (e) {
    console.error('[ms] deleteEvent 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('ms:respondEvent', async (_e, { eventId, response, accountId }) => {
  try {
    await msGraph.respondEvent(eventId, response, accountId);
    return { ok: true };
  } catch (e) {
    console.error('[ms] respondEvent 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
ipcMain.handle('ms:getCategories', async (_e, accountId) => {
  try { return { categories: await msGraph.getCategories(accountId) }; }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('ms:createCategory', async (_e, { accountId, displayName, color }) => {
  try { return { category: await msGraph.createCategory(accountId, displayName, color) }; }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('ms:setEventColor', async (_e, { id, accountId, categories }) => {
  try { return { event: await msGraph.setEventColor(id, accountId, categories) }; }
  catch (e) { return { error: e.message || String(e) }; }
});

// ----- ICS(iCalendar) 구독 (범용 · 읽기 전용) -----
ipcMain.handle('ics:list', () => {
  try { return { subs: ics.listSubs() }; }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('ics:add', (_e, payload) => {
  try { return { sub: ics.addSub(payload || {}) }; }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('ics:remove', (_e, id) => {
  try { return ics.removeSub(id); }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('ics:update', (_e, { id, patch }) => {
  try { return ics.updateSub(id, patch || {}); }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('ics:events', async (_e, range) => {
  try {
    const results = await ics.eventsForRange(range || {});
    dlog(`[ics] events → ${results.length}개 구독, 총 ${results.reduce((n, r) => n + r.events.length, 0)}건`);
    return { results };
  } catch (e) {
    console.error('[ics] events 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});

// ----- CalDAV(Apple iCloud) 구독 (Phase 1 · 읽기 전용) -----
ipcMain.handle('caldav:list', () => {
  try { return { accounts: caldav.listAccounts(), encrypted: caldav.encAvailable() }; }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('caldav:add', async (_e, payload) => {
  try { return await caldav.addAccount(payload || {}); }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('caldav:remove', (_e, id) => {
  try { return caldav.removeAccount(id); }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('caldav:update', (_e, { id, patch }) => {
  try { return caldav.updateAccount(id, patch || {}); }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('caldav:events', async (_e, range) => {
  try {
    const results = await caldav.eventsForRange(range || {});
    dlog(`[caldav] events → ${results.length}개 캘린더, 총 ${results.reduce((n, r) => n + r.events.length, 0)}건`);
    return { results };
  } catch (e) {
    console.error('[caldav] events 오류:', e.message || e);
    return { error: e.message || String(e) };
  }
});
// 저장된 계정 캘린더 목록 재탐색(앱 시작 시)
ipcMain.handle('caldav:refresh', async () => {
  try { return { accounts: await caldav.rediscoverAll(), encrypted: caldav.encAvailable() }; }
  catch (e) { return { error: e.message || String(e) }; }
});
// 쓰기(Phase 2): 생성/수정·삭제·캘린더 색(PROPPATCH)
ipcMain.handle('caldav:put', async (_e, { accountId, calUrl, spec, opts }) => {
  try { return await caldav.putEvent(accountId, calUrl, spec || {}, opts || {}); }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('caldav:delete', async (_e, { accountId, calUrl, href, etag }) => {
  try { return await caldav.deleteEvent(accountId, calUrl, href, etag); }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('caldav:respond', async (_e, { accountId, calUrl, href, etag, status }) => {
  try { return await caldav.respondEvent(accountId, calUrl, href, etag, status); }
  catch (e) { return { error: e.message || String(e) }; }
});
ipcMain.handle('caldav:setColor', async (_e, { accountId, calUrl, hex }) => {
  try { return await caldav.setCalendarColor(accountId, calUrl, hex); }
  catch (e) { return { error: e.message || String(e) }; }
});
// 앱 암호 생성 페이지 열기(온보딩). provider별 발급 페이지 분기.
ipcMain.handle('caldav:openAppPw', (_e, provider) => {
  try {
    const url = provider === 'works'
      ? 'https://common.worksmobile.com/security-settings'    // 네이버웍스: 보안설정 > 외부 앱 비밀번호
      : provider === 'naver'
      ? 'https://nid.naver.com/user2/help/myInfoV2?m=viewSecurity' // 네이버: 내정보>보안설정(구 /user2/security는 404). 로그인 후 2단계 인증>애플리케이션 비밀번호
      : 'https://account.apple.com/account/manage';          // 애플: 앱 전용 암호
    shell.openExternal(url); return { ok: true };
  }
  catch (e) { return { ok: false, error: e.message || String(e) }; }
});

// ----- 카카오 지도: 장소 검색·지오코딩·SDK 키 -----
ipcMain.handle('kakao:search', async (_e, query) => {
  try { return await kakao.search(query); }
  catch (e) { return { error: e.message || String(e), results: [] }; }
});
ipcMain.handle('kakao:geocode', async (_e, query) => {
  try { return await kakao.geocode(query); }
  catch (e) { return { ok: false, error: e.message || String(e) }; }
});
ipcMain.handle('kakao:jsKey', () => {
  try { return { key: kakao.jsKey() }; }
  catch (e) { return { key: '', error: e.message || String(e) }; }
});
ipcMain.handle('map:tile', async (_e, { z, x, y, dark, noLabels }) => {
  try { return await maptiles.tile(z, x, y, dark, noLabels); }
  catch (e) { return { ok: false, error: e.message || String(e) }; }
});
ipcMain.handle('map:route', async (_e, { oLat, oLng, dLat, dLng }) => {
  try { return await kakao.route(oLat, oLng, dLat, dLng); }
  catch (e) { return { ok: false, error: e.message || String(e) }; }
});

// ----- 데스크탑 위젯 -----
ipcMain.handle('widget:open', (_e, arg) => { try { widgets.openWidget(arg && arg.theme, arg && arg.accent); return { ok: true }; } catch (e) { return { error: String(e.message || e) }; } });
ipcMain.handle('widget:close', (_e, id) => { widgets.closeWidget(id); return { ok: true }; });
ipcMain.handle('widget:status', () => ({ enabled: widgets.isEnabled(), kind: widgets.currentKind(), locked: widgets.isLocked(), bgA: widgets.currentBgA(), flat: widgets.currentFlat(), bgColor: widgets.currentBgColor() }));
ipcMain.handle('widget:setEnabled', (_e, arg) => { try { widgets.setEnabled(!!(arg && arg.on), arg && arg.theme, arg && arg.accent); return { enabled: widgets.isEnabled() }; } catch (e) { return { error: String(e.message || e) }; } });
ipcMain.handle('widget:setOpacity', (_e, { id, value }) => { widgets.setWidgetOpacity(id, value); return { ok: true }; });
ipcMain.handle('widget:setBgA', (_e, { id, value }) => { widgets.setWidgetBgA(id, value); return { ok: true }; });
ipcMain.handle('widget:setStyle', (_e, { id, style }) => { widgets.setWidgetStyle(id, style || {}); return { ok: true }; });
ipcMain.handle('widget:setLock', (_e, { id, on }) => { widgets.setWidgetLock(id, on); return { ok: true }; });
// 위젯 피드: 위젯이 요청 → 메인창(렌더러)에 전달 / 앱이 push → 모든 위젯에 브로드캐스트
ipcMain.handle('widget:requestFeed', () => { if (mainWindow && !mainWindow.isDestroyed()) mainWindow.webContents.send('widget:requestFeed'); return { ok: true }; });
ipcMain.handle('widget:pushFeed', (_e, feed) => { widgets.broadcastFeed(feed); return { ok: true }; });
// 위젯 종류 전환(위젯 컨트롤/설정 공용) — 위젯 반영 + 메인창(설정 UI)에도 통지해 동기화
ipcMain.handle('widget:setKind', (_e, { kind }) => { widgets.setWidgetKind(null, kind); if (mainWindow && !mainWindow.isDestroyed()) mainWindow.webContents.send('widget:kind', kind); return { ok: true }; });
// 미니캘린더 날짜 클릭 → 앱을 그 날짜로 이동
ipcMain.handle('widget:openDate', (_e, date) => { showMainThen((w) => w.webContents.send('open:date', date || null)); return { ok: true }; });
ipcMain.handle('widget:update', (_e, { id, patch }) => { widgets.updateInst(id, patch || {}); return { ok: true }; });
// 위젯에서 일정 클릭 → 메인 창 포커스 + 상세 열기 / 빈 곳 → 새 일정
ipcMain.handle('widget:focusEvent', (_e, eventId) => {
  showMainThen((w) => w.webContents.send('open:event', eventId));
});
ipcMain.handle('widget:newEvent', (_e, date) => {
  showMainThen((w) => w.webContents.send('open:create', date || null));
});

// ----- UI 설정 영속(로밍 userData 미러) -----
// 부팅 hydrate 는 state 평가 전에 동기적으로 값을 읽어야 하므로 sendSync 를 쓴다(시작 1회, 소용량).
ipcMain.on('settings:snapshot', (e) => { try { e.returnValue = settingsStore.get('kv') || {}; } catch (_) { e.returnValue = {}; } });
ipcMain.handle('settings:set', (_e, { key, value }) => {
  try { const kv = settingsStore.get('kv') || {}; kv[key] = value; settingsStore.set('kv', kv); return { ok: true }; }
  catch (err) { return { error: String((err && err.message) || err) }; }
});
ipcMain.handle('settings:delete', (_e, key) => {
  try { const kv = settingsStore.get('kv') || {}; delete kv[key]; settingsStore.set('kv', kv); return { ok: true }; }
  catch (err) { return { error: String((err && err.message) || err) }; }
});

// ----- 일정 표시 캐시(오프라인 즉시 로딩) -----
// localStorage 는 Chromium 이 디스크 flush 를 지연/유실할 수 있어(급종료·크래시·프로필 정리),
// 캐시를 파일로 즉시 기록한다. sendSync 로 저장까지 동기 완료 → 어떤 종료에도 최신본이 남는다.
const _eventCacheFile = () => path.join(app.getPath('userData'), 'event-cache.json');
ipcMain.on('eventcache:load', (e) => {
  try { e.returnValue = fs.readFileSync(_eventCacheFile(), 'utf8'); }
  catch (_) { e.returnValue = null; }
});
ipcMain.on('eventcache:save', (e, json) => {
  try {
    const p = _eventCacheFile(), tmp = p + '.tmp';
    fs.writeFileSync(tmp, String(json || ''), 'utf8'); fs.renameSync(tmp, p);   // 원자적 교체(즉시 flush)
    e.returnValue = { ok: true };
  } catch (err) { e.returnValue = { error: String((err && err.message) || err) }; }
});

// ----- 공유 할 일 (메인↔위젯 실시간 동기화) -----
ipcMain.handle('todos:get', () => dataStore.get('todos') || []);
ipcMain.handle('todos:set', (_e, list) => {
  const arr = Array.isArray(list) ? list : [];
  dataStore.set('todos', arr);
  BrowserWindow.getAllWindows().forEach((w) => { try { w.webContents.send('todos:changed', arr); } catch (_) {} });
  return { ok: true };
});

// ── 단일 인스턴스 — 창 X 는 «트레이로 숨김»이라 이 잠금이 없으면 두 벌이 겹쳐 돈다 ──
//   겹치면 electron-store 파일(토큰·설정·할 일)을 둘이 나눠 쓰다가 나중에 저장한 쪽이 상대의
//   변경을 통째로 덮는다. 개발 중 재실행에서도, 사용자가 시작메뉴로 두 번 띄워도 똑같이 난다.
//   이미 떠 있으면 그 창을 살려 주고 새 프로세스는 조용히 물러난다.
if (!app.requestSingleInstanceLock()) {
  app.quit();
} else {
  app.on('second-instance', () => showMainThen(() => {}));
}

app.whenReady().then(async () => {
  // Windows 데스크탑 알림이 올바른 앱 이름으로 표시되도록 AppUserModelID 설정
  if (process.platform === 'win32') app.setAppUserModelId('com.planb.calendar');
  // 회사 프록시 자동 탐지·적용(Google·MS·Notion). 어떤 아웃바운드 호출보다 먼저.
  try { await require('./proxy').init(); } catch (e) { console.error('[proxy] init 실패:', (e && e.message) || e); }
  createWindow();
  createTray();          // 트레이 상주(백그라운드 알림)
  // 위젯 켜짐/꺼짐 변화(위젯 자체 X버튼 포함)를 설정 토글에 반영
  widgets.setNotifier((on) => { if (mainWindow && !mainWindow.isDestroyed()) mainWindow.webContents.send('widget:state', on); });
  // 위젯에서 배경화면 모드가 켜지면 메인 설정 토글도 동기화
  widgets.setLockNotifier((on) => { if (mainWindow && !mainWindow.isDestroyed()) mainWindow.webContents.send('widget:lockState', on); });
  widgets.restoreAll(); // 저장된 위젯 복원
  try { require('./updater').initAutoUpdate(() => mainWindow); } catch (e) { console.error('[updater] init 실패:', (e && e.message) || e); } // 자동 업데이트(패키지 앱에서만)
  try { require('./telemetry').reportStartup(); } catch (e) { console.error('[telemetry] 실패:', (e && e.message) || e); } // 익명 업데이트 통계(패키지 앱에서만)
  app.on('activate', () => {
    if (mainWindow && !mainWindow.isDestroyed()) { mainWindow.show(); mainWindow.focus(); }
    else if (BrowserWindow.getAllWindows().length === 0) createWindow();
  });
});
app.on('before-quit', () => { app.isQuitting = true; });

// ----- 로그인 시 자동 시작 -----
// Windows: setLoginItemSettings에 args를 넘기면, getLoginItemSettings도 동일한 args로
// 조회해야 openAtLogin이 올바르게 true로 보고됨(불일치 시 항상 false 반환되는 Electron 동작).
const AUTO_LAUNCH_ARGS = ['--hidden'];
ipcMain.handle('app:version', () => { try { return app.getVersion(); } catch (_) { return ''; } });
ipcMain.handle('app:getAutoLaunch', () => {
  try { return { on: app.getLoginItemSettings({ args: AUTO_LAUNCH_ARGS }).openAtLogin }; }
  catch (e) { return { on: false, error: String(e.message || e) }; }
});
ipcMain.handle('app:setAutoLaunch', (_e, on) => {
  try {
    app.setLoginItemSettings({ openAtLogin: !!on, openAsHidden: !!on, args: AUTO_LAUNCH_ARGS });
    return { on: app.getLoginItemSettings({ args: AUTO_LAUNCH_ARGS }).openAtLogin };
  } catch (e) { return { error: String(e.message || e) }; }
});

// 회사 프록시(설정 > 프록시): 수동 주소 조회/저장/연결테스트 → src/proxy.js
ipcMain.handle('proxy:get', () => { try { return require('./proxy').getConfig(); } catch (e) { return { error: String(e.message || e) }; } });
ipcMain.handle('proxy:set', (_e, url) => { try { return require('./proxy').setConfig(url); } catch (e) { return { error: String(e.message || e) }; } });
ipcMain.handle('proxy:test', (_e, url) => { try { return require('./proxy').testProxy(url); } catch (e) { return Promise.resolve({ ok: false, error: String(e.message || e) }); } });
app.on('window-all-closed', () => {
  // 트레이 상주: 창이 다 닫혀도 종료하지 않음(트레이 '종료'로만 종료).
  // 트레이가 없을 때만(예외 상황) 기존 동작 유지.
  if (process.platform !== 'darwin' && !tray) app.quit();
});
