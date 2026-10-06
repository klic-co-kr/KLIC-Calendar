// Purpose: Register extracted PlanB Calendar calendar-layout helper methods onto the main renderer Component.
(function(global){
  function registerPlanBCalendarRenderLayoutHelpers(Component){
    if(!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
  _layoutTimed(list){
    const evs=list.slice().sort((a,b)=> a.start-b.start || b.end-a.end);
    let cluster=[], clusterEnd=0, cid=0;
    const flush=()=>{ const cols=[];
      cluster.forEach(e=>{ let placed=false;
        for(let i=0;i<cols.length;i++){ if(e.start>=cols[i]-1e-9){ e._col=i; cols[i]=e.end; placed=true; break; } }
        if(!placed){ e._col=cols.length; cols.push(e.end); } });
      // _cols=동시 최대 겹침(N) · _csize=묶음 일정 수 · _cstart=묶음 내 시작순 인덱스
      const sortedByStart=cluster.slice().sort((a,b)=>a.start-b.start||a.end-b.end);
      sortedByStart.forEach((e,i)=>{ e._cstart=i; });
      // _span=오른쪽으로 비어있는(그 시간대에 충돌 없는) 컬럼까지 확장(구글식). 너비 = _span/_cols.
      cluster.forEach(e=>{ let span=1;
        for(let c=e._col+1; c<cols.length; c++){
          const conflict=cluster.some(o=> o!==e && o._col===c && o.start<e.end-1e-9 && o.end>e.start+1e-9);
          if(conflict) break; span++; }
        e._span=span; });
      cluster.forEach(e=>{ e._cols=cols.length; e._csize=cluster.length; e._cid=cid; }); cid++; cluster=[]; };
    evs.forEach(e=>{ if(cluster.length && e.start>=clusterEnd-1e-9) flush();
      cluster.push(e); clusterEnd = cluster.length===1 ? e.end : Math.max(clusterEnd, e.end); });
    flush();
  }
  // ── 겹침 배치(구글식 + 36px 하한/"+N" 접기). busy는 _layoutTimed 완료 상태. colW=px. 각 busy에 _px={left,width,w} 부여, "+N" 카드 목록 반환.
,  _placeOverlap(busy, colW){
    const PAD=3, GAP=2, MIN=36; const W = colW>0 ? colW : 132;
    const avail = W - PAD*2; const maxCols = Math.max(1, Math.floor(W / MIN));
    const byCid={}; busy.forEach(t=>{ (byCid[t._cid]=byCid[t._cid]||[]).push(t); });
    const more=[];
    Object.keys(byCid).forEach(k=>{ const grp=byCid[k]; const N=grp[0]._cols||1;
      if(N<=maxCols){ const w=Math.floor((avail-GAP*(N-1))/N); // maxCols=floor(W/36) 보장 → w≥36. 클램프 없이 영역 정확 등분(오버플로우 방지)
        grp.forEach(t=>{ const span=Math.min(t._span||1, N-(t._col||0)); const cw=Math.floor(w*span+GAP*(span-1));
          t._px={ left:PAD+(t._col||0)*(w+GAP), width:cw, w:cw }; }); }
      else { const shown=Math.max(1, maxCols-1); const slots=shown+1; const w=Math.floor((avail-GAP*(slots-1))/slots); const fold=[];
        grp.forEach(t=>{ if((t._col||0)<shown){ t._px={ left:PAD+(t._col||0)*(w+GAP), width:w, w:w }; } else { t._hidden=true; fold.push(t); } });
        const tops=fold.map(t=>t.top), bots=fold.map(t=>t.top+t.h);
        more.push({ left:PAD+shown*(w+GAP), width:w, top:Math.min.apply(null,tops), h:Math.max.apply(null,bots)-Math.min.apply(null,tops), count:fold.length, items:fold.slice() }); }
    });
    return { more, maxCols };
  }
  // 개정 OVERLAP_UX_GUIDE: free 는 배경 밴드가 아니라 '옅게 채운 카드'로 구분한다.
  //   캘린더색 16%(다크 20%) 채움 + 1.5px 같은 색 테두리, 글자는 그 옅은 배경 기준 AA 4.5 재계산.
,  _freeCardColors(hex){
    const C=window.PlanBCalendarCore;
    const dark=!!(this.state && this.state.theme==='dark');
    const surface = dark ? [35,40,56] : [255,255,255];        // --card
    const rgb=this._hexToRgb(hex);
    const fill=C.mix(surface, rgb, dark?0.20:0.16);
    const text=C.ensureContrast(rgb.slice(), fill, 4.5, dark?[255,255,255]:[0,0,0]);
    return { fill:this._rgb(fill), text:this._rgb(text),
             timeText:this._rgb(C.mix(text, fill, 0.20)), locText:this._rgb(C.mix(text, fill, 0.36)),
             border:this._rgb(rgb) };
  }
  // 할 일 칩 색(TODO_CALENDAR_DISPLAY_GUIDE §2·§3). 종일 밴드 빌더 3곳이 이걸 공유한다.
  //   일정=솔리드 / 할 일=옅은 채움+1px 같은 색 테두리+체크 원 — 「겹침 UX」의 한가함(free) 일정과
  //   «같은 방식»이라 _freeCardColors 를 그대로 쓴다(다크 20% 혼합도 그 관례를 따른다).
  // ⚠️ fade 를 쓰지 않는다. fade 는 이미 「지난 것」을 뜻해서, 어제 칸에서
  //   「지난 일정 / 완료한 할 일 / 아직 안 한 할 일」 셋이 전부 같게 보이고 가장 중요한 마지막 것이 묻힌다.
  //   지난 일정의 fade 와 «반대 방향»으로 — 지남 미완료는 도드라져야 한다.
,  _taskChipColors(ev){
    const hex=this._evSourceHex(ev);
    const fc=this._freeCardColors(hex);
    const done=!!ev.done;
    const overdue=!done && this._dayMs(ev.endRealDate||ev.realDate)<this._dayMs(this.TODAY);
    if(overdue) return { fill:'var(--danger-bg,#FBEEEC)', text:'var(--danger-fg,#C2352C)', timeText:'var(--danger-fg,#C2352C)',
      borderCss:'inset 0 0 0 1px var(--danger-bd,#E8B4AE)', checkRing:'var(--danger-fg,#C2352C)', checkFill:'transparent', checkStroke:'transparent', deco:'none' };
    return { fill:fc.fill, text:(done?'var(--muted,#9AA0B0)':fc.text), timeText:fc.timeText,
      borderCss:'inset 0 0 0 1px '+fc.border, checkRing:fc.border, checkFill:(done?fc.border:'transparent'),
      checkStroke:(done?'#fff':'transparent'), deco:(done?'line-through':'none') };
  }
,  _cardContent(w, h){
    return { showTime: w>=90 && (h==null||h>=34), showLoc: w>=140, tiny: w<56,
      fz: (h!=null&&h<22)?'11px':(w<56?'11px':'13px'), pad:(h!=null&&h<22)?'2px 6px':null }; }
  // 특정 날짜를 포함하는(다일 포함) 보이는 일정
,  _eventsOnDay(d){ const dm=new Date(d.getFullYear(),d.getMonth(),d.getDate()).getTime();
    return this._visibleEventsRange().filter(e=>{ if(!e.realDate) return false;
      const s=new Date(e.realDate.getFullYear(),e.realDate.getMonth(),e.realDate.getDate()).getTime();
      const en=e.endRealDate?new Date(e.endRealDate.getFullYear(),e.endRealDate.getMonth(),e.endRealDate.getDate()).getTime():s;
      return dm>=s && dm<=en; }); }
  // 현재 토글 상태에서 보이는 일정 전체 (월 스팬 계산용)
,  _visibleEventsRange(){ const keep=(e)=>this.state.showDeclined||e.responseStatus!=='declined'; const cf=this.state.colorFilter||{};
    // 계단식(cascade) 필터: 1·2차(계정/캘린더)를 먼저 통과해야 3차(색상)를 본다. 캘린더를 끄면 색 지정 일정도 함께 사라진다.
    const vis=(e, accHidden, calHidden)=>{ if(!keep(e)) return false; if(accHidden || calHidden) return false; if(e.color) return cf[e.color]!==true; return true; };
    const out=[];
    const calOff=(id)=>this.state.hiddenCal[id]||this.state.disabledCal[id]; // 2차(표시)+1차(사용여부)
    for(const e of this.googleEvents){ if(vis(e, this.state.hidden[e.acct], calOff(e.calendarId))) out.push(e); }
    for(const e of this.msEvents){ if(vis(e, this.state.hidden[e.acct], calOff(e.calendarId))) out.push(e); }
    for(const e of this.icsEvents){ if(vis(e, false, calOff(e.calendarId))) out.push(e); }
    for(const e of (this.caldavEvents||[])){ if(vis(e, this.state.hidden[e.acct], calOff(e.calendarId))) out.push(e); }
    for(const e of (this.notionEvents||[])){ if(vis(e, this.state.hidden[e.acct], calOff(e.calendarId))) out.push(e); }
    for(const e of (this.gtaskEvents||[])){ if(vis(e, this.state.hidden[e.acct], calOff(e.calendarId))) out.push(e); } // Google 할 일(due, 종일)
    // 로컬(이 PC) 할 일 — 계정이 없으므로 계정 게이트는 없다. 하위 캘린더 토글(todo:local)만 본다.
    for(const e of (this.localTodoEvents||[])){ if(vis(e, false, calOff(e.calendarId))) out.push(e); }
    return out; }
,  _dayMs(d){ return window.PlanBCalendarCore.dayMs(d); }
  // 주/일 뷰 상단 '종일' 밴드: 종일 + 다일(시간형 포함) 일정을 열 가로지르는 레인 막대로 배치
,  _buildBandBars(colDates){
    const N=colDates.length; if(!N) return { bars:[], h:34 };
    const c0=this._dayMs(colDates[0]), cN=this._dayMs(colDates[N-1]);
    const _todayMs=this._dayMs(this.TODAY);   // 지난 종일/다일: 끝나는 날 < 오늘이면 바램(월뷰와 동일 규칙)
    const vis=this._visibleEventsRange();
    const segs=[];
    for(const e of vis){ if(!e.realDate) continue;
      const s=this._dayMs(e.realDate), en=this._dayMs(e.endRealDate||e.realDate);
      const isMulti = en>s;
      if(!e.allDay && !isMulti) continue;            // 단일일 시간 일정 → 타임그리드
      if(en<c0 || s>cN) continue;                    // 표시 범위 밖
      const cs=Math.max(0, Math.round((s-c0)/86400000));
      const ce=Math.min(N-1, Math.round((en-c0)/86400000));
      segs.push({ e, cs, ce, len:ce-cs+1, start:s });
    }
    segs.sort((a,b)=>(b.len-a.len)||(a.start-b.start));
    const lanes=[]; const bars=[];
    for(const sg of segs){ let lane=0;
      for(;;){ const occ=lanes[lane]||(lanes[lane]=new Set()); let free=true;
        for(let c=sg.cs;c<=sg.ce;c++){ if(occ.has(c)){ free=false; break; } }
        if(free){ for(let c=sg.cs;c<=sg.ce;c++) occ.add(c); break; } lane++; }
      const ev=sg.e;
      const cc2=this._calColors(this._evSourceHex(ev));   // 2차 대비 패스: 소스색 기준 산출(AA 보정·past 포함)
      const past=(this._dayMs(ev.endRealDate||ev.realDate)<_todayMs); // 지난: opacity 대신 채움 55% 희석+글자 재판정
      const isTask=this._isTaskEvent(ev);
      const tc=isTask?this._taskChipColors(ev):null;
      bars.push({ leftPct:(sg.cs/N*100), widthPct:((sg.ce-sg.cs+1)/N*100), topPx:4+lane*24,
        title:ev.title, fill:(isTask?tc.fill:(past?cc2.pastFill:cc2.fill)), text:(isTask?tc.text:(past?cc2.pastText:cc2.text)), dot:this._eventDot(ev),
        isTask, borderCss:(isTask?tc.borderCss:'none'), deco:(isTask?tc.deco:'none'), cursor:(this._mvDraggable(ev)?'grab':'pointer'),
        gtCls:(isTask?'pb-hlbar-gt':''), onHover:(de)=>{ if(isTask) this._evHoverEnter(de, ev.id); }, onHoverOut:()=>{ if(isTask) this._evHoverLeave(); },
        onToggle:(de)=>{ if(de&&de.stopPropagation) de.stopPropagation(); this._toggleTaskEvent(ev); },
        checkRing:(isTask?tc.checkRing:''), checkFill:(isTask?tc.checkFill:''), checkStroke:(isTask?tc.checkStroke:''),
        ringCol:cc2.ring, timeText:(isTask?tc.timeText:(past?cc2.pastText:cc2.timeText)), /* 시간 라벨: opacity 대신 명시색(rules④) */
        timeLabel: ev.allDay ? '' : (this.fmt(ev.start)+'–'+this.fmt(ev.endH!=null?ev.endH:ev.end)), hasTime: !ev.allDay,
        pulseCls:this._hlCls(ev.id), dimCls:this._mvDim(ev.id),
        onClick:()=>this._evOpen(ev.id), onMoveDown:(de)=>this._evMoveDown(de, ev.id), onCtx:(de)=>this._evCtx(de, ev.id) });
    }
    return { bars, h: Math.max(34, lanes.length*24+8) };
  }
  // 월 뷰 밀도 프리셋: 'normal'(넉넉) | 그 외='compact'(조밀). 레인 높이·칩 높이·글자 크기를 한 곳에서 관리.
,  // 채도만 낮춘 hex(같은 밝기의 회색과 혼합) — 투명도 대신 쓰는 저강조 수단
  _desatHex(hex, k){ const C=window.PlanBCalendarCore; const r=this._hexToRgb(hex);
    const g=Math.round(0.2126*r[0]+0.7152*r[1]+0.0722*r[2]);
    return '#'+C.mix(r,[g,g,g],k).map(v=>Math.round(Math.max(0,Math.min(255,v))).toString(16).padStart(2,'0')).join(''); }
,  _monthMetrics(density){
    // moreH("+N" 칩·승격 일정 자리) = chipH−2: 표식은 일정 칩보다 살짝 낮아도 되므로,
    //   그 2px로 한 줄을 더 확보한다(칸 높이 122px에서 4줄→5줄).
    return density==='normal'
      ? { lane:22, chipH:20, dotH:18, titleFz:'11px', timeFz:'11px', moreH:18, moreFz:'11px', hdrH:22, gapTop:4, badgeH:20 }
      : { lane:17, chipH:15, dotH:15, titleFz:'11px', timeFz:'11px',   moreH:13, moreFz:'11px', hdrH:18, gapTop:4, badgeH:16 }; // 2차: 상하 여백 2px 확보(표시 개수 실질 동일)
  }
  // 월 뷰 6주 × (날짜셀 + 다일 스팬 막대) 레이아웃
,  _buildMonthWeeks(gStart, m){
    const vis=this._visibleEventsRange();
    const mode=this.state.monthDensity||'compact';    // 'compact'(조밀·기본) | 'normal'(보통) | 'auto'(주 단위 자동)
    const fitN=Math.max(1, this.state.monthFitN||4);  // 보통 레인에서 한 칸에 들어가는 줄 수
    const fitC=Math.max(1, this.state.monthFitC||6);  // 조밀 레인에서 들어가는 줄 수
    // 레인 0 우선 대상: 펄스(새일정·검색이동) + 상세 열린 선택 일정 → cap에 가려 안 보이는 일 방지.
    // (펄스는 3초라, 상세 보는 동안 다시 "더보기"로 숨는 걸 막으려 selId도 포함)
    const _jaPri=this.state.justAddedId || (this.state.modal==='detail'?this.state.selId:null);
    const mStyle=this.state.monthEventStyle||'outline';   // 'outline'(B·기본) | 'dot'(A) — 시간 약속에만 적용
    const dayMs=(d)=>new Date(d.getFullYear(),d.getMonth(),d.getDate()).getTime();
    const _todayMs=dayMs(this.TODAY);   // 지난 일정 fade(월=날짜 기준: 끝나는 날 < 오늘이면 fade)
    const ds=this.state.dragSel;
    const weeks=[];
    for(let w=0; w<6; w++){
      const wsDate=this.addDays(gStart,w*7); const ws=dayMs(wsDate); const weekEnd=ws+7*86400000;
      const colOther=[]; for(let c=0;c<7;c++) colOther[c]=this.addDays(wsDate,c).getMonth()!==m; // 이웃달 열(일정 카드 채도 낮춤 판정)
      const segs=[];
      for(const e of vis){ if(!e.realDate) continue; const s=dayMs(e.realDate), en=dayMs(e.endRealDate||e.realDate);
        if(en<ws || s>=weekEnd) continue;
        let cs=Math.round((Math.max(s,ws)-ws)/86400000), ce=Math.round((Math.min(en,weekEnd-86400000)-ws)/86400000);
        cs=Math.max(0,Math.min(6,cs)); ce=Math.max(0,Math.min(6,ce));
        // start: 정렬 tiebreaker. 같은 날 안에서 provider 순서가 아니라 시간순이 되도록 시작시각(ms) 합산(종일=+0 → 위).
        segs.push({ e, cs, ce, len:ce-cs, start: s + (e.allDay?0:(e.start||0)*3600000) }); }
      const natSort=(a,b)=>(b.len-a.len)||(a.start-b.start);
      const assignLanes=(sorted)=>{ const lanes=[]; const out=[]; for(const sg of sorted){ let lane=0;
        for(;;){ const occ=lanes[lane]||(lanes[lane]=new Set()); let free=true;
          for(let c=sg.cs;c<=sg.ce;c++){ if(occ.has(c)){ free=false; break; } }
          if(free){ for(let c=sg.cs;c<=sg.ce;c++) occ.add(c); break; } lane++; }
        out.push({ sg, lane }); } return out; };
      // 기본은 자연 정렬(시간순). 강조 대상이 이 상태에서 "더보기"에 가려질 때만 맨 위(레인0)로 끌어올림 → 이미 보이는 일정을 클릭·선택해도 순서 안 바뀜.
      let assigned=assignLanes(segs.slice().sort(natSort));
      // 이 주에 필요한 레인 수. auto면 "보통으로 다 들어가는 주=보통, 넘치는 주=조밀"로 주마다 밀도 자동 결정.
      const needed=assigned.reduce((mx,x)=>Math.max(mx,x.lane+1),0);
      const density = mode==='normal' ? 'normal' : mode==='compact' ? 'compact' : (needed<=fitN ? 'normal' : 'compact');
      const M=this._monthMetrics(density); const LANE=M.lane;
      const fit = density==='normal' ? fitN : fitC;
      // fit를 넘칠 때만 맨 아래 한 줄을 "+N개 더" 자리로 예약. 딱 맞으면 전부 표시(구글식).
      //   그 자리는 칩 높이(moreH=chipH−2)라 일정 칩보다 한 줄이 더 들어갈 수 있어 별도 역산:
      //   22(날짜줄) + cap*lane + moreH ≤ 칸높이−2  →  cap = floor((칸높이−24−moreH)/lane)
      const overflow=needed>fit;
      const _cellH=this.state.monthCellH||0;
      const capMore=_cellH ? Math.max(1, Math.floor((_cellH-M.hdrH-M.gapTop-2-M.moreH)/LANE)) : Math.max(1,fit-1);
      const cap=overflow?capMore:fit;
      if(_jaPri){ const f=assigned.find(x=>x.sg.e.id===_jaPri);
        if(f && f.lane>=cap) assigned=assignLanes(segs.slice().sort((a,b)=>{ const pa=(a.e.id===_jaPri)?1:0, pb=(b.e.id===_jaPri)?1:0; if(pa!==pb) return pb-pa; return natSort(a,b); })); }
      const moreByCol=[0,0,0,0,0,0,0]; const bars=[];
      // 1패스: 잘리는 일정 집계
      const hidden=[];
      for(const x of assigned){ if(x.lane>=cap){ hidden.push(x); for(let c=x.sg.cs;c<=x.sg.ce;c++) moreByCol[c]++; } }
      // "+1개 더" 방지: 남은 게 1개뿐인 칸은 칩 대신 그 일정을 칩 자리(레인 cap)에 그린다.
      //   칩과 일정 칩 높이가 같아(moreH===chipH) 넘치지 않고, 같은 한 줄에 정보 손실만 없앤다.
      //   여러 날 바는 걸치는 칸이 "전부" 1개일 때만 승격(한 칸만 승격하면 바가 잘림).
      //   승격 시 그 칸들을 0으로 만들어, 뒤 후보가 같은 레인에 겹쳐 승격되는 것도 자동 차단.
      const promoted=[];
      for(const x of hidden){
        let solo=true;
        for(let c=x.sg.cs;c<=x.sg.ce;c++){ if(moreByCol[c]!==1){ solo=false; break; } }
        if(solo){ promoted.push({ sg:x.sg, lane:cap, slot:true }); for(let c=x.sg.cs;c<=x.sg.ce;c++) moreByCol[c]=0; }
      }
      const drawList=assigned.filter(x=>x.lane<cap).concat(promoted);
      for(const { sg, lane, slot } of drawList){
        const ev=sg.e;
        // 종일/여러 날 = 꽉 찬 색 바(채움) · 단일일 시간 약속 = 시작시간 + A(점+텍스트)/B(외곽선)
        const isMulti=(sg.ce>sg.cs) || (dayMs(ev.endRealDate||ev.realDate)>dayMs(ev.realDate));
        const isFill = ev.allDay || isMulti;
        // 이웃달 칸에만 걸친 일정은 채도만 낮춰 현재 달과 구분(투명도 금지 — 대비 계산이 깨짐)
        let segOther=true; for(let c=sg.cs;c<=sg.ce;c++){ if(!colOther[c]){ segOther=false; break; } }
        const col=segOther?this._desatHex(this._eventDot(ev),0.55):this._eventDot(ev);
        // 2차 대비 패스: 소스색(개별→캘린더→계정) 기준으로 매번 산출 — AA 채움 보정·past·deep 필드 항상 보장
        const _srcHex=this._evSourceHex(ev);
        const cc2=this._calColors(segOther?this._desatHex(_srcHex,0.55):_srcHex);
        const past=(dayMs(ev.endRealDate||ev.realDate)<_todayMs); // 지난 일정: opacity 금지 → 채움 55% 희석+글자 재판정(저강조는 채움으로만)
        const _isTask=this._isTaskEvent(ev);              // 할 일은 past fade 를 타지 않는다(§3 — 지남 미완료는 도드라져야 한다)
        const _tc=_isTask?this._taskChipColors(ev):null;
        const kind = isFill ? 'fill' : mStyle;            // 'fill' | 'dot' | 'outline'
        const timeStr = (!isFill && ev.start!=null && !isNaN(ev.start)) ? this.fmt(ev.start) : '';
        bars.push({ leftPct:(sg.cs/7*100), widthPct:((sg.ce-sg.cs+1)/7*100), topPx:M.hdrH+M.gapTop+lane*LANE,
          chipH:(slot?M.moreH:M.chipH), dotH:(slot?M.moreH:M.dotH), titleFz:M.titleFz, timeFz:M.timeFz, // 승격 일정은 "+N" 칩 자리 높이로(칸을 넘지 않게)
          kindFill:kind==='fill', kindDot:kind==='dot', kindOutline:kind==='outline',
          isTask:_isTask, borderCss:(_isTask?_tc.borderCss:'none'), deco:(_isTask?_tc.deco:'none'), cursor:(this._mvDraggable(ev)?'grab':'pointer'),
          gtCls:(_isTask?'pb-hlbar-gt':''), onHover:(de)=>{ if(_isTask) this._evHoverEnter(de, ev.id); }, onHoverOut:()=>{ if(_isTask) this._evHoverLeave(); },
          onToggle:(de)=>{ if(de&&de.stopPropagation) de.stopPropagation(); this._toggleTaskEvent(ev); },
          checkRing:(_isTask?_tc.checkRing:''), checkFill:(_isTask?_tc.checkFill:''), checkStroke:(_isTask?_tc.checkStroke:''),
          title:sg.e.title, dotCol:(_isTask?_tc.checkRing:(past?cc2.pastAccent:col)), dotTitleCol:(past?'var(--muted,#7A8092)':'var(--text2,#3A3F4E)'), timeStr, hasTime:!!timeStr, // A안 지난: 제목도 muted 톤(시안 ③)
          fill:(_isTask?_tc.fill:(past?cc2.pastFill:cc2.fill)), fillText:(_isTask?_tc.text:(past?cc2.pastText:cc2.text)),
          outlineCss:'inset 0 0 0 1.5px '+(past?cc2.pastAccent:col), outText:cc2.deep, outTime:cc2.deepSoft, // B안: 테두리=원색·글자=deep 4.5 톤·시간=deepSoft(투명도 대체)
          ringCol:cc2.ring,
          pulseCls:this._hlCls(ev.id)+(M.chipH<=15?' pb-ring-sm':''), dimCls:this._mvDim(ev.id),
          onClick:()=>this._evOpen(ev.id), onMoveDown:(de)=>this._evMoveDown(de, ev.id), onCtx:(de)=>this._evCtx(de, ev.id) }); }
      const days=[];
      for(let c=0;c<7;c++){ const date=this.addDays(wsDate,c); const cellDate=this.clone(date);
        const other=date.getMonth()!==m; const isT=this.sameDay(date,this.TODAY);
        let inDrag=false; if(ds&&ds.mode==='month'){ const a=Math.min(ds.s.getTime(),ds.e.getTime()),b=Math.max(ds.s.getTime(),ds.e.getTime()); inDrag=date.getTime()>=a&&date.getTime()<=b; }
        let moveTgt=false; { const dmv=this.state.dragMove; if(dmv&&dmv.tYmd&&this._ymd(date)===dmv.tYmd) moveTgt=true; } // 드래그 이동(A) 목표 셀(제목 칩 표시)
        const hd=this._holidayCellDeco?this._holidayCellDeco(date,other):{deco:false,hol:'',lunar:'',tip:''}; // 공휴일·음력 셀 헤더 장식
        days.push({ dayNum:date.getDate(), isOtherMonth:other, todayFlag:isT, notToday:!isT, inDrag, moveTgt,
          hdrH:M.hdrH, badgeH:M.badgeH, // 밀도별 헤더 높이·오늘 배지 크기(조밀 18/16 · 보통 22/20)
          holName:hd.hol, hasHolName:!!hd.hol, lunarLabel:hd.lunar, hasLunar:!!hd.lunar, holTip:hd.tip,
          holColor:hd.holColor||'var(--holiday,#D9607A)', lunarColor:hd.lunarColor||'var(--lunar,#B0B6C4)', holMaxW:hd.holMaxW||76,
          // 오늘 = accent 틴트(칸 전체). 배지는 그대로 두고 면적으로 알린다(오늘>이웃달 우선).
          numColor:this.numColorOf(date,other), cellBg:isT?'var(--today-tint)':(other?'var(--surface-dim,#FAFAFC)':'var(--surface,#FFFFFF)'),
          moreCount:moreByCol[c], hasMore:moreByCol[c]>0, moreTop:M.hdrH+M.gapTop+cap*LANE, moreH:M.moreH, moreFz:M.moreFz,
          onDown:(e)=>{ if(e&&e.button!==0)return; this._monthDragDown(cellDate); },
          onEnter:()=>this._monthDragEnter(cellDate),
          onDbl:()=>{ if(this._isFormDirty()){ this.setState({leaveConfirm:true}); return; } this.setState({dragSel:null}); this._openCreateNow(cellDate); }, // 더블클릭 → 현재시각~+1h (편집 중이면 먼저 확인)
          onCtx:(e)=>{ if(e&&e.preventDefault)e.preventDefault(); this.setState({ctxMenu:{x:e.clientX,y:e.clientY,date:cellDate}}); },
          onMore:(e)=>{ if(e&&e.stopPropagation)e.stopPropagation(); this.setState({dayPeek:{date:cellDate,x:e.clientX,y:e.clientY}}); } }); }
      weeks.push({ days, bars });
    }
    return weeks;
  }
,  _buildCalendarFrameData(acc, view, focus, y, m){
    const baseShort=['일','월','화','수','목','금','토'];
    const order=this.startDay()===1 ? [1,2,3,4,5,6,0] : [0,1,2,3,4,5,6];
    const dowLabels=order.map(i=>({ label:baseShort[i], labelFull:baseShort[i]+'요일', color:this.dowColorOf(i) }));
    let columns, colDates;
    const _gridW=this.state.gridW||0;
    if(view==='day'){
      colDates=[this.clone(focus)];
      const colWpx=_gridW>0 ? (_gridW-64) : 0;
      columns=[this.buildCol(focus,true,colWpx)];
    } else {
      const ws=this.weekStart(focus);
      let days=[0,1,2,3,4,5,6];
      if(!this.state.showWeekend) days=days.filter(i=>{ const wd=this.addDays(ws,i).getDay(); return wd!==0 && wd!==6; });
      colDates=days.map(i=>this.addDays(ws,i));
      const colWpx=(_gridW>0 && days.length) ? (_gridW-64)/days.length : 0;
      columns=days.map(i=>this.buildCol(this.addDays(ws,i),false,colWpx));
    }
    const band=this._buildBandBars(colDates);
    const timeLabels=[];
    // 라벨은 눈금선 중앙에 오도록 -50% 올리는데, 첫 시(0시)는 그리드 맨 위라 종일 밴드 경계선과 겹쳐
    //   선도 글자도 뭉개졌다 → 첫 라벨만 이동 없이 선 아래에 둔다.
    for(let h=this.DAY_START;h<this.DAY_END;h++) timeLabels.push({ v:this._sbsHourLabel(h), sty: h===this.DAY_START ? '' : 'transform:translateY(-50%);' }); // 일일뷰와 동일 형식(시만, 분 없음)
    const mFirst=new Date(y,m,1);
    const gStart=this.weekStart(mFirst);
    return {
      dowLabels,
      columns,
      hasAllDay:band.bars.length>0,
      allDayBars:band.bars,
      allDayBandH:band.h,
      timeLabels,
      // 주/일 거터 현재시각 '분(MM)' 마커(일일뷰 sbs와 동일). 주간 거터는 헤더 스페이서가 없어 오프셋 0.
      wkShowNow:columns.some(c=>c&&c.showNow), wkNowMin:String(new Date().getMinutes()).padStart(2,'0'), wkNowLabelTop:(this._nowH()-this.DAY_START)*60,
      monthWeeks:this._buildMonthWeeks(gStart, m),
      miniGrid:this._buildMiniGridData({ acc, view, focus, gStart, m }),
    };
  }
,  buildCol(date, full, colWpx){
    const _dmv=this.state.dragMove; const _mvTgtCol=!!(_dmv && _dmv.taskKind && _dmv.tYmd===this._ymd(date));
    const dows=['일','월','화','수','목','금','토'];
    const isT=this.sameDay(date,this.TODAY);
    const all=this.evForDate(date);
    // 단일일 시간 일정만 그리드에. 다일(시간형) 일정은 상단 종일 밴드의 스팬 막대로.
    const colW = colWpx>0 ? colWpx : 132;
    const timed=all.filter(e=>!e.allDay && !(e.endRealDate && this._dayMs(e.endRealDate)>this._dayMs(e.realDate))).map(e=>{ const c=this.acctOf(e); const src=this._evSourceHex(e); const cc=this._calColors(src); const free=!!e.free; // free(한가함)=배경으로 깔되 solid(일반 카드와 동일 채움·AA)
      return { eid:e.id, title:e.title, time:this.fmt(e.start)+' - '+this.fmt(e.end), loc:e.location||'', _free:free, _srcHex:src,
        start:e.start, end:e.end, top:(e.start-this.DAY_START)*60, h:Math.max((e.end-e.start)*60,28), fill:cc.fill, accent:c.accent, text:cc.text, timeText:cc.timeText, locText:cc.locText, ringCol:cc.ring, solidBg:cc.fill, solidFg:cc.text, lineTone:cc.line, dot:this._eventDot(e), dimCls:this._mvDim(e.id),
        resizable:!!e.writable, onResizeDown:(de)=>this._evResizeDown(de, e.id),
        onClick:()=>this._evOpen(e.id), onMoveDown:(de)=>this._evMoveDown(de, e.id), onCtx:(de)=>this._evCtx(de, e.id) }; });
    // 개정 OVERLAP_UX_GUIDE: free 를 컬럼 배정에서 빼지 않는다. 빼면 남은 busy 가 클러스터에 혼자가 되어
    //   N=1 전체 폭이 되고, 전체 폭 배경과 겹친다(실측: Flight KE102 free:true × 10:00-15:00 busy).
    //   그대로 넣으면 알고리즘이 두 경우를 다 처리한다 — 겹치는 busy 없으면 N=1 전체 폭, 있으면 반 폭씩.
    this._layoutTimed(timed);
    const { more }=this._placeOverlap(timed, colW);
    const events=[]; const moreChips=[];
    // free 는 채움 강도로만 구분한다(배경 밴드·제목 레인 폐기).
    timed.forEach(t=>{ if(!t._free) return; const fc=this._freeCardColors(t._srcHex);
      t.fill=fc.fill; t.text=fc.text; t.timeText=fc.timeText; t.locText=fc.locText; t._freeBd=fc.border; });
    // busy: card색 1px 외곽선으로만 배경과 분리(그림자·좌측바 없음) + 폭 구간별 축약 + <90px hover 확장
    // 현재시각 선이 카드를 지나면 카드 안(배경 위·텍스트 아래, z:-1)에 그려 텍스트 가림 방지(일일뷰와 동일). isT=오늘 컬럼만.
    const _nowTop=(this._nowH()-this.DAY_START)*60;
    // 지난 일정 fade: 지난 날 컬럼=전체, 오늘 컬럼=now-bar 지난 부분만. 미래=없음.
    const _tY=this._ymd(this.TODAY), _dY=this._ymd(date); const _dayPast=_dY<_tY, _dayFuture=_dY>_tY;
    timed.forEach(t=>{ if(t._hidden) return; const px=t._px||{left:3,width:colW-6,w:colW-6}; const cd=this._cardContent(px.w, t.h);
      t.tip=t.title; t.leftCss=px.left+'px'; t.widthCss=px.width+'px'; t.z=3; t.bs=t._free ? ('0 0 0 1px var(--card,#fff), inset 0 0 0 1.5px '+t._freeBd) : '0 0 0 1px var(--card,#fff)'; t.cls=(px.w<90?'narrow':'')+(cd.tiny?' tiny':''); t.showTime=cd.showTime; t.showLoc=cd.showLoc&&!!t.loc; t.fz=cd.fz;
      const _cross=isT && _nowTop>=t.top && _nowTop<=t.top+t.h; t.hasNowLine=_cross; t.nowY=_cross?(_nowTop-t.top):0;
      let _fadeH=0; if(_dayPast) _fadeH=t.h; else if(!_dayFuture){ if(_nowTop>=t.top+t.h) _fadeH=t.h; else if(_nowTop>t.top) _fadeH=_nowTop-t.top; }
      t.hasFade=_fadeH>0; t.fadeH=_fadeH;
      // 축약으로 아예 안 그려진 정보가 있으면 hover 팝오버 대상(폭이 아니라 '잘렸는지'가 기준).
      //   시간 줄은 폭<90 이나 높이<34 에서, 장소 줄은 폭<140 에서 생략된다.
      t.hidden = (!t.showTime || (!t.showLoc && !!t.loc)) ? '1' : '';
      t.onHover=(de)=>this._evHoverEnter(de, t.eid); t.onHoverOut=()=>this._evHoverLeave();  // 규칙2·7
      events.push(t); });
    events.forEach(t=>{ t.pulseCls = this._hlCls(t.eid); });
    // "+N" 접기 카드 — 클릭 시 그 시간대 목록 팝오버
    more.forEach(mc=>{ moreChips.push({ leftCss:mc.left+'px', widthCss:mc.width+'px', top:mc.top, h:Math.max(mc.h,26), z:4, n:mc.count, onClick:(de)=>this._overlapPeek(de, mc.items) }); });
    const timedOut=events;
    const allday=all.filter(e=>e.allDay).map(e=>{ const c=this.acctOf(e); const cc=this._calColors(this._evSourceHex(e)); // 채움: 개별색 우선→캘린더→계정, 테마·AA
      return { eid:e.id, title:e.title, fill:cc.fill, accent:cc.accent, text:cc.text, dot:this._eventDot(e), dimCls:this._mvDim(e.id),
        onClick:()=>this._evOpen(e.id), onMoveDown:(de)=>this._evMoveDown(de, e.id), onCtx:(de)=>this._evCtx(de, e.id) }; });
    const colDate=this.clone(date);
    const onCtx=(e)=>{ if(e&&e.preventDefault) e.preventDefault();
      let hour=null;
      try{ const r=e.currentTarget.getBoundingClientRect(); hour=this.DAY_START + (e.clientY-r.top)/60; }catch(_){}
      this.setState({ ctxMenu:{ x:e.clientX, y:e.clientY, date:colDate, hour } }); };
    const onDown=(e)=>{ if(e&&e.button!==0) return; try{ const r=e.currentTarget.getBoundingClientRect(); this._timeDragDown(e, colDate, r); }catch(_){} };
    const onDbl=(e)=>{ if(this._isFormDirty()){ this.setState({leaveConfirm:true}); return; } // 편집 중이면 먼저 확인
      let hour=null; try{ const r=e.currentTarget.getBoundingClientRect(); hour=this.DAY_START+(e.clientY-r.top)/60; }catch(_){}
      this.setState({dragSel:null}); if(hour!=null && !isNaN(hour)) this.openCreateTime(colDate, hour, hour+1); }; // 더블클릭 → 클릭한 슬롯 시각~+1h
    const onEnter=()=>this._timeDragEnter(colDate);
    // 드래그 시간 미리보기 (가로 범위 내 모든 날짜 컬럼에 시간 밴드 표시)
    const ds=this.state.dragSel; let dragShow=false, dragTop=0, dragH=0;
    if(ds && ds.mode==='time'){ const d1=ds.endDate||ds.date; const a0=Math.min(ds.date.getTime(),d1.getTime()), b0=Math.max(ds.date.getTime(),d1.getTime());
      if(date.getTime()>=a0 && date.getTime()<=b0){ const a=Math.min(ds.h1,ds.h2), b=Math.max(ds.h1,ds.h2);
        dragShow=true; dragTop=(a-this.DAY_START)*60; dragH=Math.max((b-a)*60,2); } }
    // 드래그 이동(A) 프리뷰 밴드 — 목표 날짜의 시간 슬롯. 일정 내용(이름+시간)을 이 밴드 안에 표시(dragShow와 별개).
    let moveBand=null;
    const dmv=this.state.dragMove;
    if(dmv && dmv.tYmd && !dmv.tAllDay && dmv.tStartH!=null && this._ymd(date)===dmv.tYmd){
      moveBand={ top:(dmv.tStartH-this.DAY_START)*60, h:Math.max((dmv.tDurH||1)*60,30) }; }
    const whd=this._holidayCellDeco?this._holidayCellDeco(date,false):{deco:false,hol:'',lunar:'',tip:''}; // 주뷰 헤더: 숫자 아래 세로 스택(공휴일명→음력)
    return { dowKo: full ? dows[date.getDay()]+'요일' : dows[date.getDay()], dayNum:date.getDate(),
      holName:whd.hol, hasHolName:!!whd.hol, lunarLabel:whd.lunar, hasLunar:!!whd.lunar, holTip:whd.tip,
      isToday:isT, notToday:!isT, dowColor:this.dowColorOf(date.getDay()), numColor:this.numColorOf(date,false),
      // 할 일 드래그 중에는 «목적지 열 전체»를 옅게 켠다 — 헤더·종일밴드·시간그리드가 이 값을 공유하므로
      //   한 곳만 바꾸면 열이 통째로 켜진다. 「10시에 놨는데 왜 종일이지」를 놓기 «전»에 답하는 장치다.
      bandBg:(_mvTgtCol?'var(--accent-soft,rgba(90,185,139,.06))':(isT?'var(--today-tint)':'var(--surface,#FFFFFF)')), // 오늘 열 전체 틴트(헤더·종일밴드·시간그리드 동일 규칙)
      showNow:isT, nowTop:(this._nowH()-this.DAY_START)*60, events:timedOut, moreChips, allDay:allday, onCtx, onDown, onEnter, onDbl,
      dragShow, dragTop, dragH, moveBand };
  }
,  _overlapPeek(de, items){ let x=0,y=0; try{ x=de.clientX; y=de.clientY; }catch(_){}
    const peekItems=(items||[]).map(t=>({ title:t.title, time:t.time, fill:t.solidBg||t.fill, text:t.solidFg||t.text, timeText:t.timeText||t.solidFg||t.text, dot:t.dot, onClick:t.onClick }));
    this.setState({ tsPeek:{ x, y, items:peekItems } }); }
,  _renderCtxDateLabel(core){
    return core.contextMenuDateLabel(
      this.state.ctxMenu&&this.state.ctxMenu.date,
      this.state.ctxMenu&&this.state.ctxMenu.hour,
      this.state.ctxMenu&&this.state.ctxMenu.hour!=null&&!isNaN(this.state.ctxMenu.hour)
        ? this.fmt(Math.round(this.state.ctxMenu.hour*2)/2)
        : ''
    );
  }

    });
  }
  global.PlanBCalendarRegisterRenderLayoutHelpers = registerPlanBCalendarRenderLayoutHelpers;
})(typeof window!=="undefined" ? window : globalThis);
