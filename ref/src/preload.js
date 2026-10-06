const { contextBridge, ipcRenderer } = require('electron');

// 렌더러(캘린더 UI)에서 window.electronAPI 로 접근.
// 타이틀바의 최소화 / 최대화 / 닫기 버튼이 이 API를 호출합니다.
contextBridge.exposeInMainWorld('electronAPI', {
  minimize: () => ipcRenderer.send('win:minimize'),
  maximize: () => ipcRenderer.send('win:maximize'),
  close: () => ipcRenderer.send('win:close'),

  // Google 캘린더 연동
  google: {
    connect: (opts) => ipcRenderer.invoke('google:connect', opts),   // {withTasks} — 할 일 범위는 옵트인
    disconnect: (accountId) => ipcRenderer.invoke('google:disconnect', accountId),
    status: () => ipcRenderer.invoke('google:status'),
    accounts: () => ipcRenderer.invoke('google:accounts'),
    listEvents: (range) => ipcRenderer.invoke('google:listEvents', range),
    listCalendars: (accountId) => ipcRenderer.invoke('google:listCalendars', accountId),
    createEvent: (payload, calendarId, accountId) => ipcRenderer.invoke('google:createEvent', { payload, calendarId, accountId }),
    updateEvent: (id, payload, calendarId, accountId) => ipcRenderer.invoke('google:updateEvent', { id, payload, calendarId, accountId }),
    deleteEvent: (id, calendarId, accountId) => ipcRenderer.invoke('google:deleteEvent', { id, calendarId, accountId }),
    getColors: (accountId) => ipcRenderer.invoke('google:getColors', accountId),
    setEventColor: (id, calendarId, accountId, colorId) => ipcRenderer.invoke('google:setEventColor', { id, calendarId, accountId, colorId }),
    respondEvent: (calendarId, eventId, response, accountId) => ipcRenderer.invoke('google:respondEvent', { calendarId, eventId, response, accountId })
  },

  // 공휴일(내재화)·음력 — 달력 장식 데이터
  holidays: {
    get: () => ipcRenderer.invoke('holidays:get'),
    onUpdated: (cb) => ipcRenderer.on('holidays:updated', (_e, data) => cb(data))
  },
  lunar: {
    range: (p) => ipcRenderer.invoke('lunar:range', p)
  },

  // Google Tasks(할 일) — 패널 양방향 동기화 + 캘린더 종일 표시
  gtasks: {
    all: (p) => ipcRenderer.invoke('gtasks:all', p),
    insert: (p) => ipcRenderer.invoke('gtasks:insert', p),
    patch: (p) => ipcRenderer.invoke('gtasks:patch', p),
    remove: (p) => ipcRenderer.invoke('gtasks:delete', p),
    listCreate: (p) => ipcRenderer.invoke('gtasks:listCreate', p),
    listRename: (p) => ipcRenderer.invoke('gtasks:listRename', p)
  },

  // Notion 연동 (Phase 1: 인증·발견 / Phase 2: 매핑·조회)
  notion: {
    connect: () => ipcRenderer.invoke('notion:connect'),
    disconnect: (accountId) => ipcRenderer.invoke('notion:disconnect', accountId),
    status: () => ipcRenderer.invoke('notion:status'),
    accounts: () => ipcRenderer.invoke('notion:accounts'),
    listDatabases: (accountId) => ipcRenderer.invoke('notion:listDatabases', accountId),
    sources: (accountId) => ipcRenderer.invoke('notion:sources', accountId),
    pageContent: (pageId, accountId) => ipcRenderer.invoke('notion:pageContent', { pageId, accountId }),
    createEvent: (payload, dataSourceId, accountId) => ipcRenderer.invoke('notion:createEvent', { payload, dataSourceId, accountId }),
    updateEvent: (id, payload, dataSourceId, accountId) => ipcRenderer.invoke('notion:updateEvent', { id, payload, dataSourceId, accountId }),
    deleteEvent: (id, accountId) => ipcRenderer.invoke('notion:deleteEvent', { id, accountId }),
    saveMapping: (source) => ipcRenderer.invoke('notion:saveMapping', source),
    removeSource: (dataSourceId) => ipcRenderer.invoke('notion:removeSource', dataSourceId),
    listEvents: (range) => ipcRenderer.invoke('notion:listEvents', range)
  },

  // Microsoft 365 (Graph) 연동
  ms: {
    connect: () => ipcRenderer.invoke('ms:connect'),
    disconnect: (accountId) => ipcRenderer.invoke('ms:disconnect', accountId),
    status: () => ipcRenderer.invoke('ms:status'),
    accounts: () => ipcRenderer.invoke('ms:accounts'),
    listEvents: (range) => ipcRenderer.invoke('ms:listEvents', range),
    listCalendars: (accountId) => ipcRenderer.invoke('ms:listCalendars', accountId),
    createEvent: (payload, accountId, target) => ipcRenderer.invoke('ms:createEvent', { payload, accountId, target }),
    updateEvent: (id, payload, accountId, target) => ipcRenderer.invoke('ms:updateEvent', { id, payload, accountId, target }),
    deleteEvent: (id, accountId, target) => ipcRenderer.invoke('ms:deleteEvent', { id, accountId, target }),
    getCategories: (accountId) => ipcRenderer.invoke('ms:getCategories', accountId),
    createCategory: (accountId, displayName, color) => ipcRenderer.invoke('ms:createCategory', { accountId, displayName, color }),
    setEventColor: (id, accountId, categories) => ipcRenderer.invoke('ms:setEventColor', { id, accountId, categories }),
    respondEvent: (eventId, response, accountId) => ipcRenderer.invoke('ms:respondEvent', { eventId, response, accountId })
  },

  // ICS(iCalendar) 구독 (범용 · 읽기 전용)
  ics: {
    list: () => ipcRenderer.invoke('ics:list'),
    add: (payload) => ipcRenderer.invoke('ics:add', payload),
    remove: (id) => ipcRenderer.invoke('ics:remove', id),
    update: (id, patch) => ipcRenderer.invoke('ics:update', { id, patch }),
    events: (range) => ipcRenderer.invoke('ics:events', range)
  },

  // CalDAV(Apple iCloud) 구독 (Phase 1 · 읽기 전용)
  caldav: {
    list: () => ipcRenderer.invoke('caldav:list'),
    add: (payload) => ipcRenderer.invoke('caldav:add', payload),
    remove: (id) => ipcRenderer.invoke('caldav:remove', id),
    update: (id, patch) => ipcRenderer.invoke('caldav:update', { id, patch }),
    events: (range) => ipcRenderer.invoke('caldav:events', range),
    refresh: () => ipcRenderer.invoke('caldav:refresh'),
    put: (accountId, calUrl, spec, opts) => ipcRenderer.invoke('caldav:put', { accountId, calUrl, spec, opts }),
    delete: (accountId, calUrl, href, etag) => ipcRenderer.invoke('caldav:delete', { accountId, calUrl, href, etag }),
    respond: (accountId, calUrl, href, etag, status) => ipcRenderer.invoke('caldav:respond', { accountId, calUrl, href, etag, status }),
    setColor: (accountId, calUrl, hex) => ipcRenderer.invoke('caldav:setColor', { accountId, calUrl, hex }),
    openAppPw: (provider) => ipcRenderer.invoke('caldav:openAppPw', provider)
  },

  // 카카오 지도 (장소 검색·지오코딩·SDK 키)
  kakao: {
    search: (query) => ipcRenderer.invoke('kakao:search', query),
    geocode: (query) => ipcRenderer.invoke('kakao:geocode', query),
    jsKey: () => ipcRenderer.invoke('kakao:jsKey')
  },

  // 지도 타일 (메인 프로세스가 받아 data URI로 반환 → file:// 로드 이슈 회피)
  map: {
    tile: (z, x, y, dark, noLabels) => ipcRenderer.invoke('map:tile', { z, x, y, dark, noLabels }),
    route: (oLat, oLng, dLat, dLng) => ipcRenderer.invoke('map:route', { oLat, oLng, dLat, dLng })
  },

  // 데스크탑 위젯 창 제어
  widget: {
    open: (theme, accent) => ipcRenderer.invoke('widget:open', { theme, accent }),
    close: (id) => ipcRenderer.invoke('widget:close', id),
    setOpacity: (id, value) => ipcRenderer.invoke('widget:setOpacity', { id, value }),
    setBgA: (id, value) => ipcRenderer.invoke('widget:setBgA', { id, value }),
    onBgA: (cb) => ipcRenderer.on('widget:bgA', (_e, v) => cb(v)),
    setStyle: (id, style) => ipcRenderer.invoke('widget:setStyle', { id, style }),
    onStyle: (cb) => ipcRenderer.on('widget:style', (_e, s) => cb(s)),
    onLocked: (cb) => ipcRenderer.on('widget:locked', (_e, on) => cb(on)),
    setLock: (id, on) => ipcRenderer.invoke('widget:setLock', { id, on }),
    onLockState: (cb) => ipcRenderer.on('widget:lockState', (_e, on) => cb(on)),
    requestFeed: () => ipcRenderer.invoke('widget:requestFeed'),
    pushFeed: (feed) => ipcRenderer.invoke('widget:pushFeed', feed),
    onFeed: (cb) => ipcRenderer.on('widget:feed', (_e, feed) => cb(feed)),
    onRequestFeed: (cb) => ipcRenderer.on('widget:requestFeed', () => cb()),
    setKind: (id, kind) => ipcRenderer.invoke('widget:setKind', { id, kind }),
    onKind: (cb) => ipcRenderer.on('widget:kind', (_e, kind) => cb(kind)),
    openDate: (date) => ipcRenderer.invoke('widget:openDate', date),
    update: (id, patch) => ipcRenderer.invoke('widget:update', { id, patch }),
    focusEvent: (eventId) => ipcRenderer.invoke('widget:focusEvent', eventId),
    newEvent: (date) => ipcRenderer.invoke('widget:newEvent', date),
    // 설정의 "위젯 사용하기" 토글
    status: () => ipcRenderer.invoke('widget:status'),
    setEnabled: (on, theme, accent) => ipcRenderer.invoke('widget:setEnabled', { on, theme, accent }),
    onState: (cb) => ipcRenderer.on('widget:state', (_e, on) => cb(on))
  },

  // 자동 업데이트 안내창
  updater: {
    onDownloaded: (cb) => ipcRenderer.on('update:downloaded', (_e, v) => cb(v)),
    install: () => ipcRenderer.invoke('update:install')
  },

  // 왓츠뉴: 업데이트 다운로드 시 메인이 파싱한 '새 기능' 하이라이트({version, highlights[]})
  whatsnew: {
    onNotes: (cb) => ipcRenderer.on('whatsnew:notes', (_e, d) => cb(d))
  },

  // 앱 설정 (자동 시작 등)
  app: {
    version: () => ipcRenderer.invoke('app:version'),
    getAutoLaunch: () => ipcRenderer.invoke('app:getAutoLaunch'),
    setAutoLaunch: (on) => ipcRenderer.invoke('app:setAutoLaunch', on)
  },

  // 회사 프록시 (설정 > 프록시) — 수동 주소 저장/조회/연결테스트
  proxy: {
    get: () => ipcRenderer.invoke('proxy:get'),
    set: (url) => ipcRenderer.invoke('proxy:set', url),
    test: (url) => ipcRenderer.invoke('proxy:test', url)
  },

  // UI 설정 영속(로밍 userData 미러) — 재시작/재부팅 후 설정 유지
  //  snapshotSync: 부팅 시 저장된 전체 설정을 동기로 반환(state 평가 전 hydrate 용)
  settings: {
    snapshotSync: () => { try { return ipcRenderer.sendSync('settings:snapshot'); } catch (_) { return {}; } },
    set: (key, value) => ipcRenderer.invoke('settings:set', { key, value }),
    delete: (key) => ipcRenderer.invoke('settings:delete', key)
  },

  // 일정 표시 캐시(오프라인 즉시 로딩) — 파일 기반(즉시 flush). load/save 모두 동기.
  eventCache: {
    loadSync: () => { try { return ipcRenderer.sendSync('eventcache:load'); } catch (_) { return null; } },
    save: (json) => { try { return ipcRenderer.sendSync('eventcache:save', json); } catch (_) { return null; } }
  },

  // 공유 할 일 (메인↔위젯)
  todos: {
    get: () => ipcRenderer.invoke('todos:get'),
    set: (list) => ipcRenderer.invoke('todos:set', list),
    onChanged: (cb) => ipcRenderer.on('todos:changed', (_e, list) => cb(list))
  },

  // OS 네이티브 토스트 (브랜드 아이콘) — main에서 Notification 생성
  notify: (payload) => ipcRenderer.send('notify', payload),

  // 커스텀 알림 창의 "미루기" → 메인 앱 렌더러로 전달
  onToastSnooze: (cb) => ipcRenderer.on('toast:snooze', (_e, d) => cb(d)),

  // 위젯/알림 → 메인 딥링크 수신 (메인 렌더러에서 사용)
  onOpenEvent: (cb) => ipcRenderer.on('open:event', (_e, id) => cb(id)),
  onOpenCreate: (cb) => ipcRenderer.on('open:create', (_e, d) => cb(d)),
  onOpenDate: (cb) => ipcRenderer.on('open:date', (_e, d) => cb(d))
});
