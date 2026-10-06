// Purpose: Google Tasks(할 일) 렌더러 로직 — 패널 양방향 동기화 + 캘린더 종일 표시 + 로컬 이관.
//   마크업은 app.dc.html, 로직은 전부 이 파일(APP_DC_RULES 준수).
//   설계 정본: desktop-app/GOOGLE_TASKS_INTEGRATION_DESIGN.md
// 모드 전환: 구글 연결+tasks 권한으로 조회가 한 번 성공하면(_gtasksReady) 패널 정본=구글.
//   그 전(미연결·재동의 필요·첫 로드 전)은 기존 로컬 할 일 그대로.
(function (global) {
  const GT_ACCT_KEY = 'plan_gtasks_account';  // 기기별(할 일은 한 계정만) — SETTINGS_KEYS 에 넣지 않는다
  const GT_OFF = '__off__';
  function registerPlanBCalendarGTasksHelpers(Component) {
    if (!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      get _gtasksapi() { return (global.electronAPI && global.electronAPI.gtasks) || null; },

      _gtasksMigrated() { try { return localStorage.getItem('plan_gtasks_migrated') === 'v1'; } catch (_) { return false; } },

      // ── 할 일 «연결 계정» — 지정은 하나뿐 ──
      //   저장 원값: 계정 id(이메일) / '' 미지정 / '__off__' 끔. 기기별이라 localStorage 직접(로밍 미러 금지 — §2).
      _gtasksAccountRaw() { try { return localStorage.getItem(GT_ACCT_KEY) || ''; } catch (_) { return ''; } },
      // 해석은 여기 한 곳. 지정이 없거나 끔이면 null(=로컬 모드).
      //   ⚠️ 「미지정 → 첫 계정」 자동 해석을 폐기했다. 할 일 범위(auth/tasks)가 «옵트인»이 되면서
      //      기본 연결에는 그 권한이 없다 — 권한 없는 계정을 자동으로 지정하면 조회가 실패하고
      //      사용자는 켠 적도 없는 기능의 오류를 본다.
      //   대신 «권한을 이미 준 계정»이 있으면 그것을 쓴다. 스코프 자체가 「켰던 적 있다」는 증거라
      //      별도 마이그레이션 키가 필요 없다(스위치를 켜면 그 순간 지정값도 저장된다).
      //   ⚠️ 지정한 계정이 사라졌을 때도 다른 계정으로 «승계하지 않는다» — 그 계정엔 권한이 없을 수
      //      있고, 보이는 할 일이 조용히 바뀌는 것이 더 나쁘다(계정 해제 경로는 §4-D 가 직접 갱신한다).
      //   ⚠️ «권한이 있는지»까지 본다. 지정값만 보면 「스위치는 켜져 있는데 조회는 403 으로 실패해
      //      로컬 모드로 떨어지는」 어긋난 상태가 만들어진다 — 그 상태에서 할 일을 추가하면
      //      구글에 올라간 줄 알지만 이 PC 에만 저장된다(실제로 발생). 권한이 없으면 지정도 없다.
      _gtasksAccountId() {
        const raw = this._gtasksAccountRaw();
        if (raw === GT_OFF) return null;
        const accs = this.state.googleAccounts || [];
        if (raw) { const a = accs.find((x) => x.id === raw); return (a && a.tasks) ? raw : null; }
        const granted = accs.find((a) => a.tasks);
        return granted ? granted.id : null;
      },
      _gtasksSetAccountRaw(v) { try { localStorage.setItem(GT_ACCT_KEY, v == null ? '' : String(v)); } catch (_) {} },

      // 모드 판정 한 곳 — addTodo·_onTodosChanged·미러·패널 뷰모델이 이걸 공유한다.
      //   전환 중에는 true 로 고정한다: 4단계에서 gtaskLists 를 비우므로 그대로 두면 «로컬 모드» 로 오인돼
      //   addTodo 가 가짜 로컬 todo 를 저장하고 위젯까지 브로드캐스트한다(설계 §5-0).
      _gtasksActive() {
        if (this.state.gtasksSwitching) return true;
        return !!(this._gtasksReady && (this.gtaskLists || []).length);
      },

      // 지정 계정의 할 일 로드. 인자는 «선택» — 없으면 _gtasksAccountId() 로 해석한다.
      //   (호출부 4곳이 전부 인자 없이 부른다. 전환 절차만 인자를 넘긴다.)
      //   오류 규약: NEED_RECONSENT=재동의 배너 / 네트워크=오프라인 표시+캐시 보존 / 그 외=조용히 재시도.
      async loadGTasks(accountId) {
        const acct = (accountId !== undefined) ? accountId : this._gtasksAccountId();
        if (!this._gtasksapi || !this.state.googleStatus || !this.state.googleStatus.connected || !acct) {
          this.gtasks = []; this.gtaskLists = []; this.gtaskEvents = []; this._gtasksReady = false;
          this._gtasksLastLoadOk = true;   // 「조회 실패」가 아니라 「연결이 없다」 — 확정적 없음(§4-B 청소 허용)
          this.setState({ gtasksReconsent: false, __tick: (this.state.__tick || 0) + 1 });
          return;
        }
        // 요청 세대 가드: 전환 직전에 나간 «옛 계정» 응답이 늦게 도착해 화면을 되돌리는 것을 막는다.
        //   ⚠️ 체크는 await 직후, 어떤 분기보다도 먼저 — 에러 분기(배너·오프라인 표시)도 옛 응답이 태우면 안 된다.
        const gen = this._gtasksGen = (this._gtasksGen || 0) + 1;
        const r = await this._gtasksapi.all({ accountId: acct });
        if (gen !== this._gtasksGen) return;
        if (r && r.error) {
          this._gtasksLastLoadOk = false;  // 「모른다」 — 미러 청소도, 저장 스냅샷 해제도 하지 않는다
          if (r.error === 'NEED_RECONSENT') { this.setState({ gtasksReconsent: true }); return; }
          if (this._isNetErr && this._isNetErr(r.error)) { if (this._markOffline) this._markOffline(); return; } // 복원된 캐시 보존
          return; // 기타 오류: 다음 sync 에서 재시도
        }
        this.gtaskLists = r.lists || [];
        this.gtasks = r.tasks || [];
        this._gtasksReady = true;
        this._gtasksLastLoadOk = true;
        this._gtasksSaveSnapshot = null;   // 실데이터가 왔으므로 저장 보호 해제(§5-1)
        if (this._gtAcctMarkOk) this._gtAcctMarkOk();   // 오프라인 줄의 「…기준」 시각
        this._deriveGtaskEvents();
        if (this._saveEventCache) this._saveEventCache();
        this._maybeOfferGTasksMigration();
        this._mirrorGtasksToWidget();
        if (this._markOnline) this._markOnline();
        this.setState({ gtasksReconsent: (r.needReconsent || []).length > 0, __tick: (this.state.__tick || 0) + 1 });
      },

      // 부팅 대조: 복원한 캐시가 «지금 지정된 계정»의 것인지 확인하고 아니면 비운다.
      //   ⚠️ 복원 시점(_restoreEventCache)에는 계정 목록을 아직 모른다 → refreshGoogleStatus() 안에서,
      //      loadGTasks() 호출보다 «먼저 동기적으로» 부른다(then 으로 붙이면 정상 데이터를 덮는다).
      //   ⚠️ 옛 pack 은 이 필드가 undefined 다 — 비우면 오프라인 첫 실행에서 패널이 빈 채로 굳는다. 그대로 둔다.
      _gtasksVerifyCacheAcct() {
        const cached = this._gtasksCacheAcct;
        this._gtasksCacheAcct = undefined;
        if (cached == null) return;
        if (cached === this._gtasksAccountId()) return;
        this.gtasks = []; this.gtaskLists = []; this.gtaskEvents = []; this._gtasksReady = false;
      },

      // due 있는 task → 캘린더 종일 이벤트 파생(gtaskEvents). 완료는 흐림+체크 표시용 done 플래그.
      _deriveGtaskEvents() {
        const out = [];
        for (const t of (this.gtasks || [])) {
          if (!t.due) continue;
          const [y, m, d] = String(t.due).split('-').map(Number);
          if (!y) continue;
          const rd = new Date(y, m - 1, d);
          const acct = 'g:' + (t.accountId || 'default');
          // 색 우선순위(캘린더와 같은 규칙): ① 목록에 지정한 색 ② 없으면 계정 accent.
          //   계정 하나만 쓰는 방향이라 계정색만 쓰면 «모든 할 일이 한 색»이 되어 색이 정보를 나르지 않는다.
          const hex = this._calColorOf('gt:' + t.tasklistId) || (this.acctInfo(acct) || {}).accent || '#5AB98B';
          out.push({
            id: 'gt_' + t.tasklistId + '_' + t.id, source: 'gtask', gtask: true, allDay: true,
            realDate: rd, endRealDate: rd, title: t.title, acct, accountId: t.accountId,
            calendarId: 'gt:' + t.tasklistId, calName: t.tasklistTitle, tag: t.tasklistTitle,
            colors: this._calColors(hex), color: null, writable: false, done: t.status === 'completed',
            loc: '', notes: t.notes || '', attendees: [],
            _gtask: { accountId: t.accountId, tasklistId: t.tasklistId, taskId: t.id },
          });
        }
        this.gtaskEvents = out;
      },

      // 이관·추가 대상 기본 목록: «지정 계정»의 첫 목록(=Google 기본 목록).
      //   ⚠️ 첫 구글 계정이 아니다 — 지정 계정과 어긋나면 엉뚱한 계정에 할 일이 들어간다.
      _gtasksDefaultTarget() {
        const primary = this._gtasksAccountId();
        return (this.gtaskLists || []).find((l) => l.accountId === primary) || (this.gtaskLists || [])[0] || null;
      },

      // ── 패널 조작(낙관적 반영 → 실패 시 롤백+스낵) ──
      async addGTask(text) {
        const title = String(text || '').trim();
        // 추가 대상은 «패널에서 고른 목록»이다(TODO_ADD_TARGET_GUIDE A-3). 목록 간 이동이 불가능하므로
        //   여기서 정해지는 것이 최종이다. 선택이 없으면 기본 목록으로 폴백.
        const target = (this._todoAddTarget && this._todoAddTarget()) || this._gtasksDefaultTarget();
        if (!title || !target || !this._gtasksapi) return;
        const temp = { id: 'tmp_' + Date.now(), tasklistId: target.id, tasklistTitle: target.title, accountId: target.accountId,
          title, notes: '', due: null, status: 'needsAction', completedAt: null, position: '', updated: null, link: null };
        this.gtasks = [temp, ...(this.gtasks || [])];
        this.setState({ newTodo: '', __tick: (this.state.__tick || 0) + 1 });
        const r = await this._gtasksapi.insert({ accountId: target.accountId, tasklistId: target.id, title });
        if (r && r.error) {
          this.gtasks = (this.gtasks || []).filter((t) => t !== temp);
          this._snack(this._isNetErr && this._isNetErr(r.error) ? '오프라인에서는 할 일을 추가할 수 없습니다' : '할 일 추가 실패');
          this.setState({ __tick: (this.state.__tick || 0) + 1 });
          return;
        }
        temp.id = r.id; // 서버 id 로 승격(다음 전체 로드가 순서·필드 정정)
        if (this._saveEventCache) this._saveEventCache();
        this._mirrorGtasksToWidget();
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
        if (this._todoPulse) this._todoPulse(temp.id);   // 접혀 있거나 화면 밖이어도 어디 갔는지 보이게

      },
      async toggleGTask(t) {
        if (!t || !this._gtasksapi) return;
        const to = t.status === 'completed' ? 'needsAction' : 'completed';
        const prev = { status: t.status, completedAt: t.completedAt };
        t.status = to; t.completedAt = to === 'completed' ? new Date().toISOString() : null;
        this._deriveGtaskEvents(); this._mirrorGtasksToWidget();
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
        const r = await this._gtasksapi.patch({ accountId: t.accountId, tasklistId: t.tasklistId, taskId: t.id, patch: { status: to } });
        if (r && r.error) {
          t.status = prev.status; t.completedAt = prev.completedAt;
          this._deriveGtaskEvents(); this._mirrorGtasksToWidget();
          this._snack(this._isNetErr && this._isNetErr(r.error) ? '오프라인에서는 할 일을 수정할 수 없습니다' : '할 일 변경 실패');
          this.setState({ __tick: (this.state.__tick || 0) + 1 });
          return;
        }
        if (this._saveEventCache) this._saveEventCache();
      },
      async deleteGTask(t) {
        if (!t || !this._gtasksapi) return;
        const arr = this.gtasks || [];
        const idx = arr.indexOf(t);
        if (idx < 0) return;
        arr.splice(idx, 1);
        this._deriveGtaskEvents(); this._mirrorGtasksToWidget();
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
        if (this._todoUndoArm) this._todoUndoArm(t);   // 5초 실행 취소 — 확인 대화상자 대신(A-3)
        const r = await this._gtasksapi.remove({ accountId: t.accountId, tasklistId: t.tasklistId, taskId: t.id });
        if (r && r.error) {
          arr.splice(Math.min(idx, arr.length), 0, t); // 롤백
          this._deriveGtaskEvents(); this._mirrorGtasksToWidget();
          this._snack(this._isNetErr && this._isNetErr(r.error) ? '오프라인에서는 할 일을 삭제할 수 없습니다' : '할 일 삭제 실패');
          this.setState({ __tick: (this.state.__tick || 0) + 1 });
          return;
        }
        if (this._saveEventCache) this._saveEventCache();
      },
      // 제목 수정(§2). 낙관 반영 → 실패 시 옛 제목으로 롤백.
      async renameGTask(t, title) {
        const next = String(title || '').trim();
        if (!t || !this._gtasksapi || !next || next === t.title) return;
        const prev = t.title;
        t.title = next;
        this._deriveGtaskEvents(); this._mirrorGtasksToWidget();
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
        const r = await this._gtasksapi.patch({ accountId: t.accountId, tasklistId: t.tasklistId, taskId: t.id, patch: { title: next } });
        if (r && r.error) {
          t.title = prev;
          this._deriveGtaskEvents(); this._mirrorGtasksToWidget();
          this._snack(this._isNetErr && this._isNetErr(r.error) ? '오프라인에서는 할 일을 수정할 수 없습니다' : '할 일 수정 실패');
          this.setState({ __tick: (this.state.__tick || 0) + 1 });
          return;
        }
        if (this._saveEventCache) this._saveEventCache();
      },

      // 마감일 지정·해제(§3). ymd='YYYY-MM-DD' 또는 null(지우기).
      //   due 는 날짜만 유효하다 — 시각을 실어 보내도 구글이 버린다(설계 §2).
      async setGTaskDue(t, ymd) {
        if (!t || !this._gtasksapi) return;
        const next = ymd || null;
        const prev = t.due;
        if (prev === next) return;
        t.due = next;
        this._deriveGtaskEvents();   // 캘린더 종일 항목이 여기서 생기고 사라진다
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
        const r = await this._gtasksapi.patch({ accountId: t.accountId, tasklistId: t.tasklistId, taskId: t.id, patch: { due: next } });
        if (r && r.error) {
          t.due = prev;
          this._deriveGtaskEvents();
          this._snack(this._isNetErr && this._isNetErr(r.error) ? '오프라인에서는 마감일을 바꿀 수 없습니다' : '마감일 변경 실패');
          this.setState({ __tick: (this.state.__tick || 0) + 1 });
          return;
        }
        if (this._saveEventCache) this._saveEventCache();
      },

      // ── 목록(tasklist) 생성·이름변경(§5) ──
      //   생성은 서버 id 가 있어야 목록이 성립하므로 낙관 반영하지 않고 응답을 기다린다.
      async createGTaskList(title) {
        const name = String(title || '').trim();
        if (!name || !this._gtasksapi) return;
        // 전환 직후 gtaskLists 가 빈 창에서도 «지정 계정»에 만들어야 한다(첫 계정 폴백이면 엉뚱한 곳에 생긴다).
        const accId = (this._gtasksDefaultTarget() || {}).accountId || this._gtasksAccountId();
        if (!accId) return;
        const r = await this._gtasksapi.listCreate({ accountId: accId, title: name });
        if (r && r.error) {
          this._snack(this._isNetErr && this._isNetErr(r.error) ? '오프라인에서는 목록을 만들 수 없습니다' : '목록 추가 실패');
          return;
        }
        this.gtaskLists = [...(this.gtaskLists || []), { id: r.id, title: r.title || name, accountId: accId }];
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
        if (this._saveEventCache) this._saveEventCache();
      },

      async renameGTaskList(list, title) {
        const next = String(title || '').trim();
        if (!list || !this._gtasksapi || !next || next === list.title) return;
        const prev = list.title;
        list.title = next;
        (this.gtasks || []).forEach((t) => { if (t.tasklistId === list.id) t.tasklistTitle = next; });
        this._deriveGtaskEvents();
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
        const r = await this._gtasksapi.listRename({ accountId: list.accountId, tasklistId: list.id, title: next });
        if (r && r.error) {
          list.title = prev;
          (this.gtasks || []).forEach((t) => { if (t.tasklistId === list.id) t.tasklistTitle = prev; });
          this._deriveGtaskEvents();
          this._snack(this._isNetErr && this._isNetErr(r.error) ? '오프라인에서는 목록 이름을 바꿀 수 없습니다' : '목록 이름 변경 실패');
          this.setState({ __tick: (this.state.__tick || 0) + 1 });
          return;
        }
        if (this._saveEventCache) this._saveEventCache();
      },

      // 캘린더 상세에서 완료 토글(이벤트 id 'gt_<listId>_<taskId>' → task 역참조)
      _gtaskOfEvent(ev) {
        const g = ev && ev._gtask;
        if (!g) return null;
        return (this.gtasks || []).find((t) => t.id === g.taskId && t.tasklistId === g.tasklistId) || null;
      },

      // ── 로컬 → 구글 1회 이관 ──
      _maybeOfferGTasksMigration() {
        try {
          if (this._gtasksMigrated() || this._gtasksMigrateDeferred) return;
          const local = (this.state.todos || []).filter((t) => t && t.text && !String(t.id || '').startsWith('gt:'));
          if (!local.length) { try { localStorage.setItem('plan_gtasks_migrated', 'v1'); } catch (_) {} return; } // 옮길 게 없으면 완료 처리
          // 자동 지정 경로(스위치를 누르지 않고 구글 모드가 된 경우)의 «유일한 안전망» — 없애지 않는다(§4-A).
          //   부분 실패 후 재호출이면 문구만 「남았습니다 — 다시 시도」로 바꾼다(방금 닫은 모달 뒤에 같은 말이 또 뜨지 않게).
          if (!this.state.gtasksMigrateOffer) this.setState({ gtasksMigrateOffer: { count: local.length, retry: !!this._gtasksMigrateRetry } });
        } catch (_) {}
      },
      deferGTasksMigration() { this._gtasksMigrateDeferred = true; this.setState({ gtasksMigrateOffer: null }); },
      async runGTasksMigration() {
        const target = this._gtasksDefaultTarget();
        if (!target || !this._gtasksapi) return;
        const local = (this.state.todos || []).filter((t) => t && t.text && !String(t.id || '').startsWith('gt:'));
        if (!local.length) return;
        // 원본 백업 — «덮어쓰지» 않고 합친다. 껐다 켜기를 반복하면 매번 이관이 일어나는데,
        //   덮어쓰면 두 번째 이관이 첫 번째 백업을 지워 복구 근거가 사라진다. id 로 중복만 거른다.
        try {
          let prev = []; try { prev = JSON.parse(localStorage.getItem('plan_todos_backup_migrated') || '[]'); } catch (_) { prev = []; }
          const seen = new Set((Array.isArray(prev) ? prev : []).map((x) => x && x.id));
          localStorage.setItem('plan_todos_backup_migrated', JSON.stringify((Array.isArray(prev) ? prev : []).concat(local.filter((x) => !seen.has(x.id)))));
        } catch (_) {}
        this.setState({ gtasksMigrateOffer: null });
        // ⚠️ 재진입 가드. 아래 _saveTodos 는 공유 store 로 브로드캐스트되어 todos:changed 로 되돌아온다.
        //   이관을 «마친 적 있는» 사용자(plan_gtasks_migrated='v1')가 다시 이관하면 _onTodosChanged 가
        //   구글 분기를 타서 ⓐ 남은 로컬 항목마다 addGTask 로 중복 생성하고
        //   ⓑ 위젯 목록에 없는 «기존 구글 할 일을 전부 삭제»한다. 지금까지는 플래그 덕에 우연히 안 터졌다.
        this._gtasksMigrating = true;
        let fail = 0;
        for (const t of local) {
          // ⚠️ due 를 반드시 함께 넘긴다 — 빠지면 로컬에서 잡아 둔 마감일이 이관과 함께 사라진다.
          const r = await this._gtasksapi.insert({ accountId: target.accountId, tasklistId: target.id,
            title: t.text, due: t.due || undefined, status: t.done ? 'completed' : undefined });
          if (r && r.error) { fail += 1; continue; }
          // 성공분 즉시 로컬에서 제거 → 재시도 시 중복 없음(멱등)
          this._saveTodos((this.state.todos || []).filter((x) => !(x && x.id === t.id)));
        }
        this._gtasksMigrating = false;
        this._gtasksMigrateRetry = fail;
        if (fail) { this._gtasksMigrateDeferred = false; this._snack('할 일 ' + fail + '개 이관 실패 — 나중에 다시 시도할 수 있어요'); }
        else { try { localStorage.setItem('plan_gtasks_migrated', 'v1'); } catch (_) {} this._snack('할 일을 Google 계정으로 옮겼습니다'); }
        if (this.state.gtasksSwitching) return;   // 전환 중엔 절차(§5-1 7단계)가 직접 로드한다
        await this.loadGTasks();
      },

      // ── 위젯 호환: 기본 목록의 미완료 할 일을 공유 store('todos')에 미러 ──
      //   이관 완료 전엔 미러하지 않음(로컬 원본을 덮으면 이관할 데이터가 사라짐).
      _mirrorGtasksToWidget() {
        try {
          if (!this._gtasksActive() || !this._gtasksMigrated()) return;
          const T = global.electronAPI && global.electronAPI.todos;
          const target = this._gtasksDefaultTarget();
          if (!T || !target) return;
          const rows = (this.gtasks || []).filter((t) => t.tasklistId === target.id && t.status !== 'completed' && !String(t.id).startsWith('tmp_'))
            .map((t) => ({ id: 'gt:' + t.tasklistId + ':' + t.id, text: t.title, done: false }));
          const json = JSON.stringify(rows);
          if (this._gtasksMirrorJson === json) return;
          this._gtasksMirrorJson = json;
          this._gtasksMirrorEcho = true; // 곧 돌아올 todos:changed 는 내 미러 에코
          T.set(rows);
        } catch (_) {}
      },
      // todos:changed 수신(위젯·다른 창 포함). 구글 모드면 위젯 조작(gt: 완료/삭제·새 항목 추가)을 구글에 반영.
      _onTodosChanged(list) {
        const arr = list || [];
        // 전환 중엔 위젯발 변경을 무시한다 — 대상 목록이 비어 addGTask 가 조용히 삼키고, 절차 끝의 미러가 덮어 사라진다.
        if (this.state.gtasksSwitching) return;
        // 이관 중의 변경은 «내가 만든 것»이다(성공분을 로컬에서 지우는 _saveTodos 의 에코).
        //   구글 분기로 흘려보내면 남은 로컬 항목을 중복 생성하고 기존 구글 할 일을 삭제한다.
        if (this._gtasksMigrating) { this.setState({ todos: arr }); return; }
        if (!(this._gtasksActive() && this._gtasksMigrated())) { this.setState({ todos: arr }); this._deriveLocalTodoEvents(); return; }
        if (this._gtasksMirrorEcho) { this._gtasksMirrorEcho = false; this.setState({ todos: arr }); this._deriveLocalTodoEvents(); return; }
        const target = this._gtasksDefaultTarget();
        const cur = new Map((this.gtasks || []).filter((t) => target && t.tasklistId === target.id && t.status !== 'completed')
          .map((t) => ['gt:' + t.tasklistId + ':' + t.id, t]));
        const seen = new Set();
        for (const it of arr) {
          if (!it) continue;
          const id = String(it.id || '');
          if (id.startsWith('gt:')) {
            seen.add(id);
            const t = cur.get(id);
            if (t && it.done) this.toggleGTask(t);          // 위젯에서 완료 체크
          } else if (it.text) {
            this.addGTask(it.text);                          // 위젯에서 새 할 일 추가 → 구글로
          }
        }
        for (const [id, t] of cur) { if (!seen.has(id)) this.deleteGTask(t); } // 위젯에서 × 삭제
        this.setState({ todos: arr }); this._deriveLocalTodoEvents();
      },

      // ── 연결 계정 전환 절차(§5-1) ──
      //   A 켜기 · B 끄기 · C 계정 바꾸기 · D 계정 해제가 «모두» 이 순서를 탄다.
      //   nextRaw: 계정 id | '__off__'(끔). 확인창 승인(1단계)은 호출부가 이미 마쳤다.
      async _gtasksSwitchTo(nextRaw, prevAcctOverride) {
        if (this.state.gtasksSwitching) return;
        // 2. 실행취소 큐 정리 — 안 지우면 5초 안에 「실행 취소」를 눌렀을 때 «옛 계정»에 되살아난다
        if (this._todoUndoT) { clearTimeout(this._todoUndoT); this._todoUndoT = null; }
        if (this._snackTimer && this.state.snack && this.state.snack.undoFn) { clearTimeout(this._snackTimer); this._snackTimer = null; }
        this.setState({ todoUndo: null, snack: (this.state.snack && this.state.snack.undoFn) ? null : this.state.snack });
        // 3. 직전 값 스냅샷 → 저장 보호. 이웃 provider 의 _saveEventCache 가 «비운» gtasks 를 확정 저장하는 것을 막는다.
        //   ⚠️ 계정 해제 경로는 이미 계정이 목록에서 빠진 뒤라 _gtasksAccountId() 가 «새» 계정을 준다.
        //      스냅샷의 데이터는 옛 계정 것이므로 라벨도 옛 계정이어야 부팅 대조가 옳게 판단한다.
        this._gtasksSaveSnapshot = { gtasks: this.gtasks || [], gtaskLists: this.gtaskLists || [],
          accountId: (prevAcctOverride !== undefined) ? prevAcctOverride : this._gtasksAccountId() };
        // 4. 비우기(인스턴스 필드)
        this.gtasks = []; this.gtaskLists = []; this.gtaskEvents = [];
        this._gtasksReady = false; this._gtasksMirrorJson = null;
        // 5. 지정값 저장 → 6. 전환 플래그(여기서부터 _gtasksActive() 는 true 고정)
        this._gtasksSetAccountRaw(nextRaw);
        this.setState({ gtasksSwitching: true, gtasksReconsent: false });
        this._gtAcctArmProgress();   // 스켈레톤은 300ms 뒤에만 — 입력 비활성은 위 플래그로 «즉시»
        const gen = this._gtasksSwitchGen = (this._gtasksSwitchGen || 0) + 1;
        // 7. 끔이면 미러 정리, 아니면 새 계정 로드
        if (nextRaw === GT_OFF) {
          this._gtasksSaveSnapshot = { gtasks: [], gtaskLists: [], accountId: null }; // 끔은 「비우는 것」이 의도
          this._gtasksLastLoadOk = true;
          this._gtasksCleanupMirror();
          if (this._saveEventCache) this._saveEventCache();  // 캐시에서도 지운다 — 안 지우면 재시작 때 구글 모드로 부활
        } else {
          await this.loadGTasks(this._gtasksAccountId());
          // 지정한 계정의 할 일 목록이 옛 설정 때문에 달력에서 숨겨져 있으면 여기서 되돌린다.
          this._gtAcctUnhideLists(this._gtasksAccountId());
        }
        if (gen !== this._gtasksSwitchGen) return;   // 겹쳐 돌린 전환 — 마무리는 뒤엣것이 한다
        // 8. 플래그 해제 + 미러 + 재렌더(생략하면 로딩 표시가 영구 고정된다)
        this._gtAcctDisarmProgress();
        this.setState({ gtasksSwitching: false });
        this._mirrorGtasksToWidget();
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
      },

      // 구글 모드가 «확정적으로» 끝났을 때 위젯 미러(gt: id)를 화면·공유 store 양쪽에서 걷어낸다.
      //   ⚠️ 이관을 마친 사용자의 state.todos 는 전부 gt: 미러다 — 안 걷으면 동의하지 않은 「구글→로컬 복사」가 남는다.
      //   진짜 로컬 항목(gt: 아닌 id)은 그대로 남아 되돌아온다 — 이것이 옳은 동작이다(§4-B).
      _gtasksCleanupMirror() {
        const rest = (this.state.todos || []).filter((t) => t && !String(t.id || '').startsWith('gt:'));
        this._gtasksMirrorJson = null;
        if (rest.length === (this.state.todos || []).length) return;
        if (this._saveTodos) this._saveTodos(rest); else this.setState({ todos: rest });
      },

      // 계정 해제(§4-D): 해제한 계정이 «할 일 계정»일 때만 정리한다.
      //   무관한 계정(캘린더용)을 끊었는데 패널이 통째로 재로딩되면 엉뚱한 피해다.
      //   남은 구글 계정이 없으면 저장값을 '__off__' 로 «명시» — '' 로 두면 다음에 아무 계정이나
      //   연결했을 때 「미지정 → 첫 계정」 자동 해석을 다시 타서 지정하지 않은 계정이 붙는다.
      async _gtasksAfterDisconnect(accountId, prevTaskAcct) {
        if (!accountId || accountId !== prevTaskAcct) return;
        const rest = (this.state.googleAccounts || []).filter((a) => a.id !== accountId);
        await this._gtasksSwitchTo(rest.length ? rest[0].id : GT_OFF, prevTaskAcct);
      },

      // 재동의(스코프 업그레이드): 기존 연결 흐름 재사용 — 같은 계정 선택 시 tasks 동의만 추가로 뜸.
      // 재동의(스코프 업그레이드) — 할 일 범위를 «명시적으로» 요구한다(기본 연결에는 없다).
      async gtasksReconnect() { await this.connectGoogle({ withTasks: true }); if (this.state.gtasksSwitching) return; await this.loadGTasks(); },

    });
  }
  global.PlanBCalendarRegisterGTasksHelpers = registerPlanBCalendarGTasksHelpers;
})(window);
