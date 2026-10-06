// Purpose: 업데이트 후 "새로워졌어요" 인앱 토스트(WHATS_NEW_GUIDE ①안).
//   기존 알림 토스트 껍데기(360px·radius 15·PlanB 라벨·×)를 재사용하고 안 내용만 교체한다.
//   표시 조건: 업데이트 사용자에게만. planb_seen_version 이 있고 현재 앱 버전과 다르면 표시.
//     저장값이 없어도 이미 온보딩한 유저(plan_onboarded='1')면 = seen_version 도입 전 버전에서 넘어온 기존 유저로 보고 표시
//     (이 기능이 처음 담기는 릴리스에서도 기존 유저에게 뜨게 하기 위함). 저장값·온보딩 둘 다 없으면 진짜 신규 설치 → 투어에 양보, 시드만.
//   sticky(자동 사라짐 없음). ×/더보기/카드본문 클릭으로만 닫히고, 닫히는 순간 planb_seen_version 을 기록해 1회 소진.
//   더보기 = 웹 릴리스노트를 shell.openExternal(main 창-열기 핸들러 경유 _openExternalUrl)로 연다.
// 설계: reference/업데이트 토스트.dc.html · WHATS_NEW_GUIDE.md
(function(global){
  var SEEN_KEY = 'planb_seen_version';
  var NOTES_KEY = 'planb_whatsnew_notes'; // 메인이 릴리스노트에서 파싱해 보낸 {version, highlights} 저장(다음 실행용)
  var RELEASES_URL = 'https://planb-calendar.co.kr/releases.html';
  // ⚠️ 미리보기 전용: true 면 저장값과 무관하게 실행할 때마다 토스트를 띄운다(seen 기록도 안 함).
  //    시안 눈으로 확인하는 용도. 배포 전 반드시 false 로 되돌릴 것.
  var FORCE_PREVIEW = false;
  // 불릿 소스: (1순위) 업데이트 다운로드 시 메인이 GitHub 릴리스 본문의 "## 새 기능"을 파싱해 저장한 값 →
  //   버전 올려도 자동. (2순위/폴백) 아래 번들 상수 — 릴리스노트 파싱 실패·오프라인·도입 릴리스(1.8.0 자체)용.
  //   폴백을 쓸 땐 버전 올릴 때 여기 highlights 도 함께 교체(안 바꾸면 스테일 방지로 조용히 건너뜀).
  var WHATSNEW = {
    version: '2.0.0',
    // 2.0.0 릴리스노트 '## 새 기능' 상위 3개 제목과 동기화(= parseNewFeatures 출력과 동일). 원본: docs/release-notes-2.0.0.md
    highlights: [
      '공휴일 표시',
      '음력 표시',
      '할 일에 마감일',
    ],
  };

  function registerPlanBCalendarWhatsNewHelpers(Component){
    if(!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      // componentDidMount 에서 1회 호출. 앱 버전 확인 후 표시/시드 여부를 판단한다.
      _initWhatsNew(){
        try{
          // 업데이트 다운로드 시 메인이 파싱해 보낸 '새 기능' 하이라이트를 저장(설치 후 다음 실행 토스트가 읽음).
          var WN = global.electronAPI && global.electronAPI.whatsnew;
          if(WN && WN.onNotes && !this._wnSub){ this._wnSub=true; WN.onNotes((d)=>{
            try{ if(d && d.version && Array.isArray(d.highlights) && d.highlights.length){
              localStorage.setItem(NOTES_KEY, JSON.stringify({ version:String(d.version), highlights:d.highlights.slice(0,3) }));
            } }catch(_){}
          }); }
          var A = global.electronAPI && global.electronAPI.app;
          if(!A || !A.version) return;
          A.version().then((v)=>{
            v = String(v||'');
            if(!v) return;
            // ⚠️ 미리보기: 게이팅 무시하고 무조건 표시(seen 기록 안 함 → 매 실행 재현). 배포 전 FORCE_PREVIEW=false.
            if(FORCE_PREVIEW){ var pv=this._whatsNewHighlightsFor(v); this.setState({ whatsNew:{ version:v, items:(pv.length?pv:WHATSNEW.highlights.slice(0,3)) } }); return; }
            var stored=null; try{ stored=localStorage.getItem(SEEN_KEY); }catch(_){}
            if(stored===v) return; // 이 버전 이미 봄 → 아무 것도 안 함
            var hasStored = (stored!=null && stored!=='');
            // '기존 유저' 판정: 투어 완료(plan_onboarded) OR 실사용 흔적(연결 계정·설정·알림 등).
            // plan_onboarded 하나에만 의존하면, 투어를 창 닫기로 넘긴 헤비 유저가 '신규 설치'로 오판돼 토스트를 놓친다.
            var existingUser=false; try{ existingUser=(localStorage.getItem('plan_onboarded')==='1'); }catch(_){}
            if(!existingUser) existingUser=this._hasExistingUsage();
            // '업데이트 사용자'인지 판정:
            //  - 저장값이 있고 현재 버전과 다르면 = 명백한 업데이트.
            //  - 저장값이 없어도 기존 유저면 = seen_version 도입 이전 버전에서 넘어온 유저 → 업데이트로 취급.
            //    (이렇게 해야 seen_version이 처음 생기는 이번 릴리스에서도 기존 유저에게 토스트가 뜬다.)
            //  - 저장값도 없고 기존 유저 흔적도 없음 = 진짜 신규 설치 → 투어에 양보, 토스트 건너뜀(현재 버전만 시드).
            if(!hasStored && !existingUser){ this._markWhatsNewSeen(v); return; }
            // 업데이트: 현재 앱 버전용 하이라이트(파싱값 우선·번들 폴백)가 있을 때만 토스트. 없으면 조용히 시드.
            var items=this._whatsNewHighlightsFor(v);
            if(items.length){
              this._markWhatsNewSeen(v); // 표시 즉시 소진 — ×/더보기 없이 앱을 꺼도 다음 실행에 다시 안 뜨게(가이드: 3경로 1회 소진)
              this.setState({ whatsNew:{ version:v, items:items } });
            } else {
              this._markWhatsNewSeen(v);
            }
          }).catch(()=>{});
        }catch(_){}
      },
      // 이 버전에 보여줄 불릿: (1) 릴리스노트 파싱 저장값(버전 일치) 우선 → (2) 번들 상수 폴백(이 버전용일 때만).
      _whatsNewHighlightsFor(v){
        try{ var raw=localStorage.getItem(NOTES_KEY); if(raw){ var o=JSON.parse(raw);
          if(o && o.version===v && Array.isArray(o.highlights) && o.highlights.length) return o.highlights.slice(0,3);
        } }catch(_){}
        if(v===WHATSNEW.version && WHATSNEW.highlights.length) return WHATSNEW.highlights.slice(0,3);
        return [];
      },
      // 진짜 신규 설치 vs 기존 유저 구분(투어 미완료 보강): 연결 계정·실사용 흔적이 localStorage에 있으면 기존 유저.
      // 진짜 신규 설치는 이 키들이 전부 비어 있음. plan_onboarded는 _tourEnd에서만 저장돼 놓치는 경우가 있어 이 신호를 병행.
      _hasExistingUsage(){
        try{
          var KEYS=['plan_google_calendars','plan_ms_calendars','plan_acct_colors','plan_acct_names','plan_notifications','plan_event_snapshot','plan_last_cal','plan_cal_colors'];
          for(var i=0;i<KEYS.length;i++){ var val=null; try{ val=localStorage.getItem(KEYS[i]); }catch(_){}
            if(val && val!=='' && val!=='[]' && val!=='{}' && val!=='null') return true; }
        }catch(_){}
        return false;
      },
      _markWhatsNewSeen(v){ try{ localStorage.setItem(SEEN_KEY, String(v||'')); }catch(_){} },
      // 닫힘(× / 더보기 / 카드 클릭) → 버전 기록 후 상태 제거. 1회 소진.
      _dismissWhatsNew(){ var w=this.state.whatsNew; if(w&&w.version) this._markWhatsNewSeen(w.version); this.setState({ whatsNew:null }); },
      // 더보기: 릴리스노트 외부 열기 + 닫힘. (_openExternalUrl = window.open → main 창-열기 핸들러 → shell.openExternal)
      _whatsNewMore(){ if(this._openExternalUrl) this._openExternalUrl(RELEASES_URL); this._dismissWhatsNew(); },
      // renderVals 에 스프레드되는 뷰 모델.
      _whatsNewView(){
        var w=this.state.whatsNew;
        if(!w) return { whatsNew:false };
        var items=(w.items||[]).slice(0,3);
        var single=items.length===1;          // 1개뿐이면 타이틀을 그 내용으로 바꾸고 불릿 생략(가이드 규칙)
        return {
          whatsNew:true,
          whatsNewVersion:'v'+w.version,
          whatsNewTitle: single ? items[0] : '새로워졌어요',
          whatsNewShowList: !single && items.length>0,
          whatsNewItems: items,
          onWhatsNewMore:(e)=>{ if(e&&e.stopPropagation) e.stopPropagation(); this._whatsNewMore(); },
          onWhatsNewClose:(e)=>{ if(e&&e.stopPropagation) e.stopPropagation(); this._dismissWhatsNew(); }, // × 는 카드 클릭(더보기)로 전파되지 않게 stopPropagation
        };
      },
    });
  }
  global.PlanBCalendarRegisterWhatsNewHelpers = registerPlanBCalendarWhatsNewHelpers;
})(window);
