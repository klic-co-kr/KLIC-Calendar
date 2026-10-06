// Purpose: 월·주·일 뷰에서 일정(이벤트)에 우클릭 시 뜨는 컨텍스트 메뉴 — 복사/수정/삭제.
//   수정·삭제는 기존 openEditSel/deleteSel(selId 기반)을 재사용하고, 복사는 같은 내용으로
//   '새 일정' 폼을 열어 사용자가 위치/시간 조정 후 저장(=복제). 로직 전부 이 파일. (APP_DC_RULES 준수)
(function (global) {
  function registerPlanBCalendarEvtMenuHelpers(Component) {
    Object.assign(Component.prototype, {

      // 이벤트 바 우클릭 → 컨텍스트 메뉴 열기. 셀의 '새 일정' 메뉴로 버블링되지 않게 stopPropagation.
      _evCtx(e, id) {
        if (e) { if (e.preventDefault) e.preventDefault(); if (e.stopPropagation) e.stopPropagation(); }
        const ev = this.findEv(id);
        if (!ev) return;
        this.setState({
          evtMenu: { x: (e && e.clientX) || 0, y: (e && e.clientY) || 0, id, title: ev.title || '일정', ro: !ev.writable },
          ctxMenu: null, dragMenu: null,
        });
      },
      closeEvtMenu() { if (this.state.evtMenu) this.setState({ evtMenu: null }); },

      // 메뉴 → 수정: 대상 선택 후 기존 편집 폼 재사용.
      _evtMenuEdit() { const em = this.state.evtMenu; if (!em || em.ro) return; this.setState({ evtMenu: null, selId: em.id }); this.openEditSel(); },
      // 메뉴 → 삭제: 대상 선택 후 기존 삭제 재사용(확인창 포함).
      _evtMenuDelete() { const em = this.state.evtMenu; if (!em || em.ro) return; this.setState({ evtMenu: null, selId: em.id }); this.deleteSel(); },
      // 메뉴 → 복사(복제): 같은 내용으로 '새 일정' 폼을 연다. 읽기전용 일정도 내 캘린더로 복제 가능.
      _evtMenuCopy() { const em = this.state.evtMenu; if (!em) return; this.setState({ evtMenu: null }); this._duplicateEvent(em.id); },

      _duplicateEvent(id) {
        const e = this.findEv(id); if (!e) return;
        const d = e.realDate;
        const _pc = this._placeCoords()[String(e.loc || '').trim()];
        this.setState({
          modal: 'create', editId: null, editCalId: null, editSource: null, editAccountId: null, opError: null,
          form: {
            title: (e.title || '') + ' (사본)', allDay: !!e.allDay,
            date: this._ymd(d), endDate: this._ymd(e.endRealDate || d),
            startTime: e.allDay ? '10:00' : this._hhmm(e.start), endTime: e.allDay ? '11:00' : this._hhmm(e.end),
            location: (_pc && _pc.name) ? _pc.name : (e.loc || ''), locAddr: (_pc && _pc.addr) ? _pc.addr : '',
            notes: e.notes || '', acct: e.writable ? e.acct : '',
            calendarId: e.source === 'ms' ? null : (e.writable ? (e.calendarId || null) : null),
            reminder: e.reminder || 'default', color: e.color || null, colorId: e.colorId || null,
            categories: (e.categories || []).slice(),
            attendees: (e.attendees || []).filter(a => a.email && !a.self).map(a => ({ email: a.email, name: a.name, optional: false })),
            attendeeInput: '',
          },
        });
      },

      // 메뉴 → 세부정보 복사(클립보드 텍스트). 키보드 Ctrl+C와 공용.
      _evtMenuCopyText() { const em = this.state.evtMenu; if (!em) return; this.setState({ evtMenu: null }); this._copyEventText(em.id); },
      _copyEventText(id) {
        const e = this.findEv(id); if (!e) return;
        const d = e.realDate ? new Date(e.realDate) : null;
        const p2 = (n) => String(n).padStart(2, '0');
        const dateStr = d ? (d.getFullYear() + '-' + p2(d.getMonth() + 1) + '-' + p2(d.getDate())) : '';
        const timeStr = e.allDay ? '종일' : (this.fmt(e.start) + '–' + this.fmt(e.end));
        const lines = [e.title || '(제목 없음)', (dateStr + ' ' + timeStr).trim()];
        if (e.loc) lines.push('장소: ' + e.loc);
        if (e.notes) lines.push(String(e.notes).trim());
        const text = lines.filter(Boolean).join('\n');
        try {
          if (typeof navigator !== 'undefined' && navigator.clipboard && navigator.clipboard.writeText) {
            navigator.clipboard.writeText(text).then(() => this._snack('세부정보를 복사했어요')).catch(() => this._snack('복사에 실패했어요'));
          } else { this._snack('클립보드를 사용할 수 없어요'); }
        } catch (_) { this._snack('복사에 실패했어요'); }
      },

      // 메뉴 색 스와치 선택 → 기존 일정 색 즉시 변경. 이동과 동일한 full-payload 업데이트 경로 재사용(필드 유실 없음).
      async _quickSetColor(id, cc) {
        this.setState({ evtMenu: null });
        const full = this.findEv(id); if (!full || !cc) return;
        const a = String(full.acct || '');
        if (!full.writable || !(a.startsWith('g:') || a.startsWith('m:'))) {
          // 읽기전용/로컬(ICS·공휴일 등) → 이 기기 표시색만 변경(_setEventColor).
          this._setEventColor(id, cc.hex); this._snack('색을 바꿨어요 (이 기기에서만)'); return;
        }
        const spec = { date: full.realDate, allDay: !!full.allDay, startH: full.allDay ? null : full.start, durH: this._mvDurationH(full), spanDays: this._mvSpanDays(full) };
        const payload = this._mvPayload(full, spec);
        if (a.startsWith('g:')) { payload.colorId = cc.key; payload.categories = []; }
        else { payload.colorId = null; payload.categories = [cc.key]; }
        const route = { id: full.gid, source: full.source, calId: full.calendarId, accountId: full.accountId || null };
        let r; try { r = await this._mvUpdate(route, payload); } catch (err) { r = { error: String((err && err.message) || err) }; }
        if (r && r.error) { this._snack('색 변경 실패: ' + r.error); return; }
        await this._reloadAround(full.source, full.realDate); // 색 바꾼 일정 날짜 주변만 재조회
        this._snack('색을 바꿨어요');
      },

      // 컨텍스트 메뉴 뷰(위치·라벨·색 스와치·핸들러). 템플릿에 spread. 열려 있지 않으면 hasEvtMenu:false만.
      _evtMenuView() {
        const em = this.state.evtMenu;
        if (!em) return { hasEvtMenu: false };
        const vw = (typeof window !== 'undefined' && window.innerWidth) || 1280;
        const vh = (typeof window !== 'undefined' && window.innerHeight) || 800;
        const ev = this.findEv(em.id) || {};
        // 계정별 팔레트(구글 colorId / MS 카테고리 / 로컬 폴백). 메뉴 폭 고려해 최대 10색.
        const palRaw = (typeof this._paletteFor === 'function') ? (this._paletteFor(ev.acct) || []) : [];
        const swatches = palRaw.slice(0, 10).map((cc) => ({ hex: cc.hex, name: cc.name, onPick: () => this._quickSetColor(em.id, cc) }));
        const hasColor = swatches.length > 0;
        const pos = global.PlanBCalendarCore.contextMenuPosition(em.x, em.y, vw, vh, 200, hasColor ? 226 : 182);
        // 읽기전용: 수정/삭제 비활성(흐리게 + 클릭 무시). 복제·세부정보 복사·색은 가능.
        const roStyle = em.ro ? 'opacity:.4;cursor:not-allowed;pointer-events:none;' : 'cursor:pointer;';
        return {
          hasEvtMenu: true, evtMenuX: pos.x + 'px', evtMenuY: pos.y + 'px',
          evtMenuTitle: em.title, evtMenuActStyle: roStyle,
          evtMenuSwatches: swatches, evtMenuHasColor: hasColor,
          evtCopy: () => this._evtMenuCopy(),
          evtCopyText: () => this._evtMenuCopyText(),
          evtEdit: () => this._evtMenuEdit(),
          evtDelete: () => this._evtMenuDelete(),
          closeEvtMenu: () => this.closeEvtMenu(),
        };
      },

    });
  }
  global.PlanBCalendarRegisterEvtMenuHelpers = registerPlanBCalendarEvtMenuHelpers;
})(window);
