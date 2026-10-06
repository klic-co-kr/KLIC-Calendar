// Purpose: Extend PlanBCalendarCore with notification, toast, search, peek, tour, session, and ICS panel helpers split out from planb-core.js.
(function(global){
  const PlanBCalendarCore = global.PlanBCalendarCore;
  Object.assign(PlanBCalendarCore, {
    notificationKind(type, notificationTypes){
      return notificationTypes && notificationTypes[type] ? type : 'reminder';
    },
    notificationIconFlags(kind){
      return {
        iconClock:kind==='reminder',
        iconMail:kind==='invite',
        iconPencil:kind==='change',
        iconBan:kind==='cancel',
        iconUpdate:kind==='update'
      };
    },
    notificationRowStyle(read){
      return {
        hasDot:!read,
        rowBg:read?'transparent':'var(--surface2,#FAFBFF)',
        rowOpacity:read?'0.62':'1'
      };
    },
    buildNotificationRowView(notification, typeStyle, kind, whenText){
      return {
        id:notification.id,
        emoji:typeStyle.emoji,
        fill:typeStyle.fill,
        stroke:typeStyle.stroke,
        ...PlanBCalendarCore.notificationIconFlags(kind),
        title:notification.title,
        sub:notification.sub||'',
        isInvite:notification.type==='invite',
        isUpdate:notification.type==='update',
        ...PlanBCalendarCore.notificationRowStyle(notification.read),
        when:whenText
      };
    },
    toastAccountSuffix(accountName){
      return accountName ? (' · '+accountName) : '';
    },
    buildToastRowView(toast, snoozeMenuOpen){
      return {
        ...toast,
        notVideo: !toast.isVideo,
        plain: !toast.isVideo && !toast.hasLoc,
        notDepart: !toast.isDepart,   // 출발 알림 토스트가 아니면 기존 리마인더 레이아웃
        acctSuffix: PlanBCalendarCore.toastAccountSuffix(toast.acctName),
        snoozeMenuOpen
      };
    },
    buildToastSnoozeOption(value, label){
      return { value:String(value), label };
    },
    buildToastSnoozeMenu(choices){
      return (choices||[]).map(o=>({ label:o.label, value:o.value }));
    },
    buildSoonSnoozeChoices(){
      return [5,10,15].map(v=>({ value:v, label:`${v}분` }));
    },
    buildMenuAndToastSummary(options){
      const opts=options||{};
      const contextPos=opts.ctxMenu
        ? PlanBCalendarCore.contextMenuPosition(opts.ctxMenu.x, opts.ctxMenu.y, opts.viewportWidth, opts.viewportHeight, 180, 130)
        : { x:0, y:0 };
      const dragPos=opts.dragMenu
        ? PlanBCalendarCore.dragMenuPosition(opts.dragMenu.x, opts.dragMenu.y, opts.viewportWidth, opts.viewportHeight, 200, 84)
        : { x:0, y:0 };
      const snoozeChoices=(opts.snoozeChoices||[]).map(([value,label])=>PlanBCalendarCore.buildToastSnoozeOption(value, label));
      const snoozeMenu=PlanBCalendarCore.buildToastSnoozeMenu(snoozeChoices);
      const toastRows=(opts.toasts||[]).map(toast=>({
        toast,
        view:PlanBCalendarCore.buildToastRowView(toast, opts.toastSnoozeFor===toast.id),
        snoozeOpts:snoozeMenu
      }));
      const soonChoices=PlanBCalendarCore.buildSoonSnoozeChoices();
      const soonActionMap=PlanBCalendarCore.buildSoonActionMap(soonChoices);
      return {
        contextPos,
        dragPos,
        toastRows,
        soonChoices,
        soonActionMap
      };
    },
    notificationSummary(unread, notifList){
      return {
        hasUnread: unread>0,
        badge: unread>9 ? '9+' : String(unread),
        empty: (notifList||[]).length===0,
        countLabel: String(unread)
      };
    },
    notificationBadgeLabel(unread){
      return unread>9 ? '9+' : String(unread);
    },
    buildNotificationTabView(key, label, activeKey, accent){
      const active = activeKey===key;
      return {
        key,
        label,
        bg:active?accent:'var(--surface2,#F4F6FB)',
        fg:active?'#fff':'var(--text2,#5A6072)'
      };
    },
    buildNotificationPanelSummary(filterTabs, activeFilter, accent, unread, notifList){
      return {
        tabs:(filterTabs||[]).map(([key,label])=>PlanBCalendarCore.buildNotificationTabView(key, label, activeFilter, accent)),
        summary:PlanBCalendarCore.notificationSummary(unread, notifList)
      };
    },
    buildNotificationsMetaSummary(options){
      const opts=options||{};
      const notificationRows=(opts.notifications||[])
        .filter(n=> opts.filterKey==='all' ? true : n.type===opts.filterKey)
        .map(n=>{
          const kind=PlanBCalendarCore.notificationKind(n.type, opts.notificationTypes);
          const typeStyle=opts.notificationTypes[kind];
          return {
            notification:n,
            view:PlanBCalendarCore.buildNotificationRowView(n, typeStyle, kind, opts.whenText(n.ts))
          };
        });
      const unread=(opts.notifications||[]).filter(n=>!n.read).length;
      const panel=PlanBCalendarCore.buildNotificationPanelSummary(
        opts.filterTabs,
        opts.filterKey,
        opts.accent,
        unread,
        notificationRows.map(row=>row.view)
      );
      return {
        unread,
        notificationRows,
        panel
      };
    },
    buildSoonCardView(event, account, whenText){
      return {
        title:event.title,
        accent:account.accent,
        when:whenText,
        acctName:account.name
      };
    },
    // buildSearchResultView 는 planb-core.js 가 정본(emoji/fill 반환, 검색 드롭다운 마크업이 그 필드를 씀).
    // 예전 이 자리에 중복 정의가 있어 core 버전을 덮어써 왼쪽 아이콘 박스가 비던 버그를 제거함.
    buildSearchResults(events, query, accountResolver, timeFormatter){
      const sq=(query||'').trim().toLowerCase();
      if(!sq) return { searchOpen:false, results:[] };
      const results=(events||[])
        .filter(e=>((e.title||'').toLowerCase().includes(sq) || (e.loc||'').toLowerCase().includes(sq) || (e.notes||'').toLowerCase().includes(sq)))
        .sort((a,b)=>((a.realDate?a.realDate.getTime():0)-(b.realDate?b.realDate.getTime():0)))
        .slice(0,40)
        .map(e=>{
          const c=accountResolver(e);
          const d=e.realDate;
          const whenText=PlanBCalendarCore.searchResultWhen(d, e.allDay, timeFormatter(e.start));
          return { event:e, account:c, whenText, view:PlanBCalendarCore.buildSearchResultView(e, c, whenText) };
        });
      return { searchOpen:results.length>0, results };
    },
    buildSoonActionMap(choices){
      return {
        snz5:(choices&&choices[0]&&choices[0].value)||5,
        snz10:(choices&&choices[1]&&choices[1].value)||10,
        snz15:(choices&&choices[2]&&choices[2].value)||15
      };
    },
    tsPeekPosition(peek, viewportWidth, viewportHeight, width=236){
      return {
        x:Math.max(8, Math.min((peek?.x||0)+6, viewportWidth-width-8)),
        y:Math.max(8, Math.min((peek?.y||0)+6, viewportHeight-360))
      };
    },
    emptyTsPeek(){
      return { x:'0px', y:'0px', count:0, items:[] };
    },
    buildTsPeekView(peek, x, y, items){
      return {
        x:x+'px',
        y:y+'px',
        count:items.length,
        items
      };
    },
    dayPeekPosition(originX, originY, viewportWidth, viewportHeight, width=248, itemCount=0){
      let x=originX, y=originY;
      if(x+width>viewportWidth-8) x=Math.max(8, originX-width);
      const estH=Math.min(360, 60+itemCount*34+34);
      if(y+estH>viewportHeight-8) y=Math.max(8, viewportHeight-estH-8);
      return { x, y, estH };
    },
    buildDayPeekView(date, position, items){
      return {
        x:position.x+'px',
        y:position.y+'px',
        dateLabel:`${date.getMonth()+1}월 ${date.getDate()}일`,
        items
      };
    },
    contextMenuPosition(x, y, viewportWidth, viewportHeight, width=180, height=130){
      let px=x, py=y;
      if(px+width>viewportWidth-8) px=Math.max(8, px-width);
      if(py+height>viewportHeight-8) py=Math.max(8, viewportHeight-height-8);
      return { x:px, y:py };
    },
    dragMenuPosition(x, y, viewportWidth, viewportHeight, width=200, height=84){
      return {
        x:Math.max(8, Math.min(x, viewportWidth-width-8)),
        y:Math.max(8, Math.min(y, viewportHeight-height-8))
      };
    },
    buildTourSummary(tourStep, steps, rect, viewportWidth, viewportHeight, accent){
      const ts=tourStep;
      if(ts==null) return null;
      if(ts===0) return { mode:'welcome' };
      if(!(ts>=1 && ts<=steps.length)) return { mode:'finish' };
      const s=steps[ts-1];
      const r=rect;
      const pad=6, TW=300, TH=150, M=4;
      let spot=null, tipTop, tipLeft;
      if(r && r.width){
        // 스포트라이트: 테두리(outline 2px + offset 2px)가 잘리지 않게 뷰포트 안쪽으로 클램프
        let sx=Math.max(M, r.left-pad), sy=Math.max(M, r.top-pad);
        let sw=r.width+pad*2, sh=r.height+pad*2;
        if(sx+sw > viewportWidth - M) sw=viewportWidth - M - sx;
        if(sy+sh > viewportHeight - M) sh=viewportHeight - M - sy;
        spot={ x:sx, y:sy, w:sw, h:sh };
        const below=(r.bottom + TH + 20) < viewportHeight;
        tipTop=below ? (r.bottom + 14) : Math.max(14, r.top - TH - 14);
        tipLeft=Math.min(Math.max(12, r.left - 4), viewportWidth - TW - 12);
        // 말풍선이 스포트라이트를 가리면 옆으로 이동(오른쪽 우선, 공간 없으면 왼쪽)
        const overlaps=!(tipLeft+TW <= spot.x || tipLeft >= spot.x+spot.w || tipTop+TH <= spot.y || tipTop >= spot.y+spot.h);
        if(overlaps){
          const rightX=spot.x+spot.w+14, leftX=spot.x-TW-14;
          if(rightX+TW <= viewportWidth-12){ tipLeft=rightX; tipTop=Math.min(Math.max(14, r.top), viewportHeight - TH - 12); }
          else if(leftX >= 12){ tipLeft=leftX; tipTop=Math.min(Math.max(14, r.top), viewportHeight - TH - 12); }
        }
      } else {
        tipTop=viewportHeight/2 - 80;
        tipLeft=viewportWidth/2 - TW/2;
      }
      return {
        mode:'coach',
        title:s.title,
        desc:s.desc,
        showArrows:!!s.arrows,
        last:ts===steps.length,
        dots:steps.map((_,i)=>({ w:(i===(ts-1))?'18px':'6px', bg:(i===(ts-1))?accent:'var(--line,#D9DEEA)' })),
        hasSpot:!!spot,
        spotX:((spot&&spot.x)||0)+'px',
        spotY:((spot&&spot.y)||0)+'px',
        spotW:((spot&&spot.w)||0)+'px',
        spotH:((spot&&spot.h)||0)+'px',
        tipX:tipLeft+'px',
        tipY:tipTop+'px'
      };
    },
    contextMenuDateLabel(date, hour, hourText=''){
      if(!date) return '';
      return `${date.getMonth()+1}월 ${date.getDate()}일` + (hour!=null && !isNaN(hour) ? ' '+hourText : '');
    },
    syncIndicatorView(syncing, accent, offline){
      // 오프라인: 회전 없이 사선(\) 오버레이 — "동기화 안 됨, 마지막 데이터 표시 중" 상태 표시(배너 대체)
      if(offline) return { color:'var(--muted,#A2A8B8)', spin:'', offline:true, title:'오프라인 — 마지막 동기화 일정 표시 중' };
      return {
        color: syncing ? accent : 'var(--muted,#7A8092)',
        spin: syncing ? 'transform-origin:50% 50%;animation:pbspin .8s linear infinite;' : '',
        offline:false, title:'새로고침'
      };
    },
    buildSessionProfileSummary(syncing, accent, googleAccounts, msAccounts, accountNameResolver, offline){
      const sync=PlanBCalendarCore.syncIndicatorView(syncing, accent, offline);
      const primaryKey=PlanBCalendarCore.primaryAccountKey(googleAccounts, msAccounts);
      const primaryName=primaryKey ? accountNameResolver(primaryKey) : '';
      const g=(googleAccounts||[])[0], m=(msAccounts||[])[0];
      return {
        sync,
        avatarName:PlanBCalendarCore.avatarDisplayName(primaryName),
        avatarEmail:PlanBCalendarCore.avatarDisplayEmail(g||m)
      };
    },
    buildSessionAndIcsMetaSummary(options){
      const opts=options||{};
      const sessionProfile=PlanBCalendarCore.buildSessionProfileSummary(
        opts.syncing,
        opts.accent,
        opts.googleAccounts,
        opts.msAccounts,
        opts.accountNameResolver,
        opts.offline
      );
      const icsSummary=PlanBCalendarCore.buildIcsListSummary(
        opts.icsSubs,
        opts.palette,
        opts.colorResolver,
        opts.onPickColor
      );
      return { sessionProfile, icsSummary };
    },
    primaryAccountKey(googleAccounts, msAccounts){
      const g=(googleAccounts||[])[0], m=(msAccounts||[])[0];
      return g ? ('g:'+g.id) : (m ? ('m:'+m.id) : null);
    },
    avatarDisplayName(accountName){
      return accountName || '게스트';
    },
    avatarDisplayEmail(profile){
      return profile && profile.email ? profile.email : '연결된 계정 없음';
    },
    buildIcsSwatchView(accent, selectedAccent){
      return {
        c:accent,
        b:accent===selectedAccent ? 'var(--text,#2A2E3D)' : 'transparent'
      };
    },
    buildIcsItemView(sub, fill, accent){
      return {
        id:sub.id,
        name:sub.name,
        url:sub.url,
        fill,
        accent:accent||'#E0686B'
      };
    },
    buildIcsListSummary(icsSubs, palette, calColorResolver, onColor){
      return (icsSubs||[]).map(sub=>{
        const cc=calColorResolver(sub.color);
        return {
          sub,
          view:PlanBCalendarCore.buildIcsItemView(sub, cc.fill, sub.color),
          swatches:(palette||[]).map(p=>({ ...PlanBCalendarCore.buildIcsSwatchView(p.accent, sub.color), accent:p.accent, onClick:()=>onColor(sub.id, p.accent) }))
        };
      });
    },
  });
})(window);
