// Purpose: 설정 > 프록시 탭 전용 로직(수동 프록시 주소 조회/저장/연결테스트 + 뷰 모델).
// app.dc.html 코드 위생 룰에 따라 신규 기능 로직을 여기로 분리한다.
// 실제 프록시 적용은 메인 프로세스 src/proxy.js가 담당(IPC: window.electronAPI.proxy).
(function(global){
  function registerPlanBCalendarProxyHelpers(Component){
    if(!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      // 저장된 수동 프록시 + 현재 적용 상태를 로드(부트스트랩 시 1회).
      _loadProxyConfig(){
        const P=window.electronAPI&&window.electronAPI.proxy;
        if(!(P&&P.get)) return;
        P.get().then(r=>{ if(!r||r.error) return;
          this.setState({ proxyUrl:(r.url!=null?r.url:''), proxyApplied:r.applied||null, proxySource:r.source||'direct' });
        }).catch(()=>{});
      },
      // 연결 테스트: 입력창의 주소(비었으면 현재 적용값)로 프록시 경유 접속 시도.
      _testProxy(){
        const P=window.electronAPI&&window.electronAPI.proxy;
        if(!(P&&P.test)) return;
        this.setState({ proxyTesting:true, proxyMsg:'', proxyMsgKind:'' });
        P.test(this.state.proxyUrl||'').then(r=>{
          if(r&&r.ok) this.setState({ proxyTesting:false, proxyMsg:'연결 성공'+(r.ms!=null?(' ('+r.ms+'ms)'):''), proxyMsgKind:'ok' });
          else this.setState({ proxyTesting:false, proxyMsg:'연결 실패: '+((r&&r.error)||'알 수 없는 오류'), proxyMsgKind:'err' });
        }).catch(e=>this.setState({ proxyTesting:false, proxyMsg:'연결 실패: '+((e&&e.message)||e), proxyMsgKind:'err' }));
      },
      // 저장: 수동 주소를 메인에 반영(비우면 자동 감지로 폴백) → 즉시 적용.
      _saveProxy(){
        const P=window.electronAPI&&window.electronAPI.proxy;
        if(!(P&&P.set)) return;
        P.set(this.state.proxyUrl||'').then(r=>{
          if(!r||r.error){ this.setState({ proxyMsg:'저장 실패'+((r&&r.error)?(': '+r.error):''), proxyMsgKind:'err' }); return; }
          if(r.invalid){ this.setState({ proxyMsg:'주소 형식을 확인하세요 (예: http://호스트:포트)', proxyMsgKind:'err' }); return; }
          this.setState({ proxyApplied:r.applied||null, proxySource:r.source||'direct', proxyMsg:'저장되었습니다', proxyMsgKind:'saved' });
        }).catch(e=>this.setState({ proxyMsg:'저장 실패: '+((e&&e.message)||e), proxyMsgKind:'err' }));
      },
      // 설정 > 프록시 탭의 뷰 모델(app.dc.html 바인딩 대상).
      _renderProxySettingsView(){
        const st=this.state;
        const acc=st.accent||'#5B6CF0';
        const kind=st.proxyMsgKind||'';
        const msgColor = kind==='err' ? 'var(--danger-fg,#D8443B)'
                        : (kind==='ok'||kind==='saved') ? '#2E9E6B'
                        : 'var(--muted,#9499AB)';
        return {
          proxyUrlVal: st.proxyUrl!=null ? st.proxyUrl : '',
          proxyAccent: acc,
          proxyTestLabel: st.proxyTesting ? '테스트 중…' : '연결 테스트',
          proxyMsg: st.proxyMsg||'',
          proxyMsgShow: !!(st.proxyMsg),
          proxyMsgColor: msgColor,
          onProxyInput:(e)=>this.setState({ proxyUrl:e.target.value, proxyMsg:'', proxyMsgKind:'' }),
          onProxyTest:()=>this._testProxy(),
          onProxySave:()=>this._saveProxy(),
        };
      },
    });
  }
  global.PlanBCalendarRegisterProxyHelpers = registerPlanBCalendarProxyHelpers;
})(window);
