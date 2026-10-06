// Purpose: CalDAV(Apple iCloud) 연동 렌더러 로직 — Phase 1: 읽기 전용.
//   ICS 파이프라인(loadIcsEvents/mapIcsEvent) 미러. 계정 연결·캘린더 표시·색/가시성.
//   앱 암호 온보딩(딥링크). 로직 전부 이 파일(APP_DC_RULES 준수). 설계: CALDAV_ICLOUD_DESIGN.md
(function (global) {
  function registerPlanBCalendarCalDavHelpers(Component) {
    Object.assign(Component.prototype, {
      get _caldavapi() { return (window.electronAPI && window.electronAPI.caldav) || null; },

      // 계정 목록 로드 → 이벤트 로드
      async loadCalDav() {
        if (!this._caldavapi) return;
        // 저장된 캘린더 목록으로 이벤트를 먼저 표시(빠름). 재탐색은 블로킹하지 않음.
        const l = await this._caldavapi.list();
        this.setState({ caldavAccounts: (l && l.accounts) || [], caldavEncAvail: !(l && l.encrypted === false) });
        await this.loadCalDavEvents();
        // 캘린더 추가/삭제 반영은 백그라운드 재탐색으로 — 목록이 바뀌면 다시 로드.
        if (this._caldavapi.refresh) {
          const before = JSON.stringify((this.state.caldavAccounts || []).map((a) => (a.calendars || []).map((c) => c.url + '|' + (c.name || ''))));
          this._caldavapi.refresh().then((r) => {
            if (r && r.accounts) {
              const after = JSON.stringify(r.accounts.map((a) => (a.calendars || []).map((c) => c.url + '|' + (c.name || ''))));
              this.setState({ caldavAccounts: r.accounts });
              if (after !== before) this.loadCalDavEvents();
            }
          }).catch(() => {});
        }
      },
      async loadCalDavEvents(o) {
        this.caldavEvents = this.caldavEvents || [];
        if (!this._caldavapi || !(this.state.caldavAccounts || []).length) {
          this.caldavEvents = []; this.setState({ __tick: (this.state.__tick || 0) + 1 }); return;
        }
        const win = this._loadWindow(o);
        const r = await this._caldavapi.events({ timeMin: win.min.toISOString(), timeMax: win.max.toISOString() });
        const results = (r && r.results) || [];
        const okResults = results.filter((res) => res.ok !== false);
        const failCount = results.length - okResults.length;
        // 오프라인/전체 실패: 복원된 캐시를 그대로 두고 병합·저장을 건너뜀
        //   (빈 결과를 병합하면 현재 창의 일정이 지워지고 → 그 상태가 다시 캐시로 저장되어 오염됨)
        if ((r && r.error) || (results.length > 0 && okResults.length === 0) || !results.length) {
          if (r && r.error) this._snack('iCloud 조회 실패: ' + r.error);
          if (this._markOffline) this._markOffline();
          this.setState({ __tick: (this.state.__tick || 0) + 1 });
          return;
        }
        const all = [];
        for (const res of okResults) {
          for (const ev of (res.events || [])) { try { const m = this.mapCalDavEvent(ev); if (m) all.push(m); } catch (_) {} }
        }
        // 캘린더별 병합: 성공한 캘린더만 창 안을 교체하고, 실패한 캘린더의 기존 일정은 보존.
        //   (소스 통째 창 교체(_mergeSourceRange)는 한 캘린더만 실패해도 그 일정을 지웠고,
        //    "완전 성공만 저장" 정책과 겹치면 실패 1개가 상존할 때 캐시가 영원히 안 갱신됐음)
        const okUrls = new Set(okResults.map((res) => res.calUrl));
        const rMin = win.min.getTime(), rMax = win.max.getTime();
        const keep = (e) => {
          if (!okUrls.has(e.calendarId)) return true;                        // 실패/미조회 캘린더: 통째 보존
          const s = this._evStart(e); if (!s) return true;
          const sMs = s.getTime();
          const enMs = e.endRealDate ? new Date(e.endRealDate).getTime() : sMs;
          return enMs < rMin || sMs > rMax;                                   // 성공 캘린더: 창 밖만 보존
        };
        this.caldavEvents = (this.caldavEvents || []).filter(keep).concat(all);
        if (failCount) this._snack('일부 캘린더 조회 실패: ' + results.filter((res) => res.ok === false).map((res) => res.calName || '이름없음').join(', '));
        if (this._saveEventCache) this._saveEventCache(); // 실패 캘린더 일정은 위에서 보존되므로 항상 저장해도 안전
        if (this._markOnline) this._markOnline();
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
      },

      // 연결(온보딩): 이메일 + 앱 암호 → 탐색까지 성공하면 저장
      async addCalDavAccount() {
        if (!this._caldavapi) { this.setState({ caldavError: '데스크탑 앱에서만 연결할 수 있습니다.' }); return; }
        const email = (this.state.caldavEmail || '').trim();
        const appPassword = (this.state.caldavPw || '').replace(/\s+/g, '');
        if (!email || !appPassword) { this.setState({ caldavError: 'Apple ID 이메일과 앱 암호를 입력하세요.' }); return; }
        this.setState({ caldavAdding: true, caldavError: null });
        const r = await this._caldavapi.add({ email, appPassword });
        this.setState({ caldavAdding: false });
        if (r && r.error) { this.setState({ caldavError: r.error }); return; }
        this.setState({ caldavEmail: '', caldavPw: '' });
        await this.loadCalDav();
      },
      // 아이디 형식으로 네이버웍스 자동 판별: @회사도메인=웍스, 순수 ID·@naver.com=소비자.
      _inferNaverWorks(id) { const s = String(id || '').trim().toLowerCase(); return s.includes('@') && !s.endsWith('@naver.com'); },
      // 네이버/네이버웍스 캘린더 연결: CalDAV 재사용. 체크박스(naverWorks)로 서버 분기.
      async addNaverAccount() {
        if (!this._caldavapi) { this.setState({ naverError: '데스크탑 앱에서만 연결할 수 있습니다.' }); return; }
        const works = !!this.state.naverWorks;
        let email = (this.state.naverId || '').trim();
        const appPassword = (this.state.naverPw || '').replace(/\s+/g, '');
        if (!email || !appPassword) { this.setState({ naverError: (works ? '웍스 이메일과' : '네이버 아이디와') + ' 앱 비밀번호를 입력하세요.' }); return; }
        if (!works) email = email.replace(/@naver\.com$/i, ''); // 소비자는 ID만(웍스는 이메일 그대로)
        const serverUrl = works ? 'https://caldav.worksmobile.com/' : 'https://caldav.calendar.naver.com/';
        const provider = works ? 'works' : 'naver';
        this.setState({ naverAdding: true, naverError: null });
        const r = await this._caldavapi.add({ email, appPassword, serverUrl, provider });
        this.setState({ naverAdding: false });
        if (r && r.error) { this.setState({ naverError: r.error }); return; }
        this.setState({ naverId: '', naverPw: '', naverWorks: false });
        await this.loadCalDav();
      },
      _openNaverPw() { if (this._caldavapi && this._caldavapi.openAppPw) this._caldavapi.openAppPw(this.state.naverWorks ? 'works' : 'naver'); },
      // CalDAV 계정 provider 판별(애플과 'dav:' 키 공유) — 로고 분기용. 네이버=초록 N, 웍스=초록 W.
      _isNaverAcct(acctKey) { const a = (this.state.caldavAccounts || []).find((x) => ('dav:' + x.id) === acctKey); return !!(a && a.provider === 'naver'); },
      _isWorksAcct(acctKey) { const a = (this.state.caldavAccounts || []).find((x) => ('dav:' + x.id) === acctKey); return !!(a && a.provider === 'works'); },
      async removeCalDavAccount(id) {
        if (!this._caldavapi) return;
        await this._caldavapi.remove(id);
        await this.loadCalDav();
      },
      async setCalDavCalColor(accountId, calUrl, color) {
        // 낙관적 로컬 반영
        this.setState({ caldavAccounts: (this.state.caldavAccounts || []).map((a) => a.id !== accountId ? a
          : { ...a, calendars: a.calendars.map((c) => c.url === calUrl ? { ...c, color } : c) }) });
        const colors = this._calColors(color);
        this.caldavEvents = (this.caldavEvents || []).map((e) => e.calendarId === calUrl ? { ...e, colors } : e);
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
        // 서버 반영(PROPPATCH) → 아이폰/웹에도 반영
        if (this._caldavapi && this._caldavapi.setColor) {
          const r = await this._caldavapi.setColor(accountId, calUrl, color);
          if (r && r.error) this._snack('iCloud 캘린더 색 변경 실패: ' + r.error);
        }
      },
      _openApplePw() { if (this._caldavapi && this._caldavapi.openAppPw) this._caldavapi.openAppPw('apple'); },

      // 폼 → CalDAV 쓰기 spec. 시간형은 로컬 입력을 UTC ISO로 변환(캘린더별 TZ 관리 없음).
      // reminder 값('none'|'default'|분문자열) → VALARM용 '시작 몇 분 전'(number) | null(알림없음) | undefined(원본보존).
      _caldavReminderMin(r) {
        if (r === undefined) return undefined;
        if (r === null || r === 'none') return null;
        const n = parseInt(r, 10);
        return isNaN(n) ? ((this.state.defaultAlertMin != null) ? this.state.defaultAlertMin : null) : n; // 'default'→설정 기본값
      },
      _caldavSpec(f, payload) {
        // 참석자: 폼/이동 payload는 항상 현재 참석자 전량을 담아옴 → 그대로 치환(유실 없음). undefined면 백엔드가 원본 보존.
        const attendees = Array.isArray(f.attendees) ? f.attendees.map((a) => ({ email: a.email, name: a.name || '', optional: !!a.optional, responseStatus: a.responseStatus })) : undefined;
        const reminderMin = this._caldavReminderMin(payload.reminder); // 앱 알림 → VALARM으로 서버에 기록(네이버/웍스 자체 푸시)
        if (f.allDay) return { title: payload.title, allDay: true, startDate: f.date, endDate: f.endDate || f.date, location: payload.location, description: payload.description, attendees, reminderMin };
        return {
          title: payload.title, allDay: false,
          startISO: new Date(f.date + 'T' + f.startTime).toISOString(),
          endISO: new Date((f.endDate || f.date) + 'T' + f.endTime).toISOString(),
          location: payload.location, description: payload.description, attendees, reminderMin,
        };
      },

      // CalDAV 정규화 일정 → UI 이벤트 모델 (읽기 전용). mapIcsEvent 미러.
      mapCalDavEvent(e) {
        const _acct = (this.state.caldavAccounts || []).find((a) => a.id === e.accountId);
        const _defName = _acct ? (_acct.provider === 'naver' ? 'Naver' : _acct.provider === 'works' ? 'Naver Works' : 'iCloud') : 'iCloud'; // 이름 없는 캘린더 폴백 라벨
        const colors = this._calColors(e.color || '#3A82F7');
        // RSVP: 내 주소가 참석자에 있으면(주최자 아님·비반복) 참석 응답 가능. 내 참석자엔 self:true·현재상태 표시.
        const _atts = Array.isArray(e.attendees) ? e.attendees.map((a) => ({ ...a })) : [];
        const _self = _acct ? ((_acct.provider === 'naver' && !/@/.test(_acct.email)) ? _acct.email + '@naver.com' : _acct.email) : '';
        const _selfLc = String(_self).toLowerCase();
        const _isOrg = !!(e.organizer && String(e.organizer.email || '').toLowerCase() === _selfLc);
        let _myStatus = null;
        for (const a of _atts) { if (String(a.email || '').toLowerCase() === _selfLc) { a.self = true; _myStatus = a.responseStatus || 'needsAction'; } }
        const _canRsvp = !e.recurring && !_isOrg && _myStatus != null;
        const common = { calendarId: e.calUrl, calName: e.calName || _defName, colors, acct: 'dav:' + e.accountId, tag: e.calName || _defName,
          source: 'caldav', writable: !e.recurring, canRsvp: _canRsvp, responseStatus: _myStatus, free: !!e.free, title: e.title, loc: e.location || '', notes: e.description || '',
          reminder: (typeof e.reminder === 'number') ? String(e.reminder) : 'none', // VALARM 값 존중, 없으면 알림 없음
          attendees: _atts, organizer: e.organizer || null, // 웹캘 참석자·주최자 수신(+내 참석자 self 표시)

          _dav: { accountId: e.accountId, calUrl: e.calUrl, href: e.href, etag: e.etag, uid: e.uid, recurring: !!e.recurring, recurrenceId: e.recurrenceId || null, isOverride: !!e.isOverride } };
        const id = 'dav_' + e.accountId + '_' + e.id;
        if (e.allDay) {
          const [y, mo, da] = String(e.start).split('-').map(Number); if (!y) return null;
          const rd = new Date(y, mo - 1, da);
          return { ...common, id, color: this._evColor(id), allDay: true, realDate: rd, endRealDate: this._allDayEndRD(rd, e.end) };
        }
        const s = new Date(e.start), en = new Date(e.end);
        if (isNaN(s)) return null;
        const start = s.getHours() + s.getMinutes() / 60;
        let end = isNaN(en) ? start + 1 : en.getHours() + en.getMinutes() / 60;
        if (end <= start) end = Math.min(start + 1, 24);
        const rd = new Date(s.getFullYear(), s.getMonth(), s.getDate());
        return { ...common, id, color: this._evColor(id), start, end, endH: (isNaN(en) ? null : en.getHours() + en.getMinutes() / 60), realDate: rd, endRealDate: this._timedEndRD(rd, e.end) };
      },
    });
  }
  global.PlanBCalendarRegisterCalDavHelpers = registerPlanBCalendarCalDavHelpers;
})(window);
