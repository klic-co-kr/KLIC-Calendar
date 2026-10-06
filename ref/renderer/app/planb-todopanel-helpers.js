// Purpose: 사이드바 「할 일」 패널 UI — 뷰모델과 인터랙션(제목 수정·마감일 팝오버·완료 접기·목록 관리).
//   마크업은 app.dc.html, 로직은 전부 이 파일(APP_DC_RULES 준수).
//   데이터·API 계층은 planb-gtasks-helpers.js(로드·CRUD·이관·위젯 미러)가 담당한다 — 여기서는 그걸 호출만 한다.
//   설계 정본: desktop-app/TODO_PANEL_GUIDE.md (시안 `reference/할일 패널 재설계.dc.html`)
//
// 이 패널의 단 하나의 제약은 폭이다: 사이드바 284 → 카드 260 → 카드 안쪽 228px.
//   그래서 「정보는 상시, 행동은 hover」다 — 마감일 배지는 늘 보이고 삭제 ×는 hover 에만 나온다.
//   × 자리(18+10=28px)를 평상시 제목에 돌려주면 제목 가용 폭이 172 → 200px 이 된다(가이드 §1).
//   ⚠️ 그래서 × 는 opacity 가 아니라 display 로 숨긴다 — opacity:0 은 자리를 그대로 먹어 폭이 안 돌아온다.
//
// 어느 기능도 «행을 키우지 않는다»(가이드 §7). 제목은 그 자리에서 input 이 되고, 마감일은 팝오버로
//   빠지고, 완료 접기와 목록 관리는 행 밖(요약 행·카드 헤더)에 산다. 행이 커지면 아래가 밀려
//   커서 밑의 대상이 바뀌고 스크롤이 흔들린다 — 캘린더에서 hover 확장을 폐기한 것과 같은 함정이다.
(function (global) {
  const LS_SHOW_DONE = 'plan_todo_show_done';   // 완료 항목 표시(전역)
  const LS_LIST_ORDER = 'plan_todo_list_order'; // 목록 표시 순서 — 구글 API 에 순서가 없어 로컬 보관
  const LS_ADD_TARGET = 'plan_todo_add_target'; // 마지막에 고른 «추가 대상» 목록 id

  function registerPlanBCalendarTodoPanelHelpers(Component) {
    if (!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {

      // ── 영속(로컬) ──
      _todoShowDone() {
        if (this._todoShowDoneCache == null) {
          try { this._todoShowDoneCache = localStorage.getItem(LS_SHOW_DONE) !== '0'; } catch (_) { this._todoShowDoneCache = true; }
        }
        return this._todoShowDoneCache;
      },
      _todoToggleShowDone() {
        const v = !this._todoShowDone();
        this._todoShowDoneCache = v;
        try { localStorage.setItem(LS_SHOW_DONE, v ? '1' : '0'); } catch (_) {}
        this.setState({ todoMenu: false, __tick: (this.state.__tick || 0) + 1 });
      },
      _todoListOrder() {
        if (!this._todoListOrderCache) {
          try { this._todoListOrderCache = JSON.parse(localStorage.getItem(LS_LIST_ORDER) || '[]') || []; } catch (_) { this._todoListOrderCache = []; }
        }
        return this._todoListOrderCache;
      },
      _todoSaveListOrder(ids) {
        this._todoListOrderCache = ids;
        try { localStorage.setItem(LS_LIST_ORDER, JSON.stringify(ids)); } catch (_) {}
      },
      // 저장된 순서를 적용하되, 새로 생긴 목록은 뒤에 붙인다(구글에서 만든 목록이 사라지지 않게).
      _todoOrderedLists() {
        const lists = (this.gtaskLists || []).slice();
        const order = this._todoListOrder();
        if (!order.length) return lists;
        const rank = new Map(order.map((id, i) => [id, i]));
        return lists.sort((a, b) => (rank.has(a.id) ? rank.get(a.id) : 1e6) - (rank.has(b.id) ? rank.get(b.id) : 1e6));
      },
      _todoMoveList(list, dir) {
        const ids = this._todoOrderedLists().map((l) => l.id);
        const i = ids.indexOf(list.id), j = i + dir;
        if (i < 0 || j < 0 || j >= ids.length) return;
        ids.splice(j, 0, ids.splice(i, 1)[0]);
        this._todoSaveListOrder(ids);
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
      },

      // ── A. 추가 대상 목록 ──
      //   Google Tasks API 는 할 일을 다른 목록으로 «이동»시키지 못한다(tasks.move 는 같은 목록 안
      //   위치만). 옮기려면 지우고 다시 만드는 수밖에 없어 완료 이력이 사라진다 — 그래서
      //   «추가하는 순간»이 목록을 정할 유일한 기회이고, 되돌릴 수 없는 결정은 행하기 전에 보여야 한다.
      //
      //   기본값: 마지막에 고른 목록 → 없거나 사라졌으면 «화면 맨 위» 목록.
      //   ⚠️ 구글이 준 첫 목록이 아니다. 사용자가 순서를 바꿨다면 그것이 그 사람의 우선순위이고,
      //   「순서를 바꿔도 추가는 첫 목록으로 간다」는 어긋남도 이것으로 함께 풀린다.
      _todoAddTarget() {
        const lists = this._todoOrderedLists();
        if (!lists.length) return null;
        let saved = null;
        try { saved = localStorage.getItem(LS_ADD_TARGET); } catch (_) {}
        // 저장된 목록이 삭제됐거나 계정 연결이 끊겼으면 조용히 폴백한다 — 오류를 띄우지 않는다
        return lists.find((l) => l.id === saved) || lists[0];
      },
      _todoSetAddTarget(l) {
        try { localStorage.setItem(LS_ADD_TARGET, l.id); } catch (_) {}
        this.setState({ todoListPick: false });
        this._todoRefocusInput();
      },
      // 목록 선택 팝오버는 «칩»에 앵커한다 — 조상에 오프셋을 주면 칩과 입력칸을 덮어
      //   「무엇을 고르는 중인지」가 안 보인다(마감일 팝오버에서 이미 겪었다).
      _todoListPickOpen(domEv) {
        if (this.state.todoListPick) { this.setState({ todoListPick: false }); return; }
        this._setPopAnchor(domEv, { todoListPick: true, todoEdit: null, todoDue: null, todoMenu: false, todoListEdit: null });
      },
      // 팝오버에서 고른 뒤 입력으로 돌아온다 — 칩은 포커스 중에만 보이므로 포커스를 잃으면 칩도 사라진다.
      _todoRefocusInput() {
        setTimeout(() => {
          try { const el = document.querySelector('[data-todoinput]'); if (el && el.focus) el.focus(); } catch (_) {}
        }, 0);
      },

      // ── A-3 삭제 실행 취소(5초) ──
      //   추가 직후에는 스낵바를 쓰지 않기로 했는데(결과가 화면에 남으므로) 삭제는 다르다 —
      //   화면에서 «사라지고» 되돌릴 방법이 없다. 같은 원칙의 서로 다른 결론이다.
      //   확인 대화상자는 쓰지 않는다: 할 일 삭제는 흔한 동작이라 매번 물으면 마찰이 크고,
      //   실행 취소가 더 값싸다.
      _todoUndoArm(task) {
        if (this._todoUndoT) { clearTimeout(this._todoUndoT); this._todoUndoT = null; }
        this.setState({ todoUndo: { title: task.title, tasklistId: task.tasklistId, accountId: task.accountId, due: task.due || null, status: task.status } });
        this._todoUndoT = setTimeout(() => { this.setState({ todoUndo: null }); this._todoUndoT = null; }, 5000);
      },
      // 마감일 이동 실행취소(캘린더 드래그). 삭제 복원과 «같은 슬롯»을 쓰고 kind 로 가른다.
      //   ⚠️ 이 바는 사이드바 위젯 안이 아니라 «전역 스낵바»로 나간다 — 드래그는 캘린더에서 일어나므로
      //   되돌리기도 그 자리 근처여야 하고, 할 일 위젯을 숨겨두면 위젯 안 바는 아예 안 보인다.
      _todoUndoArmDue(task, prevDue, ymd) {
        if (this._todoUndoT) { clearTimeout(this._todoUndoT); this._todoUndoT = null; }
        const m = Number(String(ymd).slice(5, 7)), d = Number(String(ymd).slice(8, 10));
        this._snackUndo('「' + task.title + '」 마감일 → ' + m + '월 ' + d + '일', () => {
          const t = (this.gtasks || []).find((x) => x.id === task.id && x.tasklistId === task.tasklistId);
          if (t) this.setGTaskDue(t, prevDue);
        }, 5000);
      },

      // 복원은 «같은 목록에 다시 만드는 것»이다 — 구글이 삭제된 task 를 되살려주지 않는다.
      //   그래서 id 는 새로 발급된다(완료 이력이 아니라 항목 자체를 되돌리는 것이 목적).
      async _todoUndoRun() {
        const u = this.state.todoUndo;
        if (!u) return;
        if (this._todoUndoT) { clearTimeout(this._todoUndoT); this._todoUndoT = null; }
        this.setState({ todoUndo: null });
        if (!this._gtasksapi) return;
        const r = await this._gtasksapi.insert({ accountId: u.accountId, tasklistId: u.tasklistId, title: u.title, due: u.due, status: u.status });
        if (r && r.error) { this._snack('복원 실패'); return; }
        this.gtasks = [{ id: r.id, tasklistId: u.tasklistId, tasklistTitle: (this.gtaskLists || []).find((l) => l.id === u.tasklistId)?.title || '',
          accountId: u.accountId, title: u.title, notes: '', due: u.due, status: u.status, completedAt: null, position: '', updated: null, link: null },
          ...(this.gtasks || [])];
        this._deriveGtaskEvents();
        if (this._mirrorGtasksToWidget) this._mirrorGtasksToWidget();
        if (this._saveEventCache) this._saveEventCache();
        this.setState({ __tick: (this.state.__tick || 0) + 1 });
        this._todoPulse(r.id);
      },

      // ── 열고 닫기(팝오버·메뉴는 서로 배타) ──
      _todoCloseAll(extra) {
        this.setState(Object.assign({ todoEdit: null, todoDue: null, todoMenu: false, todoListEdit: null, todoListNew: null, todoListPick: false }, extra || {}));
      },
      _todoAnyOpen() {
        const s = this.state;
        return !!(s.todoEdit || s.todoDue || s.todoMenu || s.todoListEdit || s.todoListNew != null || s.todoListPick);
      },

      // ── §2 제목 인라인 수정 ──
      //   진입은 제목 «한 번» 클릭. 체크 원과 × 는 이미 별개 히트존이라 제목 영역은 비어 있는 제스처다.
      _todoEditStart(t) {
        this.setState({ todoEdit: { id: t.id, text: t.title }, todoDue: null, todoMenu: false, todoListEdit: null });
      },
      _todoEditCommit(t) {
        const e = this.state.todoEdit;
        if (!e || e.id !== t.id) return;
        const next = String(e.text || '').trim();
        this.setState({ todoEdit: null });
        if (!next) return;                       // 빈 제목은 «취소» — 삭제로 해석하지 않는다(가이드 §2)
        this.renameGTask(t, next);
      },
      _todoEditKey(ev, t) {
        if (!ev) return;
        if (ev.key === 'Enter') { ev.preventDefault(); this._todoEditCommit(t); }
        else if (ev.key === 'Escape') { ev.preventDefault(); ev.stopPropagation(); this.setState({ todoEdit: null }); }
      },

      // ── §3 마감일 ──
      //   배치는 공용 팝오버(_popStyle)가 «앵커 rect 기준 fixed」로 계산한다 — 트리거의 화면 좌표를
      //   기억해 두는 것이 전부다(_setPopAnchor). 그래서 행 아래 6px 에 뜨면서도 사이드바
      //   스크롤 컨테이너에 잘리지 않는다.
      _todoDueOpen(domEv, t) {
        const base = t.due || this._ymd(this.TODAY);
        this._setPopAnchor(domEv, { todoDue: t.id, todoDueM: String(base).slice(0, 7), todoEdit: null, todoMenu: false, todoListEdit: null, todoListNew: null });
      },
      _todoDueShiftMonth(step) {
        const m = String(this.state.todoDueM || this._ymd(this.TODAY).slice(0, 7));
        const [y, mo] = m.split('-').map(Number);
        const d = new Date(y, mo - 1 + step, 1);
        this.setState({ todoDueM: d.getFullYear() + '-' + String(d.getMonth() + 1).padStart(2, '0') });
      },
      _todoDuePick(t, ymd) {
        this.setState({ todoDue: null });
        // 어댑터에 tasklistId 가 없으면 로컬(이 PC) 할 일이다 — 팝오버 자체는 둘을 구분하지 않는다.
        if (!t.tasklistId) { this._setLocalTodoDue(t, ymd); return; }
        this.setGTaskDue(t, ymd);
      },

      // 프리셋 3개 — 할 일 마감일은 대부분 오늘·내일·이번 주다(가이드 §3).
      _todoDuePresets(t) {
        const T = this.TODAY;
        const mk = (d) => this._ymd(d);
        const today = new Date(T.getFullYear(), T.getMonth(), T.getDate());
        const tomorrow = new Date(today); tomorrow.setDate(today.getDate() + 1);
        const nextMon = new Date(today);
        nextMon.setDate(today.getDate() + ((8 - today.getDay()) % 7 || 7));   // 다음 주 월요일(오늘이 월요일이면 다음 주)
        return [
          { key: 'today', label: '오늘', ymd: mk(today) },
          { key: 'tomorrow', label: '내일', ymd: mk(tomorrow) },
          { key: 'nextmon', label: '다음 주 월요일', ymd: mk(nextMon) },
        ].map((p) => {
          const sel = t.due === p.ymd;
          // 선택 표시는 POPOVER_SELECTION_GUIDE 규칙 — 틴트 + 700 + 우측 체크(글자에 색을 쓰지 않는다)
          return {
            label: p.label, sub: (Number(p.ymd.slice(5, 7)) + '/' + Number(p.ymd.slice(8, 10))),
            sel, bg: sel ? 'var(--accent-soft,rgba(90,185,139,.06))' : 'transparent', weight: sel ? '700' : '500',
            onPick: () => this._todoDuePick(t, p.ymd),
          };
        });
      },

      // 미니 달력 격자 — 앞 공백 + 그 달 날짜. 선택일 accent 채움 · 오늘 옅은 배경.
      _todoDueGrid(t, acc) {
        const m = String(this.state.todoDueM || this._ymd(this.TODAY).slice(0, 7));
        const [y, mo] = m.split('-').map(Number);
        const first = new Date(y, mo - 1, 1);
        const lastDay = new Date(y, mo, 0).getDate();
        const todayYmd = this._ymd(this.TODAY);
        const cells = [];
        for (let i = 0; i < first.getDay(); i++) cells.push({ n: '', empty: true, c: 'transparent', bg: 'transparent', w: '500', onPick: () => {} });
        for (let d = 1; d <= lastDay; d++) {
          const ymd = y + '-' + String(mo).padStart(2, '0') + '-' + String(d).padStart(2, '0');
          const isSel = t.due === ymd, isToday = ymd === todayYmd;
          const dow = new Date(y, mo - 1, d).getDay();
          cells.push({
            n: String(d), empty: false,
            c: isSel ? '#fff' : (dow === 0 ? 'var(--danger-fg,#C4443C)' : 'var(--text,#3A3F4E)'),
            bg: isSel ? acc : (isToday ? 'var(--surface2,#F1F3F9)' : 'transparent'),
            w: (isSel || isToday) ? '700' : '500',
            onPick: () => this._todoDuePick(t, ymd),
          });
        }
        return cells;
      },

      // 마감일 팝오버 뷰모델 — 구글 할 일과 로컬 할 일이 «같은 팝오버»를 쓴다.
      //   task 는 { id, due, title, tasklistId } 만 보면 되는 최소 형태다(로컬은 어댑터가 씌워 준다).
      _todoDuePopVM(vm, task, acc) {
        vm.duePopOn = !!task;
        if (!task) return vm;
        const m = String(this.state.todoDueM || '');
        vm.duePresets = this._todoDuePresets(task);
        vm.dueMonthLabel = m.slice(0, 4) + '년 ' + Number(m.slice(5, 7)) + '월';
        vm.dueDows = ['일', '월', '화', '수', '목', '금', '토'].map((d, i) => ({ t: d, c: i === 0 ? 'var(--danger-fg,#C4443C)' : 'var(--muted,#9AA0B0)' }));
        vm.dueDays = this._todoDueGrid(task, acc);
        vm.duePrev = () => this._todoDueShiftMonth(-1);
        vm.dueNext = () => this._todoDueShiftMonth(1);
        vm.dueHasValue = !!task.due;
        vm.dueClear = () => this._todoDuePick(task, null);
        return vm;
      },

      // ── §5 목록 관리 ──
      _todoListRenameStart(l) {
        this.setState({ todoListEdit: { id: l.id, text: l.title }, todoEdit: null, todoDue: null, todoMenu: false });
      },
      _todoListRenameCommit(l) {
        const e = this.state.todoListEdit;
        if (!e || e.id !== l.id) return;
        const next = String(e.text || '').trim();
        this.setState({ todoListEdit: null });
        if (!next) return;
        this.renameGTaskList(l, next);
      },
      _todoListRenameKey(ev, l) {
        if (!ev) return;
        if (ev.key === 'Enter') { ev.preventDefault(); this._todoListRenameCommit(l); }
        else if (ev.key === 'Escape') { ev.preventDefault(); ev.stopPropagation(); this.setState({ todoListEdit: null }); }
      },
      // 목록 추가는 «인라인 입력»이다 — Electron 은 window.prompt 를 지원하지 않고,
      //   확인창을 띄우는 것도 이 패널의 조용함과 맞지 않는다. 목록 맨 아래에 입력 행이 열린다.
      _todoListAdd() { this.setState({ todoMenu: false, todoListNew: '', todoEdit: null, todoDue: null, todoListEdit: null }); },
      _todoListNewCommit() {
        const v = String(this.state.todoListNew || '').trim();
        this.setState({ todoListNew: null });
        if (v) this.createGTaskList(v);
      },
      _todoListNewKey(ev) {
        if (!ev) return;
        if (ev.key === 'Enter') { ev.preventDefault(); this._todoListNewCommit(); }
        else if (ev.key === 'Escape') { ev.preventDefault(); ev.stopPropagation(); this.setState({ todoListNew: null }); }
      },
      _todoMenuItems() {
        const lists = this._todoOrderedLists();
        const first = lists[0];
        return [
          { key: 'add', label: '목록 추가', onClick: () => this._todoListAdd() },
          { key: 'rename', label: '목록 이름 변경', onClick: () => { this.setState({ todoMenu: false }); if (first) this._todoListRenameStart(first); } },
          { key: 'order', label: this.state.todoOrder ? '순서 바꾸기 끝내기' : '목록 순서 바꾸기', onClick: () => this.setState({ todoMenu: false, todoOrder: !this.state.todoOrder }) },
          { key: 'done', label: '완료 항목 표시', check: this._todoShowDone(), onClick: () => this._todoToggleShowDone() },
          { key: 'open', label: '구글에서 열기', onClick: () => { this.setState({ todoMenu: false }); this._openExternalUrl('https://tasks.google.com/'); } },
        ];
      },

      // ── 뷰모델 ──
      //   행 하나에 들어가는 것: 체크 · 제목(또는 input) · 마감일 배지 · [hover] 달력 아이콘 · [hover] ×
      _todoPanelVM(acc) {
        const active = this._gtasksActive();
        const offer = this.state.gtasksMigrateOffer;
        const vm = {
          gtasksMode: active, gtasksLocalMode: !active,
          gtasksReconsent: !!this.state.gtasksReconsent && !!(this.state.googleStatus && this.state.googleStatus.connected),
          // 배너에 «계정명»을 넣는다 — 계정이 여럿이면 어느 것을 다시 연결할지 알 수 없었다.
          gtasksReconsentText: 'Google 할 일을 쓰려면 ' + (this._gtAcctName(this._gtasksAccountId()) || 'Google') + ' 계정을 다시 연결해 주세요',
          gtasksReconnect: () => this.gtasksReconnect(),
          gtasksMigrate: active && !!offer, gtasksMigrateCount: offer ? offer.count : 0,
          gtasksMigrateText: offer
            ? (offer.retry
                ? ('할 일 ' + offer.count + '개가 이 PC에 남았습니다. 다시 시도할까요?')
                : ('이 PC의 할 일 ' + offer.count + '개를 Google 할 일로 옮길까요? 옮기면 다른 기기와도 동기화됩니다.'))
            : '',
          gtasksMigrateBtn: (offer && offer.retry) ? '다시 시도' : '옮기기',
          gtasksMigrateRun: () => this.runGTasksMigration(), gtasksMigrateDefer: () => this.deferGTasksMigration(),
          gtaskSections: [], gtasksRemainCount: '', todoInputDis: !!this.state.gtasksSwitching,
          todoMenuOpen: false, todoMenuItems: [],
          todoMenuToggle: (de) => (this.state.todoMenu
            ? this.setState({ todoMenu: false })
            : this._setPopAnchor(de, { todoMenu: true, todoEdit: null, todoDue: null, todoListEdit: null, todoListNew: null })),
        };
        // 로컬 모드: 「이 PC」 라벨·빈 목록 안내는 이쪽에도 필요하다(끔 상태가 바로 여기다).
        if (!active) {
          Object.assign(vm, this._gtAcctPanelVM(false, (this.state.todos || []).length > 0));
          // 로컬 할 일도 마감일을 쓴다 — 같은 팝오버를 어댑터로 태운다(planb-localtodo-helpers).
          const lt = this.state.todoDue ? (this.state.todos || []).find((x) => x && x.id === this.state.todoDue) : null;
          this._todoDuePopVM(vm, lt ? this._localTodoAsTask(lt) : null, acc);
          return vm;
        }

        vm.todoMenuOpen = !!this.state.todoMenu;
        vm.todoMenuBg = this.state.todoMenu ? 'var(--surface2,#F1F3F9)' : 'transparent';
        vm.todoMenuItems = this._todoMenuItems().map((m) => ({ label: m.label, hasCheck: !!m.check, onClick: m.onClick }));
        // 마감일 팝오버 내용은 «지금 열린 하나»뿐이라 최상위에 둔다(공용 팝오버 블록이 렌더한다).
        this._todoDuePopVM(vm, (this.gtasks || []).find((x) => x.id === this.state.todoDue), acc);
        vm.todoInputDis = !!this.state.gtasksSwitching;   // 보이는 것은 늦춰도 되지만 받는 것은 늦추면 안 된다
        vm.todoListNewOpen = this.state.todoListNew != null;
        vm.todoListNewText = this.state.todoListNew || '';
        vm.todoListNewChange = (ev) => this.setState({ todoListNew: ev.target.value });
        vm.todoListNewKey = (ev) => this._todoListNewKey(ev);
        vm.todoListNewBlur = () => this._todoListNewCommit();

        const showDone = this._todoShowDone();
        const orderMode = !!this.state.todoOrder;
        const edit = this.state.todoEdit, dueOpenId = this.state.todoDue, listEdit = this.state.todoListEdit;
        const doneOpen = !!this.state.todoDoneOpen;
        const todayYmd = this._ymd(this.TODAY);

        const fmtDue = (due) => Number(due.slice(5, 7)) + '/' + Number(due.slice(8, 10));
        const dueTone = (due) => (due < todayYmd ? 'var(--danger-fg,#C4443C)' : 'var(--text2,#4A4F60)'); // 지남=경고(accent 아님), 그 밖=본문색
        const mkRow = (t) => {
          const done = t.status === 'completed';
          const editing = !!(edit && edit.id === t.id);
          const dueOpen = dueOpenId === t.id;
          return {
            id: t.id, text: t.title,
            editing, notEditing: !editing, editText: editing ? edit.text : '',
            editUnderline: '1.5px solid ' + acc,
            // 편집 중 행 배경. hover 배경과 «같은 방식»으로 좌우를 빼고 넣어 높이가 변하지 않게 한다
            //   (margin:0 -6px + padding:6px → 상하 padding 은 평상시와 같은 6px).
            rowStyle: editing ? 'background:var(--accent-soft,rgba(90,185,139,.08));margin:0 -6px;padding:6px;' : '',
            accColor: acc,
            // 수정 중에는 배지와 × 를 숨긴다 — 입력 중 오클릭으로 삭제되면 복구할 수 없다(가이드 §2)
            hasDue: !!t.due && !editing, dueLabel: t.due ? fmtDue(t.due) : '', dueColor: t.due ? dueTone(t.due) : '',
            // 팝오버 열린 배지는 틴트로 「지금 이 행」을 말한다
            dueBg: dueOpen ? 'var(--surface2,#EDEFF5)' : 'transparent',
            showActs: !editing,                       // hover 로 나타나는 것들(×, 달력 아이콘)
            showCalIcon: !t.due && !editing,          // 마감일 없는 행만 hover 시 달력 아이콘
            ringColor: done ? acc : 'var(--muted,#D2D7E2)', fillColor: done ? acc : 'var(--card,#fff)',
            checkColor: done ? '#fff' : 'transparent',
            textColor: done ? 'var(--muted,#B0B5C2)' : 'var(--text,#3A3F4E)', deco: done ? 'line-through' : 'none',
            onToggle: () => this.toggleGTask(t),
            onDelete: () => this.deleteGTask(t),
            onTitleClick: () => this._todoEditStart(t),
            onEditChange: (ev) => this.setState({ todoEdit: { id: t.id, text: ev.target.value } }),
            onEditKey: (ev) => this._todoEditKey(ev, t),
            onEditBlur: () => this._todoEditCommit(t),   // 포커스 이탈도 저장(가이드 §2)
            onDueClick: (de) => (dueOpen ? this.setState({ todoDue: null }) : this._todoDueOpen(de, t)),
            onHover: (de) => this._todoHoverEnter(de, t),
            onHoverOut: () => this._evHoverLeave(),
            pulseCls: this._todoHlCls(t.id),   // 방금 추가된 항목 1회 강조(스낵바 대신)
            hasListLabel: false, listLabel: '',                // 완료 통합 목록에서만 채운다(B-2)
            dueOpen,
          };
        };

        let remain = 0, lastAcct = null;
        const lists = this._todoOrderedLists();
        const doneAllLists = [];   // B-2: 완료는 목록별이 아니라 카드 맨 아래 «하나»로 모은다
        const openOf = (l) => (this.gtasks || []).filter((t) => t.tasklistId === l.id && t.status !== 'completed');
        // B-3: «미완료»가 0이면 헤더까지 숨긴다 — 완료는 카드 맨 아래로 모였으니 접근이 끊기지 않는다.
        //   순서 바꾸기 중에는 대상이라 보여야 한다(가이드 §6).
        const shown = lists.filter((l) => openOf(l).length || orderMode);
        // 그룹 헤더는 «묶을 것이 둘 이상일 때»만 — 계정을 하나만 연결했으면 이 줄 자체가 없다.
        //   ⚠️ 판정은 «실제로 렌더되는 섹션» 기준이다. 전체 목록으로 세면, 둘째 계정의 목록이
        //   미완료 0 이라 숨겨졌는데도 헤더가 남아 「한 계정만 보이는데 계정 헤더가 있는」 화면이 된다.
        //   ⚠️ accountId 종류만 세도 안 된다. undefined 와 'default' 로 섞여 들어오면 계정이 하나인데도
        //   2로 세어 헤더가 나타난다. 정규화 + 연결 계정 수를 함께 본다.
        const acctKinds = new Set(shown.map((l) => 'g:' + (l.accountId || 'default')));
        const multiAcct = acctKinds.size > 1 && (this.state.googleAccounts || []).length > 1;
        lists.forEach((l, li) => {
          const all = (this.gtasks || []).filter((t) => t.tasklistId === l.id);
          const open = all.filter((t) => t.status !== 'completed');
          all.filter((t) => t.status === 'completed').forEach((t) => doneAllLists.push({ t, list: l }));
          remain += open.length;
          if (!open.length && !orderMode) return;
          const acctKey = 'g:' + (l.accountId || 'default');
          const groupLabel = (multiAcct && acctKey !== lastAcct) ? this._todoAcctLabel(l.accountId) : '';
          lastAcct = acctKey;
          const editingList = !!(listEdit && listEdit.id === l.id);
          const calOff = this._gtAcctListCalOff(l);
          vm.gtaskSections.push({
            key: l.id,
            // 이 목록이 달력에서 꺼져 있으면 알린다 — 안 그러면 「패널엔 있는데 달력엔 없다」의
            //   원인을 찾을 수 없다(gt: 행은 꺼지면 사이드바 캘린더 목록에서 사라진다).
            calOff, onCalOn: () => this._gtAcctListCalOn(l),
            groupLabel, hasGroup: !!groupLabel,
            title: l.title,                       // 목록 헤더는 «목록명 + 개수»만 — provider 명을 반복하지 않는다(가이드 §6)
            count: open.length,
            editingList, notEditingList: !editingList, listEditText: editingList ? listEdit.text : '',
            onTitleClick: () => this._todoListRenameStart(l),
            onListEditChange: (ev) => this.setState({ todoListEdit: { id: l.id, text: ev.target.value } }),
            onListEditKey: (ev) => this._todoListRenameKey(ev, l),
            onListEditBlur: () => this._todoListRenameCommit(l),
            orderMode,
            upColor: li > 0 ? 'var(--text2,#4A4F60)' : 'var(--line,#E4E7EF)',
            downColor: li < lists.length - 1 ? 'var(--text2,#4A4F60)' : 'var(--line,#E4E7EF)',
            onUp: () => this._todoMoveList(l, -1), onDown: () => this._todoMoveList(l, 1),
            rows: open.map(mkRow),
          });
        });
        vm.gtasksRemainCount = remain + '개 남음';

        // B-2: 완료 «한 줄». 목록 수가 늘어도 항상 1줄이고, 미완료 섹션들이 붙어 「남은 일」이 연속으로 읽힌다.
        //   펼치면 각 항목에 목록명 라벨을 붙여 어디 것인지 알린다.
        vm.hasDone = showDone && doneAllLists.length > 0;
        vm.doneLabel = '완료 ' + doneAllLists.length + '개';
        vm.doneOpen = doneOpen;
        vm.doneRot = doneOpen ? 180 : 0;
        vm.onDoneToggle = () => this.setState({ todoDoneOpen: !this.state.todoDoneOpen });
        vm.doneRows = doneOpen ? doneAllLists
          .sort((a, b) => String(b.t.completedAt || '').localeCompare(String(a.t.completedAt || '')))
          .slice(0, 20)
          .map(({ t, list }) => Object.assign(mkRow(t), { listLabel: list.title, hasListLabel: true })) : [];
        // ── A. 추가 대상 칩 + 선택 팝오버 ──
        //   칩은 «입력 포커스 중에만» 나타난다. 평상시 아이콘 0개를 지키면서도, 타이핑하려면
        //   포커스가 들어가므로 「추가 직전에 반드시 보인다」가 자동으로 보장된다.
        //   칩이 입력칸 «아래 한 줄»인 이유: 옆에 두면 긴 목록명이 입력을 97px 로 만든다.
        //   아래면 228px 을 다 써서 입력 205px 을 하나도 내주지 않고 이름 전체가 들어간다.
        const target = this._todoAddTarget();
        const pickOn = !!this.state.todoListPick;
        vm.todoTargetName = target ? target.title : '';
        vm.todoChipShow = !!(this.state.todoInputFocus || pickOn) && !!target;
        vm.todoChipBg = pickOn ? 'var(--accent-soft,rgba(90,185,139,.10))' : 'var(--surface2,#EDEFF5)';
        vm.todoChipRing = pickOn ? ('inset 0 0 0 1.5px ' + acc) : 'none';
        vm.todoChipRot = pickOn ? 180 : 0;
        // ⚠️ mousedown 으로 연다 — click 은 input 의 blur 뒤라, 그때는 칩이 이미 사라져 있다.
        vm.todoChipDown = (de) => this._todoListPickOpen(de);
        vm.todoListPickOn = pickOn;
        vm.todoListOpts = lists.map((l) => {
          const openN = (this.gtasks || []).filter((t) => t.tasklistId === l.id && t.status !== 'completed').length;
          const sel = !!(target && l.id === target.id);
          return {
            title: l.title,                                   // 목록 이름은 축약하지 않는다(B-4) — 넘치면 말줄임
            // 빈 목록도 선택지에는 나온다 — 숨기면 새 목록에 첫 항목을 넣을 수 없다
            count: openN ? String(openN) : '비어 있음',
            countColor: openN ? 'var(--muted,#9AA0B0)' : 'var(--muted,#C5CAD6)',
            sel, bg: sel ? 'var(--accent-soft,rgba(90,185,139,.06))' : 'transparent', weight: sel ? '700' : '500',
            onPick: () => this._todoSetAddTarget(l),
          };
        });
        vm.todoListPickAdd = () => this._todoListAdd();
        // A-3 실행 취소 — 어두운 스낵바가 아니라 «팝오버와 같은 표면»이다(라이트=흰 카드).
        //   색을 갖는 것은 「실행 취소」 글자 하나뿐.
        const undo = this.state.todoUndo;
        vm.todoUndoOn = !!undo;
        vm.todoUndoText = undo ? ('「' + undo.title + '」 삭제됨') : '';
        vm.todoUndoRun = () => this._todoUndoRun();
        vm.onTodoFocus = () => this.setState({ todoInputFocus: true });
        vm.onTodoBlur = () => this.setState({ todoInputFocus: false });
        const _hasRows = vm.gtaskSections.some((sec) => sec.rows.length) || doneAllLists.length > 0;
        Object.assign(vm, this._gtAcctPanelVM(true, _hasRows));
        return vm;
      },

      // 계정 헤더 라벨 = «계정명만». provider 는 로고가 말하므로 글자로 반복하지 않는다 —
      //   글자로 적으면 폭만 먹고, 계정이 여럿일 때 정작 구분해야 할 계정명이 뒤로 밀린다.
      //   ⚠️ provider 명으로 폴백하지 말 것. acctInfo().name 은 별칭이 없으면 'Google' 로 떨어지는데,
      //   그걸 그대로 쓰면 계정마다 「Google」 하나만 남아 «구분이 사라진다».
      //   닉네임 → 이메일 로컬파트 순. 계정 칩·캘린더 팝오버가 쓰는 형식과 같다.
      _todoAcctLabel(accountId) {
        const inf = this.acctInfo('g:' + accountId) || {};
        const a = (this.state.googleAccounts || []).find((x) => x.id === accountId);
        const email = a && a.email;
        if (inf.name && inf.name !== 'Google') return inf.name;      // 사용자가 붙인 별칭
        return email ? String(email).split('@')[0] : String(accountId || '');
      },

      // 추가 직후 — 스낵바를 만들지 않는다(대상이 추가하는 순간 화면에 있었으므로 어디로 갔는지 안다).
      //   다만 그 섹션이 접혀 있거나 화면 밖일 수 있으니, 기존 「일정 추가 하이라이트」(pb-pulse,
      //   3s 1회 감쇠)를 그대로 재사용해 새 항목을 한 번 짚어주고 보이는 데까지만 스크롤한다.
      // 할 일 «행»의 강조는 «안쪽» 링(.pbtd-pulse)이다 — 캘린더 카드의 바깥 링(.pb-pulse)을 쓰면
      //   목록 컨테이너(overflow-y:auto)가 좌측을 잘라 한쪽만 잘린 것처럼 보인다(할일 배지 하이라이트 규칙4).
      _todoHlCls(id) { return (id != null && id === this.state.justAddedId) ? 'pbtd-pulse' : ''; },

      _todoPulse(taskId) {
        if (taskId == null) return;
        if (this._todoPulseT) { clearTimeout(this._todoPulseT); this._todoPulseT = null; }
        this.setState({ justAddedId: taskId });
        setTimeout(() => {
          try {
            const el = document.querySelector('.pbtd-row.pbtd-pulse');
            if (el && el.scrollIntoView) el.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
          } catch (_) {}
        }, 40);
        this._todoPulseT = setTimeout(() => { this.setState({ justAddedId: null }); this._todoPulseT = null; }, 3000);
      },

      // 편집 input 이 «열린 순간»에만 포커스를 준다.
      //   ⚠️ 매 렌더마다 focus() 를 부르면 입력 중에 캐럿이 끝으로 튄다. 그래서 전이만 잡는데,
      //   이 프레임워크는 componentDidUpdate 에 prevState 를 넘기지 않으므로 인스턴스 필드로 추적한다
      //   (기존 _lastModal·_lastView 와 같은 패턴).
      _todoFocusEdit() {
        const s = this.state;
        const key = s.todoEdit ? 'row:' + s.todoEdit.id : (s.todoListEdit ? 'list:' + s.todoListEdit.id : (s.todoListNew != null ? 'new' : ''));
        if (this._lastTodoEditKey === key) return;
        this._lastTodoEditKey = key;
        if (!key) return;
        try {
          const el = document.querySelector('.pbtd-edit, .pbtd-newinput');
          if (el && el.focus) { el.focus(); if (el.select) el.select(); }
        } catch (_) {}
      },

      // ── §8 잘린 제목 hover 미리보기 ──
      //   캘린더 카드의 팝오버를 «그대로» 쓴다. 제목 span 에 data-evline 을 달아두면
      //   _evHoverShouldOpen 의 판정(폭이 아니라 실제로 잘렸는지)이 문자 그대로 같아진다.
      //   행 클래스 .pbtd-row 는 evhover 의 위임 추적 CARD_SEL 에 등록돼 있다(그래야 닫힘도 같이 동작).
      _todoHoverEnter(domEv, t) {
        if (!this._evHoverEnter) return;
        if (this.state.todoEdit || this.state.todoDue) return;   // 편집·팝오버 중에는 미리보기를 띄우지 않는다
        this._evHoverEnter(domEv, 'todo:' + t.tasklistId + ':' + t.id);
      },
      // 할 일용 미리보기 내용(캘린더 팝오버 컴포넌트를 그대로 쓰되 내용만 갈아끼운다)
      _todoHoverView(eid) {
        const [, listId, taskId] = String(eid).split(':');
        const t = (this.gtasks || []).find((x) => x.id === taskId && x.tasklistId === listId);
        if (!t) return null;
        // 시안(②긴 제목 케이스)은 «제목 + 한 줄»이다 — 소속 칩을 두지 않는다.
        //   칩을 넣으면 목록명이 칩과 본문에 두 번 나오고, 미리보기가 캘린더 일정만큼 무거워진다.
        const list = t.tasklistTitle || '';
        let sub = list;
        if (t.due) {
          const [y, m, d] = t.due.split('-').map(Number);
          const dow = '일월화수목금토'[new Date(y, m - 1, d).getDay()];
          sub = m + '월 ' + d + '일 (' + dow + ') 마감' + (list ? ' · ' + list : '');
        }
        return { title: t.title, sub };
      },
    });
  }
  global.PlanBCalendarRegisterTodoPanelHelpers = registerPlanBCalendarTodoPanelHelpers;
})(window);
