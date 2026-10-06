const { contextBridge, ipcRenderer } = require('electron');

// 커스텀 알림 창(toast.html) ↔ 메인
contextBridge.exposeInMainWorld('toastAPI', {
  // 메인 → 창: 현재 표시할 토스트 목록
  onToasts: (cb) => ipcRenderer.on('toasts', (_e, items) => cb(items)),
  // 창 → 메인: 버튼/타이머 동작 ({type:'open'|'join'|'snooze'|'close'|'closeAll'|'resize', id, min, height})
  action: (p) => ipcRenderer.send('toast:action', p),
});
