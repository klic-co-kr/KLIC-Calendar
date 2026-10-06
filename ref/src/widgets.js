// 데스크탑 위젯 창 관리 — 메인 창과 별개의 프레임리스 BrowserWindow.
// 인스턴스(뷰·테마·고정·위치/크기)를 electron-store에 영속화하고 앱 시작 시 복원.
const { BrowserWindow, screen } = require('electron');
const path = require('path');
const Store = require('electron-store');

const store = new Store({ name: 'widgets' });
const KEY = 'instances';
const windows = new Map(); // id -> BrowserWindow

// 위젯 켜짐/꺼짐이 바뀔 때 메인 창 토글을 동기화하기 위한 알림 콜백(main.js에서 등록).
let notify = () => {};
function setNotifier(fn) { notify = typeof fn === 'function' ? fn : () => {}; }
// 배경화면 모드(잠금) 상태가 바뀔 때 메인 설정 UI를 동기화하기 위한 알림 콜백.
let lockNotify = () => {};
function setLockNotifier(fn) { lockNotify = typeof fn === 'function' ? fn : () => {}; }
// 열려 있는 (단일) 위젯 창을 반환. id가 없으면 첫 창.
function firstWindow(id) {
  if (id) return windows.get(id);
  for (const w of windows.values()) { if (w && !w.isDestroyed()) return w; }
  return null;
}
// 저장된 (단일) 위젯이 배경화면 모드인지.
function isLocked() { const l = load(); return !!(l[0] && l[0].locked); }

// 통합 위젯 하나(좌 아젠다 + 우 월달력) 기본/최소 크기.
const DEFAULTS = { w: 620, h: 400, minW: 460, minH: 300 };

function load() { return store.get(KEY) || []; }
function save(list) { store.set(KEY, list); }
function genId() { return 'w_' + Math.random().toString(36).slice(2, 9); }
function debounce(fn, ms) { let t; return (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; }

// 멀티 모니터: 저장된 좌표가 화면 밖이면 가장 가까운 디스플레이 작업영역으로 보정
function clampToScreen(b) {
  if (!b || b.x == null || b.y == null) return b;
  try {
    const disp = screen.getDisplayMatching({ x: b.x, y: b.y, width: b.w || 300, height: b.h || 360 }) || screen.getPrimaryDisplay();
    const wa = disp.workArea;
    let { x, y, w, h } = b;
    w = Math.min(w || 300, wa.width); h = Math.min(h || 360, wa.height);
    x = Math.max(wa.x, Math.min(x, wa.x + wa.width - w));
    y = Math.max(wa.y, Math.min(y, wa.y + wa.height - h));
    return { x, y, w, h };
  } catch (_) { return b; }
}

function updateInst(id, patch) {
  const list = load(); const i = list.find((x) => x.id === id);
  if (i) { Object.assign(i, patch); save(list); }
}

function createWidgetWindow(inst) {
  const d = DEFAULTS;
  const b = clampToScreen(inst.bounds) || {};
  const win = new BrowserWindow({
    width: b.w || d.w, height: b.h || d.h,
    x: (b.x != null ? b.x : undefined), y: (b.y != null ? b.y : undefined),
    minWidth: d.minW, minHeight: d.minH,
    frame: false, resizable: true, skipTaskbar: true,
    transparent: true, hasShadow: false, // 라운드 코너를 투명하게(창 배경색이 코너에 비치지 않게)
    // 기본은 항상 위. 배경화면 모드(locked)면 뒤로 물러남(아래 setIgnoreMouseEvents로 클릭도 통과).
    alwaysOnTop: !inst.locked, fullscreenable: false, maximizable: false, minimizable: false,
    backgroundColor: '#00000000', show: false,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true, nodeIntegration: false, sandbox: false,
    },
  });
  win.loadFile(path.join(__dirname, '..', 'renderer', 'widget.html'), {
    query: { id: inst.id, view: 'planb', kind: inst.kind || 'month', theme: inst.theme || 'light', accent: inst.accent || '',
      locked: inst.locked ? '1' : '0', bgA: String(inst.bgA != null ? inst.bgA : 86), opacity: String(inst.opacity != null ? inst.opacity : 1),
      flat: inst.flat ? '1' : '0', bgColor: inst.bgColor || '#FFFFFF' },
  });
  // 투명도 = 창 전체 opacity(배경+내용). CSS 알파는 투명창에서 회색 렌더 문제 있어 setOpacity로 처리.
  try { win.setOpacity(typeof inst.opacity === 'number' ? Math.max(0.1, Math.min(1, inst.opacity)) : 1); } catch (_) {}
  // 배경화면 모드(locked) 복원: 마우스 통과 + 이동/리사이즈 차단(alwaysOnTop은 위 생성옵션에서 처리).
  try { win.setIgnoreMouseEvents(!!inst.locked); win.setMovable(!inst.locked); win.setResizable(!inst.locked); } catch (_) {}
  win.once('ready-to-show', () => win.show());

  const persist = debounce(() => {
    if (win.isDestroyed()) return;
    const r = win.getBounds();
    updateInst(inst.id, { bounds: { x: r.x, y: r.y, w: r.width, h: r.height } });
  }, 400);
  win.on('move', persist);
  win.on('resize', persist);
  win.on('closed', () => windows.delete(inst.id));

  windows.set(inst.id, win);
  return win;
}

// 통합 위젯은 단일 인스턴스: 이미 열려 있으면 포커스, 아니면 (저장분 재사용해) 생성.
function openWidget(theme, accent) {
  for (const w of windows.values()) { if (w && !w.isDestroyed()) { w.show(); w.focus(); return; } }
  const list = load();
  const inst = list[0] || { id: genId(), locked: false, bounds: null };
  inst.view = 'planb';
  if (theme) inst.theme = theme;
  if (!inst.theme) inst.theme = 'light';
  if (accent) inst.accent = accent;
  save([inst]); // 옛 다중 위젯(월/주/일 등) 정리 → 단일 통합 위젯
  createWidgetWindow(inst);
  notify(true);
  return inst;
}

function closeWidget(id) {
  const w = windows.get(id);
  if (w && !w.isDestroyed()) w.close();
  save(load().filter((i) => i.id !== id));
  notify(isEnabled());
}

// 저장된 인스턴스가 있으면 "사용 중"(앱 시작 시 복원됨) → 설정 토글의 진실 소스.
function isEnabled() { return load().length > 0; }

// 설정의 "위젯 사용하기" 토글: 켜면 열고(영속·재시작 복원), 끄면 모두 닫고 저장분 제거.
function setEnabled(on, theme, accent) {
  if (on) {
    openWidget(theme, accent);
  } else {
    for (const w of windows.values()) { if (w && !w.isDestroyed()) w.close(); }
    windows.clear();
    save([]);
    notify(false);
  }
  return isEnabled();
}

// 위젯 종류(월/미니/아젠다) 전환 — 단일 위젯이라 저장분 전체에 반영 + 열린 창에 통지
function setWidgetKind(id, kind) {
  const k = ['month', 'mini', 'agenda'].includes(kind) ? kind : 'month';
  save(load().map((i) => ({ ...i, kind: k })));
  for (const w of windows.values()) { if (w && !w.isDestroyed()) { try { w.webContents.send('widget:kind', k); } catch (_) {} } }
}
function currentKind() { const l = load(); return (l[0] && l[0].kind) || 'month'; }

// 배경화면 모드(잠금) 토글 + 영속. 켜면 마우스가 위젯을 통과(클릭·호버 무반응)하고 다른 창 뒤로
// 물러나 바탕화면처럼 동작한다. 켜진 뒤엔 위젯을 클릭할 수 없으므로 해제는 메인 앱 설정에서 한다.
// id가 없으면 열려 있는 (단일) 위젯에 적용.
function setWidgetLock(id, on) {
  const w = firstWindow(id);
  if (w && !w.isDestroyed()) { try {
    w.setIgnoreMouseEvents(!!on);   // 배경모드=마우스 이벤트 통과
    w.setAlwaysOnTop(!on);          // 배경모드=뒤로 물러남
    w.setMovable(!on); w.setResizable(!on);
    w.webContents.send('widget:locked', !!on);   // 위젯 UI(이동버튼·닫기) 숨김/표시 — 배경모드는 클릭 통과라 어차피 무반응
  } catch (_) {} }
  const l = load(); if (l[0]) { l[0].locked = !!on; save(l); }
  lockNotify(!!on);
}

// 앱(렌더러)이 보낸 '필터·색 적용된' 이벤트 피드를 모든 위젯 창으로 브로드캐스트
function broadcastFeed(feed) {
  for (const w of windows.values()) {
    if (w && !w.isDestroyed()) { try { w.webContents.send('widget:feed', feed); } catch (_) {} }
  }
}

// 배경 틴트 투명도(--bgA, 20~100%) 설정 + 영속. 설정 > 위젯 슬라이더에서 조절 → 열린 위젯에 통지.
function setWidgetBgA(id, value) {
  const v = Math.max(20, Math.min(100, parseInt(value, 10) || 86));
  const w = firstWindow(id);
  if (w && !w.isDestroyed()) { try { w.webContents.send('widget:bgA', v); } catch (_) {} }
  const l = load(); if (l[0]) { l[0].bgA = v; save(l); }
}
function currentBgA() { const l = load(); return (l[0] && l[0].bgA != null) ? l[0].bgA : 86; }

// 단색 모드(flat) + 배경색 설정 + 영속. 열린 위젯에 실시간 통지.
function setWidgetStyle(id, style) {
  const flat = !!(style && style.flat);
  const bgColor = (style && style.bgColor) || '#FFFFFF';
  const w = firstWindow(id);
  if (w && !w.isDestroyed()) { try { w.webContents.send('widget:style', { flat, bgColor }); } catch (_) {} }
  const l = load(); if (l[0]) { l[0].flat = flat; l[0].bgColor = bgColor; save(l); }
}
function currentFlat() { const l = load(); return !!(l[0] && l[0].flat); }
function currentBgColor() { const l = load(); return (l[0] && l[0].bgColor) || '#FFFFFF'; }

// 투명도(창 전체 opacity 0.1~1.0) 설정 + 영속
function setWidgetOpacity(id, value) {
  const v = Math.max(0.1, Math.min(1, Number(value) || 1));
  const w = windows.get(id);
  if (w && !w.isDestroyed()) { try { w.setOpacity(v); } catch (_) {} }
  updateInst(id, { opacity: v });
}

// 앱 시작 시 저장된 (단일) 위젯 복원. 옛 다중 인스턴스는 첫 것만 통합으로 복원.
function restoreAll() {
  const list = load();
  if (!list.length) return;
  const inst = list[0];
  inst.view = 'planb';
  save([inst]);
  createWidgetWindow(inst);
}

module.exports = { openWidget, closeWidget, setWidgetOpacity, setWidgetBgA, currentBgA, setWidgetStyle, currentFlat, currentBgColor, setWidgetKind, setWidgetLock, isLocked, currentKind, broadcastFeed, updateInst, restoreAll, isEnabled, setEnabled, setNotifier, setLockNotifier };
