// Purpose: UI 설정을 electron-store(로밍 userData)에 미러해 재시작/재부팅 후에도 유지.
//
// 배경: 기존엔 설정(테마·색상 이름·보기·밀도 등)이 렌더러 localStorage 에만 있었고,
//   localStorage 는 Electron 의 sessionData(=%LOCALAPPDATA%\...\session-data)에 저장된다.
//   반면 계정 토큰은 electron-store(=%APPDATA% 로밍 userData)에 있어, 로컬 AppData 가
//   초기화/정리(로밍 프로필·Storage Sense·정리툴 등)되면 "토큰은 유지·설정만 리셋"되는
//   증상이 났다. 이를 없애기 위해 설정의 '원본'을 토큰과 같은 로밍 store 로 옮긴다.
//
// 동작:
//   1) 부팅 hydrate: 메인 store 스냅샷을 localStorage 로 동기 복원(원본=store). state 평가
//      전에 끝나야 하므로 sendSync 사용(시작 1회, 소용량).
//   2) 최초 이관: store 에 없고 localStorage 에만 있는 값은 store 로 승격(기존 사용자 보존).
//   3) 저장 미러: _persist(화이트리스트 키) 저장 시 store 에도 기록(app.dc.html 훅에서 호출).
//
// 이 파일은 app.dc.html <head> 최상단에서 로드되어 IIFE 로 즉시 hydrate 를 실행한다.
(function (global) {
  // 미러 대상(설정성) localStorage 키. 알림/토스트/todos 등 휘발·데이터성 키는 제외.
  var KEYS = [
    'plan_settings',        // 테마·강조색·보기·월밀도·시간형식·주시작·주말/거절 표시 등 대부분
    'plan_color_names',     // 일정 색상 이름(라벨)
    'plan_acct_colors', 'plan_acct_names', 'plan_acct_emojis', // 계정별 색/이름/이모지
    'plan_cal_colors', 'plan_event_colors',                    // 캘린더별/이벤트별 색
    'plan_hidden', 'plan_hidden_cal', 'plan_disabled_cal',     // 사이드바 표시 토글
    'plan_color_filter', 'plan_color_filter_open',             // 색 필터
    'plan_sidebar_w', 'plan_onboarded',                        // 사이드바 폭·온보딩 완료
    'plan_google_calendars', 'plan_ms_calendars', 'plan_notion_databases', // provider 하위 목록 캐시(오프라인 사이드바 유지 — localStorage 리셋 대비)
    'plan_show_holidays', 'plan_show_lunar', 'plan_show_lunar_daily' // 공휴일·음력 표시 토글
  ];
  var SET = {};
  for (var i = 0; i < KEYS.length; i++) SET[KEYS[i]] = true;

  var api = (global.electronAPI && global.electronAPI.settings) || null;

  function lsGet(k) { try { return localStorage.getItem(k); } catch (_) { return null; } }
  function lsSet(k, v) { try { localStorage.setItem(k, v); } catch (_) {} }

  // 부팅 시 store → localStorage 복원 + 최초 이관.
  function hydrate() {
    if (!api || !api.snapshotSync) return;
    var snap;
    try { snap = api.snapshotSync() || {}; } catch (_) { snap = {}; }
    for (var j = 0; j < KEYS.length; j++) {
      var k = KEYS[j];
      var stored = Object.prototype.hasOwnProperty.call(snap, k) ? snap[k] : null;
      if (stored != null && typeof stored === 'string') {
        // store 가 원본: localStorage 로 복원(덮어씀).
        lsSet(k, stored);
      } else {
        // store 에 없음 → localStorage 에만 있던 기존 값을 store 로 승격(최초 이관).
        var local = lsGet(k);
        if (local != null && api.set) { try { api.set(k, local); } catch (_) {} }
      }
    }
  }

  // _persist(key, obj) 훅: 화이트리스트 키면 store 에 미러(localStorage 에 들어갈 문자열로).
  function mirror(key, obj) {
    if (!api || !api.set || !SET[key]) return;
    try { api.set(key, JSON.stringify(obj)); } catch (_) {}
  }

  // 문자열을 localStorage 에 직접 setItem 하는 경로용(현재 localStorage 값을 그대로 미러).
  function mirrorRaw(key) {
    if (!api || !api.set || !SET[key]) return;
    var v = lsGet(key);
    if (v != null) { try { api.set(key, v); } catch (_) {} }
  }

  // localStorage 저장 + store 미러를 한 번에(직접 setItem 하던 캐시 키용).
  function setAndMirror(key, str) {
    lsSet(key, str);
    if (api && api.set && SET[key]) { try { api.set(key, str); } catch (_) {} }
  }

  global.PlanBSettingsPersist = { mirror: mirror, mirrorRaw: mirrorRaw, setAndMirror: setAndMirror, KEYS: KEYS };

  try { hydrate(); } catch (_) {}
})(window);
