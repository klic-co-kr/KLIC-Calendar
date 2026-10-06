// Purpose: "캘린더별 나란히 보기"(side-by-side, view:'sbs') 뷰 로직 — 컬럼=캘린더. 구현: 뷰모드+컬럼+헤더+종일밴드+시간그리드(솔리드 채움·계단식)+가로스크롤(폭 자동조절)+읽기전용 3중신호+생성(더블클릭·빈칸 드래그)+컬럼 드래그 재정렬(sbsOrder 영속화). (미구현/Phase 2: 컬럼 선택 피커)
(function(global){
  function registerDayCols(Component){
    if(!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {

  // provider 마크(website index.html hero .logostrip 승인본). React 엘리먼트 반환 → 마크업 {{ col.mark }}로 렌더.
  _sbsMark(kind){
    const R=global.React||(typeof window!=='undefined'&&window.React); if(!R) return null;
    const h=R.createElement, S=11;
    if(kind==='google') return h('svg',{width:S,height:S,viewBox:'0 0 24 24'},
      h('path',{key:1,fill:'#4285F4',d:'M22.56 12.25c0-.78-.07-1.53-.2-2.25H12v4.26h5.92a5.06 5.06 0 0 1-2.2 3.32v2.77h3.57c2.08-1.92 3.28-4.74 3.28-8.1z'}),
      h('path',{key:2,fill:'#34A853',d:'M12 23c2.97 0 5.46-.98 7.28-2.66l-3.57-2.77c-.98.66-2.23 1.06-3.71 1.06-2.86 0-5.29-1.93-6.16-4.53H2.18v2.84A11 11 0 0 0 12 23z'}),
      h('path',{key:3,fill:'#FBBC05',d:'M5.84 14.1a6.6 6.6 0 0 1 0-4.2V7.06H2.18a11 11 0 0 0 0 9.88l3.66-2.84z'}),
      h('path',{key:4,fill:'#EA4335',d:'M12 5.38c1.62 0 3.06.56 4.21 1.64l3.15-3.15C17.45 2.09 14.97 1 12 1A11 11 0 0 0 2.18 7.06l3.66 2.84C6.71 7.31 9.14 5.38 12 5.38z'}));
    if(kind==='ms') return h('svg',{width:S,height:S,viewBox:'0 0 24 24'},
      h('path',{key:1,fill:'#F25022',d:'M2 2h9.5v9.5H2z'}),h('path',{key:2,fill:'#7FBA00',d:'M12.5 2H22v9.5h-9.5z'}),
      h('path',{key:3,fill:'#00A4EF',d:'M2 12.5h9.5V22H2z'}),h('path',{key:4,fill:'#FFB900',d:'M12.5 12.5H22V22h-9.5z'}));
    if(kind==='apple') return h('svg',{width:S,height:S,viewBox:'0 0 24 24'},
      h('path',{fill:'#3A3F4E',d:'M17.05 12.7c-.02-2.1 1.72-3.11 1.8-3.16-.98-1.44-2.51-1.63-3.05-1.65-1.3-.13-2.54.76-3.2.76-.66 0-1.68-.74-2.76-.72-1.42.02-2.73.83-3.46 2.1-1.48 2.56-.38 6.35 1.06 8.43.7 1.02 1.54 2.16 2.63 2.12 1.06-.04 1.46-.68 2.74-.68 1.27 0 1.63.68 2.75.66 1.14-.02 1.86-1.03 2.55-2.06.8-1.18 1.13-2.32 1.15-2.38-.03-.01-2.2-.84-2.22-3.35zM14.99 6.3c.58-.71.98-1.69.87-2.67-.84.03-1.86.56-2.47 1.26-.54.62-1.01 1.62-.88 2.58.94.07 1.9-.47 2.48-1.17z'}));
    if(kind==='naver') return h('svg',{width:S,height:S,viewBox:'0 0 24 24'},
      h('rect',{key:1,width:24,height:24,rx:5,fill:'#03C75A'}),
      h('path',{key:2,transform:'translate(4.5 5) scale(0.625)',fill:'#fff',d:'M16.273 12.845 7.376 0H0v24h7.727V11.155L16.624 24H24V0h-7.727v12.845Z'}));
    if(kind==='works') return h('svg',{width:S,height:S,viewBox:'0 0 24 24'},
      h('rect',{key:1,width:24,height:24,rx:5,fill:'#03C75A'}),
      h('path',{key:2,d:'M5.5 7.5 L8.5 16.5 L12 10 L15.5 16.5 L18.5 7.5',fill:'none',stroke:'#fff',strokeWidth:2.1,strokeLinecap:'round',strokeLinejoin:'round'}));
    if(kind==='notion') return h('svg',{width:S,height:S,viewBox:'0 0 24 24'},
      h('path',{key:1,fill:'#fff',stroke:'#ECEEF4',strokeWidth:.6,d:'M4.1 3.5l13.6-1c1.7-.13 2.13-.03 3.2.74l2.34 1.65c.73.53.97.68.97 1.26v16.6c0 1.07-.4 1.7-1.75 1.8l-15.98.96c-1.02.06-1.5-.1-2.04-.78L1.6 21.6c-.58-.78-.83-1.36-.83-2.05V5.4c0-.88.4-1.6 1.7-1.7z'}),
      h('path',{key:2,fill:'#000',d:'M17.7 2.5L4.1 3.5c-.68.06-.83.4-.56.64l2.34 1.85c.44.34 1.02.29 2.1.24l13.7-.82c.29 0 .05-.29-.04-.34l-2.77-1.95c-.29-.19-.68-.43-1.05-.43z'}),
      h('path',{key:3,fill:'#000',opacity:.05,d:'M17.02 7.3l-.02 12.55c0 .68-.2.99-.83 1.03l-11.85.69c-.63.04-.92-.29-.92-.97V9.4c0-.68.24-.99.88-1.03z'}),
      h('path',{key:4,fill:'#000',d:'M9.9 9.45v8.4l1.94-.14v-4.9l4.13 4.7 1.87-.15V8.86l-1.94.14v4.72l-3.94-4.43z'}));
    return h('svg',{width:S,height:S,viewBox:'0 0 24 24',fill:'none',stroke:'#9AA0B0',strokeWidth:2,strokeLinecap:'round',strokeLinejoin:'round'},
      h('rect',{key:1,x:3,y:4,width:18,height:17,rx:2}),h('path',{key:2,d:'M3 9h18M8 2v4M16 2v4'}));
  }

  // 나란히 뷰 컬럼 대상 = 표시(hidden/disabled 아닌) 모든 하위 캘린더. 계정순(MS→Google→iCloud→Notion→구독)→원본 순서. 읽기전용·구독 포함.
,  _sbsCalendars(){
    const st=this.state; const out=[];
    const off=(id)=> st.hiddenCal[id]||st.disabledCal[id];
    (st.msAccounts||[]).forEach(a=>{ const k='m:'+a.id; if(st.hidden[k]) return; const inf=this.acctInfo(k);
      const list=(this.msCalendars||[]).filter(c=>('m:'+(c.accountId||'default'))===k && !off(c.id));
      if(list.length) list.forEach(c=>out.push({ key:c.id, acct:k, calId:c.id, name:c.name, owner:inf.name, color:this._calColorOf(c.id)||c.color||'#5B9BE5', provider:'ms', readonly:c.canEdit===false }));
      else out.push({ key:k, acct:k, calId:null, name:(inf.name&&inf.name!=='Microsoft'?inf.name:'내 캘린더'), owner:inf.name, color:inf.accent, provider:'ms', readonly:false });
    });
    (st.googleAccounts||[]).forEach(a=>{ const k='g:'+a.id; if(st.hidden[k]) return; const inf=this.acctInfo(k);
      const gcals=(this.googleCalendars||[]).filter(c=>('g:'+(c.accountId||'default'))===k && !off(c.id));
      gcals.sort((x,y)=>(y.primary?1:0)-(x.primary?1:0));   // primary 우선 — 할 일 칩이 붙을 컬럼을 정하기 위해
      // 할 일은 «컬럼이 아니다»(TODO_CALENDAR_DISPLAY_GUIDE §8). 전부 종일이라 그 컬럼의 시간 그리드가
      //   통째로 비고, 컬럼이 넷이면 화면 1/4 을 칩 몇 개가 차지해 남은 컬럼이 좁아진다(겹침 접기가 일찍 발동).
      //   → 그 계정의 primary 캘린더 «컬럼의 종일 밴드»에 얹는다. 사이드바 gt: 토글은 그대로 유효하다(off 가 여기서 걸린다).
      const tlIds=(this.gtaskLists||[]).filter(l=>('g:'+(l.accountId||'default'))===k && !off('gt:'+l.id)).map(l=>l.id);
      gcals.forEach((c,i)=>out.push({ key:c.id, acct:k, calId:c.id, name:c.summary, owner:inf.name||c.summary, color:this._calColorOf(c.id)||c.backgroundColor||'#5AB98B', provider:'google', readonly:!(c.accessRole==='owner'||c.accessRole==='writer'), taskListIds:(i===0?tlIds:[]) }));
      // 표시 중인 캘린더가 하나도 없는데 할 일 목록만 켜져 있으면 그 계정 할 일이 조용히 사라진다 →
      //   MS 쪽에 이미 있는 계정 fallback 컬럼과 같은 방식으로 자리를 만든다.
      if(!gcals.length && tlIds.length) out.push({ key:k, acct:k, calId:null, name:(inf.name&&inf.name!=='Google'?inf.name:'내 캘린더'), owner:inf.name, color:inf.accent, provider:'google', readonly:true, taskListIds:tlIds });
    });
    (st.caldavAccounts||[]).forEach(a=>{ const k='dav:'+a.id; if(st.hidden[k]) return; const inf=this.acctInfo(k);
      (a.calendars||[]).filter(c=>!off(c.url)).forEach(c=>out.push({ key:c.url, acct:k, calId:c.url, name:c.name, owner:inf.name||'iCloud', color:this._calColorOf(c.url)||c.color||'#3A82F7', provider:(a.provider==='naver'?'naver':(a.provider==='works'?'works':'apple')), readonly:false }));
    });
    (st.notionAccounts||[]).forEach(a=>{ const k=a.id; if(st.hidden[k]) return; const inf=this.acctInfo(k); const custom=(st.acctNames||{})[k]; const label=(custom&&custom.trim())?custom:'Notion';
      (this.notionSources||[]).filter(s=>s.accountId===k && s.map && s.map.date && !off(s.dataSourceId)).forEach(s=>out.push({ key:s.dataSourceId, acct:k, calId:s.dataSourceId, name:s.title, owner:label, color:this._calColorOf(s.dataSourceId)||inf.accent||'#787774', provider:'notion', readonly:s.writable===false }));
    });
    (st.icsSubs||[]).forEach(s=>{ if(off(s.id)) return; out.push({ key:s.id, acct:'ics', calId:s.id, name:s.name, owner:'구독', color:this._calColorOf(s.id)||s.color||'#E0686B', provider:'ics', readonly:true }); });
    // 로컬(이 PC) 할 일도 «컬럼이 아니다» — 구글 할 일과 같은 이유(§8: 전부 종일이라 시간 그리드가 통째로 빈다).
    //   다만 붙일 «계정»이 없으므로 첫 컬럼의 종일 밴드에 얹는다. 칩 자체가 체크 원·자기 색·「할 일」
    //   이름을 갖고 있어 그 컬럼 것으로 오해되지 않는다(구글 할 일이 primary 캘린더 컬럼에 얹히는 것과 같다).
    if((this.localTodoEvents||[]).length && !off(this.LOCAL_TODO_CAL_ID)){
      if(out.length) out[0].localTodos=true;
      else out.push({ key:'todo:local', acct:'local', calId:null, name:'할 일', owner:'이 PC', color:this._calColorOf(this.LOCAL_TODO_CAL_ID)||this._accent(), provider:'google', readonly:true, localTodos:true });
    }
    // 사용자 지정 순서(sbsOrder) 우선. 저장 안 된 캘린더는 원래(계정순) 순서로 뒤에(안정 정렬).
    const order=st.sbsOrder;
    if(Array.isArray(order) && order.length){
      const rank=(k)=>{ const i=order.indexOf(k); return i<0 ? Number.MAX_SAFE_INTEGER : i; };
      out.sort((a,b)=>rank(a.key)-rank(b.key));
    }
    return out.map(c=>({ ...c, mark:this._sbsMark(c.provider) }));
  }

  // ── 컬럼 드래그 재정렬 ──
,  _sbsReorderDown(key, idx){ this._sbsDragMoved=false; this.setState({ sbsDrag:{ key, overIdx:idx } }); }
,  _sbsReorderOver(idx){ const d=this.state.sbsDrag; if(!d) return; if(idx!==d.overIdx){ this._sbsDragMoved=true; this.setState(p=> p.sbsDrag ? ({ sbsDrag:{ ...p.sbsDrag, overIdx:idx } }) : null); } }
,  _sbsReorderUp(){ const d=this.state.sbsDrag; if(!d) return; this.setState({ sbsDrag:null });
    if(!this._sbsDragMoved) return; // 단순 클릭
    const keys=this._sbsCalendars().map(c=>c.key);
    const from=keys.indexOf(d.key), to=d.overIdx;
    if(from<0 || to<0 || from===to) return;
    keys.splice(from,1); keys.splice(to>from?to-1:to, 0, d.key);
    this._setCfg({ sbsOrder:keys }); }

  // 이벤트 → 컬럼 매칭 키 (calendarId 우선, 없으면 acct)
,  _sbsEvKey(e){ return e.calendarId || e.acct; }

  // 거터 시간 라벨(정시만) — 분 생략: 12h="오전 10" / 24h="10"
,  _sbsHourLabel(h){ const hh=Math.floor(h);
    if(this.state.t24===false){ const ap=hh<12?'오전':'오후'; let h12=hh%12; if(h12===0)h12=12; return ap+' '+h12; }
    return String(hh).padStart(2,'0'); }

  // 컬럼 하나 빌드: 해당 캘린더의 그 날짜 일정 → 종일 스택 + 시간그리드(솔리드 채움·구글식 겹침: 36px 하한+"+N" 접기·배경 레인·narrow hover 확장). colWpx=컬럼 실측 폭.
,  _sbsBuildCol(date, cal, narrow, colWpx){
    const dayMs=this._dayMs.bind(this);
    // 그 컬럼의 일정 + (primary 컬럼이면) 그 계정의 할 일. 할 일은 이제 자기 컬럼이 없다(§8).
    const _tl=cal.taskListIds||[];
    const all=this._eventsOnDay(date).filter(e=>this._sbsEvKey(e)===cal.key
      || (e.source==='gtask' && _tl.length && _tl.some(id=>e.calendarId==='gt:'+id))
      || (e.source==='todo' && !!cal.localTodos));
    const isMulti=(e)=> !!(e.endRealDate && dayMs(e.endRealDate)>dayMs(e.realDate));
    const colW = colWpx>0 ? colWpx : 120;
    // ── 시간 일정(단일일) → 겹침 배치(주간뷰와 동일 규칙: 36px 하한 + "+N" 접기)
    const timed=all.filter(e=>!e.allDay && !isMulti(e)).map(e=>{ const src=this._evSourceHex(e); const cc=this._calColors(src); const free=!!e.free; // free(한가함)=배경으로 깔되 solid(일반 카드와 동일 채움·AA)
      return { eid:e.id, t:e.title, tip:e.title, time:this.fmt(e.start)+' – '+this.fmt(e.end), loc:e.loc||'', _free:free, _srcHex:src,
        start:e.start, end:e.end, top:(e.start-this.DAY_START)*60, h:Math.max((e.end-e.start)*60,26),
        bgc:cc.fill, fgc:cc.text, timeText:cc.timeText, locText:cc.locText, ringCol:cc.ring, solidBg:cc.fill, solidFg:cc.text, lineTone:cc.line,
        resizable:!!e.writable, onResizeDown:(de)=>this._evResizeDown(de,e.id),
        onClick:()=>this._evOpen(e.id), onMoveDown:(de)=>this._evMoveDown(de,e.id), onCtx:(de)=>this._evCtx(de,e.id) }; });
    // 개정 OVERLAP_UX_GUIDE: free 도 컬럼 배정에 그대로 참여시킨다(주간뷰와 동일 규칙).
    this._layoutTimed(timed);
    const { more }=this._placeOverlap(timed, colW);
    const evs=[]; const moreChips=[];
    // free 는 채움 강도로만 구분(배경 밴드·제목 레인 폐기).
    timed.forEach(t=>{ if(!t._free) return; const fc=this._freeCardColors(t._srcHex);
      t.bgc=fc.fill; t.fgc=fc.text; t.timeText=fc.timeText; t.locText=fc.locText; t._freeBd=fc.border; });
    // 현재시각 선이 카드를 지날 때 카드 안(배경 위·텍스트 아래, z:-1)에 그려 텍스트 가림 방지. 빈/한가함 구간은 컬럼 now-bar가 담당.
    const _showNow=this.sameDay(date,this.TODAY), _nowTop=(this._nowH()-this.DAY_START)*60;
    // 지난 일정 fade: 지난 날=전체, 오늘=now-bar 지난 부분(위쪽 0~nowTop)만. 미래=없음.
    const _tY=this._ymd(this.TODAY), _dY=this._ymd(date); const _dayPast=_dY<_tY, _dayFuture=_dY>_tY;
    // busy: card색 1px 외곽선으로만 배경과 분리(그림자·좌측바 없음) + 폭 구간별 축약 + <90px hover 확장
    timed.forEach(t=>{ if(t._hidden) return; const px=t._px||{left:3,width:colW-6,w:colW-6}; const cd=this._cardContent(px.w, t.h);
      t.leftCss=px.left+'px'; t.widthCss=px.width+'px'; t.z=3; t.bd=t._free ? ('0 0 0 1px var(--card,#fff), inset 0 0 0 1.5px '+t._freeBd) : '0 0 0 1px var(--card,#fff)'; t.cls=(px.w<90?'narrow':'')+(cd.tiny?' tiny':'');
      t.showTime=cd.showTime && !!t.time; t.showLoc=cd.showLoc && !!t.loc; t.fz=cd.fz;
      t.bg=t.bgc; t.fg=t.fgc; t.pulseCls=this._hlCls(t.eid); t.dimCls=this._mvDim(t.eid);
      t.hidden = (!t.showTime || (!t.showLoc && !!t.loc)) ? '1' : '';   // 축약으로 생략된 정보 유무
      t.onHover=(de)=>this._evHoverEnter(de, t.eid); t.onHoverOut=()=>this._evHoverLeave();  // 규칙2·7
      const _cross=_showNow && _nowTop>=t.top && _nowTop<=t.top+t.h; t.hasNowLine=_cross; t.nowY=_cross?(_nowTop-t.top):0;
      let _fadeH=0; if(_dayPast) _fadeH=t.h; else if(!_dayFuture){ if(_nowTop>=t.top+t.h) _fadeH=t.h; else if(_nowTop>t.top) _fadeH=_nowTop-t.top; }
      t.hasFade=_fadeH>0; t.fadeH=_fadeH;
      evs.push(t); });
    // "+N" 접기 카드
    more.forEach(mc=>{ moreChips.push({ leftCss:mc.left+'px', widthCss:mc.width+'px', top:mc.top, h:Math.max(mc.h,26), z:4, n:mc.count, onClick:(de)=>this._overlapPeek(de, mc.items) }); });
    // ── 종일·다일 → 컬럼별 스택 (캡은 아래에서 3줄 상한으로 처리)
    const adAll=all.filter(e=>e.allDay || isMulti(e)).map(e=>{ const cc=this._calColors(this._evSourceHex(e)); // 채움: 개별색 우선→캘린더→계정, 테마·AA
      const isTask=this._isTaskEvent(e); const tc=isTask?this._taskChipColors(e):null;   // 할 일: 옅은 채움+테두리+체크 원, past fade 를 타지 않는다
      return { eid:e.id, t:e.title, bg:(isTask?tc.fill:(_dayPast?cc.pastFill:cc.fill)), fg:(isTask?tc.text:(_dayPast?cc.pastText:cc.text)),
        isTask, borderCss:(isTask?tc.borderCss:'none'), deco:(isTask?tc.deco:'none'), gtCls:(isTask?'pb-hlbar-gt':''),
        onHover:(de)=>{ if(isTask) this._evHoverEnter(de, e.id); }, onHoverOut:()=>{ if(isTask) this._evHoverLeave(); },
        onToggle:(de)=>{ if(de&&de.stopPropagation) de.stopPropagation(); this._toggleTaskEvent(e); },
        checkRing:(isTask?tc.checkRing:''), checkFill:(isTask?tc.checkFill:''), checkStroke:(isTask?tc.checkStroke:''),
        onClick:()=>this._evOpen(e.id) }; }); // 지난 날: opacity 대신 희석 채움+재판정 글자
    // 밴드 «높이» 상한 3줄 + "+N"(§8 개정). 종일 밴드는 모든 컬럼이 «같은 행»을 공유하므로,
    //   한 컬럼에 5개가 몰리면 나머지 컬럼도 빈 5줄이 된다 — 가로로 되찾은 폭을 세로로 다시 뱉는 셈이다.
    //   제한 대상은 개수가 아니라 높이라서, 3줄까지 보이고 넘치면 각 컬럼에서 +N 으로 접는다(월뷰와 같은 패턴).
    const AD_CAP=3;
    const adOver=Math.max(0, adAll.length-AD_CAP);
    const allday=adOver>0 ? adAll.slice(0, AD_CAP-1) : adAll;   // +N 칩이 한 줄을 쓰므로 2줄만 남긴다
    const adMore=adOver>0 ? (adAll.length-(AD_CAP-1)) : 0;
    const adMoreItems=adOver>0 ? adAll.slice(AD_CAP-1) : [];
    // ── 쓰기 가능 컬럼: 빈 슬롯 더블클릭 → 그 캘린더에 새 일정
    const onDbl = cal.readonly ? null : (e)=>{ if(this._isFormDirty()){ this.setState({leaveConfirm:true}); return; }
      let hour=null; try{ const r=e.currentTarget.getBoundingClientRect(); hour=this.DAY_START+(e.clientY-r.top)/60; }catch(_){}
      if(hour==null||isNaN(hour)) return; this.setState({dragSel:null});
      this.openCreateTime(this.clone(date), hour, hour+1);
      this._setForm({ acct:cal.acct, calendarId:cal.calId||null }); this._setLastCal(cal.acct, cal.calId||null); };
    // ── 쓰기 가능 컬럼: 빈 시간대 드래그 → 그 캘린더에 새 일정(기존 시간 드래그 머신 재사용). 시작 컬럼을 _sbsDragCal에 기억 → _dragNewEvent에서 타깃 지정.
    const onDown = cal.readonly ? null : (e)=>{ if(e&&e.button!==0) return;
      this._sbsDragCal={ acct:cal.acct, calId:cal.calId||null, key:cal.key };
      try{ const r=e.currentTarget.getBoundingClientRect(); this._timeDragDown(e, this.clone(date), r); }catch(_){} };
    // 드래그 미리보기: 이 컬럼에서 드래그 중일 때만(모든 컬럼이 같은 날짜라 key로 구분)
    let dragShow=false, dragTop=0, dragH=0;
    const ds=this.state.dragSel;
    if(ds && ds.mode==='time' && this._sbsDragCal && this._sbsDragCal.key===cal.key){
      const a=Math.min(ds.h1,ds.h2), b=Math.max(ds.h1,ds.h2);
      dragShow=true; dragTop=(a-this.DAY_START)*60; dragH=Math.max((b-a)*60,2); }
    // 이동(A) 프리뷰: 이 컬럼(캘린더)에서 드래그 이동 중이면 목표 시간 밴드(제목+목표시간)
    let moveBand=null;
    const dmv=this.state.dragMove;
    if(dmv && dmv.sbsColKey===cal.key && !dmv.tAllDay && dmv.tStartH!=null){
      moveBand={ top:(dmv.tStartH-this.DAY_START)*60, h:Math.max((dmv.tDurH||1)*60,30),
        title:dmv.title||'일정', label:dmv.label||'', fill:dmv.fill||'var(--card,#fff)', text:dmv.text||'#fff' }; }
    // 헤더 3px 바: 쓰기=채움, 읽기전용=점선(사선) 바
    const barStyle = 'height:3px;border-radius:2px;margin-bottom:7px;' + (cal.readonly
      ? 'background:repeating-linear-gradient(90deg,'+cal.color+' 0 4px,transparent 4px 7px);'
      : 'background:'+cal.color+';');
    return { key:cal.key, name:cal.name, owner:cal.owner, color:cal.color, mark:cal.mark, readonly:cal.readonly,
      barStyle, count:String(all.length),
      allday, adMore, hasAdMore:adMore>0,
      onAdMore:(e)=>{ if(e&&e.stopPropagation)e.stopPropagation(); this.setState({dayPeek:{date:date,x:e.clientX,y:e.clientY}}); },
      events:evs, moreChips, showNow:this.sameDay(date,this.TODAY), nowTop:(this._nowH()-this.DAY_START)*60,
      onDbl, onDown, dragShow, dragTop, dragH, moveBand };
  }

  // 스크롤 컨테이너 폭 측정 → sbsW. 컬럼 폭 자동조절용(주간뷰 _measureGrid 미러). 폭 변할 때만 setState.
,  _measureSbs(){ if(this.state.view!=='sbs') return;
    // 뷰 전환 직후엔 clientWidth가 아직 0(레이아웃 전)이라, 0은 저장 안 하고 다음 프레임까지 미뤄 유효폭이 잡힌 뒤 반영(now-bar 중앙정렬과 동일 이슈).
    const apply=()=>{ const el=this.scrollRef&&this.scrollRef.current; if(!el) return; const w=el.clientWidth||0;
      if(w>0 && Math.abs(w-(this.state.sbsW||0))>0.5) this.setState({ sbsW:w }); };
    apply(); if(typeof requestAnimationFrame==='function') requestAnimationFrame(apply); setTimeout(apply,160); }

  // 나란히 뷰 프레임 데이터 (view==='sbs'에서만 호출)
,  _buildSbsData(focus){
    const cals=this._sbsCalendars();
    // 컬럼 폭 자동조절: 가용폭을 N등분해 화면을 꽉 채운다(적으면 넓게, 많으면 좁게). 최소 90px 밑으로만 가로 스크롤.
    const GUTTER=64, MINW=90; const N=cals.length;
    const avail=(this.state.sbsW||0)-GUTTER;
    const colW = (N>0 && avail>0) ? Math.max(MINW, Math.floor(avail/N)) : MINW;
    const narrow = colW < 120;   // 좁으면 소유자 줄·이벤트 시간/장소 생략(제목 위주)
    const cols=cals.map(c=>this._sbsBuildCol(focus, c, narrow, colW));
    const drag=this.state.sbsDrag;
    // 시간 눈금선 배경. 마크업이 {{ col.bandBg }}(주간뷰 변수명)를 쓰고 있었는데 이 루프의 변수는 c 라
    //   값이 undefined → gradient 가 통째로 무효가 되어 일뷰에만 가로선이 없었다.
    //   오늘 틴트는 쓰지 않는다 — 주간뷰에서는 '오늘 열'을 나머지와 구분하는 신호지만,
    //   일뷰는 모든 열이 같은 날짜라 전체가 칠해질 뿐 구분 기능이 없다.
    const _sbsBand = 'var(--surface,#FFFFFF)';
    cols.forEach((c,i)=>{ c.bandBg = _sbsBand;
      c.nowDot = !!c.showNow && i===0; // 현재시각 동그라미는 맨 왼쪽 첫 컬럼에만 1개(선은 컬럼마다 연속)
      c.isDragging = !!(drag && drag.key===c.key);
      c.dropBefore = !!(drag && drag.overIdx===i && drag.key!==c.key); // 이 컬럼 앞에 삽입 가이드
      c.headOpacity = c.isDragging ? '.4' : '1';
      c.onReorderDown = (e)=>{ if(e&&e.button!==0) return; this._sbsReorderDown(c.key, i); };
      c.onReorderEnter = ()=>this._sbsReorderOver(i); });
    const timeLabels=[]; for(let h=this.DAY_START;h<this.DAY_END;h++) timeLabels.push({ v:this._sbsHourLabel(h), sty: h===this.DAY_START ? '' : 'transform:translateY(-50%);' }); // 첫 라벨은 종일 밴드 경계선과 겹치므로 이동 없음
    // 현재시각 거터 마커: 오늘이면 왼쪽 거터에 '분(MM)' 알약 표시(위치=헤더88px[이름40+종일밴드48] + now-bar top). now-bar 원점 마커(dot) 대체.
    const nowMin=String(new Date().getMinutes()).padStart(2,'0');
    // 종일 밴드 높이: 컬럼 중 최대 종일 개수만큼 늘림(주간뷰와 동일하게 전부 표시). 없으면 밴드 생략.
    const maxAd=cols.reduce((m,c)=>Math.max(m,((c.allday&&c.allday.length)||0)+((c.adMore>0)?1:0)),0);   // +N 칩도 한 줄
    const adBandH = maxAd>0 ? Math.max(34, maxAd*24 + 8) : 0;   // 주간뷰와 동일(최소 34, 줄당 24=카드20+gap4, 상하 패딩 8)
    const headerH = 40 + adBandH;                    // 이름 헤더40 + 종일 밴드
    return { isSbs:true, sbsEmpty:cals.length===0, hasSbsCols:cals.length>0, sbsCols:cols, sbsColCount:cals.length,
      sbsColW:colW, sbsShowOwner:!narrow, sbsTimeLabels:timeLabels, sbsGridHeight:(this.DAY_END-this.DAY_START)*60,
      sbsHasAllDay:maxAd>0, sbsAdBandH:adBandH, sbsHeaderH:headerH,
      sbsShowNow:this.sameDay(focus, this.TODAY), sbsNowMin:nowMin, sbsNowLabelTop:(headerH + (this._nowH()-this.DAY_START)*60),
      sbsOpenSettings:()=>this.setState({ screen:'settings' }) };
  }

    });
  }
  global.PlanBCalendarRegisterDayCols = registerDayCols;
})(typeof window!=='undefined' ? window : globalThis);
