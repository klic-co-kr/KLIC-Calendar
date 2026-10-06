// Purpose: 설정 화면 전용 핸들러(환경설정 저장·계정 편집·위젯/자동시작 토글 등).
// app.dc.html 코드 위생 룰에 따라 설정 로직을 여기로 분리한다. 코어 공유 로직
// (acctInfo·색 팔레트·연결/해제·_persist/_accent/startDay)은 app.dc.html에 남긴다.
(function(global){
  function registerPlanBCalendarSettingsHelpers(Component){
    if(!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      // 설정(강조색·테마·시작요일·시간형식·보기·보기토글) 변경 + localStorage 영속화
      _setCfg(patch){ const next={...this.state, ...patch}; const cfg={}; this.SETTINGS_KEYS.forEach(k=>{ cfg[k]=next[k]; }); this._persist('plan_settings',cfg); this.setState(patch); },
      // 계정 색: 투명(배경 캘린더용)이면 점만, 아니면 accent/fill/text 저장.
      _setAcctColor(k,p){ const val = p.transparent
          ? { accent:'#AEB4C2', fill:'transparent', text:'var(--text2,#5A6072)', transparent:true }
          : { accent:p.accent, fill:p.fill, text:p.text };
        const c={...this.state.acctColors, [k]:val}; this._persist('plan_acct_colors',c); this.setState({acctColors:c}); },
      // 이름: 빈 값도 그대로 저장(되살아남 방지). 표시는 acctInfo가 공백이면 기본값으로 폴백.
      _setAcctName(k,name){ const c={...this.state.acctNames, [k]:(name||'')}; this._persist('plan_acct_names',c); this.setState({acctNames:c}); },
      // 위젯 순서 이동(설정 위젯 탭)
      _moveWidget(k,dir){ const order=[...(this.state.widgetOrder&&this.state.widgetOrder.length?this.state.widgetOrder:['mini','cal','todo'])];
        const i=order.indexOf(k), j=i+dir; if(i<0||j<0||j>=order.length) return;
        [order[i],order[j]]=[order[j],order[i]]; this._setCfg({ widgetOrder:order }); },
      // 로그인 시 자동 시작 토글(메인 프로세스 반영)
      _toggleAutoLaunch(){ const next=!this.state.autoLaunch; this.setState({ autoLaunch:next });
        const A=window.electronAPI&&window.electronAPI.app;
        if(A&&A.setAutoLaunch) A.setAutoLaunch(next).then(r=>{ if(r&&typeof r.on==='boolean') this.setState({ autoLaunch:r.on });
          if(r&&r.error) this.setState({ autoLaunch:!next }); }).catch(()=>this.setState({ autoLaunch:!next })); },
      // 위젯 사용 토글(메인 프로세스 반영)
      _setWidgetKind(k){ this.setState({ widgetKind:k }); const _W=window.electronAPI&&window.electronAPI.widget; if(_W&&_W.setKind) _W.setKind(null, k); },
      _toggleWidget(){ const next=!this.state.widgetOn; this.setState({ widgetOn:next });
        const W=window.electronAPI&&window.electronAPI.widget;
        if(W&&W.setEnabled) W.setEnabled(next, this.state.theme||'light', this.state.accent||'')
          .then(r=>{ if(r&&typeof r.enabled==='boolean') this.setState({ widgetOn:r.enabled });
            if(r&&r.error) this.setState({ widgetOn:!next }); }).catch(()=>this.setState({ widgetOn:!next })); },
      // 위젯 배경화면 모드 토글(설정에서 켜고/끄기). 위젯은 켜지면 마우스 통과라 스스로 못 끔 → 여기가 해제 지점.
      _toggleWidgetBg(){ const next=!this.state.widgetLocked; this.setState({ widgetLocked:next }); const W=window.electronAPI&&window.electronAPI.widget; if(W&&W.setLock) W.setLock(null, next); },
      // 위젯 배경 투명도(--bgA, 20~100%) 슬라이더 → 열린 위젯에 실시간 반영 + 영속.
      _setWidgetBgA(v){ const n=Math.max(20,Math.min(100,parseInt(v,10)||86)); if(n===this.state.widgetBgA) return; this.setState({ widgetBgA:n }); const W=window.electronAPI&&window.electronAPI.widget; if(W&&W.setBgA) W.setBgA(null, n); },
      // 단색 모드 on/off (배경색은 유지). 위젯에 실시간 통지.
      _setWidgetFlat(on){ on=!!on; if(on===this.state.widgetFlat) return; this.setState({ widgetFlat:on }); const W=window.electronAPI&&window.electronAPI.widget; if(W&&W.setStyle) W.setStyle(null, { flat:on, bgColor:this.state.widgetBgColor||'#FFFFFF' }); },
      // 단색 모드 배경색 선택(스와치는 flat일 때만 노출됨).
      _setWidgetBgColor(hex){ if(!hex) return; this.setState({ widgetBgColor:hex }); const W=window.electronAPI&&window.electronAPI.widget; if(W&&W.setStyle) W.setStyle(null, { flat:this.state.widgetFlat, bgColor:hex }); },

      // 계정별 알림 on/off(설정 알림 탭)
      _setAcctAlert(k,on){ this._setCfg({ perAccountAlerts:{ ...this.state.perAccountAlerts, [k]:on } }); },
      // MS 계정 재연결 안내 플래그 설정/해제.
      _setReconsent(id,on){ const cur=this.state.msReconsent||{}; if(!!cur[id]===!!on) return; const m={...cur}; if(on) m[id]=true; else delete m[id]; this.setState({ msReconsent:m }); },

      // ----- 출발지(길찾기 기준점) 설정: 상세 지도에 현재→일정 경로를 그릴 때의 시작점 -----
      _originDisplay(){ return this.state.originText!=null ? this.state.originText : ((this.state.originPlace&&this.state.originPlace.name)||''); },
      _searchOrigin(q){
        const s=String(q||'').trim();
        clearTimeout(this._originSugTimer);
        if(s.length<2 || !(this._kakaoapi&&this._kakaoapi.search)){ if(this.state.originSugOpen||this.state.originSug.length) this.setState({originSug:[],originSugOpen:false,originSugIdx:-1}); return; }
        this._originSugTimer=setTimeout(async()=>{
          const token=(this._originSugToken||0)+1; this._originSugToken=token;
          try{
            const r=await this._kakaoapi.search(s);
            if(this._originSugToken!==token) return;
            const list=((r&&r.results)||[]).slice(0,6);
            // 비동기 결과 도착 시 방향키 선택(idx) 유지 — -1 리셋하면 선택이 풀림.
            this.setState({ originSug:list, originSugOpen:list.length>0, originSugIdx:Math.min(this.state.originSugIdx, list.length-1) });
          }catch(_){ if(this._originSugToken===token) this.setState({originSug:[],originSugOpen:false,originSugIdx:-1}); }
        }, 250);
      },
      _pickOrigin(sug){ const name=(sug&&sug.name)||''; const addr=(sug&&sug.address)||''; if(sug&&sug.lat!=null&&sug.lng!=null) this._setCfg({ originPlace:{ name, addr, lat:sug.lat, lng:sug.lng } }); this.setState({ originText:name, originSug:[], originSugOpen:false, originSugIdx:-1 }); },
      _clearOrigin(){ this._setCfg({ originPlace:null }); this.setState({ originText:'', originSug:[], originSugOpen:false, originSugIdx:-1 }); },
      _onOriginKey(e){
        if(!this.state.originSugOpen || !this.state.originSug.length) return;
        const n=this.state.originSug.length, i=this.state.originSugIdx;
        if(e.key==='ArrowDown'){ e.preventDefault(); this.setState({ originSugIdx: i>=n-1?0:i+1 }); }
        else if(e.key==='ArrowUp'){ e.preventDefault(); this.setState({ originSugIdx: i<=0?n-1:i-1 }); }
        else if(e.key==='Enter'){ if(i>=0 && i<n){ e.preventDefault(); this._pickOrigin(this.state.originSug[i]); } }
        else if(e.key==='Escape'){ e.preventDefault(); this.setState({ originSug:[], originSugOpen:false, originSugIdx:-1 }); }
      },

      // ----- ICS 구독 설정(이름/색) 편집 -----
      // 이름: 입력 중엔 로컬만, blur 시 영속화 (네트워크 재조회 없이)
      _icsLocalName(id,name){ this.setState({ icsSubs:this.state.icsSubs.map(s=>s.id===id?{...s,name}:s) }); },
      async _icsPersistName(id){ const s=this.state.icsSubs.find(x=>x.id===id); if(s && this._icsapi) await this._icsapi.update(id,{name:s.name}); },
      // 색상: 즉시 반영 + 영속화 + 이미 로드된 일정 색상도 갱신
      async setIcsColor(id,color){
        this.setState({ icsSubs:this.state.icsSubs.map(s=>s.id===id?{...s,color}:s) });
        if(this._icsapi) await this._icsapi.update(id,{color});
        const colors=this._calColors(color);
        this.icsEvents=this.icsEvents.map(e=>e.calendarId===id?{...e,colors}:e);
        this.setState({ __tick:(this.state.__tick||0)+1 });
      },
    });
  }
  global.PlanBCalendarRegisterSettingsHelpers = registerPlanBCalendarSettingsHelpers;
})(window);
