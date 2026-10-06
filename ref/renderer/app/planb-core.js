// Purpose: Provide first-pass extracted constants and pure helper functions for the PlanB Calendar DC renderer without changing runtime behavior.
(function(global){
  const PlanBCalendarCore = {
    ACC: {
      work:    { name:'업무 (M365)', short:'업무', emoji:'🏢', accent:'#5B9BE5', fill:'#E8F1FC', text:'#2D6BB0', grp:'my' },
      personal:{ name:'개인 (Google)', short:'개인', emoji:'🏠', accent:'#5AB98B', fill:'#E9F6EF', text:'#2F7D57', grp:'my' },
      ics:     { name:'구독', short:'구독', emoji:'🔗', accent:'#E0686B', fill:'#FCECEC', text:'#B0484B', grp:'sub' },
      caldav:  { name:'Apple', short:'Apple', emoji:'☁️', accent:'#3A82F7', fill:'#E8F0FE', text:'#2E6BD6', grp:'sub' },
      naver:   { name:'Naver', short:'Naver', emoji:'🟢', accent:'#03C75A', fill:'#E7F8EF', text:'#029A47', grp:'sub' },
      works:   { name:'Naver Works', short:'Works', emoji:'🟢', accent:'#03C75A', fill:'#E7F8EF', text:'#029A47', grp:'sub' }, // 네이버웍스(기업용) — 네이버 계열이라 로고·색 공유, 이름만 구분
    },
    TOUR_STEPS: [
      { key:'sidebar',  title:'사이드바',      desc:'계정·미니 달력·할 일을 한곳에서 관리해요. 캘린더를 켜고 끄거나 색을 바꿀 수 있어요.' },
      { key:'newevent', title:'새 일정 추가',  desc:'이 버튼으로, 또는 해당일/시간을 드래그 하거나 단축키 N 키로 일정을 만들 수 있어요.' },
      { key:'views',    title:'월·주·일 보기', desc:'보기 모드를 바꿔요. M·W·D 단축키로 보기 형식을 바꿀 수 있어요.' },
      { key:'calendar', title:'달력 이동',     desc:'마우스의 가로/세로 휠과 키보드 방향키로 이전/다음·보기를 이동해요.', arrows:true },
      { key:'search',   title:'일정 검색',     desc:'상단 검색창(또는 Ctrl+F)으로 일정을 빠르게 찾아요.' },
      { key:'notif',    title:'알림',          desc:'알림 종을 누르면 알림 센터에서 지난 알림과 초대를 확인할 수 있어요.' },
      { key:'avatar',   title:'설정 · 계정',   desc:'오른쪽 톱니(설정) 아이콘을 누르면 계정·색·알림·시작 옵션과 정보·단축키까지 모두 설정할 수 있어요.' },
    ],
    EXT_PALETTE: ['#5B9BE5','#6C7BE0','#8A78E0','#B084CC','#E87FA0','#C76B98','#E0686B','#E2925A','#E0AE5A','#7FB069','#5AB98B','#3DA39A','#4FB0C0','#8A93A6'],
    EVENT_COLORS: [
      {hex:'#5B9BE5', name:'바다'}, {hex:'#5AB98B', name:'숲'}, {hex:'#8A78E0', name:'라벤더'}, {hex:'#E87FA0', name:'장미'},
      {hex:'#E0AE5A', name:'호박'}, {hex:'#E0686B', name:'토마토'}, {hex:'#4FB0C0', name:'공작'}, {hex:'#8A909E', name:'그래파이트'},
      {hex:'#EA9A45', name:'귤'}, {hex:'#A6C255', name:'청포도'}, {hex:'#B96BAA', name:'자두'}, {hex:'#5468C0', name:'남색'},
    ],
    REMINDER_PRESETS: [['default','기본 알림'],['none','알림 없음'],['0','정시'],['5','5분 전'],['10','10분 전'],['15','15분 전'],['30','30분 전'],['60','1시간 전'],['1440','1일 전'],['2880','2일 전'],['10080','1주일 전'],['43200','1개월 전']],
    NOTIFICATION_TYPES: {
      reminder:{emoji:'⏰',fill:'#E8F1FC',stroke:'#2D6BB0'},
      invite:{emoji:'📩',fill:'#EFEBFB',stroke:'#6A4FD0'},
      change:{emoji:'✏️',fill:'#FAF2E1',stroke:'#9A6B1F'},
      cancel:{emoji:'🚫',fill:'#FCEBF0',stroke:'#C2456A'},
      update:{emoji:'🎉',fill:'#E7F6EC',stroke:'#2E8B57'}
    },
    NOTIF_FILTER_TABS: [['all','전체'],['invite','초대'],['reminder','리마인더']],
    SNOOZE_CHOICES: [['5','5분'],['10','10분'],['30','30분'],['60','1시간'],['start','시작 때']],
    PROVIDER_UI: {
      name:{ ms:'Microsoft', google:'Google' },
      mono:{ ms:'M', google:'G' }
    },
    ALERT_OPTION_DEFS: [['알림없음',null],['정시',0],['5분 전',5],['10분 전',10],['30분 전',30],['1시간 전',60]],
    ACCENT_SWATCH_COLORS: ['#5B6CF0','#2A6FDB','#1F8A5B','#E0668B','#E08A3C','#EC1D00','#7A5CF0'],
    VIEW_TOGGLE_DEFS: [
      ['showWeekend','주말 표시'],
      ['showDeclined','거절한 일정 표시'],
      ['showWeekNum','주 번호 표시'],
    ],
    ALERT_TOGGLE_DEFS: [
      ['alertsEnabled','데스크탑 알림','일정 시작 전 데스크탑 알림 표시'],
      ['alertSound','알림 소리','알림 시 소리 재생'],
      ['allDayAlert','종일 일정 알림','종일 일정은 전날 오후 6시에 알림'],
    ],
    DEFAULT_WIDGET_ORDER: ['mini','cal','todo'],
    SHORTCUTS: [['새 일정','N'],['오늘로 이동','T'],['이전/다음','← →'],['월 보기','M'],['주 보기','W'],['일 보기','D'],['검색','Ctrl + F'],['직전 일정 이동 되돌리기','Ctrl + Z']],
    WIDGET_LABELS: {mini:'작은 달력', cal:'캘린더 목록', todo:'할 일'},
    pad(n){ return String(n).padStart(2,'0'); },
    ymd(d){ return `${d.getFullYear()}-${PlanBCalendarCore.pad(d.getMonth()+1)}-${PlanBCalendarCore.pad(d.getDate())}`; },
    hhmm(h){ const hh=Math.floor(h), mm=Math.round((h-hh)*60); return `${PlanBCalendarCore.pad(hh)}:${PlanBCalendarCore.pad(mm)}`; },
    hourToHHMM(h){ h=Math.round(h*2)/2; if(h<0)h=0; if(h>23.5)h=23.5; const hh=Math.floor(h), mm=(h-hh)>=0.5?30:0; return PlanBCalendarCore.pad(hh)+':'+PlanBCalendarCore.pad(mm); },
    hhmmToMin(s){ const m=/^(\d{1,2}):(\d{2})$/.exec(String(s||'').trim()); if(!m) return 0; return Math.max(0,Math.min(24*60-1, (+m[1])*60 + (+m[2]))); },
    minToHHMM(m){ m=Math.max(0,Math.min(24*60-1,Math.round(m))); return PlanBCalendarCore.pad(Math.floor(m/60))+':'+PlanBCalendarCore.pad(m%60); },
    clone(d){ return new Date(d.getTime()); },
    addDays(d,n){ const x=PlanBCalendarCore.clone(d); x.setDate(x.getDate()+n); return x; },
    sameDay(a,b){ return a.getFullYear()===b.getFullYear()&&a.getMonth()===b.getMonth()&&a.getDate()===b.getDate(); },
    // 위경도 → 월드 픽셀(줌 z, 타일256). 슬리피맵 표준.
    _worldPx(lat, lng, z){ const n=Math.pow(2,z); const r=lat*Math.PI/180; return { x:(lng+180)/360*n*256, y:(1-Math.log(Math.tan(r)+1/Math.cos(r))/Math.PI)/2*n*256 }; },
    // 월드 픽셀 → 위경도(역변환).
    _pxLngLat(x, y, z){ const n=Math.pow(2,z); const lng=x/(n*256)*360-180; const r=Math.atan(Math.sinh(Math.PI*(1-2*y/(n*256)))); return { lat:r*180/Math.PI, lng }; },
    // 지도 콘텐츠를 (dx,dy)픽셀 드래그했을 때의 새 중심 좌표(중심은 반대로 이동).
    panLngLat(lat, lng, dx, dy, z){ const p=PlanBCalendarCore._worldPx(lat,lng,z); return PlanBCalendarCore._pxLngLat(p.x-dx, p.y-dy, z); },
    // 중심(centerLat/Lng) 기준 W×H 뷰포트 타일 목록 + 마커(markerLat/Lng, 기본=중심)의 화면상 핀 위치 계산(순수).
    buildMapTiles(centerLat, centerLng, W, H, z, markerLat, markerLng, tileBase){
      W = W||440; H = H||164; z = z||15;
      if(centerLat==null||centerLng==null||isNaN(centerLat)||isNaN(centerLng)) return { tiles:[], pinLeft:Math.round(W/2)+'px', pinTop:Math.round(H/2)+'px' };
      const base = tileBase || 'https://tile.openstreetmap.org';
      const n = Math.pow(2, z);
      const c = PlanBCalendarCore._worldPx(centerLat, centerLng, z);
      const originX = c.x - W/2, originY = c.y - H/2;
      const tx0 = Math.floor(originX/256), tx1 = Math.floor((originX+W)/256);
      const ty0 = Math.floor(originY/256), ty1 = Math.floor((originY+H)/256);
      const tiles = [];
      for(let ty=ty0; ty<=ty1; ty++){
        if(ty<0 || ty>n-1) continue;
        for(let tx=tx0; tx<=tx1; tx++){
          const wx = ((tx % n) + n) % n;
          tiles.push({ z, x:wx, y:ty, src:`${base}/${z}/${wx}/${ty}.png`, left:Math.round(tx*256-originX)+'px', top:Math.round(ty*256-originY)+'px' });
        }
      }
      const mLat=(markerLat==null||isNaN(markerLat))?centerLat:markerLat;
      const mLng=(markerLng==null||isNaN(markerLng))?centerLng:markerLng;
      const mp = PlanBCalendarCore._worldPx(mLat, mLng, z);
      return { tiles, pinLeft:Math.round(mp.x-originX)+'px', pinTop:Math.round(mp.y-originY)+'px' };
    },
    // 위경도 한 점을 현재 뷰(center/zoom/W·H) 기준 화면 픽셀로 투영. 경로 선·출발점 오버레이용.
    projectLatLng(centerLat, centerLng, W, H, z, lat, lng){
      const c = PlanBCalendarCore._worldPx(centerLat, centerLng, z);
      const p = PlanBCalendarCore._worldPx(lat, lng, z);
      return { x: p.x - (c.x - W/2), y: p.y - (c.y - H/2) };
    },
    // 점 목록(=[{lat,lng}])이 W×H 뷰에 pad 여백 안에서 다 들어오는 중심좌표+정수 줌 계산. 경로 전체 보기용.
    fitBounds(pts, W, H, pad, padTop){
      W = W||440; H = H||166; pad = pad==null?24:pad; padTop = padTop==null?pad:padTop;
      const arr = (pts||[]).filter(p=>p && !isNaN(p.lat) && !isNaN(p.lng));
      if(!arr.length) return null;
      let minLat=90, maxLat=-90, minLng=180, maxLng=-180;
      for(const p of arr){ if(p.lat<minLat)minLat=p.lat; if(p.lat>maxLat)maxLat=p.lat; if(p.lng<minLng)minLng=p.lng; if(p.lng>maxLng)maxLng=p.lng; }
      let centerLat=(minLat+maxLat)/2; const centerLng=(minLng+maxLng)/2;
      const availW=Math.max(1, W-2*pad), availH=Math.max(1, H-pad-padTop);
      let best=1;
      for(let z=19; z>=1; z--){
        const a=PlanBCalendarCore._worldPx(minLat, minLng, z);
        const b=PlanBCalendarCore._worldPx(maxLat, maxLng, z);
        if(Math.abs(b.x-a.x)<=availW && Math.abs(b.y-a.y)<=availH){ best=z; break; }
      }
      // 상단 여백이 더 크면(예: 요약 알약 자리) 중심을 북쪽으로 밀어 경로를 아래로 내림.
      if(padTop!==pad){
        const dyPx=(padTop-pad)/2;
        const mpp=156543.03392*Math.cos(centerLat*Math.PI/180)/Math.pow(2,best); // m/px
        centerLat += (dyPx*mpp)/111320;
      }
      return { centerLat, centerLng, z:best };
    },
    // 축척 눈금: 위도·줌 기준 1/2/5 단위의 "보기 좋은" 거리와 그에 해당하는 픽셀 폭. (예: 100m)
    mapScale(lat, z, maxPx){
      maxPx = maxPx || 88;
      const mpp = 156543.03392 * Math.cos((lat||0)*Math.PI/180) / Math.pow(2, z||15); // m/px
      const maxM = mpp * maxPx;
      if(!(maxM>0)) return { px:0, label:'' };
      const pow = Math.pow(10, Math.floor(Math.log10(maxM)));
      const r = maxM / pow;
      const nice = (r>=5?5:(r>=2?2:1)) * pow;
      const px = Math.round(nice / mpp);
      const label = nice>=1000 ? (nice/1000)+'km' : Math.round(nice)+'m';
      return { px, label };
    },
    reminderLabel(r){ if(r==null||r==='default') return '기본 알림'; if(r==='none') return '알림 없음'; const n=parseInt(r,10); if(isNaN(n)) return String(r); if(n===0) return '정시'; if(n%43200===0) return (n/43200)+'개월 전'; if(n%10080===0) return (n/10080)+'주일 전'; if(n%1440===0) return (n/1440)+'일 전'; if(n%60===0) return (n/60)+'시간 전'; return n+'분 전'; }, // 개월=30일 근사
    // 시작까지 남은 시간(분) → 토스트/OS알림 문구. 분/시간/일/주일/개월 단위(reminderLabel과 통일). 경계는 60초 틱 지터 대비 -2분 여유.
    untilStartLabel(mins){ if(mins==null) return ''; if(mins<=0) return '지금 시작'; if(mins<58) return mins+'분 후 시작'; if(mins<1438) return Math.round(mins/60)+'시간 후 시작'; if(mins<10078) return Math.round(mins/1440)+'일 후 시작'; if(mins<43198) return Math.round(mins/10080)+'주일 후 시작'; return Math.round(mins/43200)+'개월 후 시작'; },
    videoLink(e){ if(e&&e.onlineUrl) return e.onlineUrl; const s=((e&&e.loc||'')+' '+(e&&e.htmlLink||'')+' '+(e&&e.notes||'')); const m=s.match(/https?:\/\/[^\s]*(meet\.google|zoom\.us|teams\.microsoft|whereby\.com|webex\.com|works\.do\/[^\s]*call)[^\s]*/i); return m?m[0]:null; }, // 소문자화 제거(대소문자 구분 링크 보존), /i로 매칭. works.do/…call=네이버웍스 미팅(맨몸 works.do=소개페이지라 제외)
    meetProvider(url){ const u=(url||'').toLowerCase(); if(!u) return null; if(u.includes('teams.microsoft')) return 'Microsoft Teams'; if(u.includes('zoom.us')) return 'Zoom'; if(u.includes('meet.google')) return 'Google Meet'; if(u.includes('webex')) return 'Webex'; if(u.includes('whereby')) return 'Whereby'; if(u.includes('works.do')) return '네이버웍스 미팅'; if(/^https?:\/\//.test(u)||u.startsWith('webcal')) return '링크'; return null; },
    // 규칙2: location 값이 '장소'가 아니라 '회의'인지. meetProvider 는 URL 만 보므로
    //   "Microsoft Teams 모임"(Graph location.displayName 원문)처럼 URL 없는 문구는 못 잡는다 → 이름 목록을 더한다.
    isMeetingLocation(loc, meetUrl){
      const s=String(loc||'').trim(); if(!s) return false;
      if(meetUrl && s.indexOf(meetUrl)>=0) return true;
      if(/^https?:\/\//i.test(s)) return true;
      if(PlanBCalendarCore.meetProvider(s)) return true;
      return /teams\s*(모임|meeting)|microsoft\s*teams|zoom\s*(회의|meeting)|google\s*meet|webex|whereby|네이버웍스\s*미팅|온라인\s*회의|화상\s*회의/i.test(s);
    },
    // 규칙3: provider 가 본문에 끼워 넣은 블록(회의 안내 + 이메일 원문 헤더 + 구분선)을 잘라낸다.
    //   ⚠ 구분자 형태가 확정적이지 않으므로 못 찾으면 전문을 body 로 돌려 정보를 잃지 않는다.
    splitMeetingNote(notes){
      const t=String(notes||''); if(!t.trim()) return { body:'', meet:'' };
      const lines=t.split(/\r?\n/);
      const MARK=[/^_{20,}\s*$/, /^-::~[:~\-]*$/, /Microsoft\s*Teams\s*(모임|meeting)/i,
                  /^\s*(참가|Join)\s*:/i, /^\s*(From|Sent|To|Subject|보낸\s*사람|받는\s*사람|제목)\s*:/i];
      let idx=-1;
      for(let i=0;i<lines.length;i++){ if(MARK.some(r=>r.test(lines[i]))){ idx=i; break; } }
      if(idx<0) return { body:t, meet:'' };                 // 매칭 실패 → 전문 그대로
      const body=lines.slice(0,idx).join('\n').replace(/\s+$/,'');
      const meet=lines.slice(idx).join('\n').trim();
      return { body, meet };                                // body 가 비면 회의 블록만 있는 메모 → 접힌 상태로만 노출
    },
    detectMeet(text){ const t=(text||'').trim(); if(!t) return null; const m=t.toLowerCase().match(/(teams\.microsoft|zoom\.us|meet\.google|webex\.com|whereby\.com|works\.do\/[^\s]*call)/); if(m) return PlanBCalendarCore.meetProvider(t); if(/^https?:\/\//.test(t)) return '링크'; return null; },
    colorName(hex){ const c=PlanBCalendarCore.EVENT_COLORS.find(x=>x.hex===hex); return c?c.name:null; },
    allDayEndRD(rd, endStr){ if(endStr){ const [y,m,d]=String(endStr).split('-').map(Number); if(y){ const x=new Date(y,m-1,d); x.setDate(x.getDate()-1); if(x.getTime()>rd.getTime()) return x; } } return rd; },
    timedEndRD(rd, endIso){ const e=new Date(endIso); if(isNaN(e)) return rd; const x=new Date(e.getFullYear(),e.getMonth(),e.getDate()); return x.getTime()>rd.getTime()?x:rd; },
    dayMs(d){ return new Date(d.getFullYear(),d.getMonth(),d.getDate()).getTime(); },
    hexToRgb(h){ h=String(h).replace('#',''); if(h.length===3) h=h.split('').map(c=>c+c).join(''); const n=parseInt(h,16)||0; return [(n>>16)&255,(n>>8)&255,n&255]; },
    mix(rgb,t,k){ return rgb.map((c,i)=>Math.round(c+(t[i]-c)*k)); },
    rgb(a){ return `rgb(${a[0]},${a[1]},${a[2]})`; },
    // WCAG 상대휘도 + 대비비
    relLum(rgb){ const a=rgb.map(v=>{ v/=255; return v<=0.03928 ? v/12.92 : Math.pow((v+0.055)/1.055,2.4); }); return 0.2126*a[0]+0.7152*a[1]+0.0722*a[2]; },
    contrast(a,b){ const l1=this.relLum(a), l2=this.relLum(b); const hi=Math.max(l1,l2), lo=Math.min(l1,l2); return (hi+0.05)/(lo+0.05); },
    // fg를 dir([0,0,0] 또는 [255,255,255]) 쪽으로 조금씩 밀어 bg 대비 target(기본 AA 4.5) 확보(색상은 대체로 유지)
    ensureContrast(fg, bg, target, dir){ target=target||4.5; dir=dir||[0,0,0]; let f=fg.slice(); let k=0;
      while(this.contrast(f,bg)<target && k<24){ f=this.mix(f,dir,0.08); k++; } return f; },
    themeOptionStyle(active, accent){
      return {
        bg:active?'var(--accent-soft,var(--surface2,#F4F6FB))':'transparent',
        bd:active?accent:'var(--line,var(--line,#E9ECF3))',
        fg:active?'var(--text,var(--text,#2A2E3D))':'var(--muted,var(--muted,#7A8092))'
      };
    },
    segmentedOptionStyle(active, accent){
      return {
        bg:active?'var(--accent-soft,#EEF0FE)':'var(--card,#fff)',
        fg:active?accent:'var(--muted,#7A8092)',
        bd:active?('color-mix(in srgb, '+accent+' 40%, var(--card,#fff))'):'var(--line,#E9ECF3)'
      };
    },
    toggleStyle(on, accent, knobOn=20){
      return {
        track:on?accent:'var(--muted,#D2D7E2)',
        knobX:on?knobOn:2
      };
    },
    visibleWidgetKeys(order, hiddenMap){
      return (order||[]).filter(k=>!(hiddenMap||{})[k]);
    },
    widgetChevron(collapsed){
      return collapsed?'-90deg':'0deg';
    },
    widgetMoveColor(index, lastIndex){
      return index===0 || index===lastIndex ? 'var(--muted,#D7DBE5)' : 'var(--muted,#7A8092)';
    },
    buildWidgetPanelState(key, order, hiddenMap, collapsedMap){
      const idx=(order||[]).indexOf(key);
      return {
        order:idx<0?9:idx,
        vis:!((hiddenMap||{})[key]),
        bodyVis:!((collapsedMap||{})[key]),
        chevron:this.widgetChevron((collapsedMap||{})[key])
      };
    },
    buildWidgetSettingsRow(key, label, index, orderLength, visibleOn, expandedOn, accent){
      const exp=this.toggleStyle(!!expandedOn, accent, 18);
      const vis=this.toggleStyle(!!visibleOn, accent, 18);
      return {
        label,
        upColor:this.widgetMoveColor(index, -1),
        downColor:this.widgetMoveColor(index, orderLength-1),
        expTrack:exp.track,
        expKnob:exp.knobX,
        visTrack:vis.track,
        visKnob:vis.knobX
      };
    },
    searchResultWhen(date, allDay, startText){
      return (date?`${date.getFullYear()}.${date.getMonth()+1}.${date.getDate()}`:'') + (allDay?' · 종일':(' · '+startText));
    },
    buildSearchResultView(event, account, whenText){
      return {
        title:event.title,
        emoji:account.emoji,
        fill:account.fill,
        text:account.text,
        when:whenText,
        sub:event.loc||''
      };
    },
    dayPeekTimeLabel(allDay, startText, endText){
      return allDay ? '종일' : `${startText} - ${endText}`;
    },
    buildDayPeekItemView(event, account, timeText){
      return {
        title:event.title,
        emoji:account.emoji,
        fill:account.fill,
        accent:account.accent,
        text:account.text,
        time:timeText
      };
    },
    buildDayPeekSummary(dayPeekState, events, accountResolver, timeFormatter, viewportWidth, viewportHeight){
      if(!dayPeekState) return null;
      const date=dayPeekState.date;
      const items=(events||[])
        .slice()
        .sort((a,b)=>((a.allDay?0:1)-(b.allDay?0:1))||((a.start||0)-(b.start||0)))
        .map(e=>{
          const c=accountResolver(e);
          const timeText=PlanBCalendarCore.dayPeekTimeLabel(e.allDay, timeFormatter(e.start), timeFormatter(e.end));
          return { event:e, view:PlanBCalendarCore.buildDayPeekItemView(e, c, timeText) };
        });
      const pos=PlanBCalendarCore.dayPeekPosition(dayPeekState.x, dayPeekState.y, viewportWidth, viewportHeight, 248, items.length);
      return {
        date,
        items,
        pos,
        view:PlanBCalendarCore.buildDayPeekView(date, pos, items.map(item=>item.view))
      };
    },
  };
  global.PlanBCalendarCore = PlanBCalendarCore;
})(window);
