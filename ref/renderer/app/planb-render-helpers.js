// Purpose: Register extracted PlanB Calendar render helper cluster methods onto the main renderer Component.
(function(global){
  function registerPlanBCalendarRenderHelpers(Component){
    if(!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
  // ── 사이드바 체크박스 공통 규칙 ──
  // 켜짐=고유색 채움+흰 체크 / 꺼짐=고유색 35% 투명 테두리(채움 없음) / 일부선택=채움+흰 가로막대.
  _sbChk(on, col, indet){
    const c=col||'var(--muted,#B5BAC8)';
    const dark=this.state.theme==='dark';
    const fill=dark?('color-mix(in srgb, '+c+' 88%, #000)'):c; // 다크: 명도 눌러 눈부심 완화(≈-12%)
    const active=!!on||!!indet;
    return { chkBox:active?fill:'transparent', chkBord:active?fill:('color-mix(in srgb, '+c+' 35%, transparent)'), chkOn:!!on&&!indet, chkIndet:!!indet };
  },
  _sbName(on){ return on?'var(--text,#3A3F4E)':'var(--muted,#A8AEBE)'; },              // 이름: 켜짐=text · 꺼짐=muted (색칠 금지)
  _sbCount(on){ return on?'var(--muted,#B5BAC8)':'color-mix(in srgb, var(--muted,#9499AB) 55%, transparent)'; }, // 숫자: 꺼짐이면 더 흐리게
  // 캘린더 id/url/dataSourceId → 소속 계정 키(하위→계정 전파용). ICS는 상위 계정 없음(null).
  _acctKeyOfCal(id){
    const g=(this.googleCalendars||[]).find(c=>c.id===id); if(g) return 'g:'+(g.accountId||'default');
    const m=(this.msCalendars||[]).find(c=>c.id===id); if(m) return 'm:'+(m.accountId||'default');
    for(const a of (this.state.caldavAccounts||[])){ if((a.calendars||[]).some(c=>c.url===id)) return 'dav:'+a.id; }
    const d=(this.notionDatabases||[]).find(x=>x.dataSourceId===id); if(d) return d.accountId;
    return null;
  },
  // 계정 체크박스 클릭(tri-state 부모): 보이는 하위가 하나라도 있으면 → 계정 off / 전부 꺼져 있으면 → 계정 on(하위 전무 시 전부 켜기).
  _toggleAcct(k, calIds){
    const hidden={...this.state.hidden}; const hasKids=(calIds||[]).length>0;
    const anyVisible = !hidden[k] && (hasKids ? calIds.some(id=>!this.state.hiddenCal[id]) : true);
    if(anyVisible){ hidden[k]=true; this._persist('plan_hidden',hidden); this.setState({hidden}); return; }
    delete hidden[k]; let hiddenCal=this.state.hiddenCal;
    if(hasKids && !calIds.some(id=>!this.state.hiddenCal[id])){ hiddenCal={...hiddenCal}; calIds.forEach(id=>delete hiddenCal[id]); this._persist('plan_hidden_cal',hiddenCal); }
    this._persist('plan_hidden',hidden); this.setState({hidden, hiddenCal});
  },
  _buildRenderBaseData(){
    const _accRaw = this.state.accent ?? this.props.accentColor ?? '#5B6CF0';
    const acc = (this.state.theme==='dark' && _accRaw==='#5B6CF0') ? '#7C8BF5' : _accRaw;
    const core = window.PlanBCalendarCore;
    // 선택 체크 색(POPOVER_SELECTION_GUIDE 규칙2): 하드코딩 금지 — accent 를 팝오버 배경 대비 4.5:1 까지 민다.
    //   테마 판정이 이 시점에 확실치 않으므로 두 값을 다 넘기고 [data-theme] 이 고르게 한다.
    const _chk=(bg,dir)=>core.rgb(core.ensureContrast(core.hexToRgb(acc), bg, 4.5, dir));
    const accCheckL=_chk([255,255,255],[0,0,0]);    // 라이트 팝오버 배경 #FFFFFF → 어둡게
    const accCheckD=_chk([42,48,66],[255,255,255]); // 다크 팝오버 배경 #2A3042 → 밝게
    const { view, focus, modal, screen, settingsTab } = this.state;
    return {
      acc,
      accCheckL, accCheckD,
      core,
      view,
      focus,
      modal,
      screen,
      settingsTab,
      y:focus.getFullYear(),
      m:focus.getMonth(),
    };
  },
  _buildTourViewModel(core, acc){
    const ts=this.state.tourStep;
    if(ts==null) return null;
    const ww=(typeof window!=='undefined'&&window.innerWidth)||1360;
    const wh=(typeof window!=='undefined'&&window.innerHeight)||880;
    const rect=(ts>=1 && ts<=this.TOUR_STEPS.length) ? this._tourRect(this.TOUR_STEPS[ts-1].key) : null;
    return core.buildTourSummary(ts, this.TOUR_STEPS, rect, ww, wh, acc);
  },
  _buildNotificationToastData(core, acc, menuToastSummary){
    const notificationsMetaSummary=core.buildNotificationsMetaSummary({
      notifications:this.state.notifications,
      filterKey:this.state.notifFilter,
      notificationTypes:core.NOTIFICATION_TYPES,
      filterTabs:core.NOTIF_FILTER_TABS,
      accent:acc,
      whenText:(ts)=>this._relTime(ts)
    });
    const notifList=notificationsMetaSummary.notificationRows.map(row=>({ ...row.view,
      onOpen:()=>{ this.markNotifRead(row.notification.id); this.openEventById(row.notification.eventId); },
      onInstall:()=>{ this.markNotifRead(row.notification.id); this.restartToUpdate(); },
      onReleaseNotes:()=>{ this.markNotifRead(row.notification.id); this._openReleaseNotes(row.notification.version); },
      onAccept:()=>this._notifRsvp(row.notification,'accepted'), onTentative:()=>this._notifRsvp(row.notification,'tentative'), onDecline:()=>this._notifRsvp(row.notification,'declined') }));
    const notifPanel=notificationsMetaSummary.panel;
    const notifTabs=notifPanel.tabs.map(tab=>({ ...tab, onClick:()=>this.setState({notifFilter:tab.key}) }));
    const notifSummary=notifPanel.summary;
    const notifEmpty=notifSummary.empty;
    const _sp=(e)=>{ if(e&&e.stopPropagation) e.stopPropagation(); };
    const _allToasts=menuToastSummary.toastRows.map(entry=>{ const dep=entry.toast.kind==='departure'; return ({ ...entry.view,
      onOpen:()=>this.openEventById(entry.toast.eventId),
      onJoin:(e)=>{ _sp(e); this.joinVideo(entry.toast.eventId); this._dismissToast(entry.toast.id); },
      onNavigate:(e)=>{ _sp(e); this._departNavigate(entry.toast.eventId); }, // 출발 알림 길찾기
      onSnooze:(e)=>{ _sp(e); dep ? this._departSnoozeEvent(entry.toast.eventId,'10') : this.snoozeEvent(entry.toast.eventId,'10'); },
      onSnoozeMenu:(e)=>{ _sp(e); this.setState({ toastSnoozeFor: this.state.toastSnoozeFor===entry.toast.id?null:entry.toast.id }); },
      snoozeOpts:entry.snoozeOpts.map(o=>({ label:o.label, onClick:(e)=>{ _sp(e); dep ? this._departSnoozeEvent(entry.toast.eventId,o.value) : this.snoozeEvent(entry.toast.eventId,o.value); this.setState({toastSnoozeFor:null}); } })),
      onClose:(e)=>{ _sp(e); this._dismissToast(entry.toast.id); } }); });
    // 인앱도 최근 3개만 보이고 나머지는 "더 보기"로 접기
    const _texp = !!this.state.toastsExpanded;
    const toastList = _texp ? _allToasts : _allToasts.slice(-3);
    const _hidden = _allToasts.length - toastList.length;
    const toastMore = { has: _allToasts.length>3,
      label: _texp ? '접기 ▴' : ('알림 '+_hidden+'개 더 보기 ▾'),
      onToggle: ()=>this.setState({ toastsExpanded:!this.state.toastsExpanded }) };
    let soon=null;
    if(this.state.soonId){
      const se=this.findEv(this.state.soonId);
      if(se){
        const sa=this.acctInfo(se.acct);
        const soonActionMap=menuToastSummary.soonActionMap;
        soon={ ...core.buildSoonCardView(se, sa, this._evWhen(se)),
          onJoin:()=>this.joinVideo(se.id), onClose:()=>this.setState({soonId:null}),
          snz5:()=>this.snoozeEvent(se.id,soonActionMap.snz5), snz10:()=>this.snoozeEvent(se.id,soonActionMap.snz10), snz15:()=>this.snoozeEvent(se.id,soonActionMap.snz15) };
      }
    }
    return {
      notifSummary,
      notifList,
      notifTabs,
      notifEmpty,
      toastList,
      toastMore,
      soon,
    };
  },
  _buildSessionAndIcsData(core, acc){
    const sessionAndIcsSummary=core.buildSessionAndIcsMetaSummary({
      syncing:this.state.syncing,
      offline:!!this.state.netOffline,
      accent:acc,
      googleAccounts:this.state.googleAccounts,
      msAccounts:this.state.msAccounts,
      accountNameResolver:(key)=>this.acctInfo(key).name,
      icsSubs:this.state.icsSubs,
      palette:this.PALETTE,
      colorResolver:(color)=>this._calColors(color),
      onPickColor:(id, accentColor)=>this.setIcsColor(id, accentColor)
    });
    return {
      sessionProfile:sessionAndIcsSummary.sessionProfile,
      icsSummary:sessionAndIcsSummary.icsSummary,
    };
  },
  _buildSettingsWidgetData(core, acc, view, settingsTab, createUiSummary){
    const { sessionProfile } = this._buildSessionAndIcsData(core, acc);
    const settingsTabViews=core.buildSettingsTabs(settingsTab, acc, ['accounts','general','appearance','widgets','alerts','proxy','info']);
    const tabByKey=Object.fromEntries(settingsTabViews.map(tab=>[tab.key, { ...tab, onClick:()=>this.setState({settingsTab:tab.key}) }]));
    const settingsPanelSummary=core.buildSettingsPanelSummary({ view, startDay:this.startDay(), t24:this.state.t24, theme:this.state.theme, accent:acc, state:this.state });
    const settingsGeneral=settingsPanelSummary.general;
    const tg=(on)=>core.toggleStyle(on, acc);
    const settingsAlerts=settingsPanelSummary.alerts;
    // 계정별 알림 시드: MS·Google·Apple(CalDAV)은 acctInfo 키로, ICS·Notion은 소스 목록으로.
    // 키는 _alertKey(e)와 일치해야 토글이 실제 알림에 적용됨: m:/g:/dav:=e.acct, ics=calendarId, notion=e.acct('ntn:'+ws)
    const alertKeys=[]; (this.state.msAccounts||[]).forEach(a=>alertKeys.push('m:'+a.id)); (this.state.googleAccounts||[]).forEach(a=>alertKeys.push('g:'+a.id)); (this.state.caldavAccounts||[]).forEach(a=>alertKeys.push('dav:'+a.id));
    const acctAlertSeed=[];
    alertKeys.forEach(k=>{ const a=this.acctInfo(k); acctAlertSeed.push({ key:k, name:a.name, dot:a.accent, enabled:this._acctAlertOn(k) }); });
    this.state.icsSubs.forEach(s=>{ acctAlertSeed.push({ key:s.id, name:s.name, dot:s.color, enabled:this._acctAlertOn(s.id) }); });
    (this.state.notionAccounts||[]).forEach(a=>{ const k=a.id; const custom=(this.state.acctNames||{})[k]; acctAlertSeed.push({ key:k, name:(custom&&custom.trim())?custom:'Notion', dot:this.acctInfo(k).accent, enabled:this._acctAlertOn(k) }); });
    const alertsWidgetsSummary=core.buildAlertsAndWidgetsPanelSummary({
      accountAlerts:acctAlertSeed, widgetOrder:this.state.widgetOrder, widgetHidden:this.state.widgetHidden,
      widgetCollapsed:this.state.widgetCollapsed, widgetLabels:core.WIDGET_LABELS, accent:acc
    });
    const widgetSummary=alertsWidgetsSummary.widgetSummary;
    const wHid=widgetSummary.hidden, wCol=widgetSummary.collapsed;
    const panelByKey=Object.fromEntries(alertsWidgetsSummary.widgetPanels.map(panel=>[panel.key, panel]));
    const widget=(k)=>({
      ...panelByKey[k],
      collapseRot:(panelByKey[k]&&panelByKey[k].bodyVis)?'0deg':'-90deg', // 헤더 접기 chevron 회전
      onUp:()=>this._moveWidget(k,-1), onDown:()=>this._moveWidget(k,1),
      onCollapse:()=>this._setCfg({ widgetCollapsed:{...wCol,[k]:!wCol[k]} }),
      onRemove:()=>this._setCfg({ widgetHidden:{...wHid,[k]:true} })
    });
    return {
      settingsTab,
      tabAccounts:tabByKey.accounts, tabGeneral:tabByKey.general, tabAppearance:tabByKey.appearance, tabWidgets:tabByKey.widgets, tabAlerts:tabByKey.alerts, tabProxy:tabByKey.proxy, tabInfo:tabByKey.info,
      sessionProfile,
      createUiSummary,
      tg,
      dvM:settingsGeneral.dvM, dvW:settingsGeneral.dvW, dvD:settingsGeneral.dvD, wsM:settingsGeneral.wsM, wsS:settingsGeneral.wsS,
      f24:settingsGeneral.f24, f12:settingsGeneral.f12, accentSwatches:settingsPanelSummary.accentSwatches.map(sw=>({ ...sw, onClick:()=>this._setCfg({accent:sw.color}) })),
      theme:this.state.theme, isDark:settingsPanelSummary.isDark, thL:settingsGeneral.thL, thD:settingsGeneral.thD, thS:settingsGeneral.thS,
      viewToggles:settingsAlerts.viewToggles.map(row=>({ ...row, onToggle:()=>this._setCfg({[row.key]:!this.state[row.key]}) })),
      alertOpts:settingsAlerts.alertOpts.map(opt=>({ ...opt, onClick:()=>this._setCfg({defaultAlertMin:opt.label==='끄기'?null:(core.ALERT_OPTION_DEFS.find(([label])=>label===opt.label)||[])[1]}) })),
      alertToggles:settingsAlerts.alertToggles.map(row=>({ ...row, onToggle:()=>this._setCfg({[row.key]:!this.state[row.key]}) })),
      dnd:{ ...settingsAlerts.dnd, onToggle:()=>this._setCfg({dndEnabled:!this.state.dndEnabled}), onStart:(e)=>this._setCfg({dndStart:e.target.value}), onEnd:(e)=>this._setCfg({dndEnd:e.target.value}) },
      depart:{ ...core.toggleStyle(!!this.state.departAlert, acc), on:!!this.state.departAlert, buffer:this.state.departBuffer, lead:this.state.departLead, hasOrigin:!!(this.state.originPlace&&!isNaN(this.state.originPlace.lat)), noOrigin:!(this.state.originPlace&&!isNaN(this.state.originPlace.lat)),
        onToggle:()=>this._setCfg({departAlert:!this.state.departAlert}),
        onBuffer:(e)=>this._setCfg({departBuffer:Math.max(0,Math.min(60,parseInt(e.target.value,10)||0))}),
        onLead:(e)=>this._setCfg({departLead:Math.max(0,Math.min(30,parseInt(e.target.value,10)||0))}) },
      acctAlertList:alertsWidgetsSummary.accountAlertItems.map(entry=>({ ...entry.view, onToggle:()=>this._setAcctAlert(entry.item.key,!entry.item.enabled) })),
      shortcuts:core.SHORTCUTS.map(([label,key])=>({label,key})),
      wMini:widget('mini'), wCal:widget('cal'), wTodo:widget('todo'), leftOpen:this.state.leftPanelOpen!==false,
      sidebarWpx:(this.state.sidebarW)||284, sidebarHandleLeft:((this.state.sidebarW)||284)-3, sidebarResizeStart:(e)=>this._sidebarResizeStart(e),
      widgetRows:alertsWidgetsSummary.widgetRows.map(row=>({ ...row, onUp:()=>this._moveWidget(row.key,-1), onDown:()=>this._moveWidget(row.key,1), onExp:()=>this._setCfg({ widgetCollapsed:{...wCol,[row.key]:!wCol[row.key]} }), onVis:()=>this._setCfg({ widgetHidden:{...wHid,[row.key]:!wHid[row.key]} }) }))
    };
  },
  _buildWorkspacePrepData(core, acc, view, focus, settingsTab, y, m){
    const createModalPrep=this._buildCreateModalPrepData(core, acc);
    return {
      calendarFramePrep:this._buildCalendarFrameData(acc, view, focus, y, m),
      sidebarTodoHeaderPrep:this._buildSidebarTodoHeaderData(acc, view, focus, y, m),
      calendarChromePrep:this._buildCalendarChromePrepData(acc, view),
      createModalPrep,
      settingsWorkspacePrep:this._buildSettingsWidgetData(core, acc, view, settingsTab, createModalPrep.createUiSummary),
      overlayWorkspacePrep:this._buildOverlayWorkspacePrepData(core, acc),
    };
  },
  _buildRenderWorkspaceData(){
    const { acc, accCheckL, accCheckD, core, view, focus, modal, screen, settingsTab, y, m } = this._buildRenderBaseData();
    return {
      acc,
      accCheckL, accCheckD,
      core,
      view,
      modal,
      screen,
      ...this._buildWorkspacePrepData(core, acc, view, focus, settingsTab, y, m),
    };
  },
  _buildOverlayWorkspacePrepData(core, acc){
    const sq=(this.state.searchQ||'').trim().toLowerCase();
    const searchSummary=core.buildSearchResults([...this.googleEvents, ...this.msEvents, ...this.icsEvents, ...(this.caldavEvents||[]), ...(this.notionEvents||[]), ...(this.gtaskEvents||[]), ...(this.localTodoEvents||[])], sq, (e)=>this.acctOf(e), (v)=>this.fmt(v));
    const _sIdx=this.state.searchIdx;
    const searchResults=searchSummary.results.map((item,i)=>{ const active=(i===_sIdx); const ev=item.event; // 키보드 상하 선택 표시(자동완성과 동일 패턴)
      const isNav=ev.source==='caldav'&&this._isNaverAcct(ev.acct), isWrk=ev.source==='caldav'&&this._isWorksAcct(ev.acct); // 계정 로고 분기(이모지 폐지)
      return { ...item.view, dot:this._eventDot(ev), isGoogle:ev.source==='google'||ev.source==='gtask', isMs:ev.source==='ms', isApple:ev.source==='caldav'&&!isNav&&!isWrk, isNaver:isNav, isWorks:isWrk, isNotion:ev.source==='notion', isIcs:ev.source==='ics',
        onClick:()=>this.gotoEvent(item.event.id), onHover:()=>{ if(this.state.searchIdx!==i) this.setState({ searchIdx:i }); },
        cls:active?'srch-active':'', bg:active?'var(--surface2,#F4F6FB)':'transparent' }; });
    // 드롭다운은 포커스가 아니라 "명시적 닫힘(searchDismissed) 안 됨 + 결과 있음"으로 판단 → 배경 재렌더/포커스 소실에 닫히지 않음.
    const searchOpen=!!(!this.state.searchDismissed && searchSummary.searchOpen);
    let dayPeek=null;
    if(this.state.dayPeek){
      const winW=(typeof window!=='undefined'&&window.innerWidth)||1360, winH=(typeof window!=='undefined'&&window.innerHeight)||880;
      const dayPeekSummary=core.buildDayPeekSummary(this.state.dayPeek, this._eventsOnDay(this.state.dayPeek.date), (e)=>this.acctOf(e), (v)=>this.fmt(v), winW, winH);
      dayPeek={
        ...dayPeekSummary.view,
        items:dayPeekSummary.items.map(item=>({ ...item.view, allDay:!!item.event.allDay, timed:!item.event.allDay, dotCol:this._eventDot(item.event), onClick:()=>this.setState({ modal:'detail', selId:item.event.id, dayPeek:null }) })),
        onClose:()=>this.setState({dayPeek:null}),
        onNew:()=>{ this.openCreateAt(dayPeekSummary.date); this.setState({dayPeek:null}); }
      };
    }
    const _vw=(typeof window!=='undefined'&&window.innerWidth)||1360, _vh=(typeof window!=='undefined'&&window.innerHeight)||880;
    const menuToastSummary=core.buildMenuAndToastSummary({
      ctxMenu:this.state.ctxMenu, dragMenu:this.state.dragMenu, viewportWidth:_vw, viewportHeight:_vh,
      snoozeChoices:core.SNOOZE_CHOICES, toasts:this.state.toasts, toastSnoozeFor:this.state.toastSnoozeFor
    });
    const tour=this._buildTourViewModel(core, acc);
    const { notifSummary, notifList, notifTabs, notifEmpty, toastList, toastMore, soon } = this._buildNotificationToastData(core, acc, menuToastSummary);
    return {
      searchResults,
      searchOpen,
      dayPeek,
      cmx:menuToastSummary.contextPos.x,
      cmy:menuToastSummary.contextPos.y,
      dmx:menuToastSummary.dragPos.x,
      dmy:menuToastSummary.dragPos.y,
      tour,
      notifSummary,
      notifList,
      notifTabs,
      notifEmpty,
      toastList,
      toastMore,
      soon,
    };
  },
  _buildCreateModalPrepData(core, acc){
    const editing = !!this.state.editId;
    const { sel } = this._buildDetailSelectionData(this.state.selId);
    const curAcct = this.state.form ? this.state.form.acct : null;
    const curCalId = this.state.form ? (this.state.form.calendarId||null) : null;
    const _emailOf=(k)=>{ const list = String(k).startsWith('m:')?this.state.msAccounts:this.state.googleAccounts; const a=(list||[]).find(x=>(String(k).startsWith('m:')?'m:':'g:')+x.id===k); return a?a.email||'':''; };
    const _nick=(k)=>{ const inf=this.acctInfo(k); if(inf.name && inf.name!=='Google' && inf.name!=='Microsoft') return inf.name; return inf.name || _emailOf(k); };
    const _prov=(k)=> String(k).startsWith('m:')?'Microsoft 365':'Google';
    // A-9: "Provider · 계정" 형태. 닉네임 우선, 없으면 이메일 로컬파트, 둘 다 없으면 provider 단독.
    //      구글·MS 뿐 아니라 iCloud·네이버·네이버웍스·Notion 도 같은 규칙을 탄다(계정이 둘이면 똑같이 구분이 안 되므로).
    const _provName=(k)=>{ const s=String(k); if(s.startsWith('m:')) return 'Microsoft 365'; if(s.startsWith('g:')) return 'Google'; if(s.startsWith('ntn:')) return 'Notion'; return this._acctBase(k).name; };  // 노션 키는 _acctBase 의 g:/m:/dav: 분기에 안 걸려 '계정'으로 떨어진다
    const _grpLabelAny=(k, email)=>{ const prov=_provName(k), inf=this.acctInfo(k);
      const tag=(inf.name && inf.name!==prov && inf.name!=='Google' && inf.name!=='Microsoft') ? inf.name : (email ? String(email).split('@')[0] : '');
      return tag ? `${prov} · ${tag}` : prov; };
    const _grpLabel=(k)=>_grpLabelAny(k, _emailOf(k));
    const isSel=(acctK,calId)=> acctK===curAcct && ((calId||null)===curCalId);
    const pick=(acctK,calId)=>()=>{ this._setForm({ acct:acctK, calendarId:calId||null }); this.setState({ calPickOpen:false }); this._setLastCal(acctK, calId||null); };
    const calGroups=[]; let selCal=null;
    const mkCal=(acctK,calId,name,color,ro)=>{ const sel=isSel(acctK,calId); const row={ acct:acctK, calId:calId||null, name, color, readonly:!!ro, sel, acctLabel:_nick(acctK), selCls: sel?'pb-pop-sel':'', bg: sel?'var(--ok-bg,#F1FAF5)':'transparent', op: ro?'.55':'1', fw: sel?'700':'500', cursor: ro?'default':'pointer', onClick: ro?(()=>{}):pick(acctK,calId) }; if(sel) selCal=row; return row; };
    (this.state.msAccounts||[]).forEach(a=>{ const k='m:'+a.id; const inf=this.acctInfo(k); const list=(this.msCalendars||[]).filter(c=>('m:'+(c.accountId||'default'))===k && c.canEdit!==false && !this.state.disabledCal[c.id]); list.sort((x,y)=>(y.isDefault?1:0)-(x.isDefault?1:0)); const cals = list.length ? list.map(c=>mkCal(k, c.id, c.name, (this._calColorOf(c.id)||c.color||'#5B9BE5'), false)) : [ mkCal(k, null, (inf.name && inf.name!=='Microsoft'?inf.name:'내 캘린더'), inf.accent, false) ]; calGroups.push({ isMs:true, emoji:inf.emoji, name:_grpLabel(k), cals }); });
    (this.state.googleAccounts||[]).forEach(a=>{ const k='g:'+a.id; const inf=this.acctInfo(k); const list=this.googleCalendars.filter(c=>('g:'+(c.accountId||'default'))===k && !this.state.disabledCal[c.id]); list.sort((x,y)=>(y.primary?1:0)-(x.primary?1:0)); calGroups.push({ isGoogle:true, emoji:inf.emoji, name:_grpLabel(k), cals:list.map(c=>mkCal(k, c.id, c.summary, (this._calColorOf(c.id)||c.backgroundColor||'#5AB98B'), !(c.accessRole==='owner'||c.accessRole==='writer'))) }); });
    // iCloud(CalDAV): 계정별 캘린더를 대상으로. calId=캘린더 URL.
    (this.state.caldavAccounts||[]).forEach(a=>{ const k='dav:'+a.id; const inf=this.acctInfo(k); const isNaver=a.provider==='naver', isWorks=a.provider==='works'; calGroups.push({ isApple:!(isNaver||isWorks), isNaver, isWorks, emoji:inf.emoji, name:_grpLabelAny(k, a.email), cals:(a.calendars||[]).filter(c=>!this.state.disabledCal[c.url]).map(c=>mkCal(k, c.url, c.name, c.color||'#3A82F7', false)) }); });
    // Notion: 쓰기 가능(=date 타입 매핑) data source만 생성 타깃으로. acctKey=accountId('ntn:...'), calId=dataSourceId.
    (this.state.notionAccounts||[]).forEach(a=>{ const k=a.id; const inf=this.acctInfo(k); const label=_grpLabelAny(k, a.email||'');
      const srcs=(this.notionSources||[]).filter(s=>s.accountId===k && s.writable!==false && s.map && s.map.date && !this.state.disabledCal[s.dataSourceId]);
      if(srcs.length) calGroups.push({ isNotion:true, emoji:inf.emoji, name:label, cals:srcs.map(s=>mkCal(k, s.dataSourceId, s.title, (this._calColorOf(s.dataSourceId)||inf.accent), false)) }); });
    const hasCalTargets = calGroups.length>0;
    if(!selCal){ for(const g of calGroups){ for(const c of g.cals){ if(!c.readonly){ selCal=c; break; } } if(selCal) break; } }
    const fColor = this.state.form ? this.state.form.color : null;
    const _fm=this.state.form||{};
    const _dows=['일','월','화','수','목','금','토'];
    const createModalSummary=core.buildCreateModalSummary(_fm, {
      selCal, acctAccent:curAcct?this.acctInfo(curAcct).accent:null, fallbackAccent:acc, eventColorHex:fColor, eventColorName:this._colorName(fColor), dowLabels:_dows,
      timeFormatter:(v)=>this.fmt(v), attendeeOpen:this.state.attOpen, memoOpen:this.state.memoOpen, editId:this.state.editId, saving:this.state.saving,
      accent:acc, snackText:this.state.snack&&this.state.snack.text, opErrorText:this.state.opError, reminderPresets:core.REMINDER_PRESETS,
      currentReminder:this.state.form?this.state.form.reminder:null, reminderLabel:this._reminderLabel(this.state.form?this.state.form.reminder:null)
    });
    const createCalendarSummary=createModalSummary.createCalendarSummary;
    const usedColAcct=core.buildUsedAccountColorMap([...(this.state.msAccounts||[]).map(a=>'m:'+a.id), ...(this.state.googleAccounts||[]).map(a=>'g:'+a.id)], (key)=>this.acctInfo(key));
    const createTimeAndColorSummary=core.buildCreateTimeAndColorSummary(_fm, this._paletteFor(_fm&&_fm.acct), usedColAcct, acc, this.state.timePickOpen, (v)=>this._hhmmToMin(v), (v)=>this.fmt(v));
    const reminderSummary=createModalSummary.reminderSummary;
    const createInteractions=core.buildCreateInteractionSummary({ timeOpts:createTimeAndColorSummary.timeOpts, eventColorPalette:createTimeAndColorSummary.eventColorPalette, reminderChoiceViews:reminderSummary.reminderChoiceViews });
    return {
      editing,
      sel,
      hasCalTargets, calGroups, selCalName:createCalendarSummary.selCalName, selCalColor:createCalendarSummary.selCalColor, calPickable:!editing,
      createColorDot:createCalendarSummary.createColorDot, createColorName:createCalendarSummary.createColorName,
      createColorValStyle: fColor ? 'color:var(--text,#2A2E3D);font-weight:700;' : 'color:var(--muted,#9AA0B0);font-weight:500;', // B-3: 미지정이면 낮춰서 '아직 안 골랐음'을 보이게
      _meetProv:this._detectMeet(this.state.form ? this.state.form.location : ''),
      createDateDisp:createModalSummary.createDateTimeDisplay.createDateDisp, createEndDateDisp:createModalSummary.createDateTimeDisplay.createEndDateDisp,
      createStartDisp:createModalSummary.createDateTimeDisplay.createStartDisp, createEndDisp:createModalSummary.createDateTimeDisplay.createEndDisp,
      startTimeOpen:createTimeAndColorSummary.startTimeOpen, endTimeOpen:createTimeAndColorSummary.endTimeOpen,
      startPillStyle:createTimeAndColorSummary.startPillStyle, endPillStyle:createTimeAndColorSummary.endPillStyle,
      timeOpts:createInteractions.timeOpts.map(opt=>({ value:opt.value, label:opt.label, cls:opt.cls, style:opt.style, sel:!!opt.sel, onClick: opt.disabled?(()=>{}):(()=>this._pickTime(this.state.timePickOpen, opt.value)) })),
      openStartTime:(e)=>{ this._setPopAnchor(e,{}); this._openTimePick('start'); }, openEndTime:(e)=>{ this._setPopAnchor(e,{}); this._openTimePick('end'); }, closeTimePick:()=>this.setState({ timePickOpen:null }),
      attendeeSummary:createModalSummary.attendeeSummary,
      createUiSummary:createModalSummary.createUiSummary,
      eventColorPalette:createInteractions.eventColorPalette.map(cc=>({ ...cc, onClick:()=>{ this._pickEventColor(cc); this.setState({colorPickOpen:false}); } })),
      colorPaletteEmpty: (createInteractions.eventColorPalette||[]).length===0, // A-7: MS 계정에 카테고리가 하나도 없으면 팔레트가 빈 배열 → 안내 문구
      clearEventColor:()=>{ this._setForm({color:null, colorId:null, categories:[]}); this.setState({colorPickOpen:false}); },
      inheritColorSel: !((this.state.form&&this.state.form.color)||null), // A-8: 색 미지정=캘린더 색 따르기 → 이 행에 선택 표시(팔레트엔 표시할 곳이 없음)
      inheritColorCls: !((this.state.form&&this.state.form.color)||null) ? 'pb-pop-sel' : '', toggleColorPick:(e)=>{ if(this.state.colorPickOpen){ this._closePop(); return; } this._setPopAnchor(e,{ colorPickOpen:true, timePickOpen:null, calPickOpen:false, remindPickOpen:false }); },
      isMsForm: String((this.state.form&&this.state.form.acct)||'').startsWith('m:'), // MS 계정이면 "새 카테고리" 생성 노출
      newCatOpen: !!this.state.newCatOpen, newCatName: this.state.newCatName||'',
      onNewCatName:(e)=>this.setState({newCatName:e.target.value}),
      toggleNewCat:()=>this.setState({newCatOpen:!this.state.newCatOpen, newCatName:''}),
      msPresets: this.MS_PRESETS.map(p=>({ ...p, onClick:()=>this._createMsCategory(p.preset) })),
      reminderOptions:reminderSummary.reminderOptions, reminderLabel:reminderSummary.reminderLabel,
      // A-10: '기본 알림'·'알림 없음'은 성격이 다르므로 구체값과 구분선으로 분리하고,
      //        '기본 알림'에는 설정에서 상속되는 실제 값을 병기한다(UI만 봐선 상속인지 직접 고른 건지 알 수 없었다).
      reminderChoices:createInteractions.reminderChoices.map((choice,i,arr)=>{
        const meta=(v)=>v==='default'||v==='none';
        const defMin=this.state.defaultAlertMin;
        const defTail=(defMin==null||defMin==='') ? '' : (' · '+core.reminderLabel(String(defMin)));
        return { ...choice,
          label: choice.value==='default' ? ('기본 알림'+defTail) : choice.label,
          selCls: choice.sel?'pb-pop-sel':'',
          sepStyle: (!meta(choice.value) && i>0 && meta(arr[i-1].value)) ? 'margin-top:5px;border-top:1px solid var(--pop-bd,#ECEEF4);' : '',
          onClick:()=>this.setState({ form:{ ...this.state.form, reminder:choice.value }, remindPickOpen:false }) };
      })
    };
  },
  _buildSidebarTodoHeaderData(acc, view, focus, y, m){
    const cnt=(k)=> String(k).startsWith('m:') ? this.msEvents.filter(e=>e.acct===k).length : (String(k).startsWith('g:') ? this.googleEvents.filter(e=>e.acct===k).length + (this.gtaskEvents||[]).filter(e=>e.acct===k).length : 0);
    const calCnt=(id)=>this.googleEvents.filter(e=>e.calendarId===id).length;
    const mkCalRow=(c)=>{ const on=!this.state.hiddenCal[c.id]; const col=this._calColorOf(c.id)||c.backgroundColor; const palette=this._palette().map(p=>({ c:p.accent, ring:(p.accent===col?'var(--text,#2A2E3D)':'transparent'), onClick:()=>this._setCalColor(c.id,p.accent) })); return { name:c.summary, count:calCnt(c.id), ...this._sbChk(on,col,false), nameColor:this._sbName(on), countColor:this._sbCount(on), onToggle:()=>this._toggleCal(c.id), colHex:col, palette, colorOpen:this.state.calColorPickFor===c.id, openColor:(e)=>{ if(e&&e.stopPropagation)e.stopPropagation(); this.setState({ calColorPickFor: this.state.calColorPickFor===c.id?null:c.id }); }, closeColor:()=>this.setState({calColorPickFor:null}), hasReset:true, resetLabel:'기본 색으로 (Google)', resetColor:(e)=>{ if(e&&e.stopPropagation)e.stopPropagation(); this._setCalColor(c.id,null); } }; };
    const calsOpen=this.state.personalCalsOpen||{};
    // MS 하위 캘린더 행(내/공유). 색은 로컬 override(_setCalColor) — 서버색 쓰기는 보류(프리셋 제한).
    const msCalCnt=(id)=>this.msEvents.filter(e=>e.calendarId===id).length;
    const mkMsCalRow=(c)=>{ const on=!this.state.hiddenCal[c.id]; const col=this._calColorOf(c.id)||c.color||'#5B9BE5'; const palette=this._palette().map(p=>({ c:p.accent, ring:(p.accent===col?'var(--text,#2A2E3D)':'transparent'), onClick:()=>this._setCalColor(c.id,p.accent) })); return { name:c.name, count:msCalCnt(c.id), ...this._sbChk(on,col,false), nameColor:this._sbName(on), countColor:this._sbCount(on), onToggle:()=>this._toggleCal(c.id), colHex:col, palette, colorOpen:this.state.calColorPickFor===c.id, openColor:(e)=>{ if(e&&e.stopPropagation)e.stopPropagation(); this.setState({ calColorPickFor: this.state.calColorPickFor===c.id?null:c.id }); }, closeColor:()=>this.setState({calColorPickFor:null}), hasReset:true, resetLabel:'기본 색으로 (Microsoft)', resetColor:(e)=>{ if(e&&e.stopPropagation)e.stopPropagation(); this._setCalColor(c.id,null); } }; };
    // Google 할 일 목록 하위 행(색 팔레트 없음 — 계정색 고정, hiddenCal['gt:'+listId] 토글 재사용)
    const gtCnt=(listId)=>(this.gtaskEvents||[]).filter(e=>e.calendarId==='gt:'+listId).length;
    // 할 일 목록 행 — 색 지정은 캘린더 행과 «같은 자리·같은 팝오버»다(제네릭 ch.* 마크업이 그대로 그린다).
    //   Tasks API 에 목록 색 필드가 없어 앱이 plan_cal_colors 에 'gt:목록id' 키로 저장한다.
    const mkGtaskListRow=(l)=>{ const cid='gt:'+l.id; const on=!this.state.hiddenCal[cid];
      const acc0=this.acctInfo('g:'+(l.accountId||'default')).accent; const col=this._calColorOf(cid)||acc0;
      const palette=this._palette().map(p=>({ c:p.accent, ring:(p.accent===col?'var(--text,#2A2E3D)':'transparent'), onClick:()=>this._setCalColor(cid,p.accent) }));
      return { name:l.title+' (할 일)', count:gtCnt(l.id), ...this._sbChk(on,col,false), nameColor:this._sbName(on), countColor:this._sbCount(on), onToggle:()=>this._toggleCal(cid), colHex:col, palette,
        colorOpen:this.state.calColorPickFor===cid,
        openColor:(e)=>{ if(e&&e.stopPropagation)e.stopPropagation(); this.setState({ calColorPickFor: this.state.calColorPickFor===cid?null:cid }); },
        closeColor:()=>this.setState({calColorPickFor:null}),
        hasReset:!!this._calColorOf(cid), resetLabel:'계정 색으로', resetColor:()=>this._setCalColor(cid,null) }; };
    const mkRow=(k)=>{ const a=this.acctInfo(k); const on=!this.state.hidden[k]; const isG=String(k).startsWith('g:'), isM=String(k).startsWith('m:');
      let kids=[], gtKids=[];
      if(isG){ kids=this.googleCalendars.filter(c=>('g:'+(c.accountId||'default'))===k && !this.state.disabledCal[c.id]);
        gtKids=(this.gtaskLists||[]).filter(l=>('g:'+(l.accountId||'default'))===k && !this.state.disabledCal['gt:'+l.id]); }
      else if(isM){ const own=(this.msCalendars||[]).filter(c=>('m:'+(c.accountId||'default'))===k && c.kind!=='group' && !this.state.disabledCal[c.id]); const grp=(this.msCalendars||[]).filter(c=>('m:'+(c.accountId||'default'))===k && c.kind==='group' && !this.state.disabledCal[c.id]); kids=own.concat(grp); }
      const kidIds=kids.map(c=>c.id).concat(gtKids.map(l=>'gt:'+l.id));
      const visN=kidIds.filter(id=>!this.state.hiddenCal[id]).length; const allOn=kidIds.length>0&&visN===kidIds.length; const anyOn=visN>0;
      const dispOn=kidIds.length?(on&&allOn):on; const dispIndet=kidIds.length?(on&&anyOn&&!allOn):false; const active=dispOn||dispIndet; // 표시상태=하위 집계
      const row={ name:a.name, isMs:isM, isGoogle:isG, isApple:false, noLogo:false, count:cnt(k), ...this._sbChk(dispOn,a.accent,dispIndet), nameColor:this._sbName(active), countColor:this._sbCount(active), childOpacity:on?'1':'0.4', onToggle:()=>this._toggleAcct(k, kidIds), hasChildren:false, showChildren:false, children:[], chevronRot:'0deg', onChevron:()=>{} };
      if(kidIds.length){ const open=!!calsOpen[k]; row.hasChildren=true; row.showChildren=open; row.chevronRot=open?'0deg':'-90deg'; row.children=kids.map(isG?mkCalRow:mkMsCalRow).concat(gtKids.map(mkGtaskListRow)); row.onChevron=(e)=>{ if(e&&e.stopPropagation) e.stopPropagation(); this.setState({ personalCalsOpen:{ ...calsOpen, [k]:!calsOpen[k] } }); }; }
      return row; };
    const icsCnt=(id)=>this.icsEvents.filter(e=>e.calendarId===id).length;
    const mkIcsRow=(s)=>{ const on=!this.state.hiddenCal[s.id]; return { name:s.name, isMs:false, isGoogle:false, isApple:false, isIcs:true, noLogo:false, count:icsCnt(s.id), ...this._sbChk(on,s.color,false), nameColor:this._sbName(on), countColor:this._sbCount(on), onToggle:()=>this._toggleCal(s.id), hasChildren:false, showChildren:false, children:[], chevronRot:'0deg', onChevron:()=>{} }; };
    // CalDAV(iCloud): 계정 행(펼침) + 하위 캘린더 행 — Google 계정 패턴 미러(마소/구글 옆, 구독 위).
    const caldavCnt=(url)=>(this.caldavEvents||[]).filter(e=>e.calendarId===url).length;
    const mkCalDavCalRow=(accountId,c)=>{ const on=!this.state.hiddenCal[c.url]; const col=c.color||'#3A82F7'; const openKey='dav:'+c.url;
      const palette=this._palette().map(p=>({ c:p.accent, ring:(p.accent===col?'var(--text,#2A2E3D)':'transparent'), onClick:()=>this.setCalDavCalColor(accountId,c.url,p.accent) }));
      return { name:c.name, count:caldavCnt(c.url), ...this._sbChk(on,col,false), nameColor:this._sbName(on), countColor:this._sbCount(on), onToggle:()=>this._toggleCal(c.url), colHex:col, palette, colorOpen:this.state.calColorPickFor===openKey, openColor:(e)=>{ if(e&&e.stopPropagation)e.stopPropagation(); this.setState({ calColorPickFor: this.state.calColorPickFor===openKey?null:openKey }); }, closeColor:()=>this.setState({calColorPickFor:null}), hasReset:false, resetLabel:'', resetColor:()=>{} }; };
    const mkCalDavAcctRow=(a)=>{ const k='dav:'+a.id; const on=!this.state.hidden[k]; const open=!!calsOpen[k]; const info=this.acctInfo(k); const isNaver=a.provider==='naver', isWorks=a.provider==='works';
      const kids=(a.calendars||[]).filter(c=>!this.state.disabledCal[c.url]); const total=kids.reduce((n,c)=>n+caldavCnt(c.url),0);
      const visN=kids.filter(c=>!this.state.hiddenCal[c.url]).length; const allOn=kids.length>0&&visN===kids.length; const anyOn=visN>0;
      const dispOn=kids.length?(on&&allOn):on; const dispIndet=kids.length?(on&&anyOn&&!allOn):false; const active=dispOn||dispIndet;
      return { name:info.name, isApple:!(isNaver||isWorks), isNaver, isWorks, isMs:false, isGoogle:false, noLogo:false, count:total, ...this._sbChk(dispOn,info.accent,dispIndet), nameColor:this._sbName(active), countColor:this._sbCount(active), childOpacity:on?'1':'0.4', onToggle:()=>this._toggleAcct(k, kids.map(c=>c.url)), hasChildren:kids.length>0, showChildren:open, chevronRot:open?'0deg':'-90deg', children:kids.map(c=>mkCalDavCalRow(a.id,c)), onChevron:(e)=>{ if(e&&e.stopPropagation) e.stopPropagation(); this.setState({ personalCalsOpen:{ ...calsOpen, [k]:!calsOpen[k] } }); } }; };
    // Notion(워크스페이스): 계정 행(펼침) + data source 하위 행 — CalDAV 패턴 미러. calId=dataSourceId.
    const notionCnt=(dsId)=>(this.notionEvents||[]).filter(e=>e.calendarId===dsId).length;
    const mkNotionCalRow=(accountId,d)=>{ const on=!this.state.hiddenCal[d.dataSourceId]; const col=this._calColorOf(d.dataSourceId)||this.acctInfo(accountId).accent||'#787774'; const openKey='ntn:'+d.dataSourceId;
      const palette=this._palette().map(p=>({ c:p.accent, ring:(p.accent===col?'var(--text,#2A2E3D)':'transparent'), onClick:()=>this._setCalColor(d.dataSourceId,p.accent) }));
      return { name:d.title, count:notionCnt(d.dataSourceId), ...this._sbChk(on,col,false), nameColor:this._sbName(on), countColor:this._sbCount(on), onToggle:()=>this._toggleCal(d.dataSourceId), colHex:col, palette, colorOpen:this.state.calColorPickFor===openKey, openColor:(e)=>{ if(e&&e.stopPropagation)e.stopPropagation(); this.setState({ calColorPickFor: this.state.calColorPickFor===openKey?null:openKey }); }, closeColor:()=>this.setState({calColorPickFor:null}), hasReset:false, resetLabel:'', resetColor:()=>{} }; };
    const mkNotionAcctRow=(a)=>{ const k=a.id; const on=!this.state.hidden[k]; const open=!!calsOpen[k]; const info=this.acctInfo(k);
      const dss=(this.notionDatabases||[]).filter(d=>d.accountId===k && !this.state.disabledCal[d.dataSourceId]); // 설정에서 '사용 안 함' 처리한 소스 제외(caldav 패턴)
      const total=dss.reduce((n,d)=>n+notionCnt(d.dataSourceId),0);
      const visN=dss.filter(d=>!this.state.hiddenCal[d.dataSourceId]).length; const allOn=dss.length>0&&visN===dss.length; const anyOn=visN>0;
      const dispOn=dss.length?(on&&allOn):on; const dispIndet=dss.length?(on&&anyOn&&!allOn):false; const active=dispOn||dispIndet;
      const custom=(this.state.acctNames||{})[k]; const nm=(custom&&custom.trim())?custom:'Notion'; // 기본 닉네임=브랜드명(Google/MS와 통일)
      return { name:nm, isApple:false, isMs:false, isGoogle:false, isNotion:true, noLogo:false, count:total, ...this._sbChk(dispOn,info.accent,dispIndet), nameColor:this._sbName(active), countColor:this._sbCount(active), childOpacity:on?'1':'0.4', onToggle:()=>this._toggleAcct(k, dss.map(d=>d.dataSourceId)), hasChildren:dss.length>0, showChildren:open, chevronRot:open?'0deg':'-90deg', children:dss.map(d=>mkNotionCalRow(k,d)), onChevron:(e)=>{ if(e&&e.stopPropagation) e.stopPropagation(); this.setState({ personalCalsOpen:{ ...calsOpen, [k]:!calsOpen[k] } }); } }; };
    const acctItems=[]; (this.state.msAccounts||[]).forEach(a=>acctItems.push(mkRow('m:'+a.id))); (this.state.googleAccounts||[]).forEach(a=>acctItems.push(mkRow('g:'+a.id))); (this.state.caldavAccounts||[]).forEach(a=>acctItems.push(mkCalDavAcctRow(a))); (this.state.notionAccounts||[]).forEach(a=>acctItems.push(mkNotionAcctRow(a)));
    const acctGroups=[ { label:'', items:acctItems } ]; // MS 그룹은 각 MS 계정의 하위 자식(내/공유 캘린더 아래)으로 표시 — 별도 묶음 아님
    if(this.state.icsSubs.length) acctGroups.push({ label:'구독', readOnly:true, items:this.state.icsSubs.map(mkIcsRow) });
    // 로컬(이 PC) 할 일 — 마감일이 달력에 나오므로 끌 자리가 있어야 한다(구글 목록은 gt: 행이 그 역할을 한다).
    //   계정이 없어 계정 행 아래 자식으로 둘 수 없으므로 «구독»처럼 독립 행으로 세운다. 있을 때만 보인다.
    if((this.localTodoEvents||[]).length){ const _lc=this.LOCAL_TODO_CAL_ID; const _on=!this.state.hiddenCal[_lc]; const _col=this._calColorOf(_lc)||acc;
      acctGroups.push({ label:'', items:[{ name:'할 일 (이 PC)', isMs:false, isGoogle:false, isApple:false, isIcs:false, noLogo:true, count:this.localTodoEvents.length,
        ...this._sbChk(_on,_col,false), nameColor:this._sbName(_on), countColor:this._sbCount(_on),
        onToggle:()=>this._toggleCal(_lc), hasChildren:false, showChildren:false, children:[], chevronRot:'0deg', onChevron:()=>{} }] }); }
    // 로컬 할 일 행 — 마감일 배지·달력 아이콘까지 포함(로직은 planb-localtodo-helpers.js).
    const rawTodos=this.state.todos; const todos=rawTodos.map(t=>this._localTodoRow(t, acc)); const doneN=rawTodos.filter(t=>t.done).length;
    const dows=['일','월','화','수','목','금','토']; let headerTitle, headerSub='', headerPill='', hasPill=false;
    if(view==='month'){ headerTitle=`${y}년 ${m+1}월`; } else if(view==='day'||view==='sbs'){ headerTitle=`${m+1}월 ${focus.getDate()}일`; headerSub=`${y}년 · ${dows[focus.getDay()]}요일`; } else { const ws=this.weekStart(focus), we=this.addDays(ws,6); headerTitle = ws.getMonth()===we.getMonth() ? `${ws.getMonth()+1}월 ${ws.getDate()}일 – ${we.getDate()}일` : `${ws.getMonth()+1}월 ${ws.getDate()}일 – ${we.getMonth()+1}월 ${we.getDate()}일`; headerSub=`${y}년`; const oneJan=new Date(y,0,1); const wn=Math.round((this.weekStart(focus)-this.weekStart(oneJan))/604800000)+1; headerPill=`${wn}주차`; hasPill=!!this.state.showWeekNum; }
    // 일뷰(day/sbs) 타이틀 옆 공휴일 알약 + 음력 풀텍스트(HOLIDAY_LUNAR_GUIDE — 텍스트만 두면 큰 제목에 묻힘)
    const hh=((view==='day'||view==='sbs') && this._holidayHeaderInfo) ? this._holidayHeaderInfo(focus) : { pill:'', hasPill:false, lunarText:'', hasLunar:false };
    return { acctGroups, rawTodos, todos, doneN, y, m, headerTitle, headerSub, headerPill, hasPill,
      holPill:hh.pill, hasHolPill:hh.hasPill, holLunarText:hh.lunarText, hasHolLunar:hh.hasLunar };
  },
  _buildCalendarChromePrepData(acc, view){
    const tb=(a)=>({bg:a?'var(--card,#fff)':'transparent',fg:a?acc:'var(--muted,#7A8092)',sh:a?'0 1px 3px rgba(28,32,56,.14)':'none'});
    const vt=(a)=>({bg:a?'var(--accent-soft,#EEF0FE)':'transparent',fg:a?acc:'var(--muted,#7A8092)',bd:a?('color-mix(in srgb, '+acc+' 40%, var(--card,#fff))'):'var(--line,#E9ECF3)'});
    const monthEventStyle=this.state.monthEventStyle||'outline';
    const monthDensity=this.state.monthDensity||'compact';   // 'compact'(조밀·기본) | 'normal'(보통) | 'auto'(주 단위 자동)
    const _mdRing=(on)=> on ? acc : 'color-mix(in srgb, var(--muted,#7A8092) 55%, var(--card,#fff))';   // 라디오 링: 선택=강조색 · 비선택=연회색
    return {
      tM:tb(view==='month'),
      tW:tb(view==='week'),
      tS:tb(view==='sbs'),
      tD:tb(view==='sbs'),   // '일' 버튼 = 나란히(sbs) 활성표시(일일뷰 대체)
      msDot:vt(monthEventStyle==='dot'),
      msOut:vt(monthEventStyle==='outline'),
      monthStyleHint:monthEventStyle==='dot'
        ? '점 + 시작시간 + 제목 — 가장 가벼움(구글식)'
        : '캘린더색 외곽선 칩 + 시작시간 — 종일(채움)과 또렷이 구분',
      mdAuto:vt(monthDensity==='auto'),
      mdNormal:vt(monthDensity==='normal'),
      mdDense:vt(monthDensity==='compact'),
      monthDensityHint:monthDensity==='normal'
        ? '여백을 넉넉히 두고 하루 4개까지 표시합니다.'
        : monthDensity==='compact'
        ? '줄간격을 좁혀 하루 6~7개까지 표시합니다.'
        : '주마다 자동 조절 — 여유로운 주는 넉넉하게, 일정 많은 주는 촘촘하게 표시합니다.',
      mdAutoOn:monthDensity==='auto', mdNormalOn:monthDensity==='normal', mdDenseOn:monthDensity==='compact',
      mdAutoRing:_mdRing(monthDensity==='auto'), mdNormalRing:_mdRing(monthDensity==='normal'), mdDenseRing:_mdRing(monthDensity==='compact'),
    };
  },
  _buildDetailSelectionData(selId){
    const dows=['일','월','화','수','목','금','토'];
    let sel=null;
    if(selId!=null){ const e=this.findEv(selId); if(e){ const c=this.acctOf(e); const d = e.realDate || new Date(); const w=dows[d.getDay()]; const ed = e.endRealDate || d; const multiDay = ed.getTime() > d.getTime(); const dateStr = multiDay ? `${d.getMonth()+1}월 ${d.getDate()}일 (${dows[d.getDay()]}) ~ ${ed.getMonth()+1}월 ${ed.getDate()}일 (${dows[ed.getDay()]})` : `${d.getFullYear()}년 ${d.getMonth()+1}월 ${d.getDate()}일 (${w})`; const rs=e.responseStatus; const rsvpS=(on,bg,bd,fg)=>on?{bg,bd,fg}:{bg:'transparent',bd:'var(--line,#E9ECF3)',fg:'var(--muted,#7A8092)'}; const accS=rsvpS(rs==='accepted','var(--ok-bg)','var(--ok-bd)','var(--ok-fg)'); const tenS=rsvpS(rs==='tentative','var(--warn-bg)','var(--warn-bd)','var(--warn-fg)'); const decS=rsvpS(rs==='declined','var(--danger-bg)','var(--danger-bd)','var(--danger-fg)'); const _ci=this._eventCalInfo(e); const _pcd=this._placeCoords()[String(e.loc||'').trim()];
      const _mi=this._meetInfo(e);                                            // 규칙1: 파생값 1회
      const _core=window.PlanBCalendarCore;
      const _locIsMeet=_core.isMeetingLocation(e.loc, _mi.url);               // 규칙2: 장소 아님 → 📍 행 생략
      const _note=_core.splitMeetingNote(e.notes);                            // 규칙3: provider 삽입 블록 분리
      const _memoOpen=this.state.detailMemoOpenId===selId;                    // 규칙4: 더보기(일정 바뀌면 자동 접힘)
      const _meetNoteOpen=this.state.detailMeetNoteOpenId===selId;
      // 규칙8: 회의·장소·알림·주최·참석자를 한 카드로 합치므로 '첫 행'이 조건에 따라 달라진다.
      //   .first 는 border-top 을 지우는 클래스라, 실제로 보이는 첫 행에만 붙여야 카드 위에 줄이 안 생긴다.
      const _hasLocRow=!!(e.loc&&e.loc.trim()) && !_locIsMeet;
      const _hasOrg=!!(e.organizer && (e.organizer.name||e.organizer.email));
      const _hasAtt=Array.isArray(e.attendees) && e.attendees.length>0;
      const _order=[]; if(_mi.isMeeting) _order.push('meet'); if(_hasLocRow) _order.push('loc');
      _order.push('rem'); if(_hasOrg) _order.push('org'); if(_hasAtt) _order.push('att');
      const _rc=(k)=> _order[0]===k ? 'ec-row first' : 'ec-row';
      sel={ title:e.title, accent:c.accent, fill:c.fill, text:c.text, emoji:c.emoji, acctName:(e.source==='ics'?(e.calName||'구독'):this.acctInfo(e.acct).name), tag:e.tag, dot:this._eventDot(e), colorName:this._colorName(e.color), hasColorName:!!this._colorName(e.color) && String(e.color||'').toLowerCase()!==String(_ci.color||'').toLowerCase(), editable:!!e.writable, canRsvp:!!e.canRsvp, accBg:accS.bg, accBd:accS.bd, accFg:accS.fg, tenBg:tenS.bg, tenBd:tenS.bd, tenFg:tenS.fg, decBg:decS.bg, decBd:decS.bd, decFg:decS.fg, dateStr, timeStr:e.allDay?'종일':`${this.fmt(e.start)} – ${this.fmt(e.end)}`, loc:e.loc||'미지정', hasLoc:!!(e.loc&&e.loc.trim()) && !_locIsMeet, locName:(_pcd&&_pcd.name)?_pcd.name:(e.loc||'미지정'), locAddr:(_pcd&&_pcd.addr)?_pcd.addr:'', hasLocAddr:!!(_pcd&&_pcd.addr), reminder: (this._isTaskEvent(e) ? '마감일에는 시각이 없어 알림을 설정할 수 없습니다' : this._reminderLabel(e.reminder)), notes: e.notes||'', hasNotes: !!(e.notes && e.notes.trim()),
              // Notion 본문 지연조회: 상세 여는 순간부터 메모 카드를 마운트(불러오는 중)해 sc-if 뒤집기 회피.
              showMemo: (!!(e.notes && e.notes.trim())) || (e.source==='notion' && !e._notionLoaded),
              notesDisplay: (e.notes && e.notes.trim()) ? _note.body : ((e.source==='notion' && !e._notionLoaded) ? '본문 불러오는 중…' : ''),
              hasMemoBody: !!(_note.body && _note.body.trim()),
              // 더보기 노출 여부는 DOM 측정 없이 추정한다(카드 폭 236px·13px 기준 한 줄 ≈ 18자).
              hasMemoMore: String(_note.body||'').split(/\r?\n/).reduce((n,l)=>n+Math.max(1,Math.ceil(l.length/18)),0) > 6,
              // 규칙4: 내부 스크롤 대신 6줄 클램프 + 더보기
              memoClamp: _memoOpen ? '' : '-webkit-line-clamp:6;-webkit-box-orient:vertical;display:-webkit-box;overflow:hidden;',
              memoMoreLabel: _memoOpen ? '접기' : '더보기',
              onToggleMemo: ()=>this.setState({ detailMemoOpenId: _memoOpen ? null : selId }),
              // 규칙3: 회의 안내 원문 접기. 구분자를 못 찾으면 meet 이 비어 토글 자체가 안 나온다(전문이 body 로 감).
              hasMeetNote: !!(_note.meet && _note.meet.trim()),
              meetNote: _note.meet,
              meetNoteOpen: _meetNoteOpen,
              meetNoteLabel: _meetNoteOpen ? '회의 안내 원문 접기' : '회의 안내 원문 보기',
              onToggleMeetNote: ()=>this.setState({ detailMeetNoteOpenId: _meetNoteOpen ? null : selId }),
              notionUrl:(e.source==='notion'?(e.url||''):''), hasNotionUrl:(e.source==='notion'&&!!e.url), onOpenNotion:()=>this._openExternalUrl(e.url), isMeeting:_mi.isMeeting, meetProvider:_mi.provider||'웹미팅', hasOrganizer: !!(e.organizer && (e.organizer.name||e.organizer.email)), organizerName: (e.organizer&&(e.organizer.name||e.organizer.email))||'', organizerEmail:(e.organizer&&e.organizer.email)||'', rsvpPending: !!e.canRsvp && rs!=='accepted' && rs!=='tentative' && rs!=='declined', rsvpAcc: rs==='accepted', rsvpTen: rs==='tentative', rsvpDec: rs==='declined', hasAttendCard: !!(e.organizer && (e.organizer.name||e.organizer.email)) || ((e.attendees||[]).some(a=>a.email&&!a.self)), attRowClass:_rc('att'), remRowClass:_rc('rem'), meetRowClass:_rc('meet'), locRowClass:_rc('loc'), orgRowClass:_rc('org'), calLabel:_ci.name, calDotColor:_ci.color, calNick:_ci.nick, isGoogle:e.source==='google'||e.source==='gtask', isMs:e.source==='ms', isApple:e.source==='caldav' && !this._isNaverAcct(e.acct) && !this._isWorksAcct(e.acct), isNaver:e.source==='caldav' && this._isNaverAcct(e.acct), isWorks:e.source==='caldav' && this._isWorksAcct(e.acct), isNotion:e.source==='notion', isIcs:e.source==='ics',
              isGtask:this._isTaskEvent(e), gtaskDone:!!e.done, gtaskLabel:e.done?'완료됨 · 되돌리기':'완료로 표시', gtaskBg:e.done?'var(--surface2,#F1F3F9)':c.accent, gtaskFg:e.done?'var(--muted,#7A8092)':'#fff',
              onGtaskToggle:()=>this._toggleTaskEvent(e),
              ...this._attendeeView(e.attendees) }; } }
    return { sel };
  },
  _buildMiniGridData({ acc, view, focus, gStart, m }){
    const miniGrid=[];
    const fwsMs=this._dayMs(this.weekStart(focus)), fweMs=fwsMs+6*86400000;
    for(let i=0;i<42;i++){
      const date=this.addDays(gStart,i); const evs=this.evForDate(date);
      const other=date.getMonth()!==m; const isT=this.sameDay(date,this.TODAY); const d=this.clone(date); const col=i%7;
      const dms=this._dayMs(date);
      const inWeek = view==='week' && dms>=fwsMs && dms<=fweMs;
      const isSel = view==='sbs' && this.sameDay(date,focus) && !isT;
      const isHol = !other && this._isHoliday && this._isHoliday(date); // 미니는 이름·음력 없이 숫자 빨강만(HOLIDAY_LUNAR_GUIDE)
      const numColor = other?'var(--muted,#C5CAD6)':(isHol?'var(--holiday,#D9607A)':date.getDay()===0?'var(--holiday,#D9607A)':date.getDay()===6?'#5B9BE5':'var(--text2,#4A4F60)');
      let numBg='transparent', numFg=numColor, numFw='500', numSize=24, numRing='none';
      if(isT){ numBg=acc; numFg='var(--today-fg,#fff)'; numFw='700';
        if(isHol){ numSize=20; numRing='0 0 0 2px var(--card,#fff), 0 0 0 3.5px var(--holiday,#D9607A)'; } } // 오늘=공휴일: accent 원+흰 간격+빨간 링(원 축소로 셀 크기 유지)
      else if(isSel){ numBg='var(--accent-soft,#EEF0FE)'; numFg=acc; numFw='700'; }
      const miniTip = this._holidayCellDeco ? this._holidayCellDeco(date, other).tip : ''; // 미니는 이름·음력 대신 호버 툴팁(시안 ③)
      miniGrid.push({ dayNum:date.getDate(), numBg, numFg, numFw, numSize, numRing, tip:miniTip,
        rowBg: inWeek?'var(--accent-soft,#EEF0FE)':'transparent',
        rowRad: inWeek?(col===0?'9px 0 0 9px':col===6?'0 9px 9px 0':'0'):'0',
        dots:evs.slice(0,3).map(e=>this.acctOf(e).accent), onClick:()=>this.setState({focus:d}) });
    }
    return miniGrid;
  }

    });
  }
  global.PlanBCalendarRegisterRenderHelpers = registerPlanBCalendarRenderHelpers;
})(window);
