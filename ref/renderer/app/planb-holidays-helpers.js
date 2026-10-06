// Purpose: 공휴일 내재화·음력 표시 렌더러 로직(하부 골조) — 마크업은 시안 확정 후 app.dc.html 에.
//   공휴일: 메인(holidays:get)에서 {'YYYY-MM-DD':[이름]} 수신(번들+주1회 갱신, 출처 표기용 source 포함).
//   음력: 표시 창 범위를 lunar:range 로 받아 캐시(로컬 계산이라 실패 없음·오프라인 무관).
//   토글: state.showHolidays(기본 ON)·state.showLunar(기본 OFF) — localStorage + 로밍 미러(settings-persist).
(function (global) {
  const _p2 = (n) => String(n).padStart(2, '0');
  const _ymd = (d) => d.getFullYear() + '-' + _p2(d.getMonth() + 1) + '-' + _p2(d.getDate());

  function registerPlanBCalendarHolidaysHelpers(Component) {
    if (!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      get _holidaysapi() { return (global.electronAPI && global.electronAPI.holidays) || null; },
      get _lunarapi() { return (global.electronAPI && global.electronAPI.lunar) || null; },

      // ── 공휴일 ──
      async loadHolidays() {
        if (!this._holidaysapi) return;
        const apply = (r) => {
          if (!r || r.error || !r.holidays) return;
          this._holidayMap = r.holidays;                 // {'YYYY-MM-DD': [이름,...]}
          this._holidaySource = r.source || null;        // 설정 화면 출처 표기용 {name, repo, page, license}
          this.setState({ __tick: (this.state.__tick || 0) + 1 });
        };
        if (!this._holidaysSubscribed) {                 // 백그라운드 갱신(주1회) 반영 구독은 1회만
          this._holidaysSubscribed = true;
          try { this._holidaysapi.onUpdated(apply); } catch (_) {}
        }
        apply(await this._holidaysapi.get());
      },
      _holidayNamesOf(d) { const m = this._holidayMap; if (!m || !d) return null; const a = m[_ymd(d)]; return (a && a.length) ? a : null; },
      _isHoliday(d) { return !!(this.state.showHolidays && this._holidayNamesOf(d)); },
      _holidayLabelOf(d) { const a = this.state.showHolidays ? this._holidayNamesOf(d) : null; return a ? a.join(', ') : ''; },

      // ── 음력 ──
      // 표시 창을 넉넉히(focus ±8개월, IPC 상한 500일 내) 커버. focus 가 커버 밖으로 나가면 재요청·병합.
      async ensureLunarRange(center) {
        if (!this._lunarapi || !this.state.showLunar) return;
        const c = center || this.state.focus || new Date();
        const covered = this._lunarCovered;               // {fromMs, toMs}
        const needFrom = new Date(c.getFullYear(), c.getMonth() - 8, 1);
        const needTo = new Date(c.getFullYear(), c.getMonth() + 9, 0);
        if (covered && covered.fromMs <= +needFrom && covered.toMs >= +needTo) return;
        if (this._lunarLoading) return; this._lunarLoading = true;
        try {
          const r = await this._lunarapi.range({ from: _ymd(needFrom), to: _ymd(needTo) });
          if (r && r.lunar) {
            this._lunarMap = { ...(this._lunarMap || {}), ...r.lunar };
            const prev = this._lunarCovered;
            this._lunarCovered = prev
              ? { fromMs: Math.min(prev.fromMs, +needFrom), toMs: Math.max(prev.toMs, +needTo) }
              : { fromMs: +needFrom, toMs: +needTo };
            this.setState({ __tick: (this.state.__tick || 0) + 1 });
          }
        } catch (_) {} finally { this._lunarLoading = false; }
      },
      _lunarOf(d) { const m = this._lunarMap; if (!m || !d || !this.state.showLunar) return null; return m[_ymd(d)] || null; },
      // 기본 표기: '6.22' / 윤달 '윤6.22' (최종 포맷은 시안 확정 시 조정)
      _lunarLabelOf(d) { const l = this._lunarOf(d); return l ? ((l.leap ? '윤' : '') + l.m + '.' + l.d) : ''; },

      // ── 셀 헤더(날짜 줄) 장식 뷰모델 — HOLIDAY_LUNAR_GUIDE 규칙 ──
      // 음력 밀도 기본 = 음력 1일·15일·공휴일 당일만(연휴 전체가 공휴일이라 명절 자동 커버). "매일 표시" 옵션(showLunarDaily).
      // 열화(칸 좁아질 때): 음력 → 이름 말줄임(css) → 이름 숨김. 숫자 빨강은 폭 0이라 끝까지 유지.
      _holidayCellDeco(d, other) {
        const names = this.state.showHolidays ? this._holidayNamesOf(d) : null;
        const l = this._lunarOf(d);
        const lunarVisible = !!(l && (this.state.showLunarDaily || l.d === 1 || l.d === 15 || !!names));
        const w = this.state.monthCellW || 999;                            // 측정 전엔 전부 표시
        const hol = (names && w >= 84) ? names[0] : '';
        const lunar = (lunarVisible && w >= 104) ? ((l.leap ? '윤' : '') + l.m + '.' + l.d) : '';
        const tipParts = [];
        if (names) tipParts.push(names.join(', '));
        if (l) tipParts.push('음력 ' + (l.leap ? '윤' : '') + l.m + '월 ' + l.d + '일');
        return { deco: !!(hol || lunar), hol, lunar,
          holMaxW: w < 124 ? 44 : 76,                                      // 열화 중간 단계: 좁으면 이름 말줄임 폭 축소(시안 ⑥)
          // 이웃달 칸은 숫자와 같은 위계로 흐리게(시안 미규정 — 결과 보고 원복 검토)
          holColor: other ? 'color-mix(in srgb, var(--holiday,#D9607A) 45%, transparent)' : 'var(--holiday,#D9607A)',
          lunarColor: other ? 'color-mix(in srgb, var(--lunar,#B0B6C4) 55%, transparent)' : 'var(--lunar,#B0B6C4)',
          tip: (this.state.showHolidays || this.state.showLunar) ? tipParts.join(' · ') : '' };
      },
      // 일뷰 상단 타이틀용: 공휴일 알약 + 음력 풀텍스트("음력 7월 3일")
      _holidayHeaderInfo(d) {
        const names = this.state.showHolidays ? this._holidayNamesOf(d) : null;
        const l = this._lunarOf(d);
        return { pill: names ? names.join(', ') : '', hasPill: !!names,
          lunarText: l ? ('음력 ' + (l.leap ? '윤' : '') + l.m + '월 ' + l.d + '일') : '', hasLunar: !!l };
      },

      // ── 설정 토글(로밍 미러 포함) ──
      setShowHolidays(on) { const v = !!on; this._persist('plan_show_holidays', v); this.setState({ showHolidays: v }); },
      setShowLunar(on) { const v = !!on; this._persist('plan_show_lunar', v); this.setState({ showLunar: v }); if (v) this.ensureLunarRange(); },
      setShowLunarDaily(on) { const v = !!on; this._persist('plan_show_lunar_daily', v); this.setState({ showLunarDaily: v }); },

      // 설정 화면 출처 표기용(사용자 요청: holidays-kr 출처 노출)
      _holidaySourceView() {
        const s = this._holidaySource || { name: '대한민국의 공휴일 (holidays-kr)', repo: 'https://github.com/hyunbinseo/holidays-kr' };
        return { name: s.name, onOpen: () => this._openExternalUrl && this._openExternalUrl(s.repo) };
      },
    });
  }
  global.PlanBCalendarRegisterHolidaysHelpers = registerPlanBCalendarHolidaysHelpers;
})(window);
