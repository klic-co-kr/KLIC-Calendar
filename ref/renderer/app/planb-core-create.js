// Purpose: Extend PlanBCalendarCore with create-modal helpers split out from planb-core.js.
(function(global){
  const PlanBCalendarCore = global.PlanBCalendarCore;
  Object.assign(PlanBCalendarCore, {
    attendeeCountLabel(attendees){
      const count=(attendees||[]).length;
      return count ? (count+'명') : '';
    },
    buildAttendeeView(attendee){
      return {
        email:attendee.email,
        name:attendee.name||attendee.email
      };
    },
    buildAttendeeListSummary(attendees, attendeeCountLabel){
      const list=(attendees||[]).map(attendee=>PlanBCalendarCore.buildAttendeeView(attendee));
      return {
        countLabel:attendeeCountLabel(list),
        attendees:list
      };
    },
    createModalFlags(showAtt, showMemo, createAllDay){
      return {
        showAttAdd:!showAtt,
        showMemoAdd:!showMemo,
        notAllDay:!createAllDay,
        createShowTime:!createAllDay
      };
    },
    createDateMeta(form){
      const allDay=!!(form && form.allDay);
      const hasDifferentEnd=!!(form && form.endDate && form.endDate!==form.date);
      const createShowEndDate=!!(allDay || hasDifferentEnd);
      return {
        createShowEndDate,
        createDateLabel:createShowEndDate ? '시작일' : '날짜'
      };
    },
    createModalLabels(editId, saving, attendeeCount){
      return {
        createTitle:editId ? '일정 편집' : '새 일정',
        // 규칙8: 참석자가 있으면 저장이 곧 초대 발송이므로 라벨로 알린다. 규칙6: 삭제(42+8)가 붙는 편집 모드는 취소를 70 으로.
        saveLabel:saving ? '저장 중…' : ((attendeeCount||0) ? '초대 보내기' : (editId ? '수정' : '저장')),
        cancelW: editId ? 70 : 84
      };
    },
    allDayToggleVisuals(createAllDay, accent){
      return {
        track:createAllDay ? accent : 'var(--muted,#D2D7E2)',
        knob:createAllDay ? 20 : 2
      };
    },
    messageBanner(text){
      return {
        text:text||'',
        has:!!text
      };
    },
    buildCreateUiSummary(form, attendeeOpen, memoOpen, editId, saving, accent, snackText, opErrorText, attendeeCountLabel){
      const fm=form||{};
      const attendees=fm.attendees||[];
      const showAtt = attendees.length>0 || attendeeOpen;
      const showMemo = !!(fm.notes && fm.notes.trim()) || memoOpen;
      const createAllDay = !!fm.allDay;
      return {
        createAllDay,
        showAtt,
        showMemo,
        attCountLabel: attendeeCountLabel,
        ...PlanBCalendarCore.createModalFlags(showAtt, showMemo, createAllDay),
        ...PlanBCalendarCore.createDateMeta(fm),
        ...PlanBCalendarCore.createModalLabels(editId, saving, attendees.length),
        allDayVisuals: PlanBCalendarCore.allDayToggleVisuals(createAllDay, accent),
        snackBanner: PlanBCalendarCore.messageBanner(snackText),
        opErrorBanner: PlanBCalendarCore.messageBanner(opErrorText)
      };
    },
    menuOpenState(open){
      return !!open;
    },
    selectedCalendarLabel(selCal){
      return selCal ? (selCal.name + (selCal.acctLabel ? (' · '+selCal.acctLabel) : '')) : '캘린더 선택';
    },
    selectedCalendarColor(selCal, acctAccent, fallbackAccent){
      return selCal && selCal.color ? selCal.color : (acctAccent || fallbackAccent);
    },
    buildCreateCalendarSummary(selCal, acctAccent, fallbackAccent, eventColorHex, eventColorName){
      const selCalColor = PlanBCalendarCore.selectedCalendarColor(selCal, acctAccent, fallbackAccent);
      return {
        selCalName: PlanBCalendarCore.selectedCalendarLabel(selCal),
        selCalColor,
        createColorDot: PlanBCalendarCore.createColorDot(eventColorHex, selCalColor),
        createColorName: PlanBCalendarCore.createColorName(eventColorName)
      };
    },
    createColorDot(colorHex, selCalColor){
      return colorHex || selCalColor;
    },
    createColorName(colorName){
      return colorName || '캘린더 색';
    },
    buildCreateDateTimeDisplay(form, dowLabels, timeFormatter){
      const fm=form||{};
      const datePill=(ymd)=>{
        if(!ymd) return '';
        const p=String(ymd).split('-').map(Number);
        const dt=new Date(p[0], (p[1]||1)-1, p[2]||1);
        return `${p[1]}. ${p[2]}. (${dowLabels[dt.getDay()]})`;
      };
      const timePill=(hhmm)=>{
        if(!hhmm) return '';
        const p=String(hhmm).split(':').map(Number);
        return timeFormatter((p[0]||0)+((p[1]||0)/60));
      };
      return {
        createDateDisp:datePill(fm.date),
        createEndDateDisp:datePill(fm.endDate||fm.date),
        createStartDisp:timePill(fm.startTime),
        createEndDisp:timePill(fm.endTime)
      };
    },
    buildTimePickOption(minute, currentMinute, anchorMinute, exactMinuteMatch, pickerType, sameDay, startMinute, accent, timeFormatter){
      const hh=Math.floor(minute/60), mm=minute%60;
      const value=String(hh).padStart(2,'0')+':'+String(mm).padStart(2,'0');
      const sel=exactMinuteMatch && minute===currentMinute;
      const disabled=pickerType==='end' && sameDay && minute<=startMinute;
      // 선택 표시는 공용 .pb-pop-sel 로 통일(A-3) — 인라인 색을 쓰면 팝오버마다 규칙이 갈린다
      const cls=(sel?'tp-anchor pb-pop-sel ':(!exactMinuteMatch&&minute===anchorMinute?'tp-anchor ':''))+(disabled?'tp-dis':'');
      const style='';
      return {
        value,
        label:timeFormatter(hh+mm/60),
        cls:cls.trim(),
        style,
        sel,      // 규칙3: 시간에도 우측 체크 — 4종 '틴트 + 700 + 체크' 통일
        disabled
      };
    },
    buildEventColorOption(colorHex, selectedColor, usedBy){
      const sel=selectedColor===colorHex;
      return {
        sel,
        ring:(sel?'var(--text,#2A2E3D)':'var(--swatch-bd,rgba(0,0,0,.08))'),  // A-7: 원색 위 테두리는 테마별 반투명
        used:!!usedBy[colorHex] && !sel,
        usedEmoji:usedBy[colorHex]||''
      };
    },
    buildCreateTimeAndColorSummary(form, eventColors, usedBy, accent, timePickOpen, hhmmToMin, timeFormatter){
      const fm=form||{};
      const pickerType=timePickOpen;
      const startTimeOpen=pickerType==='start', endTimeOpen=pickerType==='end';
      // 규칙5: '지금 편집 중'은 1.5px accent 테두리가 담당한다 — 글자색은 --text 그대로(역할 중복 제거). 틴트도 6%(규칙4).
      const openStyle=`background:color-mix(in srgb, ${accent} 6%, var(--card,#fff));box-shadow:inset 0 0 0 1.5px ${accent};`;
      let timeOpts=[];
      if(pickerType){
        const currentHHMM=pickerType==='start'?(fm.startTime||'00:00'):(fm.endTime||'00:00');
        const currentMinute=hhmmToMin(currentHHMM);
        const anchorMinute=Math.min(1435,Math.round(currentMinute/5)*5);
        const exactMinuteMatch=currentMinute%5===0;
        const sameDay=(fm.endDate||fm.date)===fm.date;
        const startMinute=hhmmToMin(fm.startTime||'00:00');
        for(let minute=0; minute<24*60; minute+=5){
          // A-6: 현재값이 5분 격자에 없으면(예: 13:17) 그 값을 제자리에 끼워 넣는다.
          //   안 그러면 어느 항목에도 선택 표시가 안 걸려 "내 시각이 사라진" 것처럼 보인다.
          if(!exactMinuteMatch && currentMinute>minute-5 && currentMinute<minute){
            timeOpts.push(PlanBCalendarCore.buildTimePickOption(currentMinute, currentMinute, currentMinute, true, pickerType, sameDay, startMinute, accent, timeFormatter));
          }
          timeOpts.push(PlanBCalendarCore.buildTimePickOption(minute, currentMinute, anchorMinute, exactMinuteMatch, pickerType, sameDay, startMinute, accent, timeFormatter));
        }
        // 마지막 격자(23:55) 뒤에 오는 값(23:56~23:59)도 놓치지 않게
        if(!exactMinuteMatch && currentMinute>1435){
          timeOpts.push(PlanBCalendarCore.buildTimePickOption(currentMinute, currentMinute, currentMinute, true, pickerType, sameDay, startMinute, accent, timeFormatter));
        }
      }
      return {
        startTimeOpen,
        endTimeOpen,
        startPillStyle:startTimeOpen?openStyle:'',
        endPillStyle:endTimeOpen?openStyle:'',
        timeOpts,
        eventColorPalette:(eventColors||[]).map(color=>({ hex:color.hex, name:color.name, key:color.key, ...PlanBCalendarCore.buildEventColorOption(color.hex, fm.color||null, usedBy||{}) }))
      };
    },
    buildUsedAccountColorMap(accountKeys, accountInfoResolver){
      const out={};
      (accountKeys||[]).forEach(key=>{
        const info=accountInfoResolver(key);
        if(info && info.accent) out[info.accent]=info.emoji||'';
      });
      return out;
    },
    buildReminderList(presets, currentReminder){
      const remList=(presets||[]).slice();
      if(currentReminder!=null && !remList.some(p=>p[0]===currentReminder)){
        remList.unshift([currentReminder, PlanBCalendarCore.reminderLabel(currentReminder)]); // 웹캘 비프리셋 값(2일·1주 등) 사람이 읽는 라벨로
      }
      return remList;
    },
    buildReminderChoice(optionValue, optionLabel, currentReminder){
      return {
        value:optionValue,
        label:optionLabel,
        sel:(currentReminder==null ? optionValue==='default' : String(currentReminder)===optionValue)
      };
    },
    buildReminderUiSummary(presets, currentReminder, reminderLabel){
      const remList=PlanBCalendarCore.buildReminderList(presets, currentReminder);
      return {
        remList,
        reminderOptions: remList.map(p=>({ value:p[0], label:p[1] })),
        reminderLabel,
        reminderChoiceViews: remList.map(p=>PlanBCalendarCore.buildReminderChoice(p[0], p[1], currentReminder))
      };
    },
    buildCreateInteractionSummary(options){
      const opts=options||{};
      return {
        timeOpts:(opts.timeOpts||[]).map(opt=>({
          value:opt.value,
          label:opt.label,
          cls:opt.cls,
          style:opt.style,
          sel:!!opt.sel,   // 규칙3 체크 표시용 — 빠뜨리면 체크가 조용히 사라진다
          disabled:!!opt.disabled
        })),
        eventColorPalette:(opts.eventColorPalette||[]).map(color=>({
          ...color,
          hex:color.hex,
          name:color.name
        })),
        reminderChoices:(opts.reminderChoiceViews||[]).map(choice=>({
          ...choice,
          value:choice.value,
          label:choice.label
        }))
      };
    },
    buildCreateModalSummary(form, options){
      const opts=options||{};
      const attendeeSummary=PlanBCalendarCore.buildAttendeeListSummary((form&&form.attendees)||[], PlanBCalendarCore.attendeeCountLabel);
      const createCalendarSummary=PlanBCalendarCore.buildCreateCalendarSummary(
        opts.selCal,
        opts.acctAccent,
        opts.fallbackAccent,
        opts.eventColorHex,
        opts.eventColorName
      );
      const createDateTimeDisplay=PlanBCalendarCore.buildCreateDateTimeDisplay(form||{}, opts.dowLabels||[], opts.timeFormatter);
      const createUiSummary=PlanBCalendarCore.buildCreateUiSummary(
        form||{},
        !!opts.attendeeOpen,
        !!opts.memoOpen,
        opts.editId,
        !!opts.saving,
        opts.accent,
        opts.snackText,
        opts.opErrorText,
        attendeeSummary.countLabel
      );
      const reminderSummary=PlanBCalendarCore.buildReminderUiSummary(opts.reminderPresets||[], opts.currentReminder, opts.reminderLabel);
      return {
        attendeeSummary,
        createCalendarSummary,
        createDateTimeDisplay,
        createUiSummary,
        reminderSummary
      };
    },
  });
})(window);
