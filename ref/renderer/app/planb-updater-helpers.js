// Purpose: 자동 업데이트 안내창(렌더러). 메인(updater.js)에서 다운로드 완료 이벤트를 받아
// "업데이트 준비됨 — 지금 재시작 / 나중에" 배너를 띄우고, 재시작 시 즉시 설치를 요청한다.
(function(global){
  function registerPlanBCalendarUpdaterHelpers(Component){
    if(!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      // componentDidMount에서 1회 호출: 메인 → 렌더러 다운로드 완료 구독.
      _initUpdaterUI(){
        try{
          const u = global.electronAPI && global.electronAPI.updater;
          if(u && u.onDownloaded) u.onDownloaded((v)=>{ this.setState({ updateReady:(v||true) });
            // 알림센터(종)에도 새 버전 항목 추가. id=버전별이라 중복 자동 방지(_pushNotif).
            try{ if(typeof v==='string' && v) this._pushNotif({ id:'update_'+v, type:'update', version:v, title:'새 버전 '+v+' 준비됨', sub:'재시작하면 적용돼요' }); }catch(_){} });
        }catch(_){}
      },
      restartToUpdate(){ try{ const u=global.electronAPI&&global.electronAPI.updater; if(u&&u.install) u.install(); }catch(_){} },
      // 알림센터 '새 버전' 항목 → 릴리스노트 웹(버전 태그) 열기. window.open → main setWindowOpenHandler가 외부 브라우저로.
      _openReleaseNotes(v){ try{ window.open('https://github.com/planbcalendar/planbcalendar.github.io/releases'+(v?('/tag/v'+v):''), '_blank'); }catch(_){} },
      dismissUpdate(){ this.setState({ updateReady:null }); }, // 배너만 닫음 — 다음 종료 시 자동 설치됨
      _updateBannerView(){
        const v = this.state.updateReady;
        const ver = (typeof v === 'string' && v) ? (' v'+v) : '';
        return {
          updateReady: !!v,
          updateReadyLabel: '새 버전'+ver+'이 준비됐어요. 지금 재시작해 적용할까요?',
          onUpdateRestart: ()=>this.restartToUpdate(),
          onUpdateLater: ()=>this.dismissUpdate(),
        };
      },
    });
  }
  global.PlanBCalendarRegisterUpdaterHelpers = registerPlanBCalendarUpdaterHelpers;
})(window);
