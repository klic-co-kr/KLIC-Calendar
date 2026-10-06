// Purpose: Register event-detail sidebar helpers — top-tile mode, web-meeting brand, and same-day vertical paging — onto the renderer Component.
// 상세 사이드바 전용 로직만 담당(마크업은 app.dc.html 템플릿). 지도/RSVP/뷰모델(sel)은 기존 헬퍼 재사용.
(function(global){
  // 웹미팅 제공자 → 브랜드 색. 타일 배경 톤(t1/t2)은 브랜드색을 카드색과 섞어(color-mix)
  // 라이트/다크 어느 테마에서도 은은하게 어울리도록 계산한다(하드코딩 파스텔 제거).
  function meetBrand(provider){
    const p = String(provider || '').toLowerCase();
    let color = '#7A8092';   // 규칙10: 기본값은 중립 회색 — teams 와 같은 색이면 미지의 제공자와 구분되지 않는다
    if(p.includes('웍스')||p.includes('works')) color = '#03C75A';
    else if(p.includes('zoom'))    color = '#2D8CFF';
    else if(p.includes('meet'))    color = '#00897B';
    else if(p.includes('webex'))   color = '#00BCEB';
    else if(p.includes('whereby')) color = '#5865F2';
    else if(p.includes('teams'))   color = '#5B6CF0';
    return {
      color,
      t1: `color-mix(in srgb, ${color} 14%, var(--card, #fff))`,
      t2: `color-mix(in srgb, ${color} 8%, var(--card, #fff))`,
    };
  }

  function registerPlanBCalendarEventDetailHelpers(Component){
    if(!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      // 경로 도로 구간을 화면 픽셀로 투영 → [{pts, color}] (교통 혼잡도 색). 지도 경로 색칠용.
      // traffic_state: 1정체(빨강) 2지체(주황) 3서행(노랑) 4원활(초록) 0정보없음/6통제(회색). (실응답으로 검증됨)
      _projectRouteSegs(m){
        const roads = m && m.roadsGeo;
        if(!Array.isArray(roads) || !roads.length) return [];
        const C=window.PlanBCalendarCore, W=this._MAP_W, H=this._MAP_H;
        const COLORS={ 1:'#E5484D', 2:'#F5A524', 3:'#EAB308', 4:'#22A06B', 6:'#6B7280' }, DEF='#9AA0B0';
        const proj=(p)=>{ const q=C.projectLatLng(m.ctrLat,m.ctrLng,W,H,m.z,p.lat,p.lng); return Math.round(q.x)+','+Math.round(q.y); };
        const out=[];
        for(let i=0;i<roads.length;i++){
          const rd=roads[i]; const coords=(rd.pts||[]).slice();
          const next=roads[i+1]; if(next && next.pts && next.pts.length) coords.push(next.pts[0]); // 구간 경계 이음새 보정
          if(coords.length<2) continue;
          out.push({ pts: coords.map(proj).join(' '), color: COLORS[rd.state]||DEF });
        }
        return out;
      },
      // 규칙1: videoLink()·meetProvider() 를 두 곳에서 따로 호출하던 것을 파생값 하나로.
      //   같은 이벤트 객체면 재계산하지 않는다(렌더 1회분 캐시).
      _meetInfo(e){
        if(!e) return { url:null, isMeeting:false, provider:'' };
        if(this._meetInfoFor !== e){
          const core=global.PlanBCalendarCore;
          const url=core.videoLink(e);
          this._meetInfoFor=e;
          this._meetInfoVal={ url, isMeeting:!!url, provider: url ? (core.meetProvider(url)||'웹미팅') : '' };
        }
        return this._meetInfoVal;
      },
      // 같은 날 형제 일정(정렬: 종일 먼저 → 시작시각)과 현재 위치. 상세가 열려있지 않으면 null.
      _detailSiblings(){
        const e = (this.state.modal === 'detail' && this.state.selId != null) ? this.findEv(this.state.selId) : null;
        if(!e || !e.realDate) return null;
        const list = this._eventsOnDay(e.realDate).slice()
          .sort((a,b)=> ((a.allDay?0:1)-(b.allDay?0:1)) || ((a.start||0)-(b.start||0)) || ((a.end||0)-(b.end||0)));
        const idx = list.findIndex(x=>x.id===this.state.selId);
        return { day:e.realDate, list, idx };
      },
      // peek 카드의 시간·장소 요약: "오전 9:30 · 회의실 A".
      _pagePeekTime(e){
        const t = e.allDay ? '종일' : this.fmt(e.start);
        const loc = (e.loc && e.loc.trim()) ? (' · ' + e.loc.trim()) : '';
        return t + loc;
      },
      // 같은 패널 안에서 selId만 교체(패널 열림 유지). dir는 슬라이드 방향 힌트(componentDidUpdate에서 애니 재생).
      _pageTo(id, dir){ this._pageDir = dir; this.setState({ selId:id }); },
      // 본문 스크롤 경계에서만 세로 넘기기 → 일반 스크롤은 그대로 유지. (map-box처럼 passive:false로 부착)
      _detailWheel(e){
        const sib = this._detailSiblings();
        if(!sib || sib.list.length < 2 || sib.idx < 0) return;
        // 규칙5: currentTarget(=본문)만 보면 메모·내부 목록에 읽을 게 남아도 넘어간다.
        //   실제로 휠을 소비하는 요소(= e.target 의 스크롤 가능 조상)를 먼저 찾아 그쪽 경계로 판정한다.
        const el = this._scrollableFrom(e.target, e.currentTarget) || e.currentTarget;
        const atTop = el.scrollTop <= 0;
        const atBot = Math.ceil(el.scrollTop + el.clientHeight) >= el.scrollHeight - 1;
        const canNext = e.deltaY > 0 && atBot && sib.idx < sib.list.length - 1;
        const canPrev = e.deltaY < 0 && atTop && sib.idx > 0;
        if(!canNext && !canPrev) return;
        e.preventDefault();
        if(this._pageWheelLock) return;
        this._pageWheelLock = true; setTimeout(()=>{ this._pageWheelLock = false; }, 340);
        if(canNext) this._pageTo(sib.list[sib.idx+1].id, 'down');
        else this._pageTo(sib.list[sib.idx-1].id, 'up');
      },
      // e.target 에서 위로 올라가며 '실제로 스크롤될 수 있는' 첫 요소를 찾는다(stop 까지).
      _scrollableFrom(node, stop){
        let n = node;
        while(n && n.nodeType===1){
          try{
            const st=global.getComputedStyle(n); const oy=st.overflowY;
            if((oy==='auto'||oy==='scroll') && n.scrollHeight > n.clientHeight + 1) return n;
          }catch(_){}
          if(n===stop) break;
          n = n.parentElement;
        }
        return null;
      },
      // 장소 문자열이 '방/실 이름'류인지 판별(회의실A·대회의실·세미나실·Room 201 등).
      // 외부(구글·아웃룩) 동기화 일정은 좌표가 없어 카카오 지오코딩 폴백을 타는데, 회의실 같은
      // 상호를 포함한 엉뚱한 장소로 매칭돼 잘못된 지도가 뜨는 걸 막기 위해 지오코딩 대상에서 제외한다.
      // 보수적으로 '확실한 방 이름'만 잡아 실제 장소(라운지·홀 등 상호)를 오차단하지 않는다.
      // 해외 주소(영문)는 여기서 걸리지 않으므로 향후 영어 지원 시 그대로 지오코더로 흘려보낸다.
      _isRoomLike(loc){
        const s = String(loc || '').trim();
        if(!s) return false;
        return /(대|중|소|제?\s*\d+)?\s*회의실|회의장|세미나실|강의실|교육실|상담실|접견실|응접실|미팅\s*룸/.test(s)
            || /\b(meeting|conference|conf\.?)\s*room\b/i.test(s)
            || /\broom\s*\d/i.test(s);
      },
      // 상세 상단 타일 모드 결정: 웹미팅 > 지도(좌표 있는 물리주소) > 없음.
      // 브랜드 그라데이션·색·라벨, 사이드바 지도 치수를 템플릿에 노출.
      _renderEventDetailPanelView(){
        const core = global.PlanBCalendarCore;
        const e = (this.state.modal === 'detail' && this.state.selId != null) ? this.findEv(this.state.selId) : null;
        const mi = this._meetInfo(e);
        const vlink = mi.url;
        const isMeeting = mi.isMeeting;
        const hasMapTile = !!this.state.detailMap; // 좌표 있어 지도 타일이 뜬 경우(loading/ready)
        const mode = isMeeting ? 'meeting' : (hasMapTile ? 'map' : 'none');
        const provider = mi.provider;
        const brand = meetBrand(provider);
        // 상세는 좌측 사이드바 자리에 내용 교체로 렌더(덮개 아님) → 대기 위젯(미니달력·캘린더·할일) 언마운트.
        // 같은 날 여러 일정 → 세로 넘기기(위=이전 peek / 아래=다음 peek + 페이지 점).
        const sib = this._detailSiblings();
        const paging = !!(sib && sib.list.length >= 2 && sib.idx >= 0);
        let page = { detailPagingActive:false };
        if(paging){
          const { list, idx } = sib;
          const prev = idx > 0 ? list[idx-1] : null;
          const next = idx < list.length-1 ? list[idx+1] : null;
          page = {
            detailPagingActive: true,
            detailPageLabel: `${idx+1}/${list.length}`,
            detailHasPrev: !!prev,
            detailHasNext: !!next,
            detailPrevTitle: prev ? prev.title : '',
            detailPrevTime: prev ? this._pagePeekTime(prev) : '',
            detailNextTitle: next ? next.title : '',
            detailNextTime: next ? this._pagePeekTime(next) : '',
            detailGoPrev: prev ? (()=>this._pageTo(prev.id, 'up')) : (()=>{}),
            detailGoNext: next ? (()=>this._pageTo(next.id, 'down')) : (()=>{}),
            detailPageDots: list.map((ev,i)=>({ dotCls: i===idx ? 'pb-pd pb-pd-on' : 'pb-pd', go:()=>this._pageTo(ev.id, i<idx?'up':'down') })),
            // 규칙13: 아래가 넉넉하면 하단 peek(1개짜리 축소판) 대신 그날 목록을 펼친다.
            detailDayList: list.map((ev,i)=>({ ev, i })).filter(x=>x.i!==idx).map(({ev,i})=>({
              dot: this._eventDot ? this._eventDot(ev) : (this.acctOf(ev)||{}).accent,
              time: ev.allDay ? '종일' : this.fmt(ev.start),
              title: ev.title,
              go: ()=>this._pageTo(ev.id, i<idx?'up':'down'),
            })),
            detailDayCount: String(list.length-1),
          };
        }
        return {
          sidebarWaiting: this.state.modal !== 'detail' && this.state.modal !== 'create', // 상세·새일정·편집 열림 시 대기 위젯 언마운트
          // 사이드바에 마우스가 올라오면 이동키(↑↓) 활성. 달력에서 클릭해 연 직후엔 비활성 → 포커스가 달력에 머묾.
          onSidebarEnter: ()=>{ this._sidebarHot = true; },
          onSidebarLeave: ()=>{ this._sidebarHot = false; },
          ...page,
          detailTileMode: mode,
          detailIsMeetingTile: mode === 'meeting',
          detailIsMapTile: mode === 'map',
          detailHasTile: mode !== 'none',
          detailMeetLabel: provider,
          detailMeetColor: brand.color,
          detailMeetGrad: `linear-gradient(135deg, ${brand.t1}, ${brand.t2})`,
          // 규칙13·14: 여백이 넉넉할 때만 그날 목록을 펼치고, 그때는 하단 peek 을 감춘다(같은 정보의 축소판이므로).
          detailRoomy: !!(this.state.detailRoomy && paging),
          detailShowBottomPeek: !!(paging && page.detailHasNext && !this.state.detailRoomy),
          detailMapW: this._MAP_W,
          detailMapH: this._MAP_H,
        };
      },
    });
  }

  global.PlanBCalendarRegisterEventDetailHelpers = registerPlanBCalendarEventDetailHelpers;
})(window);
