// Purpose: Register extracted PlanB Calendar render view helper methods onto the main renderer Component.
(function(global){
  function registerPlanBCalendarRenderViewHelpers(Component){
    if(!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
  _renderDetailMenuView(core){
    return {
      detailMenuOpen:core.menuOpenState(this.state.detailMenuOpen),
      toggleDetailMenu:()=>this.setState({ detailMenuOpen:!this.state.detailMenuOpen }),
      closeDetailMenu:()=>this.setState({ detailMenuOpen:false }),
      menuEditSel:()=>{ this.setState({ detailMenuOpen:false }); this.openEditSel(); },
      menuDeleteSel:()=>{ this.setState({ detailMenuOpen:false }); this.deleteSel(); },
    };
  }
,  _renderWidgetLauncherView(){
    // 통합 데스크탑 위젯 하나. "위젯 사용하기" 토글: 켜면 열고(재시작 복원), 끄면 닫음.
    const core=window.PlanBCalendarCore;
    const acc=this.state.accent||'#6C63FF';
    return {
      widgetToggle:{ ...core.toggleStyle(!!this.state.widgetOn, acc), onToggle:()=>this._toggleWidget() },
      widgetBg:{ ...core.toggleStyle(!!this.state.widgetLocked, acc), onToggle:()=>this._toggleWidgetBg() },
      widgetBgA:(this.state.widgetBgA!=null?this.state.widgetBgA:86),
      onWidgetBgA:(e)=>this._setWidgetBgA(e&&e.target?e.target.value:86),
      widgetFlat:{ ...core.toggleStyle(!!this.state.widgetFlat, acc), onToggle:()=>this._setWidgetFlat(!this.state.widgetFlat) },
      widgetIsFlat:!!this.state.widgetFlat,
      widgetBgSwatches:['#FFFFFF','#F4F1EA','#EAF1F8','#EAF6EF','#F6EAF1','#3A3F4E','#2A3042','#1B1E27'].map(hex=>({ hex, sel:String(this.state.widgetBgColor||'#FFFFFF').toUpperCase()===hex.toUpperCase(), ring:String(this.state.widgetBgColor||'#FFFFFF').toUpperCase()===hex.toUpperCase()?'var(--accent,#5B6CF0)':'var(--line,#E4E7EF)', onClick:()=>this._setWidgetBgColor(hex) })),
      widgetBgColorVal:this.state.widgetBgColor||'#FFFFFF',
      onWidgetBgColorPick:(e)=>{ const v=e&&e.target?e.target.value:null; if(v) this._setWidgetBgColor(v); }, // 직접 선택(네이티브 색 피커)
      widgetOn:!!this.state.widgetOn,
      widgetKinds:[['month','월뷰'],['mini','미니캘린더'],['agenda','아젠다']].map(([k,label])=>{
        const sel=(this.state.widgetKind||'month')===k;
        return { key:k, label, sel,
          bg: sel?'var(--accent-soft,#EEF0FE)':'var(--card,#fff)',
          bd: sel?acc:'var(--line,#E4E7EF)',
          fg: sel?acc:'var(--text2,#4A4F60)',
          onClick:()=>this._setWidgetKind(k) };
      }),
    };
  }
,  _renderSearchControlView(searchOpen, searchResults){
    return {
      searchQ:this.state.searchQ,
      searchOpen,
      searchResults,
      searchEmpty:searchResults.length===0,
      onSearch:(e)=>this.setState({searchQ:e.target.value, searchIdx:-1, searchDismissed:false}), // 입력하면 다시 열림(쿼리·선택 초기화)
      onSearchFocus:()=>this.setState({searchFocused:true, searchDismissed:false}),
      onSearchBlur:()=>{ setTimeout(()=>{ this.setState({searchFocused:false}); if(this._syncDeferred){ this._syncDeferred=false; this._syncNow(); } }, 160); }, // 포커스만 해제(드롭다운은 유지) + 밀린 동기화 재개
      // 드롭다운 키보드 네비(위/아래/엔터/Esc) — 자동완성(_searchTitleKey 등)과 동일 패턴. 엔터=현재 선택(없으면 첫 결과) gotoEvent.
      onSearchKey:(e)=>{ const n=searchResults.length; if(!searchOpen||!n){ if(e.key==='Escape') this.setState({searchDismissed:true}); return; }
        const i=this.state.searchIdx;
        if(e.key==='ArrowDown'){ e.preventDefault(); this.setState({ searchIdx: i>=n-1?0:i+1 }); this._searchScrollActive(); }
        else if(e.key==='ArrowUp'){ e.preventDefault(); this.setState({ searchIdx: i<=0?n-1:i-1 }); this._searchScrollActive(); }
        else if(e.key==='Enter'){ e.preventDefault(); const r=searchResults[i<0?0:i]; if(r&&r.onClick) r.onClick(); }
        else if(e.key==='Escape'){ e.preventDefault(); this.setState({ searchDismissed:true, searchIdx:-1 }); } },
      clearSearch:()=>this.setState({searchQ:'',searchDismissed:true,searchIdx:-1}),
    };
  }
,  // 키보드로 이동한 검색 결과가 드롭다운 밖이면 스크롤해 보이게(렌더 후 실행).
   _searchScrollActive(){ setTimeout(()=>{ try{ const el=document.querySelector('.srch-active'); if(el&&el.scrollIntoView) el.scrollIntoView({block:'nearest'}); }catch(_){} }, 0); }
,  _renderContextMenuView(core, cmx, cmy){
    return {
      hasCtxMenu:!!this.state.ctxMenu,
      ctxX:cmx+'px',
      ctxY:cmy+'px',
      ctxDateLabel:this._renderCtxDateLabel(core),
      ctxNewEvent:()=>{ const cm=this.state.ctxMenu; this.openCreateAt(cm&&cm.date, cm?cm.hour:null); },
      ctxViewDay:()=>{ const cm=this.state.ctxMenu; this.setState({ view:'sbs', focus:cm?this.clone(cm.date):this.state.focus, ctxMenu:null }); },
      closeCtx:()=>this.setState({ ctxMenu:null }),
    };
  }
,  _renderSettingsAccountView({
    dvM, dvW, dvD, wsM, wsS, f24, f12,
    accentSwatches, viewToggles, alertOpts, alertToggles, shortcuts, dnd, depart, acctAlertList,
  }){
    return {
      acctUI:this._acctSettingsView(), // 재설계 계정 뷰모델(단일 객체)
      dvMonthBg:dvM.bg, dvMonthFg:dvM.fg, dvMonthBd:dvM.bd,
      dvWeekBg:dvW.bg, dvWeekFg:dvW.fg, dvWeekBd:dvW.bd,
      dvDayBg:dvD.bg, dvDayFg:dvD.fg, dvDayBd:dvD.bd,
      wsMonBg:wsM.bg, wsMonFg:wsM.fg, wsMonBd:wsM.bd,
      wsSunBg:wsS.bg, wsSunFg:wsS.fg, wsSunBd:wsS.bd,
      t24Bg:f24.bg, t24Fg:f24.fg, t24Bd:f24.bd,
      t12Bg:f12.bg, t12Fg:f12.fg, t12Bd:f12.bd,
      accentSwatches, viewToggles, alertOpts, alertToggles, shortcuts, dnd, depart, acctAlertList,
    };
  }
,  _renderThemeSettingView({ isDark, thL, thD, thS }){
    return {
      themeAttr: isDark?'dark':'light',
      thLightBg:thL.bg, thLightBd:thL.bd, thLightFg:thL.fg,
      thDarkBg:thD.bg, thDarkBd:thD.bd, thDarkFg:thD.fg,
      thSysBg:thS.bg, thSysBd:thS.bd, thSysFg:thS.fg,
      setLight:()=>this._setCfg({theme:'light'}),
      setDark:()=>this._setCfg({theme:'dark'}),
      setSystem:()=>this._setCfg({theme:'system'}),
      setMonth:()=>this._setCfg({view:'month'}),
      setWeek:()=>this._setCfg({view:'week'}),
      setSbs:()=>this._setCfg({view:'sbs'}),
      setDay:()=>this._setCfg({view:'sbs'}),   // '일' 뷰 = 캘린더별 나란히(일일뷰 대체). 구 병합 일뷰(view:'day')는 은퇴.
      setMonthStyleDot:()=>this._setCfg({monthEventStyle:'dot'}),
      setMonthStyleOutline:()=>this._setCfg({monthEventStyle:'outline'}),
      // 밀도 전환: 레인 높이가 바뀌므로 fit 재측정 필요. 설정 화면이면 monthRef 없어 no-op → 캘린더 복귀 시 렌더훅(2744행)이 재계산.
      setMonthDensityAuto:()=>{ this._setCfg({monthDensity:'auto'}); setTimeout(()=>this._measureMonth(),0); },
      setMonthDensityNormal:()=>{ this._setCfg({monthDensity:'normal'}); setTimeout(()=>this._measureMonth(),0); },
      setMonthDensityDense:()=>{ this._setCfg({monthDensity:'compact'}); setTimeout(()=>this._measureMonth(),0); },
      setMon:()=>this._setCfg({weekMon:true}),
      setSun:()=>this._setCfg({weekMon:false}),
      set24:()=>this._setCfg({t24:true}),
      set12:()=>this._setCfg({t24:false}),
    };
  }
,  _renderCalendarNavView(sessionProfile){
    return {
      goToday:()=>this.setState({focus:this.clone(this.TODAY)}),
      goPrev:()=>this._shift(-1),
      goNext:()=>this._shift(1),
      miniPrev:()=>this._shiftMonth(-1),
      miniNext:()=>this._shiftMonth(1),
      openCreate:()=>this.openCreateModal(),
      closeModal:()=>this._requestCloseSidebar(),
      ...(this._gtAcctConfirmVM ? this._gtAcctConfirmVM() : { gtAcctConfirmOn:false }), // 할 일 연결 계정 확인창 3종
      leaveConfirm:this.state.leaveConfirm, // 템플릿 노출(이거 없으면 확인창이 안 뜸)
      leaveKeep:()=>this.setState({leaveConfirm:false}),
      leaveDiscard:()=>this._closeSidebar(),
      openSettings:()=>this.setState({screen:'settings'}),
      closeSettings:()=>this.setState({screen:'calendar'}),
      menuRefresh:()=>{ this.setState({ avatarOpen:false }); this._syncNow(true); },
      syncColor: sessionProfile.sync.color,
      syncSpin: sessionProfile.sync.spin,
      syncOffline: !!sessionProfile.sync.offline,
      syncTitle: sessionProfile.sync.title || '새로고침',
    };
  }
,  _renderAvatarWindowView(sessionProfile){
    return {
      avatarOpen:this.state.avatarOpen,
      toggleAvatar:()=>this.setState({avatarOpen:!this.state.avatarOpen}),
      closeAvatar:()=>this.setState({avatarOpen:false}),
      avatarName:sessionProfile.avatarName,
      avatarEmail:sessionProfile.avatarEmail,
      menuSettings:()=>this.setState({avatarOpen:false, screen:'settings'}),
      menuAbout:()=>this.setState({avatarOpen:false, aboutOpen:true}),
      menuTour:()=>this._tourStart(),
      aboutOpen:this.state.aboutOpen,
      appVersion:this.state.appVersion, // 템플릿 노출(이거 없으면 정보창 버전이 빈칸)
      closeAbout:()=>this.setState({aboutOpen:false}),
      winMin:()=>{ if(window.electronAPI) window.electronAPI.minimize(); },
      winMax:()=>{ if(window.electronAPI) window.electronAPI.maximize(); },
      winClose:()=>{ if(window.electronAPI) window.electronAPI.close(); },
    };
  }
,  _renderCreateModalFieldView({
    createUiSummary, attendeeSummary, openStartTime, openEndTime, closeTimePick,
    createDateDisp, createEndDateDisp, createStartDisp, createEndDisp,
    startTimeOpen, endTimeOpen, startPillStyle, endPillStyle,
    timeOpts, reminderLabel, reminderChoices,
  }){
    const _acctOff = !!(this.state.form && !this._acctAlertOn(this.state.form.acct)); // 계정별 알림 꺼진 계정 → 알림 선택 비활성·'계정 알람 꺼짐' 표기
    return {
      form:this.state.form,
      createDateDisp, createEndDateDisp, createStartDisp, createEndDisp,
      createAllDay:createUiSummary.createAllDay,
      startTimeOpen, endTimeOpen, startPillStyle, endPillStyle, timeOpts,
      openStartTime, openEndTime, closeTimePick,
      showAtt:createUiSummary.showAtt,
      showMemo:createUiSummary.showMemo,
      attCountLabel:createUiSummary.attCountLabel,
      showAttAdd:createUiSummary.showAttAdd,
      showMemoAdd:createUiSummary.showMemoAdd,
      notAllDay:createUiSummary.notAllDay,
      // 일시 한 줄 표기용: 종료 날짜가 시작과 다르면 종료쪽 날짜 표시, "~"는 종일-같은날이 아닐 때만.
      dtMultiDay: !!(this.state.form && this.state.form.endDate && this.state.form.endDate!==this.state.form.date),
      dtSameDay: !(this.state.form && this.state.form.endDate && this.state.form.endDate!==this.state.form.date),
      dtShowTilde: !((this.state.form && this.state.form.allDay) && !(this.state.form && this.state.form.endDate && this.state.form.endDate!==this.state.form.date)),
      reminderLabel: _acctOff ? '계정 알람 꺼짐' : reminderLabel, reminderChoices,
      reminderPickable: !_acctOff, reminderDisabled: _acctOff, reminderRvStyle: _acctOff ? 'cursor:default;color:var(--muted,#9AA0B0);' : 'cursor:pointer;',
      remindPickOpen: _acctOff ? false : this.state.remindPickOpen,
      toggleRemindPick: _acctOff ? ()=>{} : (e)=>{ if(this.state.remindPickOpen){ this._closePop(); return; } this._setPopAnchor(e,{ remindPickOpen:true, timePickOpen:null, calPickOpen:false, colorPickOpen:false }); },
      closeRemindPick:()=>this.setState({ remindPickOpen:false }),
      openAtt:()=>this.setState({ attOpen:true }),
      openMemo:()=>this.setState({ memoOpen:true }),
      createAttendees:attendeeSummary.attendees.map(a=>({ ...a, onRemove:()=>this._removeAttendee(a.email) })),
      stopTip:(e)=>{ try{ e.stopPropagation(); }catch(_){} },  // B-4: ⓘ 클릭이 행 클릭(openAtt)까지 번지면 상태가 바뀌며 ⓘ 가 사라진다
      attendeeInput:(this.state.form?this.state.form.attendeeInput:'')||'',
      onAttendeeInput:(e)=>{ const v=e.target.value; this._setForm({attendeeInput:v}); this._searchEmail(v); },
      onAttendeeKey:(e)=>this._onEmailKey(e),
      addAttendee:()=>this._addAttendee(),
      onAttendeeBlur:()=>{ this._addAttendee(); setTimeout(()=>this._closeEmailSug(),150); }, // 포커스 벗어나면 입력분 추가 + 이메일 자동완성 닫기
      emailSugOpen: !!this.state.emailSugOpen,
      emailSug: (this.state.emailSug||[]).map((v,i)=>({ v, bg:(i===this.state.emailSugIdx)?'var(--surface2,#F4F6FB)':'transparent', onPick:(e)=>{ if(e&&e.preventDefault) e.preventDefault(); this._pickEmail(v); }, onHover:()=>{ if(this.state.emailSugIdx!==i) this.setState({emailSugIdx:i}); } })),
      onFormTitle:(e)=>{ const v=e.target.value; this._setForm({title:v}); this._searchTitle(v); },
      onTitleKey:(e)=>this._onTitleKey(e),
      onTitleBlur:()=>setTimeout(()=>this._closeTitleSug(),150), // 포커스 벗어나면 제목 자동완성 닫기(150ms=항목 클릭 선택 여유)
      titleSugOpen: !!this.state.titleSugOpen,
      titleSug: (this.state.titleSug||[]).map((v,i)=>({ v, bg:(i===this.state.titleSugIdx)?'var(--surface2,#F4F6FB)':'transparent', onPick:(e)=>{ if(e&&e.preventDefault) e.preventDefault(); this._pickTitle(v); }, onHover:()=>{ if(this.state.titleSugIdx!==i) this.setState({titleSugIdx:i}); } })),
      onFormDate:(e)=>{ const v=e.target.value; const f=this.state.form||{}; const patch={date:v}; if(!f.endDate || f.endDate < v) patch.endDate=v; this._setForm(patch); },
      openPicker:(e)=>{ const i=e.currentTarget&&e.currentTarget.querySelector&&e.currentTarget.querySelector('input'); if(!i) return; try{ i.showPicker(); }catch(_){ try{ i.focus(); i.click(); }catch(__){} } },
      onFormEndDate:(e)=>{ let v=e.target.value; const f=this.state.form||{}; if(f.date && v && v<f.date) v=f.date; this._setForm({endDate:v}); }, // 종료가 시작보다 빠르면 시작으로 보정
      createShowEndDate:createUiSummary.createShowEndDate,
      createDateLabel:createUiSummary.createDateLabel,
      onFormStart:(e)=>this._setForm({startTime:e.target.value}),
      onFormEnd:(e)=>this._setForm({endTime:e.target.value}),
      onFormLoc:(e)=>{ const v=e.target.value; this._setForm({location:v, locAddr:''}); this._searchLoc(v); },
      onLocKey:(e)=>this._onLocKey(e),
      // ⚠️ 제안 항목은 «onMouseDown» 으로 고른다(마크업). click 은 input 의 blur 뒤에 오는데,
      //   그 사이에 재렌더가 끼면(장소는 250ms 뒤 카카오 응답이 목록을 통째로 갈아끼운다) 클릭 대상
      //   노드가 바뀌어 click 이 «아예 발화하지 않는다» — 목록을 눌러도 선택이 안 되던 원인이다.
      //   mousedown 은 blur 보다 먼저이고 preventDefault 로 포커스도 지켜 이어서 타이핑할 수 있다.
      //   (할 일 추가 대상 칩이 같은 이유로 이미 mousedown 을 쓴다.)
      onLocBlur:()=>setTimeout(()=>this._closeLocSug(),150), // 포커스 벗어나면 장소 자동완성 닫기
      hasLocAddr: !!(this.state.form && this.state.form.locAddr),
      locSugOpen: !!this.state.locSugOpen,
      locSug: (this.state.locSug||[]).map((s,i)=>({ name:s.name, address:s.address, recent:!!s.recent, bg:(i===this.state.locSugIdx)?'var(--surface2,#F4F6FB)':'transparent', onPick:(e)=>{ if(e&&e.preventDefault) e.preventDefault(); this._pickLocSug(s); }, onHover:()=>{ if(this.state.locSugIdx!==i) this.setState({locSugIdx:i}); } })),
      onFormNotes:(e)=>this._setForm({notes:e.target.value}),
      onFormNotesInput:(e)=>this._notesInput(e),
      onFormReminder:(e)=>this._setForm({reminder:e.target.value}),
      toggleAllDay:()=>{ this._setForm({allDay:!this.state.form.allDay}); if(this.state.timePickOpen) this.setState({timePickOpen:null}); },
      createShowTime:createUiSummary.createShowTime,
      createAllDayTrack:createUiSummary.allDayVisuals.track,
      createAllDayKnob:createUiSummary.allDayVisuals.knob,
      createTitle:createUiSummary.createTitle,
      saveLabel:createUiSummary.saveLabel,
      cancelW:createUiSummary.cancelW,   // 규칙6: 편집(삭제 버튼 있음) 70 / 새 일정 84
    };
  }
,  _renderCreateModalActionView(){
    return {
      saveEvent:()=>this.saveEvent(),
      deleteSel:()=>this.deleteSel(),
      openEditSel:()=>this.openEditSel(),
      rsvpAccept:()=>this.respondToSel('accepted'),
      rsvpTentative:()=>this.respondToSel('tentative'),
      rsvpDecline:()=>this.respondToSel('declined'),
      joinSel:()=>this.joinVideo(this.state.selId),
    };
  }
,  _renderNotificationToastView({ notifSummary, notifList, notifTabs, notifEmpty, toastList, toastMore, soon }){
    return {
      notifOpen:this.state.notifOpen,
      toggleNotif:()=>this.setState({notifOpen:!this.state.notifOpen}),
      closeNotif:()=>this.setState({notifOpen:false}),
      notifUnread:notifSummary.unread,
      hasUnread:notifSummary.hasUnread,
      notifBadge:notifSummary.badge,
      notifList,
      notifTabs,
      notifEmpty,
      notifCountLabel:notifSummary.countLabel,
      markAllRead:()=>this.markAllRead(),
      toastList,
      toastMore,
      soon,
      hasSoon:!!soon,
    };
  }
,  _buildRenderTsPeek(core){
    const tp=this.state.tsPeek;
    if(!tp) return { ...core.emptyTsPeek(), onClose:()=>{} };
    const W=236, vw=(typeof window!=='undefined'?window.innerWidth:1280), vh=(typeof window!=='undefined'?window.innerHeight:800);
    const pos=core.tsPeekPosition(tp, vw, vh, W);
    const items=(tp.items||[]).map(it=>({ ...it, onClick:()=>{ this.setState({tsPeek:null}); if(it.onClick) it.onClick(); } }));
    return { ...core.buildTsPeekView(tp, pos.x, pos.y, items), onClose:()=>this.setState({tsPeek:null}) };
  }
,  _renderTourView(tour){
    return {
      tourWelcome: !!tour && tour.mode==='welcome',
      tourCoach: !!tour && tour.mode==='coach',
      tourFinish: !!tour && tour.mode==='finish',
      tourTitle: tour&&tour.title||'',
      tourDesc: tour&&tour.desc||'',
      tourShowArrows: !!(tour&&tour.showArrows),
      tourLast: !!(tour&&tour.last),
      tourDots: tour&&tour.dots||[],
      tourHasSpot: !!(tour&&tour.hasSpot),
      tourNoSpot: !!(tour&&tour.mode==='coach'&&!tour.hasSpot),
      tourSpotX: tour&&tour.spotX||'0px',
      tourSpotY: tour&&tour.spotY||'0px',
      tourSpotW: tour&&tour.spotW||'0px',
      tourSpotH: tour&&tour.spotH||'0px',
      tourTipX: tour&&tour.tipX||'0px',
      tourTipY: tour&&tour.tipY||'0px',
      tourStartBtn:()=>this._tourNext(),
      tourSkip:()=>this._tourEnd(),
      tourNext:()=>this._tourNext(),
      tourYes:()=>this._tourEnd(true),
      tourNo:()=>this._tourEnd(),
    };
  }
,  _renderTodoHeaderView(sidebarTodoHeaderPrep){
    const { doneN, rawTodos, y, m, headerTitle, headerSub, headerPill, hasPill, holPill, hasHolPill, holLunarText, hasHolLunar } = sidebarTodoHeaderPrep;
    const acc=this._accent ? this._accent() : (this.state.accent||'#5B6CF0');
    const gvm=this._todoPanelVM ? this._todoPanelVM(acc) : { gtasksMode:false, gtasksLocalMode:true, gtaskSections:[] };
    // 전환 중에는 「N개 남음」 자리를 그대로 빌려 쓴다 — 새 표면을 만들지 않는다.
    const _remain = rawTodos.length - doneN;
    return {
      todoCount: gvm.gtHeadNote || (gvm.gtasksMode ? gvm.gtasksRemainCount : `${_remain}개 남음`),
      miniTitle:`${y}년 ${m+1}월`,
      newTodo:this.state.newTodo,
      onNewTodo:(e)=>this.setState({ newTodo:e.target.value }),
      onNewTodoKey:(e)=>{ if(e.key==='Enter'){ e.preventDefault(); this.addTodo(); } },
      addTodo:()=>this.addTodo(),
      headerTitle, headerSub, headerPill, hasPill,
      holPill, hasHolPill, holLunarText, hasHolLunar,
      ...gvm,
    };
  }
,  _renderCalendarShellView(workspace){
    const { acc, accCheckL, accCheckD, screen, view, calendarFramePrep, sidebarTodoHeaderPrep, calendarChromePrep } = workspace;
    const a=this._hexToRgb(acc);
    const {
      dowLabels, columns,
      hasAllDay, allDayBars, allDayBandH,
      timeLabels, monthWeeks, miniGrid,
      wkShowNow, wkNowMin, wkNowLabelTop,
    } = calendarFramePrep;
    const { acctGroups, todos } = sidebarTodoHeaderPrep;
    const { monthStyleHint, mdAutoOn, mdNormalOn, mdDenseOn, mdAutoRing, mdNormalRing, mdDenseRing } = calendarChromePrep;
    return {
      ...this._renderTodoHeaderView(sidebarTodoHeaderPrep),
      acc,
      accCheckL, accCheckD,   // 루트 div 인라인 --accent-check-l/d 로 나간다. 여기 빠지면 CSS 폴백(#5B6CF0)만 남아 강조색을 안 따라간다.
      scrollRef:this.scrollRef,
      mainRef:this.mainRef,
      monthRef:this.monthRef,
      gridRef:this.gridRef,
      dragFill:'rgba('+a[0]+','+a[1]+','+a[2]+',0.16)',
      isCalendar: screen==='calendar',
      isSettings: screen==='settings',
      dowLabels, columns, hasAllDay, allDayBars, allDayBandH, timeLabels,
      wkShowNow, wkNowMin, wkNowLabelTop,
      gridHeight:(this.DAY_END-this.DAY_START)*60,
      monthWeeks, miniGrid, acctGroups, todos,
      ...this._buildColorFilterView(),
      isTimeGrid: view!=='month' && view!=='sbs',
      isMonth: view==='month',
      isSbs: view==='sbs',
      ...(view==='sbs' ? this._buildSbsData(this.state.focus)
        : { sbsEmpty:false, hasSbsCols:false, sbsCols:[], sbsColCount:0, sbsTimeLabels:[], sbsGridHeight:(this.DAY_END-this.DAY_START)*60 }),
      monthStyleHint,
      mdAutoOn, mdNormalOn, mdDenseOn, mdAutoRing, mdNormalRing, mdDenseRing,
    };
  }
,  _renderCalendarChromeView({ msDot, msOut, mdAuto, mdNormal, mdDense, tM, tW, tS, tD, modal, sel, reminderOptions }){
    const dm=this.state.detailMap;
    const dmReady=!!(dm&&dm.status==='ready');
    return {
      msDotBg:msDot.bg, msDotFg:msDot.fg, msDotBd:msDot.bd,
      msOutBg:msOut.bg, msOutFg:msOut.fg, msOutBd:msOut.bd,
      mdAutoBg:mdAuto.bg, mdAutoFg:mdAuto.fg, mdAutoBd:mdAuto.bd,
      mdNormalBg:mdNormal.bg, mdNormalFg:mdNormal.fg, mdNormalBd:mdNormal.bd,
      mdDenseBg:mdDense.bg, mdDenseFg:mdDense.fg, mdDenseBd:mdDense.bd,
      tabMonthBg:tM.bg, tabMonthFg:tM.fg, tabMonthSh:tM.sh,
      tabWeekBg:tW.bg, tabWeekFg:tW.fg, tabWeekSh:tW.sh,
      tabSbsBg:tS.bg, tabSbsFg:tS.fg, tabSbsSh:tS.sh,
      tabDayBg:tD.bg, tabDayFg:tD.fg, tabDaySh:tD.sh,
      modalOpen: modal!=null && this.state.screen==='calendar', // 상세/새일정 사이드바는 캘린더 화면에서만(설정 화면에선 숨김)
      modalDetail: modal==='detail',
      modalCreate: modal==='create',
      sel,
      detailMapVisible:!!dm,
      detailMapLoading:!!(dm&&dm.status==='loading'),
      detailMapReady:dmReady,
      detailMapLabel:(dm&&dm.label)||'',
      detailMapTiles:(dm&&dm.tiles)||[],
      detailMapPinLeft:(dm&&dm.pinLeft)||'220px',
      detailMapPinTop:(dm&&dm.pinTop)||'82px',
      detailMapLabelTransform:(dm&&dm.labelBelow)?'translate(-50%,9px)':'translate(-50%,calc(-100% - 32px))',
      detailMapScalePx:(dm&&dm.scalePx)||0,
      detailMapScaleLabel:(dm&&dm.scaleLabel)||'',
      // 다크 지도(테마 연동) 대비 손질: 축척 글씨/그림자 · 상단 그라디언트
      detailMapScaleColor:this.state.theme==='dark'?'#EAECF3':'#2A2E3D',
      detailMapScaleShadow:this.state.theme==='dark'?'0 1px 2px rgba(0,0,0,.9),0 0 4px rgba(0,0,0,.9)':'0 1px 2px rgba(255,255,255,.95),0 0 3px rgba(255,255,255,.95)',
      detailMapOverlay:this.state.theme==='dark'?'linear-gradient(180deg,rgba(0,0,0,0),rgba(0,0,0,.06))':'linear-gradient(180deg,rgba(0,0,0,.03),rgba(0,0,0,.16))',
      detailMapHasRoute:!!(dm&&dm.hasRoute),
      detailMapRoutePts:(dm&&dm.routePts)||'',
      detailMapRouteSegs:(dm&&dm.routeSegs)||[],
      detailMapHasSegs:!!(dm&&dm.routeSegs&&dm.routeSegs.length),
      detailMapNoSegs:!(dm&&dm.routeSegs&&dm.routeSegs.length),
      detailMapStartLeft:(dm&&dm.startLeft)||'0px',
      detailMapStartTop:(dm&&dm.startTop)||'0px',
      detailMapRouteTime:(dm&&dm.routeInfo)?this._fmtDur(dm.routeInfo.duration):'',
      detailMapRouteDist:(dm&&dm.routeInfo)?this._fmtDist(dm.routeInfo.distance):'',
      detailMapHasTaxi:!!(dm&&dm.routeInfo&&dm.routeInfo.taxi),
      detailMapTaxiFare:(dm&&dm.routeInfo&&dm.routeInfo.taxi)?this._fmtWon(dm.routeInfo.taxi):'',
      openDetailMap:()=>this._openDetailMap(),
      mapDragStart:(e)=>this._mapDragStart(e),
      reminderOptions,
    };
  }
,  _renderCreateCalendarPickerView({ editing, hasCalTargets, selCalName, selCalColor, calGroups, calPickable, createColorDot, createColorName, createColorValStyle, eventColorPalette, clearEventColor, toggleColorPick, inheritColorSel, inheritColorCls, colorPaletteEmpty, _meetProv }){
    return {
      calGroups,
      hasCalTargets,
      createAcctsEmpty:!hasCalTargets,
      selCalName,
      selCalColor,
      calPickable,
      calPickOpen:this.state.calPickOpen,
      toggleCalPick:(e)=>{ if(editing) return; if(this.state.calPickOpen){ this._closePop(); return; } this._setPopAnchor(e,{ calPickOpen:true, timePickOpen:null, colorPickOpen:false, remindPickOpen:false }); },
      closeCalPick:()=>this.setState({calPickOpen:false}),
      createColorDot,
      createColorName,
      createColorValStyle,
      eventColorPalette,
      clearEventColor,
      toggleColorPick,
      inheritColorSel, inheritColorCls, colorPaletteEmpty, // A-7·A-8 — 이 경유 함수는 넘길 키를 명시적으로 골라 받는다. 빠지면 마크업까지 안 가고 조용히 사라진다.

      colorPickOpen:this.state.colorPickOpen,
      hasCreateMeet:!!_meetProv,
      noCreateMeet:!_meetProv,
      createMeetProvider:_meetProv||'',
    };
  }
,  _renderWidgetDayPeekView({ dayPeek, wMini, wCal, wTodo, leftOpen, widgetRows, sidebarWpx, sidebarHandleLeft, sidebarResizeStart }){
    return {
      wMini, wCal, wTodo, leftOpen, widgetRows,
      sidebarWpx, sidebarHandleLeft, sidebarResizeStart,
      toggleLeft:()=>this._setCfg({ leftPanelOpen:!(this.state.leftPanelOpen!==false) }),
      dayPeek,
      hasDayPeek:!!dayPeek,
    };
  }
,  _renderDragMenuView(dmx, dmy){
    return {
      hasDragMenu:!!this.state.dragMenu,
      dragMenuX:dmx+'px',
      dragMenuY:dmy+'px',
      dragMenuLabel:this.state.dragMenu?this.state.dragMenu.label:'',
      dragNewEvent:()=>this._dragNewEvent(),
      closeDragMenu:()=>this.setState({ dragMenu:null }),
    };
  }
,  _renderSettingsTabView({ settingsTab, tabAccounts, tabGeneral, tabAppearance, tabWidgets, tabAlerts, tabProxy, tabInfo }){
    return {
      tabAccounts, tabGeneral, tabAppearance, tabWidgets, tabAlerts, tabProxy, tabInfo,
      stAccounts:settingsTab==='accounts',
      stGeneral:settingsTab==='general',
      stAppearance:settingsTab==='appearance',
      stWidgets:settingsTab==='widgets',
      stAlerts:settingsTab==='alerts',
      stProxy:settingsTab==='proxy',
      stInfo:settingsTab==='info',
      openWebsite:()=>this._openExternalUrl('https://planb-calendar.co.kr/'),
    };
  }
,  _renderFinalStatusControlView({ createUiSummary, sessionProfile }){
    return {
      hasSnack:createUiSummary.snackBanner.has,
      snackText:createUiSummary.snackBanner.text,
      ...this._renderAvatarWindowView(sessionProfile),
      connectGoogle:()=>this.connectGoogle(),
      opError: createUiSummary.opErrorBanner.text,
      hasOpError: createUiSummary.opErrorBanner.has,
    };
  }
,  _renderSettingsWorkspaceView(workspace){
    const { settingsWorkspacePrep } = workspace;
    const {
      settingsTab, tabAccounts, tabGeneral, tabAppearance, tabWidgets, tabAlerts, tabProxy, tabInfo,
      dvM, dvW, dvD, wsM, wsS, f24, f12,
      accentSwatches, viewToggles, alertOpts, alertToggles, shortcuts, dnd, depart, acctAlertList,
      tg,
      isDark, thL, thD, thS,
      sessionProfile,
      createUiSummary,
    } = settingsWorkspacePrep;
    return {
      ...this._renderSettingsTabView({ settingsTab, tabAccounts, tabGeneral, tabAppearance, tabWidgets, tabAlerts, tabProxy, tabInfo }),
      ...(this._renderProxySettingsView ? this._renderProxySettingsView() : {}),
      ...this._renderSettingsAccountView({
        dvM, dvW, dvD, wsM, wsS, f24, f12,
        accentSwatches, viewToggles, alertOpts, alertToggles, shortcuts, dnd, depart, acctAlertList,
      }),
      autoLaunchToggle:{ ...tg(this.state.autoLaunch), onToggle:()=>this._toggleAutoLaunch() },
      // 공휴일·음력 표시(달력 장식) — HOLIDAY_LUNAR_GUIDE §6
      holidayToggle:{ ...tg(this.state.showHolidays), onToggle:()=>this.setShowHolidays(!this.state.showHolidays) },
      lunarToggle:{ ...tg(this.state.showLunar), onToggle:()=>this.setShowLunar(!this.state.showLunar) },
      lunarDailyToggle:{ ...tg(!!this.state.showLunarDaily), onToggle:()=>this.setShowLunarDaily(!this.state.showLunarDaily) },
      showLunarOn:!!this.state.showLunar,
      holidaySource:this._holidaySourceView ? this._holidaySourceView() : { name:'', onOpen:()=>{} },
      // 구글 색 별명 편집은 설정 › 계정 › Google 편집 팝오버로 이관(planb-settings-accounts-helpers.js)
      originText:this._originDisplay(),
      originSugOpen:!!this.state.originSugOpen && (this.state.originSug||[]).length>0,
      originHasSaved:!!this.state.originPlace,
      originSavedAddr:(this.state.originPlace&&this.state.originPlace.addr)||'',
      onOriginInput:(e)=>{ const v=e.target.value; this.setState({originText:v}); this._searchOrigin(v); },
      onOriginKey:(e)=>this._onOriginKey(e),
      onOriginClear:()=>this._clearOrigin(),
      originSug:(this.state.originSug||[]).map((s,i)=>({ name:s.name, address:s.address, bg:(i===this.state.originSugIdx)?'var(--surface2,#F4F6FB)':'transparent', onPick:(e)=>{ if(e&&e.preventDefault) e.preventDefault(); this._pickOrigin(s); }, onHover:()=>{ if(this.state.originSugIdx!==i) this.setState({originSugIdx:i}); } })),
      ...this._renderThemeSettingView({ isDark, thL, thD, thS }),
      ...this._renderCalendarNavView(sessionProfile),
      ...this._renderFinalStatusControlView({ createUiSummary, sessionProfile }),
    };
  }
,  _renderOverlayWorkspaceView(workspace){
    const { core, acc, settingsWorkspacePrep, overlayWorkspacePrep } = workspace;
    const { wMini, wCal, wTodo, leftOpen, widgetRows, sidebarWpx, sidebarHandleLeft, sidebarResizeStart } = settingsWorkspacePrep;
    const {
      notifSummary, notifList, notifTabs, notifEmpty, toastList, toastMore, soon,
      dayPeek,
      searchOpen, searchResults,
      cmx, cmy, dmx, dmy,
      tour,
    } = overlayWorkspacePrep;
    return {
      ...this._renderNotificationToastView({
        notifSummary,
        notifList, notifTabs, notifEmpty, toastList, toastMore, soon,
      }),
      ...this._renderWidgetDayPeekView({ dayPeek, wMini, wCal, wTodo, leftOpen, widgetRows, sidebarWpx, sidebarHandleLeft, sidebarResizeStart }),
      ...this._renderWidgetLauncherView(),
      hasTsPeek:!!this.state.tsPeek,
      tsPeek:this._buildRenderTsPeek(core),
      ...this._renderSearchControlView(searchOpen, searchResults),
      ...this._renderContextMenuView(core, cmx, cmy),
      ...this._evtMenuView(),
      ...this._renderDragMenuView(dmx, dmy),
      ...this._renderDragMoveView(),
      ...this._renderTourView(tour),
      ...(this._popoverView ? this._popoverView() : {}), // 공용 팝오버(4종) 컨테이너·배치·닫기
    };
  }
,  _renderModalWorkspaceView(workspace){
    const { core, modal, calendarChromePrep, createModalPrep } = workspace;
    const { msDot, msOut, mdAuto, mdNormal, mdDense, tM, tW, tS, tD } = calendarChromePrep;
    const {
      sel, reminderOptions,
      editing, hasCalTargets, selCalName, selCalColor, calGroups, calPickable,
      createColorDot, createColorName, createColorValStyle, eventColorPalette, clearEventColor, toggleColorPick, inheritColorSel, inheritColorCls, colorPaletteEmpty, _meetProv,
      createUiSummary, attendeeSummary,
      openStartTime, openEndTime, closeTimePick,
      createDateDisp, createEndDateDisp, createStartDisp, createEndDisp,
      startTimeOpen, endTimeOpen, startPillStyle, endPillStyle,
      timeOpts, reminderLabel, reminderChoices,
    } = createModalPrep;
    return {
      ...this._evHoverView(),   // 카드 hover 미리보기 팝오버(OVERLAP_UX_GUIDE §hover)
      editing,   // 규칙6: 편집 모드에서만 푸터에 삭제 버튼
      ...this._renderCalendarChromeView({ msDot, msOut, mdAuto, mdNormal, mdDense, tM, tW, tS, tD, modal, sel, reminderOptions }),
      ...this._renderCreateCalendarPickerView({ editing, hasCalTargets, selCalName, selCalColor, calGroups, calPickable, createColorDot, createColorName, createColorValStyle, eventColorPalette, clearEventColor, toggleColorPick, inheritColorSel, inheritColorCls, colorPaletteEmpty, _meetProv }),
      ...this._renderCreateModalFieldView({ createUiSummary, attendeeSummary, openStartTime, openEndTime, closeTimePick, createDateDisp, createEndDateDisp, createStartDisp, createEndDisp, startTimeOpen, endTimeOpen, startPillStyle, endPillStyle, timeOpts, reminderLabel, reminderChoices }),
      ...this._renderCreateModalActionView(),
      ...this._renderDetailMenuView(core),
      ...this._renderEventDetailPanelView(),
    };
  }
,  _renderWorkspaceView(workspace){
    return {
      stopProp:(e)=>{ if(e&&e.stopPropagation) e.stopPropagation(); },
      ...this._renderCalendarShellView(workspace),
      ...this._renderModalWorkspaceView(workspace),
      ...this._renderOverlayWorkspaceView(workspace),
      ...this._renderSettingsWorkspaceView(workspace),
      ...this._updateBannerView(),   // 자동 업데이트 준비됨 안내창
      ...this._whatsNewView(),       // 업데이트 후 "새로워졌어요" 토스트
    };
  }
    });
  }
  global.PlanBCalendarRegisterRenderViewHelpers = registerPlanBCalendarRenderViewHelpers;
})(window);
