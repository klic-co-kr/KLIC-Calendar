// Purpose: Notion(데이터베이스) 연동 렌더러 로직 — Phase 2: 조회·표시·속성 매핑.
//   google/caldav provider 미러. 계정 연결·data source 발견·날짜/제목 속성 매핑·이벤트 표시.
//   로직 전부 이 파일(APP_DC_RULES 준수). 설계: desktop-app/NOTION_INTEGRATION_DESIGN.md
(function (global) {
  function registerPlanBCalendarNotionHelpers(Component) {
    if (!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      get _notionapi() { return (window.electronAPI && window.electronAPI.notion) || null; },

      // 상태 로드 → 매핑 목록·발견 목록 → 이벤트 로드
      async loadNotion() {
        if (!this._notionapi) return;
        await this.refreshNotionStatus();
        if (!this.state.notionStatus.connected) { this.notionEvents = []; this.setState({ __tick: (this.state.__tick || 0) + 1 }); return; }
        await this.loadNotionSources();
        await this.loadNotionDatabases();      // 매핑 드롭다운 후보(백그라운드 최신화)
        await this._autoMapNotionSources();    // 날짜 후보 1개면 자동 매핑 → 연결 즉시 표시
        await this.loadNotionEvents();
      },
      // 날짜 속성 후보가 정확히 1개이고 아직 매핑 안 된 data source를 자동 매핑.
      async _autoMapNotionSources() {
        if (!this._notionapi) return;
        const saved = new Set((this.notionSources || []).map((s) => s.dataSourceId));
        // 후보가 정확히 1개일 때만 자동. 여러 개(예: date + created_time)면 사용자가 고르게 둔다.
        const todo = (this.notionDatabases || []).filter((d) => !saved.has(d.dataSourceId) && (d.dateProps || []).length === 1 && d.titleProp);
        for (const d of todo) {
          const dp = d.dateProps[0];
          await this._notionapi.saveMapping({
            accountId: d.accountId, dataSourceId: d.dataSourceId, databaseId: d.databaseId,
            title: d.title, map: { date: dp.name, dateType: dp.type, title: d.titleProp.name }, writable: d.writable !== false,
          });
        }
        if (todo.length) await this.loadNotionSources();
      },
      async refreshNotionStatus() {
        if (!this._notionapi) return;
        const s = await this._notionapi.status();
        this.setState({ notionStatus: s || { connected: false }, notionAccounts: (s && s.accounts) || [] });
      },
      // 저장된 매핑(하위 캘린더) 목록
      async loadNotionSources() {
        if (!this._notionapi) return;
        const r = await this._notionapi.sources();
        if (r && !r.error) this.notionSources = r.sources || [];
      },
      // data source 발견 목록(속성 후보 포함). 캐시가 있으면 즉시 사용(오프라인에도 하위 목록 유지), 성공 응답으로 최신화(Google 캘린더 목록 패턴).
      async loadNotionDatabases(accountId) {
        if (!this._notionapi) return;
        if (!(this.notionDatabases || []).length) {
          try { const c = JSON.parse(localStorage.getItem('plan_notion_databases') || 'null'); if (Array.isArray(c) && c.length) { this.notionDatabases = c; this.setState({ __tick: (this.state.__tick || 0) + 1 }); } } catch (_) {}
        }
        const r = await this._notionapi.listDatabases(accountId);
        if (r && r.error) {
          if (this._isNetErr && this._isNetErr(r.error)) { if (this._markOffline) this._markOffline(); } // 오프라인: 캐시된 목록 유지, 에러 문구 없이 조용히
          else this.setState({ notionError: 'Notion 데이터베이스 조회 실패: ' + r.error });
          return;
        }
        if (r && r.databases && r.databases.length) { // length 가드: 빈 응답이 캐시를 덮지 않게
          this.notionDatabases = r.databases;
          if (!accountId) { try { window.PlanBSettingsPersist.setAndMirror('plan_notion_databases', JSON.stringify(r.databases)); } catch (_) {} } // 전체 조회일 때만 캐시(부분 조회로 덮지 않음)
          this.setState({ __tick: (this.state.__tick || 0) + 1 });
        }
      },
      async loadNotionEvents(o) {
        this.notionEvents = this.notionEvents || [];
        if (!this._notionapi || !this.state.notionStatus.connected) {
          this.notionEvents = []; this.setState({ __tick: (this.state.__tick || 0) + 1 }); return;
        }
        const win = this._loadWindow(o);
        const r = await this._notionapi.listEvents({ timeMin: win.min.toISOString(), timeMax: win.max.toISOString() });
        if (r && r.error) {
          if (/unauthorized|\b401\b|expired|revoked/i.test(r.error)) {
            this.notionEvents = [];
            this.setState({ notionStatus: { ...this.state.notionStatus, connected: false }, notionError: '세션이 만료되어 다시 연결이 필요합니다.' });
          } else if (this._isNetErr && this._isNetErr(r.error)) { this._markOffline(); } // 오프라인: 복원된 캐시 보존(병합·저장 스킵) + 배너만
          else this.setState({ notionError: '일정을 불러오지 못했습니다: ' + r.error });
          return;
        }
        const mapped = (r.events || []).map((n) => this.mapNotionEvent(n)).filter(Boolean);
        this.notionEvents = this._mergeSourceRange(this.notionEvents, mapped, win); // 범위 병합
        if ((!o || o.diff !== false) && this._diffEvents) this._diffEvents('notion', this.notionEvents, win);
        if (this._saveEventCache) this._saveEventCache();
        if (this._markOnline) this._markOnline();
        this.setState({ notionError: null });
      },

      // 연결(OAuth 원클릭) → 상태 갱신 후 발견·표시까지
      async connectNotion() {
        if (!this._notionapi) { this.setState({ notionError: '데스크탑 앱에서만 연결할 수 있습니다.' }); return; }
        this.setState({ notionConnecting: true, notionError: null });
        const r = await this._notionapi.connect();
        this.setState({ notionConnecting: false });
        if (r && r.error) { this.setState({ notionError: this._notionErrText(r.error) }); return; }
        await this.loadNotion();
      },
      async disconnectNotion(accountId) {
        if (!this._notionapi) return;
        await this._notionapi.disconnect(accountId);
        if (accountId) this.notionEvents = (this.notionEvents || []).filter((e) => e.acct !== accountId);
        else this.notionEvents = [];
        await this.refreshNotionStatus();
        await this.loadNotionSources();
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
      },
      // 사용자 친화 에러 문구(고정포트 점유·크레덴셜 등)
      _notionErrText(code) {
        if (code === 'NO_CREDENTIALS') return 'Notion 자격증명이 설정되지 않았습니다.';
        if (code === 'PORT_IN_USE') return '인증 포트(8973)가 사용 중입니다. 해당 프로그램을 닫고 다시 시도하세요.';
        if (/STATE_MISMATCH/.test(code)) return '보안 검증에 실패했습니다. 다시 시도하세요.';
        return String(code);
      },

      // 날짜 속성 매핑 저장(카드 인라인 칩). dateType: 'date' | 'created_time' | 'last_edited_time'.
      async setNotionMapping(dataSourceId, dateName, dateType) {
        const ds = (this.notionDatabases || []).find((d) => d.dataSourceId === dataSourceId);
        if (!ds || !this._notionapi) return;
        const saved = (this.notionSources || []).find((s) => s.dataSourceId === dataSourceId);
        const map = {
          date: dateName, dateType: dateType || 'date',
          title: (ds.titleProp && ds.titleProp.name) || null,
          loc: saved && saved.map ? saved.map.loc : undefined, // 기존 장소 매핑 보존(undefined=자동추천)
        };
        const r = await this._notionapi.saveMapping({
          accountId: ds.accountId, dataSourceId, databaseId: ds.databaseId,
          title: ds.title, map, writable: ds.writable !== false,
        });
        if (r && r.error) { this.setState({ notionError: '매핑 저장 실패: ' + r.error }); return; }
        await this.loadNotionSources();
        await this.loadNotionEvents(); // 날짜 매핑이 생기면 즉시 표시
      },
      // 장소 속성 매핑(출발 알림용). locName=''이면 '없음'. 날짜 매핑된 소스에만 적용.
      async setNotionLocMapping(dataSourceId, locName) {
        const ds = (this.notionDatabases || []).find((d) => d.dataSourceId === dataSourceId);
        const saved = (this.notionSources || []).find((s) => s.dataSourceId === dataSourceId);
        if (!ds || !this._notionapi) return;
        if (!(saved && saved.map && saved.map.date)) { this.setState({ notionError: '먼저 날짜 속성을 매핑하세요.' }); return; }
        const map = { ...saved.map, loc: locName };
        const r = await this._notionapi.saveMapping({
          accountId: ds.accountId, dataSourceId, databaseId: ds.databaseId,
          title: ds.title, map, writable: ds.writable !== false,
        });
        if (r && r.error) { this.setState({ notionError: '장소 매핑 저장 실패: ' + r.error }); return; }
        await this.loadNotionSources();
        await this.loadNotionEvents();
      },
      async removeNotionSource(dataSourceId) {
        if (!this._notionapi) return;
        await this._notionapi.removeSource(dataSourceId);
        await this.loadNotionSources();
        await this.loadNotionEvents();
      },

      // 상세 열 때 1회: 페이지 본문을 지연 조회해 메모(notes)로 채운다. (리스트엔 안 실어 레이트리밋 회피)
      // 메모 카드는 상세가 열리는 순간부터 '불러오는 중' 상태로 마운트돼 있어야(sel.notionPending),
      // 본문 도착 시 sc-if 뒤집기(false→true, DC 재조정 미반영) 없이 텍스트만 교체된다.
      async _notionLoadContent(id) {
        const e = this.findEv(id);
        if (!e || e.source !== 'notion' || e._notionLoaded || e._notionFetching) return;
        if (!this._notionapi || !this._notionapi.pageContent || !e._notion) { e._notionLoaded = true; return; }
        e._notionFetching = true;
        try {
          const r = await this._notionapi.pageContent(e._notion.pageId, e.accountId);
          if (r && r.content) e.notes = r.content;
        } catch (_) {}
        e._notionLoaded = true; e._notionFetching = false;
        // pageId 기준 캐시에 저장 → 60초 동기화가 notionEvents 를 교체해도 본문·로드상태 유지(mapNotionEvent 가 복원).
        this._notionContent = this._notionContent || {};
        this._notionContent[e._notion.pageId] = e.notes || '';
        this.setState({ __tick: (this.state.__tick || 0) + 1 }); // 본문 도착 → 이미 마운트된 메모 텍스트 갱신
      },
      // 외부(브라우저/Notion 앱)로 URL 열기 — 메인의 window-open 핸들러가 기본 브라우저로 넘김.
      _openExternalUrl(url) { if (url) { try { window.open(url, '_blank'); } catch (_) {} } },

      // Notion 일정(백엔드 정규화 §5.2) → UI 이벤트 모델. mapGoogleEvent 미러.
      // 종일 종료일은 백엔드에서 이미 배타적(+1일)으로 변환됨.
      mapNotionEvent(n) {
        const ov = this._calColorOf(n.calendarId); // 사용자 지정 하위 캘린더 색 우선
        const base = ov || (this.acctInfo(n.accountId) && this.acctInfo(n.accountId).accent) || '#787774';
        const colors = this._calColors(base);
        const cached = (this._notionContent || {})[n.id]; // 이미 조회한 본문 복원(동기화 교체 대비)
        const hasCached = cached != null;
        const common = {
          gid: n.gid || n.id, calendarId: n.calendarId, accountId: n.accountId || null,
          calName: n.calName || 'Notion', colors, canRsvp: false, responseStatus: null,
          title: n.title, acct: n.accountId, tag: n.calName || 'Notion', notion: true, source: 'notion',
          writable: n.writable !== false, colorId: null, loc: n.loc || '',
          notes: hasCached ? cached : (n.notes || ''), _notionLoaded: hasCached, // 캐시 있으면 즉시 복원(불러오는 중 안 뜸)
          reminder: 'default', attendees: [], lastEdited: n.lastEdited || null,
          url: n.url || null,                 // "Notion에서 열기" 링크용
          _notion: { pageId: n.id, dataSourceId: n.calendarId },
        };
        const id = 'ntn_' + n.calendarId + '_' + n.id;
        if (n.allDay) {
          const [y, mo, da] = String(n.start).split('-').map(Number);
          if (!y) return null;
          const rd = new Date(y, mo - 1, da);
          return { ...common, id, color: this._evColor(id), allDay: true, realDate: rd, endRealDate: this._allDayEndRD(rd, n.end) };
        }
        const s = new Date(n.start), e = new Date(n.end);
        if (isNaN(s)) return null;
        const start = s.getHours() + s.getMinutes() / 60;
        let end = isNaN(e) ? start + 1 : e.getHours() + e.getMinutes() / 60;
        if (end <= start) end = Math.min(start + 1, 24);
        const rd = new Date(s.getFullYear(), s.getMonth(), s.getDate());
        return { ...common, id, color: this._evColor(id), start, end, endH: (isNaN(e) ? null : e.getHours() + e.getMinutes() / 60), realDate: rd, endRealDate: this._timedEndRD(rd, n.end) };
      },
    });
  }
  global.PlanBCalendarRegisterNotionHelpers = registerPlanBCalendarNotionHelpers;
})(window);
