// Purpose: 뷰 인식 동기화(View-aware sync). "보는 달"을 벗어난 일정이 조회되지 않아
//   안 보이던 버그를 근본 해결. 로드된 날짜 범위를 추적하고, 네비게이션 시 필요 범위가
//   범위 밖이면 부족분만 조회해 병합한다. 설계 정본: desktop-app/docs/VIEW_AWARE_SYNC_DESIGN.md
//   (APP_DC_RULES 준수 — 로직은 이 파일. app.dc.html은 훅·시그니처만 최소 수정)
(function (global) {
  const DAY = 864e5;
  const NEAR_DAYS = 120;      // 근접창(초기 로드·자동 주기 sync). 시작 반응성 유지용 하한.
  const NAV_DEBOUNCE = 250;   // 연속 이동 합치기(ms)

  function registerPlanBCalendarRangeSyncHelpers(Component) {
    Object.assign(Component.prototype, {
      // ── 로드 범위 상태 (React state 아님 · 인스턴스 필드) ──
      _nearWindow() {
        const now = new Date();
        return { min: this.addDays(now, -NEAR_DAYS), max: this.addDays(now, NEAR_DAYS) };
      },
      _ensureLoadWindow() {
        if (!this._loadedMin || !this._loadedMax) {
          const n = this._nearWindow();
          this._loadedMin = n.min; this._loadedMax = n.max;
        }
      },
      // 로더가 실제 조회할 창. opts.timeMin/Max 주면 그 범위, 없으면 현재 로드된 전체창(편집 후 재조회 등).
      _loadWindow(o) {
        o = o || {};
        this._ensureLoadWindow();
        const toDate = (x) => (x instanceof Date ? x : new Date(x));
        return {
          min: o.timeMin != null ? toDate(o.timeMin) : this._loadedMin,
          max: o.timeMax != null ? toDate(o.timeMax) : this._loadedMax,
        };
      },

      // ── 배열 병합: 범위 단위 교체(replace-by-range). 범위 밖은 보존 → add/edit/delete 모두 반영 ──
      _mergeSourceRange(existing, fetched, win) {
        const rMin = win.min.getTime(), rMax = win.max.getTime();
        const outside = (e) => {
          const s = this._evStart(e); if (!s) return true;   // 날짜 없는 건(이례) 보존
          const sMs = s.getTime();
          const enMs = e.endRealDate ? new Date(e.endRealDate).getTime() : sMs;
          return enMs < rMin || sMs > rMax;                  // [rMin,rMax]와 전혀 안 겹치면 보존
        };
        const kept = (existing || []).filter(outside);
        return kept.concat(fetched || []);
      },

      // ── 스피너 통합: 로딩 카운터로 syncing 구동(자동sync·네비sync 동시에도 정확) ──
      _beginLoad() {
        this._loadingCount = (this._loadingCount || 0) + 1;
        if (!this.state.syncing) this.setState({ syncing: true });
      },
      _endLoad() {
        this._loadingCount = Math.max(0, (this._loadingCount || 0) - 1);
        if (this._loadingCount === 0 && this.state.syncing) this.setState({ syncing: false });
      },

      // ── 저장/삭제 후 재조회: 해당 일정 날짜 주변 좁은 창만(로드창이 커도 빠름). diff는 기존대로 유지 ──
      _reloadAround(source, date) {
        const d = date instanceof Date ? date : new Date(date);
        const o = { timeMin: this.addDays(d, -60), timeMax: this.addDays(d, 60) }; // diff 미지정 → 기본(true) 유지
        if (source === 'ms') return this.loadMsEvents(o);
        if (source === 'caldav') return this.loadCalDavEvents(o);
        if (source === 'notion') return this.loadNotionEvents(o);
        if (source === 'ics') return this.loadIcsEvents(o);
        return this.loadGoogleEvents(o);
      },

      // ── 위젯 피드: 앱이 '필터·색 적용된' 이벤트를 위젯에 넘겨 색/필터를 앱과 통일 ──
      // 색 = _eventDot(일정색 우선, 없으면 계정색) · 필터 = _visibleEventsRange(계정숨김·캘린더숨김/사용안함·색필터·거절 반영)
      _widgetFeed() {
        const events = (this._visibleEventsRange() || []).map((e) => {
          const rd = e.realDate, ed = e.endRealDate || rd;
          return {
            key: e.id, title: e.title || '', allDay: !!e.allDay,
            date: rd ? this._ymd(rd) : null, endDate: (ed ? this._ymd(ed) : (rd ? this._ymd(rd) : null)),
            startH: e.allDay ? null : e.start, endH: e.allDay ? null : e.end,
            color: this._eventDot(e), loc: e.loc || '',
          };
        }).filter((x) => x.date);
        return { events, t24: this.state.t24 !== false }; // 위젯 시간 표기를 앱 12/24시간제와 통일
      },
      _pushWidgetFeed(immediate) {
        if (!this.state.widgetOn) return;
        const W = window.electronAPI && window.electronAPI.widget;
        if (!W || !W.pushFeed) return;
        const send = () => { try { W.pushFeed(this._widgetFeed()); } catch (_) {} };
        if (immediate) { send(); return; }
        if (this._feedT) clearTimeout(this._feedT);
        this._feedT = setTimeout(send, 250); // 재렌더마다 호출 → 디바운스로 합침
      },

      // ── 여러 소스 동시 재조회를 좁은 창으로(드래그 이동·복제 등 뷰 로컬 변경 후). diff 기본 유지 ──
      _reloadConnectedAround(date) {
        const d = date instanceof Date ? date : new Date(date);
        return Promise.all(this._loadAllSources({ timeMin: this.addDays(d, -60), timeMax: this.addDays(d, 60) }));
      },

      // ── 연결된 소스 일괄 로드(opts 공통 전달) ──
      _loadAllSources(o) {
        const tasks = [];
        if (this.state.googleStatus.connected) tasks.push(this.loadGoogleEvents(o));
        // 할 일은 창 무관 전량(소량). 계정 전환 중엔 스킵 — 아직 커밋 안 된 옛 accountId 로 나가면
        //   그 gen 이 더 나중이라 세대 가드를 통과해 옛 계정 데이터가 새 화면에 그려진다(§5-3).
        if (this.state.googleStatus.connected && this.loadGTasks && !this.state.gtasksSwitching) tasks.push(this.loadGTasks());
        if (this.state.msStatus.connected) tasks.push(this.loadMsEvents(o));
        if (this.state.icsSubs.length) tasks.push(this.loadIcsEvents(o));
        if ((this.state.caldavAccounts || []).length) tasks.push(this.loadCalDavEvents(o));
        if (this.state.notionStatus.connected) tasks.push(this.loadNotionEvents(o));
        return tasks;
      },

      // ── 현재 뷰가 필요로 하는 날짜 범위(+프리페치 마진). 종일·경계 누락 방지로 여유 둠 ──
      _neededRange() {
        const f = this.state.focus, v = this.state.view;
        let start, end;
        if (v === 'week') {
          const ws = this.weekStart(f);
          start = this.addDays(ws, -42); end = this.addDays(ws, 7 + 42);   // 주 ± 6주
        } else if (v === 'day' || v === 'sbs') {
          start = this.addDays(f, -42); end = this.addDays(f, 42);          // 일/나란히 ± 6주
        } else { // month
          const gs = this.weekStart(new Date(f.getFullYear(), f.getMonth(), 1)); // 그리드 시작
          start = this.addDays(gs, -31); end = this.addDays(gs, 41 + 31);   // 6주 그리드 ± 1개월
        }
        return { min: start, max: end };
      },

      // ── 네비게이션 훅(디바운스): focus/view 바뀔 때 호출 ──
      _onNavMaybeFetch() {
        if (this._navDebounce) clearTimeout(this._navDebounce);
        this._navDebounce = setTimeout(() => { this._navDebounce = null; this._ensureRangeLoaded(); if (this.ensureLunarRange) this.ensureLunarRange(); }, NAV_DEBOUNCE);
      },

      // ── 필요 범위가 로드창 밖이면 부족분(델타)만 조회·병합. diff는 하지 않음(알림 오탐 방지) ──
      async _ensureRangeLoaded() {
        this._ensureLoadWindow();
        const need = this._neededRange();
        const curMin = this._loadedMin.getTime(), curMax = this._loadedMax.getTime();
        const needMin = need.min.getTime(), needMax = need.max.getTime();
        if (needMin >= curMin && needMax <= curMax) return; // 이미 커버됨 → 조회·스피너 없음

        // 부족분(델타) 범위만. 네비게이션은 단위 이동이라 보통 한쪽 1개.
        const ranges = [];
        if (needMin < curMin) ranges.push({ min: need.min, max: new Date(curMin) });
        if (needMax > curMax) ranges.push({ min: new Date(curMax), max: need.max });
        // 로드창 확장(연속 확장 모델 · eviction은 후속)
        this._loadedMin = new Date(Math.min(curMin, needMin));
        this._loadedMax = new Date(Math.max(curMax, needMax));

        const gen = (this._navGen = (this._navGen || 0) + 1);
        this._beginLoad();
        try {
          for (const rg of ranges) {
            const o = { timeMin: rg.min, timeMax: rg.max, diff: false };
            await Promise.all(this._loadAllSources(o));
            if (gen !== this._navGen) break; // 더 최신 이동이 들어오면 중단(오래된 처리 폐기)
          }
        } catch (_) {}
        this._endLoad();
      },
    });
  }
  global.PlanBCalendarRegisterRangeSyncHelpers = registerPlanBCalendarRangeSyncHelpers;
})(window);
