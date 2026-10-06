// Purpose: 드래그앤드롭 일정 이동 — 월(날짜)/주·일(날짜+시간,15분 스냅), 종일↔시간 변환,
//          이동 전 "기존→변경" 확인 다이얼로그. 반복은 그 회차만(서버 patch). ICS는 읽기전용 제외.
//          모든 로직은 이 파일에. app.dc.html 에는 마크업/state/등록 최소한만(APP_DC_RULES.md).
(function (global) {
  const SNAP_H = 15 / 60;       // 15분 스냅
  const MOVE_THRESHOLD = 4;     // 이 픽셀 이상 움직여야 '이동'으로 판정(아니면 클릭)
  const DOW = ['일', '월', '화', '수', '목', '금', '토'];

  function registerPlanBCalendarDragMoveHelpers(Component) {
    Object.assign(Component.prototype, {

      // 시간 일정 지속(시간 단위). 종일이면 null.
      _mvDurationH(e) {
        if (!e || e.allDay) return null;
        let d = (e.end != null && e.start != null) ? (e.end - e.start) : 1;
        return d > 0 ? d : 1;
      },
      // realDate~endRealDate 포함 일수(0=단일일).
      _mvSpanDays(e) {
        if (!e || !e.realDate) return 0;
        const core = window.PlanBCalendarCore;
        const s = core.dayMs(e.realDate);
        const en = e.endRealDate ? core.dayMs(e.endRealDate) : s;
        return Math.max(0, Math.round((en - s) / 86400000));
      },

      // 드래그 이동 중인 원본 일정이면 dim 클래스 반환(빌더가 사용).
      _mvDim(id) { const dm = this.state.dragMove; return (dm && dm.id === id) ? 'pb-dim' : ''; },

      // 일정 바 클릭 → 상세 열기. 단, 방금 드래그 이동이 있었으면 클릭을 무시(가드).
      _evOpen(id) {
        if (this._moveClickGuard) { this._moveClickGuard = false; return; }
        if (this._evHoverClose) this._evHoverClose();   // 상세를 열면 미리보기 팝오버는 역할이 끝난다
        this.setState({ modal: 'detail', selId: id });
        if (this._notionLoadContent) this._notionLoadContent(id);
      },

      // 일정 바 mousedown → 이동 후보 시작 (임계치 넘으면 실제 이동).
      // 자체 stopPropagation 으로 셀의 드래그-선택(새 일정) 시작을 막는다.
      // 드래그 가능 판정 — 커서(grab)와 런타임 게이트가 이 «한 곳»을 공유한다.
      //   할 일: 마감일에 시각이 없어 «가로(날짜) 이동»만 뜻이 있다.
      //   금지 셋 — ⓐ 완료된 할 일(끝난 일의 마감일을 바꾸는 건 뜻이 없다)
      //            ⓑ 나란히 보기(컬럼이 «계정»이라 가로가 날짜가 아니다 — 옆으로 끌면 계정이 바뀌는데 API 가 막는다)
      //            ⓒ 일 뷰(하루뿐이라 옮길 곳이 없다. 실제로는 setDay 가 sbs 로 보내 도달 불가지만 방어적으로 남긴다)
      //   셋 다 grab 커서를 주지 않는다 — 잡히는데 안 움직이는 것이 가장 나쁘다.
      _mvDraggable(ev) {
        if (!ev) return false;
        if (this._isTaskEvent(ev)) {
          if (ev.done) return false;
          const v = this.state.view;
          return !(v === 'day' || v === 'sbs');
        }
        return !!ev.writable;
      },

      _evMoveDown(e, evId) {
        if (e && e.button != null && e.button !== 0) return;   // 좌클릭만
        if (e && e.stopPropagation) e.stopPropagation();
        if (e && e.preventDefault) e.preventDefault();          // 텍스트 선택·네이티브 드래그 이미지 방지(클릭은 유지)
        this._moveClickGuard = false;   // 새 press마다 리셋 → 직전 드래그의 가드가 다음 클릭을 삼키지 않게
        const full = this.findEv(evId);
        if (!full) return;
        if (!this._mvDraggable(full)) {
          if (!this._isTaskEvent(full)) this._snack('읽기 전용 일정은 이동할 수 없습니다.');
          return;   // 할 일의 금지 셋은 커서(grab 없음)로 이미 알렸다 — 스낵바는 소음이다
        }
        const view = this.state.view;
        const cc = this.acctOf(full);   // 고스트 카드 색상
        const m = {
          id: full.id, gid: full.gid, source: full.source, dav: full._dav || null,   // caldav: href/etag/calUrl/accountId
          calId: full.calendarId, accountId: full.accountId || null,
          view, wasAllDay: !!full.allDay,
          title: full.title || '일정',
          gFill: cc.fill, gText: cc.text || '#fff',
          startH: full.allDay ? null : full.start,
          durH: this._mvDurationH(full),
          spanDays: this._mvSpanDays(full),
          origDate: this.clone(full.realDate),
          recurring: !!(full.recurring),
          ox: (e && e.clientX) || 0, oy: (e && e.clientY) || 0,
          moved: false,
          taskKind: this._isTaskEvent(full) ? full.source : null,   // 할 일: 날짜만 바꾸는 경량 경로로 라우팅('gtask'|'todo')
          gtaskListId: full._gtask ? full._gtask.tasklistId : null,
          gtaskTaskId: full._gtask ? full._gtask.taskId : null,
          localTodoId: full._todo ? full._todo.id : null,
        };
        if (view === 'month') {
          const f = this.state.focus;
          m.gStart = this.weekStart(new Date(f.getFullYear(), f.getMonth(), 1));
          m.rect = this.monthRef.current ? this.monthRef.current.getBoundingClientRect() : null;
        } else if (view === 'sbs') {
          // 나란히: 이벤트가 속한 컬럼 그리드 기준(세로=시간). 캘린더는 유지 → 가로 이동 무시. gridRef가 없으므로 카드의 offsetParent(그리드 div)로 좌표 잡음.
          let rect = null; try { const gp = e && e.currentTarget && e.currentTarget.offsetParent; if (gp) rect = gp.getBoundingClientRect(); } catch (_) {}
          m.rect = rect; m.sbsColKey = full.calendarId || full.acct;
        } else {
          m.rect = this.gridRef.current ? this.gridRef.current.getBoundingClientRect() : null;
          m.wkStart = (view === 'week') ? this.weekStart(this.state.focus) : null;
        }
        this._move = m;
      },

      // 일정 아래 끝 핸들 mousedown → '종료시간 조정(리사이즈)' 시작. 이동과 달리 시작·날짜 고정, 지속(끝시간)만 변경.
      _evResizeDown(e, evId) {
        if (e && e.button != null && e.button !== 0) return;   // 좌클릭만
        if (e && e.stopPropagation) e.stopPropagation();       // 카드 이동 mousedown 억제
        if (e && e.preventDefault) e.preventDefault();
        this._moveClickGuard = true;                           // 핸들 클릭이 상세를 열지 않도록
        const full = this.findEv(evId);
        if (!full) return;
        if (!full.writable) { this._snack('읽기 전용 일정은 조정할 수 없습니다.'); return; }
        if (full.allDay) return;                               // 종일은 리사이즈 없음
        const cc = this.acctOf(full);
        const dur = this._mvDurationH(full);
        this._move = {
          id: full.id, gid: full.gid, source: full.source, dav: full._dav || null,
          calId: full.calendarId, accountId: full.accountId || null,
          view: this.state.view, wasAllDay: false, resize: true,
          title: full.title || '일정', gFill: cc.fill, gText: cc.text || '#fff',
          startH: full.start, durH: dur, origDurH: dur,
          spanDays: this._mvSpanDays(full),
          origDate: this.clone(full.realDate),
          recurring: !!(full.recurring),
          sbsColKey: (this.state.view === 'sbs') ? (full.calendarId || full.acct) : null,
          ox: (e && e.clientX) || 0, oy: (e && e.clientY) || 0,
          moved: false,
        };
      },
      // 리사이즈 중 새 종료시각(시간 단위). 세로 이동량만으로 계산(rect 불필요) + 15분 스냅 + 최소 15분·DAY_END 클램프.
      _mvResizeEndH(cy) {
        const m = this._move; if (!m) return null;
        let endH = m.startH + m.origDurH + (cy - m.oy) / 60;
        endH = Math.round(endH / SNAP_H) * SNAP_H;
        endH = Math.max(m.startH + SNAP_H, Math.min(this.DAY_END, endH));
        return endH;
      },

      // 마우스 좌표 → 목표 { date, allDay, startH }.
      _mvResolve(cx, cy) {
        const m = this._move; if (!m || !m.rect) return null;
        const r = m.rect;
        if (m.view === 'month') {
          if (!m.gStart) return null;
          const colW = r.width / 7, rowH = r.height / 6;
          const col = Math.max(0, Math.min(6, Math.floor((cx - r.left) / colW)));
          const row = Math.max(0, Math.min(5, Math.floor((cy - r.top) / rowH)));
          const date = this.addDays(m.gStart, row * 7 + col);
          return { date, allDay: m.wasAllDay, startH: m.startH };   // 월뷰: 날짜만
        }
        // week / day / sbs(나란히=단일 날짜, 세로만 시간)
        let date;
        if (m.view === 'day' || m.view === 'sbs') date = this.clone(this.state.focus);
        else {
          const colW = r.width / 7;
          const col = Math.max(0, Math.min(6, Math.floor((cx - r.left) / colW)));
          date = this.addDays(m.wkStart, col);
        }
        // 할 일은 마감일에 시각이 없다 — 시간 그리드는 드롭 대상이 아니고, 어디에 놓든 그 열의 종일 밴드로 스냅한다.
        if (m.taskKind) return { date, allDay: true, startH: null };   // 할 일은 시각이 없다 — 시간 그리드에 놓아도 종일로 스냅
        if (cy < r.top) return { date, allDay: true, startH: null };  // 그리드 위 = 종일 밴드
        // 잡은 지점 유지: 시간 일정은 '원본 시작 + 커서 세로 이동량'으로 계산 → 카드 통째로 이동
        //   (h = startH + (cy-oy)/60 은 잡은 지점 오프셋을 자동 상쇄). 종일→시간 변환만 커서=시작.
        let h = (m.startH != null) ? (m.startH + (cy - m.oy) / 60)
                                   : (this.DAY_START + (cy - r.top) / 60);
        h = Math.round(h / SNAP_H) * SNAP_H;                          // 15분 스냅
        const dur = (m.durH != null && m.durH > 0) ? m.durH : SNAP_H; // 카드 전체가 그리드 안에 있도록 끝 기준 클램프
        h = Math.max(this.DAY_START, Math.min(this.DAY_END - dur, h));
        return { date, allDay: false, startH: h };
      },

      _onMoveMove(e) {
        const m = this._move; if (!m) return;
        const cx = (e && e.clientX) || 0, cy = (e && e.clientY) || 0;
        if (!m.moved) {
          if (Math.abs(cx - m.ox) < MOVE_THRESHOLD && Math.abs(cy - m.oy) < MOVE_THRESHOLD) return;
          m.moved = true; this._moveClickGuard = true;  // 클릭(상세 열기) 억제 플래그
          document.body.style.cursor = 'grabbing';
          document.body.style.userSelect = 'none'; document.body.style.webkitUserSelect = 'none';
          try { const sel = window.getSelection && window.getSelection(); if (sel && sel.removeAllRanges) sel.removeAllRanges(); } catch (_) {}
        }
        if (m.resize) {   // 종료시간 조정: 시작·날짜 고정, 지속만 변경(프리뷰 밴드가 늘었다 줄었다)
          if (m.moved) document.body.style.cursor = 'ns-resize';
          const endH = this._mvResizeEndH(cy);
          if (endH == null) return;
          const durH = endH - m.startH; m.durH = durH;
          this.setState({ dragMove: { x: cx, y: cy, id: m.id,
            label: this.fmt(m.startH) + ' ~ ' + this.fmt(endH),
            title: m.title, fill: m.gFill, text: m.gText, sbsColKey: m.sbsColKey || null,
            tYmd: this._ymd(m.origDate), tAllDay: false, tStartH: m.startH, tDurH: durH } });
          return;
        }
        const t = this._mvResolve(cx, cy);
        if (!t) return;
        const copy = !!(e && e.ctrlKey);   // Ctrl 드래그 = 복제(드롭 시 원본 유지 + 새 일정 생성)
        if (m.moved) document.body.style.cursor = copy ? 'copy' : 'grabbing';
        this.setState({ dragMove: { x: cx, y: cy, id: m.id, label: (copy ? '복제 · ' : '') + this._mvTargetLabel(t), copy,
          title: m.title, fill: m.gFill, text: m.gText, sbsColKey: m.sbsColKey || null, taskKind: m.taskKind || null,
          // 그리드 내 프리뷰(A)용 — 목표 날짜/시간
          tYmd: this._ymd(t.date), tAllDay: t.allDay, tStartH: t.startH,
          tDurH: (m.wasAllDay || m.durH == null) ? 1 : m.durH } });
      },

      // 할 일 마감일 이동 — 날짜만 바꾼다(setGTaskDue 가 낙관 반영·실패 롤백을 이미 한다).
      //   완료 토글과 달리 «원래 날짜가 화면에 남지 않으므로» 실행 취소가 필요하다.
      _applyGTaskDueMove(m, t) {
        if (this.sameDay(t.date, m.origDate)) return;                    // 변경 없음
        const task = (this.gtasks || []).find((x) => x.id === m.gtaskTaskId && x.tasklistId === m.gtaskListId);
        if (!task) return;
        const prevDue = task.due;
        const ymd = this._ymd(t.date);
        this.setGTaskDue(task, ymd);
        if (this._todoUndoArmDue) this._todoUndoArmDue(task, prevDue, ymd);
      },

      _onMoveUp(e) {
        const m = this._move; if (!m) return;
        document.body.style.cursor = '';
        document.body.style.userSelect = ''; document.body.style.webkitUserSelect = '';
        if (!m.moved) { this._move = null; this.setState({ dragMove: null }); return; }  // 클릭 → onClick 이 상세 처리
        if (m.resize) {   // 종료시간 조정 커밋: 시작·날짜 고정, 지속만 변경 → 즉시 적용(+실행취소)
          const endH = this._mvResizeEndH((e && e.clientY) || 0);
          this._move = null; this.setState({ dragMove: null });
          if (endH == null) return;
          const durH = endH - m.startH;
          if (Math.abs(durH - m.origDurH) < 1e-6) return;   // 변경 없음
          const full = this.findEv(m.id); if (!full) return;
          const route = { id: m.gid, source: m.source, calId: m.calId, accountId: m.accountId, dav: m.dav };
          const payload = this._mvPayload(full, { date: m.origDate, allDay: false, startH: m.startH, durH, spanDays: m.spanDays });
          const undoPayload = this._mvPayload(full, { date: m.origDate, allDay: false, startH: m.startH, durH: m.origDurH, spanDays: m.spanDays });
          const after = this._mvWhenText(m.origDate, false, m.startH, durH);
          this._applyMove(route, payload, undoPayload, after, '일정 시간을 조정했어요');
          return;
        }
        const cx = (e && e.clientX) || 0, cy = (e && e.clientY) || 0;
        const t = this._mvResolve(cx, cy);   // this._move 가 아직 유효할 때 계산(먼저 null 처리하면 안 됨)
        this._move = null;
        this.setState({ dragMove: null });
        if (!t) return;
        // ⚠️ 할 일은 «여기서» 갈라진다 — 아래 _mvBuildPayload/_mvPayload/_mvUpdate 는 「캘린더 일정 전체 payload」를
        //   전제하고 updateEvent 로 보낸다. 할 일이 그 경로로 흘러들면 task id 를 캘린더 이벤트 id 로 오인해
        //   엉뚱한 일정을 건드리거나 404 가 난다. 반드시 payload 를 만들기 «전»에 분기한다.
        if (m.taskKind === 'gtask') { this._applyGTaskDueMove(m, t); return; }
        if (m.taskKind === 'todo') { this._applyLocalTodoDueMove(m, t); return; }
        // Ctrl 드롭 = 복제: 원본은 그대로 두고 같은 내용의 새 일정을 목표 위치에 생성(변경 없음 판정도 건너뜀).
        if (e && e.ctrlKey) {
          const dup = this._mvBuildPayload(m, t);
          if (dup) this._createCopy({ source: m.source, calId: m.calId, accountId: m.accountId, dav: m.dav }, dup.payload, dup.after);
          return;
        }
        const sameDate = this.sameDay(t.date, m.origDate);
        const sameKind = (t.allDay === m.wasAllDay);
        const sameTime = t.allDay || (sameKind && Math.abs((t.startH || 0) - (m.startH || 0)) < 1e-6);
        if (sameDate && sameKind && sameTime) return;                // 변경 없음
        const built = this._mvBuildPayload(m, t);
        if (!built) return;
        const route = { id: m.gid, source: m.source, calId: m.calId, accountId: m.accountId, dav: m.dav };
        if (built.converted) {
          // 큰 변경(종일↔시간) → 확인 다이얼로그(하이브리드 C)
          this._movePayload = built.payload; this._moveRoute = route; this._moveUndoPayload = built.undoPayload;
          this.setState({ moveConfirm: { title: built.title, before: built.before, after: built.after,
            converted: true, recurring: m.recurring, saving: false, error: '' } });
        } else {
          // 일반 이동(날짜/시간만) → 즉시 적용 + 실행취소(Google 방식)
          this._applyMove(route, built.payload, built.undoPayload, built.after);
        }
      },

      _mvUpdate(route, payload) {
        if (route.source === 'caldav') {
          const d = route.dav || {};
          return this._caldavapi.put(d.accountId, d.calUrl, this._caldavSpec(payload, payload), { mode: 'update', href: d.href, etag: d.etag });
        }
        // Notion: route.id=pageId, route.calId=dataSourceId, route.accountId='ntn:'+workspaceId (날짜만 갱신)
        if (route.source === 'notion') return this._notionapi.updateEvent(route.id, payload, route.calId, route.accountId);
        return route.source === 'ms'
          ? this._msapi.updateEvent(route.id, payload, route.accountId, this._msTargetFor(route.calId))
          : this._gapi.updateEvent(route.id, payload, route.calId, route.accountId);
      },
      // Ctrl+드래그 복제 — 새 일정 생성(원본 유지). 생성이라 이동 실행취소(Ctrl+Z) 대상에서 분리.
      async _createCopy(route, payload, afterText) {
        let r;
        try {
          if (route.source === 'caldav') { const d = route.dav || {}; r = await this._caldavapi.put(d.accountId, d.calUrl, this._caldavSpec(payload, payload), { mode: 'create' }); }
          else if (route.source === 'notion') r = await this._notionapi.createEvent(payload, route.calId, route.accountId);
          else r = route.source === 'ms'
            ? await this._msapi.createEvent(payload, route.accountId, this._msTargetFor(route.calId))
            : await this._gapi.createEvent(payload, route.calId, route.accountId);
        } catch (err) { r = { error: String((err && err.message) || err) }; }
        if (r && r.error) {
          this._snack(/insufficient|scope|permission|403|forbidden/i.test(r.error)
            ? '쓰기 권한이 없습니다. 설정에서 계정을 다시 연결하세요.' : ('복제 실패: ' + r.error));
          return;
        }
        await this._reloadConnectedAround(this.state.focus); // 뷰 로컬 변경(이동/복제) 후 좁은 창만 재조회(로드창 커도 빠름)
        this._snack('일정을 복제했어요 · ' + afterText);
      },
      _mvErrMsg(err) {
        return /insufficient|scope|permission|403|forbidden/i.test(err)
          ? '쓰기 권한이 없습니다. 설정에서 계정을 "연결 해제" 후 다시 연결하세요.'
          : ('이동 실패: ' + err);
      },
      // 즉시 적용 + 실행취소(스낵바 버튼 · Ctrl+Z 공용)
      async _applyMove(route, payload, undoPayload, afterText, doneMsg) {
        const msg = doneMsg || '일정을 옮겼어요';
        let r; try { r = await this._mvUpdate(route, payload); } catch (err) { r = { error: String((err && err.message) || err) }; }
        if (r && r.error) { this._snack(this._mvErrMsg(r.error)); return; }
        await this._reloadConnectedAround(this.state.focus); // 뷰 로컬 변경(이동/복제) 후 좁은 창만 재조회(로드창 커도 빠름)
        if (route.source === 'caldav') { this._snack(msg + ' · ' + afterText); return; }   // caldav는 etag 변동으로 Ctrl+Z 미지원
        this._lastMoveUndo = { route, undoPayload };   // 다음 이동 전까지 Ctrl+Z 대상
        this._snackWithUndo(msg + ' · ' + afterText);
      },
      _snackWithUndo(text) {
        if (this._snackTimer) clearTimeout(this._snackTimer);
        this.setState({ snack: { text, undo: true } });
        this._snackTimer = setTimeout(() => this.setState({ snack: null }), 6000);
      },
      // 직전 이동 되돌리기(스낵바 버튼·Ctrl+Z). 다음 이동 전까지 유효 — undo 후 소진.
      async _undoLastMove() {
        const u = this._lastMoveUndo; if (!u) return;
        this._lastMoveUndo = null;
        if (this._snackTimer) clearTimeout(this._snackTimer);
        this.setState({ snack: null });
        let r; try { r = await this._mvUpdate(u.route, u.undoPayload); } catch (err) { r = { error: String((err && err.message) || err) }; }
        if (r && r.error) { this._snack('되돌리기 실패: ' + r.error); return; }
        await this._reloadConnectedAround(this.state.focus); // 뷰 로컬 변경(이동/복제) 후 좁은 창만 재조회(로드창 커도 빠름)
        this._snack('이동을 되돌렸어요.');
      },

      // 순수 payload 빌더(신규 위치 + 되돌리기 위치 공용). spec: {date, allDay, startH, durH, spanDays}
      // saveEvent 와 동일한 필드 — 날짜/시간/종일만 새 값, 나머지는 원본 보존.
      _mvPayload(full, spec) {
        const endDate = this.addDays(spec.date, spec.spanDays || 0);
        let startTime = '10:00', endTime = '11:00';
        if (!spec.allDay) {
          const sH = spec.startH != null ? spec.startH : 10;
          const dH = spec.durH != null ? spec.durH : 1;
          let eH = sH + dH; if (eH > 24) eH = 24;
          startTime = this._hhmm(sH); endTime = this._hhmm(eH);
        }
        return {
          title: full.title || '',
          location: full.loc || '',
          description: full.notes || '',
          allDay: spec.allDay,
          date: this._ymd(spec.date),
          endDate: this._ymd(endDate),
          startTime, endTime,
          reminder: full.reminder || 'default',
          colorId: (full.colorId !== undefined ? full.colorId : null),
          categories: Array.isArray(full.categories) ? full.categories : [],
          attendees: (full.attendees || []).filter(a => a && a.email && !a.self)
            .map(a => ({ email: a.email, name: a.name, optional: !!a.optional })),
        };
      },
      _mvBuildPayload(m, t) {
        const full = this.findEv(m.id); if (!full) return null;
        const allDay = t.allDay;
        const effStartH = allDay ? null : (t.startH != null ? t.startH : (m.startH != null ? m.startH : 10));
        const effDurH = allDay ? null : ((m.wasAllDay || m.durH == null) ? 1 : m.durH);  // 종일→시간 변환 시 기본 1시간
        const payload = this._mvPayload(full, { date: t.date, allDay, startH: effStartH, durH: effDurH, spanDays: m.spanDays });
        const undoPayload = this._mvPayload(full, { date: m.origDate, allDay: m.wasAllDay, startH: m.startH, durH: m.durH, spanDays: m.spanDays });
        return {
          payload, undoPayload,
          title: full.title || '일정',
          converted: allDay !== m.wasAllDay,
          before: this._mvWhenText(m.origDate, m.wasAllDay, m.startH, m.durH),
          after: this._mvWhenText(t.date, allDay, effStartH, effDurH),
        };
      },

      _mvWhenText(date, allDay, startH, durH) {
        const md = `${date.getMonth() + 1}월 ${date.getDate()}일 (${DOW[date.getDay()]})`;
        if (allDay || startH == null) return md + ' · 종일';
        let e = '';
        if (durH != null) { let eh = startH + durH; if (eh > 24) eh = 24; e = ' ~ ' + this.fmt(eh); }
        return md + ' ' + this.fmt(startH) + e;
      },
      _mvTargetLabel(t) {
        const md = `${t.date.getMonth() + 1}/${t.date.getDate()}`;
        return t.allDay ? (md + ' 종일') : (md + ' ' + this.fmt(t.startH));
      },

      async _confirmMove() {
        const mc = this.state.moveConfirm;
        if (!mc || !this._movePayload || !this._moveRoute) return;
        this.setState({ moveConfirm: { ...mc, saving: true, error: '' } });
        const rt = this._moveRoute, payload = this._movePayload;
        let r; try { r = await this._mvUpdate(rt, payload); } catch (err) { r = { error: String((err && err.message) || err) }; }
        if (r && r.error) {
          this.setState({ moveConfirm: { ...this.state.moveConfirm, saving: false, error: this._mvErrMsg(r.error) } });
          return;
        }
        const undo = this._moveUndoPayload;
        this._movePayload = null; this._moveRoute = null; this._moveUndoPayload = null;
        this.setState({ moveConfirm: null });
        await this._reloadConnectedAround(this.state.focus); // 뷰 로컬 변경(이동/복제) 후 좁은 창만 재조회(로드창 커도 빠름)
        this._lastMoveUndo = undo ? { route: rt, undoPayload: undo } : null;   // 변환 이동도 Ctrl+Z 가능
        this._snackWithUndo('일정을 이동했어요.');
      },
      _cancelMove() { this._movePayload = null; this._moveRoute = null; this.setState({ moveConfirm: null }); },

      // 오버레이 조립에서 스프레드 (마크업이 참조하는 뷰 필드).
      _renderDragMoveView() {
        const dm = this.state.dragMove, mc = this.state.moveConfirm;
        return {
          dragMoveActive: !!dm,
          // 그리드 내 프리뷰가 없는 경우(주/일에서 종일 밴드로 드롭=변환)만 커서 옆 칩으로 폴백
          dragMoveFloat: !!(dm && dm.tAllDay && this.state.view !== 'month'),
          dragMoveX: dm ? (dm.x + 14) + 'px' : '0px',
          dragMoveY: dm ? (dm.y + 18) + 'px' : '0px',
          dragMoveLabel: dm ? dm.label : '',
          dragMoveTitle: dm ? dm.title : '',
          dragMoveFill: dm ? dm.fill : '#5B6CF0',
          dragMoveText: dm ? dm.text : '#fff',
          moveConfirmOpen: !!mc,
          moveTitle: mc ? mc.title : '',
          moveBefore: mc ? mc.before : '',
          moveAfter: mc ? mc.after : '',
          moveConverted: !!(mc && mc.converted),
          moveRecurring: !!(mc && mc.recurring),
          moveSaving: !!(mc && mc.saving),
          moveError: (mc && mc.error) || '',
          hasMoveError: !!(mc && mc.error),
          snackHasUndo: !!(this.state.snack && this.state.snack.undo),
          onSnackUndo: () => { const sk=this.state.snack;
            if (sk && sk.undoFn) { const f=sk.undoFn; this.setState({ snack:null }); f(); return; }
            this._undoLastMove(); },
          moveConfirmLabel: (mc && mc.saving) ? '이동 중…' : '이동',
          confirmMove: () => this._confirmMove(),
          cancelMove: () => this._cancelMove(),
        };
      },

    });
  }
  global.PlanBCalendarRegisterDragMoveHelpers = registerPlanBCalendarDragMoveHelpers;
})(window);
