// Purpose: Extend PlanBCalendarCore with settings, account, alert, and widget helpers split out from planb-core.js.
(function(global){
  const PlanBCalendarCore = global.PlanBCalendarCore;
  Object.assign(PlanBCalendarCore, {
    buildSettingsTabView(tabKey, activeTabKey, accent){
      const active=activeTabKey===tabKey;
      return {
        bg:active?'var(--accent-soft,#EEF0FE)':'transparent',
        fg:active?accent:'var(--text2,#5A6072)'
      };
    },
    buildSettingsTabs(activeTabKey, accent, tabKeys){
      return (tabKeys||[]).map(tabKey=>({
        key:tabKey,
        ...PlanBCalendarCore.buildSettingsTabView(tabKey, activeTabKey, accent)
      }));
    },
    buildAccountColorOption(accentHex, currentAccent, usedBy){
      const sel=currentAccent===accentHex;
      return {
        c:accentHex,
        sel,
        ring:(sel?'var(--text,#2A2E3D)':'var(--line,#E9ECF3)'),
        used:!!usedBy[accentHex] && !sel,
        usedEmoji:usedBy[accentHex]||''
      };
    },
    buildAccountRowView(account, info, customized, nickSet, providerNameMap, providerMonoMap, accountNames){
      const providerLabel=providerNameMap[account.provider];
      const storedName=(account.key in (accountNames||{})) ? accountNames[account.key] : '';
      return {
        sub:(account.email ? (account.email+' · ') : '')+'일정 '+account.count+'개',
        tileBg: customized ? info.fill : 'var(--surface2,#F1F3F9)',
        emojiDisp: customized ? info.emoji : providerMonoMap[account.provider],
        dot:info.accent,
        nick: nickSet ? storedName : providerLabel,
        nickColor: nickSet ? 'var(--text,#2A2E3D)' : 'var(--muted,#9499AB)',
        showNudge: !customized,
        providerName: providerLabel,
        nickPlaceholder: providerLabel,
        nameVal: storedName
      };
    },
    buildAccountSettingsRowSummary(account, info, accountNames, accountEmojis, accountColors, providerNameMap, providerMonoMap, usedBy, paletteDefs, accent){
      const nickSet=(account.key in (accountNames||{})) && String(accountNames[account.key]).trim()!=='';
      const customized=nickSet || (account.key in (accountEmojis||{})) || (account.key in (accountColors||{}));
      return {
        nickSet,
        customized,
        paletteViews:(paletteDefs||[]).map(p=>PlanBCalendarCore.buildAccountColorOption(p.accent, info.accent, usedBy)),
        rowView:PlanBCalendarCore.buildAccountRowView(account, info, customized, nickSet, providerNameMap, providerMonoMap, accountNames),
        transparent: info.transparent===true,
        transparentRing: info.transparent===true ? accent : 'var(--line,#E9ECF3)'
      };
    },
    buildAccountGroup(label, accounts){
      return { label, accounts };
    },
    accountSettingsEmpty(msConnected, googleConnected){
      return !msConnected && !googleConnected;
    },
    connectButtonLabel(provider, loading){
      if(provider==='ms') return loading ? '연결 중…' : '＋ Microsoft 365 연결';
      return loading ? '연결 중…' : '＋ Google 연결';
    },
    buildDefaultAlertOption(optionMinute, currentMinute, accent){
      const on=currentMinute===optionMinute;
      return {
        bg:on?'var(--accent-soft,#EEF0FE)':'var(--card,#fff)',
        bd:on?('color-mix(in srgb, '+accent+' 40%, var(--card,#fff))'):'var(--line,#E9ECF3)',
        fg:on?accent:'var(--muted,#7A8092)'
      };
    },
    buildAccentSwatch(colorHex, activeAccent){
      return {
        c:colorHex,
        b:colorHex===activeAccent?'var(--text,#2A2E3D)':'transparent',
        sel:colorHex===activeAccent
      };
    },
    buildSettingsGeneralSummary(view, startDay, t24, theme, accent){
      const seg=(active)=>this.segmentedOptionStyle(active, accent);
      const mondayStart=startDay===1;
      return {
        dvM:seg(view==='month'),
        dvW:seg(view==='week'),
        dvD:seg(view==='sbs'),   // '일' = 나란히(sbs) — 일일뷰 대체
        wsM:seg(mondayStart),
        wsS:seg(!mondayStart),
        f24:seg(t24!==false),
        f12:seg(t24===false),
        thL:this.themeOptionStyle(theme==='light', accent),
        thD:this.themeOptionStyle(theme==='dark', accent),
        thS:this.themeOptionStyle(theme==='system', accent)
      };
    },
    buildSettingsPanelSummary(options){
      const opts=options||{};
      const general=PlanBCalendarCore.buildSettingsGeneralSummary(opts.view, opts.startDay, opts.t24, opts.theme, opts.accent);
      const accentSwatches=PlanBCalendarCore.ACCENT_SWATCH_COLORS.map(color=>({ ...PlanBCalendarCore.buildAccentSwatch(color, opts.accent), color }));
      const alerts=PlanBCalendarCore.buildSettingsAlertsSummary(
        PlanBCalendarCore.VIEW_TOGGLE_DEFS,
        PlanBCalendarCore.ALERT_TOGGLE_DEFS,
        PlanBCalendarCore.ALERT_OPTION_DEFS,
        opts.state,
        opts.accent
      );
      return {
        general,
        accentSwatches,
        alerts,
        isDark:opts.theme==='dark'
      };
    },
    buildSettingsToggleRow(key, label, value, accent){
      return { key, label, ...this.toggleStyle(!!value, accent) };
    },
    buildSettingsAlertsSummary(viewToggleDefs, alertToggleDefs, alertOptionDefs, state, accent){
      return {
        viewToggles:(viewToggleDefs||[]).map(([key,label])=>PlanBCalendarCore.buildSettingsToggleRow(key, label, state[key], accent)),
        alertOpts:(alertOptionDefs||[]).map(([label,min])=>({ label, ...PlanBCalendarCore.buildDefaultAlertOption(min, state.defaultAlertMin, accent) })),
        alertToggles:(alertToggleDefs||[]).map(([key,label,desc])=>PlanBCalendarCore.buildAlertToggleRow(key, label, desc, state[key], accent)),
        dnd:PlanBCalendarCore.buildDndView(state.dndEnabled, state.dndStart, state.dndEnd, accent)
      };
    },
    buildAlertToggleRow(key, label, desc, value, accent){
      return { key, label, desc, ...this.toggleStyle(!!value, accent) };
    },
    buildDndView(enabled, start, end, accent){
      return { ...this.toggleStyle(!!enabled, accent), on:!!enabled, start, end };
    },
    buildAccountAlertRow(name, dot, enabled, accent){
      return { name, dot, ...this.toggleStyle(!!enabled, accent, 18) };
    },
    buildAlertsAndWidgetsPanelSummary(options){
      const opts=options||{};
      const widgetSummary=PlanBCalendarCore.buildWidgetSummary(opts.widgetOrder, opts.widgetHidden, opts.widgetCollapsed);
      const accountAlertItems=[];
      (opts.accountAlerts||[]).forEach(item=>{
        accountAlertItems.push({ item, view:PlanBCalendarCore.buildAccountAlertRow(item.name, item.dot, item.enabled, opts.accent) });
      });
      const widgetPanels=(widgetSummary.widgetOrder||[]).map(key=>({
        key,
        ...PlanBCalendarCore.buildWidgetPanelState(key, widgetSummary.widgetOrder, widgetSummary.hidden, widgetSummary.collapsed)
      }));
      const widgetRows=(widgetSummary.widgetOrder||[]).map((key, idx)=>{
        const visible=!widgetSummary.hidden[key];
        const expanded=!widgetSummary.collapsed[key];
        return {
          key,
          ...PlanBCalendarCore.buildWidgetSettingsRow(key, (opts.widgetLabels||{})[key], idx, widgetSummary.widgetOrder.length, visible, expanded, opts.accent)
        };
      });
      return {
        accountAlertItems,
        widgetSummary,
        widgetPanels,
        widgetRows
      };
    },
    buildWidgetSummary(order, hiddenMap, collapsedMap){
      const widgetOrder=(order&&order.length)?order:PlanBCalendarCore.DEFAULT_WIDGET_ORDER;
      const hidden=hiddenMap||{};
      const collapsed=collapsedMap||{};
      return {
        widgetOrder,
        hidden,
        collapsed,
        visibleWidgetKeys:PlanBCalendarCore.visibleWidgetKeys(widgetOrder, hidden)
      };
    },
  });
})(window);
