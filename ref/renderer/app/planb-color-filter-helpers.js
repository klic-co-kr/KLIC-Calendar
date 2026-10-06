// Purpose: Sidebar "by event color" filter — usage counts, filter rows, and toggles. Filter state persists in plan_color_filter.
// "이 일정 색"을 명시 지정한 일정만 대상(캘린더 색 따름=null은 계정/구독 필터로 관리). 실제 사용 중(개수>0)인 색만 노출.
(function(global){
  function registerPlanBCalendarColorFilterHelpers(Component){
    if(!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      // 명시 색(hex)별 사용 개수. 1·2차(계정/캘린더) 필터를 통과한 일정만 집계 → 꺼진 계정/캘린더에만 쓰인 색은 목록에서 사라짐.
      // 3차(색상) 필터 자체는 무시: 색을 꺼도 목록에 남아야 다시 켤 수 있음.
      _colorFilterUsage(){
        const m = {};
        const calOff = (id)=> this.state.hiddenCal[id] || this.state.disabledCal[id]; // 2차(표시)+1차(사용여부)
        const add = (e, accHidden, calHidden)=>{ if(e && e.color && !accHidden && !calHidden){ m[e.color] = (m[e.color]||0) + 1; } };
        (this.googleEvents||[]).forEach(e=>add(e, this.state.hidden[e.acct], calOff(e.calendarId)));
        (this.msEvents||[]).forEach(e=>add(e, this.state.hidden[e.acct], calOff(e.calendarId)));
        (this.icsEvents||[]).forEach(e=>add(e, false, calOff(e.calendarId)));
        (this.caldavEvents||[]).forEach(e=>add(e, this.state.hidden[e.acct], calOff(e.calendarId)));
        (this.notionEvents||[]).forEach(e=>add(e, this.state.hidden[e.acct], calOff(e.calendarId)));
        return m;
      },
      // 팔레트 순서(기본 EVENT_COLORS 인덱스). 팔레트에 없는 hex는 뒤로.
      _colorFilterOrder(hex){ const i = global.PlanBCalendarCore.EVENT_COLORS.findIndex(c=>c.hex===hex); return i<0 ? 999 : i; },
      // 사이드바 "일정 색상별" 뷰: 사용 중인 색만, 오버라이드 이름·개수·체크 상태와 토글.
      _buildColorFilterView(){
        const counts = this._colorFilterUsage();
        const cf = this.state.colorFilter || {};
        const rows = Object.keys(counts)
          .filter(hex => counts[hex] > 0)
          .sort((a,b)=> this._colorFilterOrder(a) - this._colorFilterOrder(b))
          .map(hex => {
            const on = cf[hex] !== true;
            return {
              hex, name: this._colorName(hex) || hex, count: counts[hex], checked: on, // 계정 팔레트(구글/MS) 이름 사용
              ...this._sbChk(on, hex, false), // 켜짐=색채움+흰체크 / 꺼짐=35% 색테두리 (계정·구독 행과 동일 규칙)
              nameColor: this._sbName(on), countColor: this._sbCount(on),
              onToggle: ()=>this._toggleColorFilter(hex),
            };
          });
        const anyHidden = rows.some(r=>!r.checked);
        const open = this.state.colorFilterOpen !== false; // 기본 펼침
        return {
          hasColorFilter: rows.length > 0,
          colorFilterRows: rows,
          colorFilterAllOn: !anyHidden,
          onColorFilterAll: ()=>this._toggleColorFilterAll(),
          colorFilterOpen: open,
          colorFilterChevron: open ? '0deg' : '-90deg',
          onColorFilterToggleOpen: ()=>this._toggleColorFilterOpen(),
        };
      },
      // 섹션 접기/펼치기 (계정 캘린더 셰브론과 동일 규칙: 펼침=0deg, 접힘=-90deg).
      _toggleColorFilterOpen(){
        const open = this.state.colorFilterOpen !== false;
        this._persist('plan_color_filter_open', !open);
        this.setState({ colorFilterOpen: !open });
      },
      // 한 색 토글(체크=표시, 해제=숨김). true=숨김으로 저장.
      _toggleColorFilter(hex){
        const m = { ...(this.state.colorFilter||{}) };
        if(m[hex]) delete m[hex]; else m[hex] = true;
        this._persist('plan_color_filter', m);
        this.setState({ colorFilter:m });
      },
      // 전체 토글: 하나라도 숨김이면 모두 켜기, 아니면 사용 중인 색 모두 끄기.
      _toggleColorFilterAll(){
        const counts = this._colorFilterUsage();
        const inUse = Object.keys(counts).filter(h=>counts[h] > 0);
        const cf = this.state.colorFilter || {};
        const anyHidden = inUse.some(h=>cf[h] === true);
        const m = { ...cf };
        if(anyHidden) inUse.forEach(h=>delete m[h]);
        else inUse.forEach(h=>{ m[h] = true; });
        this._persist('plan_color_filter', m);
        this.setState({ colorFilter:m });
      },
    });
  }
  global.PlanBCalendarRegisterColorFilterHelpers = registerPlanBCalendarColorFilterHelpers;
})(window);
