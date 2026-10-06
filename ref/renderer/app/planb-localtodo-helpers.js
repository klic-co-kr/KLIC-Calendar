// Purpose: 로컬(이 PC) 할 일의 «마감일» — 달력 종일 칩 파생 + 마감일 편집.
//   마크업은 app.dc.html, 로직은 전부 이 파일(APP_DC_RULES 준수).
//
// 왜 이제 필요한가: 마감일·목록·달력 표시는 전부 Google Tasks 연동 때 붙은 것이고 로컬 쪽으로
//   되가져오지 않았다. 「구글 할 일 연동 끄기」가 정식 선택지가 되면서(TODO_ACCOUNT_SELECTION_DESIGN §4-B)
//   로컬 모드가 임시 상태가 아니라 «머무를 수 있는 상태»가 됐다. 끄기 확인창이
//   「앞으로 추가하는 할 일은 이 PC에만 저장됩니다」라고 말해 놓고 마감일을 못 쓰면 안내가 거짓이 된다.
//
// 구글 할 일과 «같은 모양»으로 보이되 저장소만 다르다 — 파생 이벤트 구조·칩 색 규칙
//   (_taskChipColors)·드래그 규칙을 그대로 공유하고, 소스만 'todo' 로 갈린다.
(function (global) {
  const CAL_ID = 'todo:local';   // 하위 캘린더 id 자리(색·표시 토글 키를 캘린더와 같은 체계로 둔다)

  function registerPlanBCalendarLocalTodoHelpers(Component) {
    if (!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      LOCAL_TODO_CAL_ID: CAL_ID,

      // 할 일 «표시» 판정 한 곳 — 구글이든 로컬이든 칩 모양·past fade 예외가 같다.
      //   ⚠️ «동작»(완료 토글·마감일 쓰기)은 저장소가 달라 여기서 합치지 않는다. 아래 두 함수가 가른다.
      _isTaskEvent(e) { return !!e && (e.source === 'gtask' || e.source === 'todo'); },

      // due 있는 로컬 할 일 → 캘린더 종일 이벤트 파생. gtask 파생(_deriveGtaskEvents)과 같은 형태.
      _deriveLocalTodoEvents() {
        const out = [];
        const hex = this._calColorOf(CAL_ID) || this._accent();
        for (const t of (this.state.todos || [])) {
          if (!t || !t.due || !t.text) continue;
          if (String(t.id || '').startsWith('gt:')) continue;      // 구글 미러는 gtaskEvents 가 이미 그린다
          const [y, m, d] = String(t.due).split('-').map(Number);
          if (!y) continue;
          out.push({
            id: 'lt_' + t.id, source: 'todo', localTodo: true, allDay: true,
            realDate: new Date(y, m - 1, d), endRealDate: new Date(y, m - 1, d),
            title: t.text, acct: 'local', accountId: null,
            calendarId: CAL_ID, calName: '할 일', tag: '할 일',
            colors: this._calColors(hex), color: null, writable: false, done: !!t.done,
            loc: '', notes: '', attendees: [],
            _todo: { id: t.id },
          });
        }
        this.localTodoEvents = out;
      },

      _localTodoOfEvent(ev) {
        const g = ev && ev._todo;
        if (!g) return null;
        return (this.state.todos || []).find((t) => t && t.id === g.id) || null;
      },

      // 칩의 체크 원 — 구글/로컬을 여기서 한 번만 가른다(호출부 4곳이 이걸 공유한다).
      _toggleTaskEvent(ev) {
        if (!ev) return;
        if (ev.source === 'todo') { const t = this._localTodoOfEvent(ev); if (t) this.toggleTodo(t.id); return; }
        const t = this._gtaskOfEvent && this._gtaskOfEvent(ev);
        if (t) this.toggleGTask(t);
      },

      // 마감일 쓰기. _saveTodos 가 파생·저장·위젯 반영까지 하므로 여기서는 목록만 갈아 끼운다.
      _setLocalTodoDue(todo, ymd) {
        if (!todo) return;
        this._saveTodos((this.state.todos || []).map((x) => (x && x.id === todo.id ? { ...x, due: ymd || null } : x)));
      },

      // 캘린더에서 끌어 마감일 이동. 구글 쪽 _applyGTaskDueMove 와 같은 «경량 경로»다 —
      //   일반 일정 payload 를 만들지 않는다(만들면 todo id 를 캘린더 이벤트 id 로 오인한다).
      _applyLocalTodoDueMove(m, t) {
        const id = m.localTodoId;
        const todo = (this.state.todos || []).find((x) => x && x.id === id);
        if (!todo) return;
        const ymd = this._ymd(t.date), prev = todo.due || null;
        if (prev === ymd) return;
        this._setLocalTodoDue(todo, ymd);
        // 실행취소는 «전역 스낵바»로 — 드래그가 캘린더에서 일어나므로 되돌리기도 그 자리 근처여야 한다
        //   (사이드바 할 일 위젯을 숨겨 뒀으면 위젯 안 바는 아예 안 보인다). 구글 쪽과 같은 규약.
        const mo = Number(ymd.slice(5, 7)), d = Number(ymd.slice(8, 10));
        this._snackUndo('「' + todo.text + '」 마감일 → ' + mo + '월 ' + d + '일', () => {
          const cur = (this.state.todos || []).find((x) => x && x.id === id);
          if (cur) this._setLocalTodoDue(cur, prev);
        }, 5000);
      },

      // 패널 로컬 모드의 행 하나 — 구글 모드 행(mkRow)의 마감일 부분만 떼어 온 것.
      //   제목 인라인 수정·목록은 로컬에 개념이 없어 넣지 않는다(구글 전용 기능).
      _localTodoRow(t, acc) {
        const done = !!t.done;
        const todayYmd = this._ymd(this.TODAY);
        const dueOpen = this.state.todoDue === t.id;
        const fmtDue = (due) => Number(due.slice(5, 7)) + '/' + Number(due.slice(8, 10));
        return {
          id: t.id, text: t.text, dot: acc,
          ringColor: done ? acc : 'var(--muted,#D2D7E2)', fillColor: done ? acc : 'var(--card,#fff)',
          checkColor: done ? '#fff' : 'transparent',
          textColor: done ? 'var(--muted,#B0B5C2)' : 'var(--text,#3A3F4E)', deco: done ? 'line-through' : 'none',
          hasDue: !!t.due, dueLabel: t.due ? fmtDue(t.due) : '',
          dueColor: t.due ? (t.due < todayYmd ? 'var(--danger-fg,#C4443C)' : 'var(--text2,#4A4F60)') : '',
          dueBg: dueOpen ? 'var(--surface2,#EDEFF5)' : 'transparent',
          showCalIcon: !t.due,
          pulseCls: this._todoHlCls(t.id),   // 구글 모드 행과 같은 안쪽 링
          onDueClick: (de) => (dueOpen ? this.setState({ todoDue: null }) : this._todoDueOpen(de, this._localTodoAsTask(t))),
          onToggle: () => this.toggleTodo(t.id),
          onDelete: () => this.deleteTodo(t.id),
        };
      },

      // 마감일 팝오버는 구글 할 일 전용으로 만들어졌다. 그 코드를 복제하지 않으려고
      //   «task 처럼 보이는 어댑터»를 씌운다 — 팝오버가 보는 것은 { id, due, title } 뿐이고,
      //   tasklistId 가 없다는 사실이 곧 「로컬」 표시다(_todoDuePick 이 그걸로 가른다).
      _localTodoAsTask(t) { return { id: t.id, due: t.due || null, title: t.text, tasklistId: null, __local: true }; },
    });
  }
  global.PlanBCalendarRegisterLocalTodoHelpers = registerPlanBCalendarLocalTodoHelpers;
})(window);
