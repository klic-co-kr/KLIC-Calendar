// Purpose: 즉시 로딩(stale-while-revalidate) — 마지막으로 표시된 일정을 localStorage에 저장하고,
//   앱 시작 시 네트워크 응답 전에 곧바로 복원해 화면에 띄운다. 이후 각 소스가 서버에서 받아 갱신.
//   구글/애플이 MS처럼 "켜자마자" 보이게 하는 목적. (APP_DC_RULES 준수 — 로직은 이 파일)
(function (global) {
  const KEY = 'plan_events_display_cache';
  function registerPlanBCalendarEventCacheHelpers(Component) {
    Object.assign(Component.prototype, {
      _cacheApi() { try { return (global.electronAPI && global.electronAPI.eventCache) || null; } catch (_) { return null; } },
      // 성공 로드 후 호출: 현재 소스의 매핑된 일정을 통째로 저장.
      //   파일(메인 프로세스, 즉시 flush) 우선 → localStorage 는 디스크 flush 지연/유실이 있어 폴백으로만.
      _saveEventCache() {
        let json;
        // 할 일 저장 보호(§5-1): 계정 전환 중에는 «직전 값»을 대신 쓴다.
        //   이 함수는 전 provider 통짜 스냅샷이라, 전환 중 이웃 provider(캘린더 등)의 정상 성공이
        //   방금 비운 gtasks=[] 를 디스크에 확정 저장해 버린다. 통째 return 은 안 된다 —
        //   그러면 「끔」의 캐시 정리까지 막혀 재시작 때 구글 모드로 부활한다. 반드시 «필드 치환».
        const gsnap = this._gtasksSaveSnapshot;
        try {
          json = JSON.stringify({
            google: this.googleEvents || [], ms: this.msEvents || [],
            ics: this.icsEvents || [], caldav: this.caldavEvents || [],
            notion: this.notionEvents || [],
            gtasks: gsnap ? (gsnap.gtasks || []) : (this.gtasks || []), // Google 할 일(원본) — 파생 이벤트는 복원 후 재계산
            gtaskLists: gsnap ? (gsnap.gtaskLists || []) : (this.gtaskLists || []),
            // 어느 계정의 할 일인지 — 해석된(resolved) 값만 저장한다. 원값('')은 그 시점 연결 목록에
            //   따라 가리키는 계정이 달라 대조에 쓸 수 없다. 부팅 대조는 _gtasksVerifyCacheAcct().
            gtasksAccount: gsnap ? (gsnap.accountId || null) : (this._gtasksAccountId ? this._gtasksAccountId() : null),
          });
        } catch (_) { return; }
        const api = this._cacheApi();
        if (api && api.save) { try { api.save(json); return; } catch (_) {} }   // 파일 저장(즉시 flush)
        try { localStorage.setItem(KEY, json); } catch (_) {}                    // 폴백(파일 API 없을 때)
      },
      // 시작 시 1회: 캐시된 일정을 즉시 복원(Date 필드 재수화)해 렌더. 네트워크 로드가 곧 덮어씀.
      _restoreEventCache() {
        let raw = null, src = 'none';
        const api = this._cacheApi();
        if (api && api.loadSync) { try { raw = api.loadSync(); if (raw) src = 'FILE'; } catch (_) { raw = null; } }
        if (!raw) { try { raw = localStorage.getItem(KEY); if (raw) src = 'localStorage'; } catch (_) { raw = null; } }  // 파일 없으면(기존 사용자) localStorage 에서 1회 이관
        let pack = null;
        try { pack = JSON.parse(raw || 'null'); } catch (_) { pack = null; }
        if (!pack) return;
        const D = (v) => (v ? new Date(v) : null);
        const hy = (arr) => (arr || []).map((e) => ({ ...e, realDate: D(e.realDate), endRealDate: D(e.endRealDate) }));
        if (Array.isArray(pack.google)) this.googleEvents = hy(pack.google);
        if (Array.isArray(pack.ms)) this.msEvents = hy(pack.ms);
        if (Array.isArray(pack.ics)) this.icsEvents = hy(pack.ics);
        if (Array.isArray(pack.caldav)) this.caldavEvents = hy(pack.caldav);
        if (Array.isArray(pack.notion)) this.notionEvents = hy(pack.notion);
        if (Array.isArray(pack.gtasks)) {
          this.gtasks = pack.gtasks; this.gtaskLists = Array.isArray(pack.gtaskLists) ? pack.gtaskLists : [];
          this._gtasksReady = this.gtaskLists.length > 0;   // 오프라인에도 패널=구글 모드 유지
          if (this._deriveGtaskEvents) this._deriveGtaskEvents();
          // 계정 대조는 여기서 못 한다 — 이 함수는 refreshGoogleStatus() 보다 먼저 돌아 계정 목록을 아직 모른다.
          //   기록만 해 두고 계정 목록이 선 «뒤» _gtasksVerifyCacheAcct() 가 대조한다.
          //   ⚠️ 옛 pack 은 이 필드가 undefined → 그대로 둔다(비우면 오프라인 첫 실행에 패널이 빈 채로 굳는다).
          this._gtasksCacheAcct = pack.gtasksAccount;
        }
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
      },

      // IPC 오류 문자열이 네트워크 단절(오프라인)인지 — src/net-error.js 의 판별식과 동일 계열.
      //   로더들이 이걸로 "오프라인(배너·캐시 보존)" vs "그 외 오류(메시지 표시)"를 가른다.
      _isNetErr(msg) { return /ENOTFOUND|ECONNREFUSED|ECONNRESET|ETIMEDOUT|ESOCKETTIMEDOUT|EAI_AGAIN|ENETUNREACH|EHOSTUNREACH|ENETDOWN|fetch failed|socket hang up|network\s*error|net::ERR/i.test(String(msg || '')); },

      // 오프라인 표시 토글(상단 새로고침 아이콘의 사선 오버레이). 로드 실패(전체)시 on, 성공시 off = "마지막 동기화 데이터 표시 중".
      _markOffline() { if (!this.state.netOffline) this.setState({ netOffline: true }); },
      _markOnline() { if (this.state.netOffline) this.setState({ netOffline: false }); },

      // 브라우저 online/offline 이벤트 구독 + 재연결 시 자동 재동기화. componentDidMount 에서 1회.
      _initOfflineWatch() {
        if (this._offlineWatchInit) return; this._offlineWatchInit = true;
        try { if (typeof navigator !== 'undefined' && navigator.onLine === false) this._markOffline(); } catch (_) {}
        this._onNetOffline = () => this._markOffline();
        this._onNetOnline = () => {
          this._markOnline();   // 낙관적으로 배너 내림(모든 provider 조합 커버) — 재조회 실패 시 로드가 다시 offline 표시
          try { if (this._reloadConnectedAround) this._reloadConnectedAround(this.state.focus); } catch (_) {}
        };
        try { window.addEventListener('offline', this._onNetOffline); window.addEventListener('online', this._onNetOnline); } catch (_) {}
      },
    });
  }
  global.PlanBCalendarRegisterEventCacheHelpers = registerPlanBCalendarEventCacheHelpers;
})(window);
