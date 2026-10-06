// Purpose: 설정 › 계정 및 구독 재설계 뷰모델(단일 acctUI 객체).
// ① 추가 타일 4종(MS·Google·Apple·URL) ② 연결됨=동일 카드 ③ 편집 팝오버(닉네임·색·하위캘 토글).
// 마크업은 app.dc.html, 로직은 여기(코드 위생 룰). caldav/ics 하부 핸들러는 각 헬퍼 재사용.
(function(global){
  // 계정 색 통일 팔레트 7색(+투명). 시안 규칙: 색 선택 UI 1종으로 통일.
  const ACCT_PALETTE = ['#5B9BE5','#8A78E0','#E87FA0','#E0686B','#E0AE5A','#5AB98B','#4FB0C0'];

  function registerPlanBCalendarSettingsAccountsHelpers(Component){
    if(!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      _acctSettingsView(){
        const acc=this._accent();
        const form=this.state.acctAddForm; // 'apple' | 'naver' | 'url' | null
        const editFor=this.state.acctEditFor;
        const toggleForm=(k)=>this.setState({ acctAddForm: form===k?null:k });

        // 다른 계정이 이미 쓰는 색 표시용
        const used={};
        const bump=(hex)=>{ const h=String(hex||'').toLowerCase(); if(h) used[h]=(used[h]||0)+1; };
        (this.state.msAccounts||[]).forEach(a=>bump(this.acctInfo('m:'+a.id).accent));
        (this.state.googleAccounts||[]).forEach(a=>bump(this.acctInfo('g:'+a.id).accent));
        (this.state.caldavAccounts||[]).forEach(a=>bump(this.acctInfo('dav:'+a.id).accent));
        (this.state.notionAccounts||[]).forEach(a=>bump(this.acctInfo(a.id).accent)); // a.id='ntn:'+workspaceId
        (this.state.icsSubs||[]).forEach(s=>bump(s.color));
        const mkPalette=(curHex,onPick)=>ACCT_PALETTE.map(hex=>{ const h=String(hex).toLowerCase(), cur=String(curHex||'').toLowerCase(); const sel=h===cur;
          return { hex, sel, used:(used[h]||0)>0 && !sel, ringCss: sel?'inset 0 0 0 2px #fff, 0 0 0 2px var(--text,#2A2E3D)':'none', onClick:()=>onPick(hex) }; });

        // 계정별 하위 캘린더 토글 행(색점·이름·표시). ICS는 없음.
        const subCalsFor=(provider,key)=>{
          let list=[];
          if(provider==='google'){ list=(this.googleCalendars||[]).filter(c=>('g:'+(c.accountId||'default'))===key).map(c=>({ id:c.id, name:c.summary, color:(this._calColorOf(c.id)||c.backgroundColor||'#5AB98B') }));
            // 전환 중에는 «이전 행 구성»을 유지한다 — 「… (할 일)」 행이 사라졌다 돌아오면 목록이 깜빡인다.
            //   전환 절차가 4단계에서 gtaskLists 를 비우므로, 그동안은 저장 스냅샷의 옛 목록을 쓴다.
            const _gtl=(this.state.gtasksSwitching && this._gtasksSaveSnapshot) ? (this._gtasksSaveSnapshot.gtaskLists||[]) : (this.gtaskLists||[]);
            _gtl.filter(l=>('g:'+(l.accountId||'default'))===key).forEach(l=>list.push({ id:'gt:'+l.id, name:l.title+' (할 일)', color:this.acctInfo(key).accent })); }
          else if(provider==='ms') list=(this.msCalendars||[]).filter(c=>('m:'+(c.accountId||'default'))===key).map(c=>({ id:c.id, name:c.name, color:(this._calColorOf(c.id)||c.color||'#5B9BE5') }));
          else if(provider==='apple'||provider==='naver'||provider==='works'){ const a=(this.state.caldavAccounts||[]).find(x=>('dav:'+x.id)===key); list=((a&&a.calendars)||[]).map(c=>({ id:c.url, name:c.name, color:c.color||'#3A82F7' })); }
          // 1차 사용여부: off(disabledCal)면 사이드바·일정에서 완전 제외
          return list.map(c=>{ const on=!this.state.disabledCal[c.id]; return { name:c.name, color:c.color, on, track:on?acc:'var(--line,#D2D7E2)', knobX:on?16:2, onToggle:()=>this._toggleCalEnabled(c.id) }; });
        };

        // Notion 매핑 행: 각 data source의 날짜 속성 선택(칩) + 표시 on/off. 제목은 자동.
        const notionMapFor=(accountId)=>(this.notionDatabases||[]).filter(d=>d.accountId===accountId).map(ds=>{
          const saved=(this.notionSources||[]).find(s=>s.dataSourceId===ds.dataSourceId);
          const curDate=saved&&saved.map&&saved.map.date;
          const dateProps=ds.dateProps||[];
          const on=!this.state.disabledCal[ds.dataSourceId];
          // 장소 매핑(출발 알림용): curLoc undefined=자동추천 / ''=없음 / 이름=사용
          const curLoc=saved&&saved.map?saved.map.loc:undefined; const effLoc=(curLoc!==undefined)?curLoc:(ds.locSuggest||''); const locProps=ds.locProps||[]; const noneSel=(effLoc===''||effLoc==null);
          const _lchip=(name,sel,onClick)=>({ name, sel, bd:sel?acc:'var(--line,#E4E7EF)', bg:sel?acc:'var(--card,#fff)', fg:sel?'#fff':'var(--text2,#4A4F60)', onClick });
          const locChips=[_lchip('없음',noneSel,()=>this.setNotionLocMapping(ds.dataSourceId,''))].concat(locProps.map(lp=>_lchip(lp.name+((curLoc===undefined&&lp.name===ds.locSuggest)?' (자동)':''), lp.name===effLoc, ()=>this.setNotionLocMapping(ds.dataSourceId,lp.name))));
          return {
            dsId:ds.dataSourceId, title:ds.title,
            titleProp:(ds.titleProp&&ds.titleProp.name)||'없음',
            hasDate:dateProps.length>0, noDate:dateProps.length===0,
            dateChips:dateProps.map(dp=>{ const sel=dp.name===curDate;
              const suffix=dp.type==='created_time'?' (생성일)':dp.type==='last_edited_time'?' (수정일)':'';
              return { name:dp.name+suffix, sel, bd:sel?acc:'var(--line,#E4E7EF)', bg:sel?acc:'var(--card,#fff)', fg:sel?'#fff':'var(--text2,#4A4F60)', onClick:()=>this.setNotionMapping(ds.dataSourceId,dp.name,dp.type) }; }),
            hasLoc:!!(saved&&saved.map&&saved.map.date)&&locProps.length>0, locChips,
            on, track:on?acc:'var(--line,#D2D7E2)', knobX:on?16:2, onToggle:()=>this._toggleCalEnabled(ds.dataSourceId),
          };
        });

        // Google 11색 로컬 별명(이 앱 전용). 구글은 이름 동기화 API가 없어 앱 로컬(colorNames, hex 키)로 관리.
        const googleAliasRows=()=>{ const gc=this.googleColors||{}; const ids=Object.keys(gc).sort((a,b)=>Number(a)-Number(b));
          const src = ids.length ? ids.map(id=>({ hex:gc[id].background, defName:(this.GOOGLE_COLOR_NAMES[id]||('색 '+id)) }))
                                 : window.PlanBCalendarCore.EVENT_COLORS.map(c=>({ hex:c.hex, defName:c.name }));
          return src.map(c=>{ const ov=(this.state.colorNames||{})[c.hex]; return { hex:c.hex, defName:c.defName, val:ov||'', isCustom:!!ov, onNameChange:(e)=>this._setColorName(c.hex,e.target.value), onReset:()=>this._setColorName(c.hex,'') }; }); };

        const cards=[];
        // 로고 없는 계정(MS/Google/Apple): 닉네임 미설정 시 회사명. 색=acctInfo.accent(로컬 override).
        const mkStd=(provider,key,company,email,count,readonly,accountId,onUnlink)=>{
          const custom=(this.state.acctNames||{})[key];
          const nick=(custom&&custom.trim())?custom:company;
          const colorHex=this.acctInfo(key).accent;
          const subCals=subCalsFor(provider,key);
          const editOpen=editFor===key;
          return {
            key, provider, isMs:provider==='ms', isGoogle:provider==='google', isApple:provider==='apple', isNaver:provider==='naver', isWorks:provider==='works', isIcs:false,
            nick, sub:[email, (count!=null?count+'개':null), (readonly?'읽기 전용':null)].filter(Boolean).join(' · '),
            colorDot:colorHex, readonly:!!readonly,
            needsReconsent: provider==='ms' && !!(this.state.msReconsent||{})[accountId],
            onReconnect:()=>this.connectMs(),
            onUnlink:()=>{ if(typeof window!=='undefined' && window.confirm && !window.confirm("'"+nick+"' 계정 연결을 해제할까요?\n이 계정의 일정이 목록에서 사라집니다.")) return; onUnlink(); },
            editOpen, onEdit:()=>this.setState({ acctEditFor: editOpen?null:key }), closeEdit:()=>this.setState({ acctEditFor:null }),
            nickVal:custom||'', nickPlaceholder:company, onNick:(e)=>this._setAcctName(key,e.target.value), onNickBlur:()=>{},
            palette:mkPalette(colorHex,(hex)=>this._setAcctColor(key,this._calColors(hex))),
            hasTransparent:true, onTransparent:()=>this._setAcctColor(key,{transparent:true}),
            hasSubCals:subCals.length>0, subCals,
            hasColorAlias:(provider==='google'), colorAliases:(provider==='google'?googleAliasRows():[]), // 색 별명은 Google만
            // 「할 일 연결」은 Google 만. 「어디서 가져올까」(계정 지정)와 「무엇을 보일까」(gt: 하위 토글)는
            //   층위가 다르므로 하위 캘린더 블록 «위»에 따로 둔다.
            ...(provider==='google' ? this._gtAcctCardVM(accountId, acc) : { todoLink:false }),
          };
        };
        (this.state.msAccounts||[]).forEach(a=>{ const k='m:'+a.id; cards.push(mkStd('ms',k,'Microsoft',a.email||'', this.msEvents.filter(e=>e.acct===k).length, false, a.id, ()=>this.disconnectMs(a.id))); });
        (this.state.googleAccounts||[]).forEach(a=>{ const k='g:'+a.id; cards.push(mkStd('google',k,'Google',a.email||'', this.googleEvents.filter(e=>e.acct===k).length, false, a.id, ()=>this.disconnectGoogle(a.id))); });
        (this.state.caldavAccounts||[]).forEach(a=>{ const k='dav:'+a.id;
          const prov=a.provider==='naver'?'naver':(a.provider==='works'?'works':'apple');
          const company=prov==='naver'?'Naver':(prov==='works'?'Naver Works':'Apple');
          cards.push(mkStd(prov,k,company,a.email||a.name||'', (this.caldavEvents||[]).filter(e=>e.acct===k).length, prov==='apple', a.id, ()=>this.removeCalDavAccount(a.id))); }); // 네이버·웍스=쓰기 가능(읽기전용 아님), 애플=읽기전용 유지
        // Notion: 워크스페이스 카드 + data source별 날짜 속성 매핑(인라인 확장). 하위캘=data source.
        (this.state.notionAccounts||[]).forEach(a=>{ const key=a.id; // key='ntn:'+workspaceId
          const custom=(this.state.acctNames||{})[key]; const company='Notion'; // 기본 닉네임=브랜드명(Google/MS와 통일). 워크스페이스명은 부제로.
          const nick=(custom&&custom.trim())?custom:company; const colorHex=this.acctInfo(key).accent;
          const editOpen=editFor===key; const nmap=notionMapFor(key);
          cards.push({
            key, provider:'notion', isMs:false, isGoogle:false, isApple:false, isNaver:false, isWorks:false, isIcs:false, isNotion:true,
            nick, sub:[a.workspaceName, (nmap.length?nmap.length+'개 DB':null), (this.notionEvents||[]).filter(e=>e.acct===key).length+'개'].filter(Boolean).join(' · '),
            colorDot:colorHex, readonly:false, needsReconsent:false,
            onUnlink:()=>{ if(typeof window!=='undefined' && window.confirm && !window.confirm("'"+nick+"' 워크스페이스 연결을 해제할까요?\n이 워크스페이스의 일정이 목록에서 사라집니다.")) return; this.disconnectNotion(a.id); },
            editOpen, onEdit:()=>this.setState({ acctEditFor: editOpen?null:key }), closeEdit:()=>this.setState({ acctEditFor:null }),
            nickVal:custom||'', nickPlaceholder:company, onNick:(e)=>this._setAcctName(key,e.target.value), onNickBlur:()=>{},
            palette:mkPalette(colorHex,(hex)=>this._setAcctColor(key,this._calColors(hex))),
            hasTransparent:true, onTransparent:()=>this._setAcctColor(key,{transparent:true}),
            hasSubCals:false, subCals:[], hasColorAlias:false, colorAliases:[],
            notionMap:nmap,
          });
        });
        // ICS: 닉네임·색은 구독 자체에 저장(전용 핸들러). 하위 캘린더 없음.
        (this.state.icsSubs||[]).forEach(s=>{ const key='ics:'+s.id; const editOpen=editFor===key;
          cards.push({
            key, provider:'ics', isMs:false, isGoogle:false, isApple:false, isNaver:false, isWorks:false, isIcs:true,
            nick:s.name||'구독', sub:[ String(s.url||'').replace(/^https?:\/\//,''), '읽기 전용' ].filter(Boolean).join(' · '),
            colorDot:s.color||'#E0686B', readonly:true, needsReconsent:false,
            onUnlink:()=>{ if(typeof window!=='undefined' && window.confirm && !window.confirm("'"+(s.name||'구독')+"' 구독을 해제할까요?")) return; this.removeIcsSub(s.id); },
            editOpen, onEdit:()=>this.setState({ acctEditFor: editOpen?null:key }), closeEdit:()=>this.setState({ acctEditFor:null }),
            nickVal:s.name||'', nickPlaceholder:'구독 이름', onNick:(e)=>this._icsLocalName(s.id,e.target.value), onNickBlur:()=>this._icsPersistName(s.id),
            palette:mkPalette(s.color,(hex)=>this.setIcsColor(s.id,hex)),
            hasTransparent:false, onTransparent:()=>{},
            hasSubCals:false, subCals:[],
            hasColorAlias:false, colorAliases:[],
          });
        });

        return {
          acc,
          // 추가 타일
          tiles:{
            ms:{ onClick:()=>this.connectMs() },
            google:{ onClick:()=>this.connectGoogle() },
            notion:{ onClick:()=>this.connectNotion() },
            apple:{ active:form==='apple', borderCol:(form==='apple'?acc:'var(--line,#E4E7EF)'), onClick:()=>toggleForm('apple') },
            naver:{ active:form==='naver', borderCol:(form==='naver'?acc:'var(--line,#E4E7EF)'), onClick:()=>toggleForm('naver') },
            url:{ active:form==='url', borderCol:(form==='url'?acc:'var(--line,#E4E7EF)'), onClick:()=>toggleForm('url') },
          },
          appleFormOpen:form==='apple', naverFormOpen:form==='naver', urlFormOpen:form==='url',
          // Apple 인라인 폼
          caldavEmail:this.state.caldavEmail||'', caldavPw:this.state.caldavPw||'',
          onCaldavEmail:(e)=>this.setState({caldavEmail:e.target.value}), onCaldavPw:(e)=>this.setState({caldavPw:e.target.value}),
          onCaldavKey:(e)=>{ if(e.key==='Enter'){ e.preventDefault(); this.addCalDavAccount(); } },
          addCaldav:()=>this.addCalDavAccount(), caldavAddLabel:this.state.caldavAdding?'연결 중…':'연결',
          openApplePw:()=>this._openApplePw(),
          caldavEncWarn:this.state.caldavEncAvail===false,
          caldavError:this.state.caldavError||'', hasCaldavError:!!this.state.caldavError,
          // 네이버 인라인 폼 (CalDAV 재사용). 웍스=체크박스+형식 자동추론(하이브리드)으로 서버 분기.
          naverId:this.state.naverId||'', naverPw:this.state.naverPw||'',
          onNaverId:(e)=>{ const v=e.target.value; this.setState({ naverId:v, naverWorks:this._inferNaverWorks(v) }); }, // 입력 형식으로 웍스 자동 체크
          onNaverPw:(e)=>this.setState({naverPw:e.target.value}),
          onNaverKey:(e)=>{ if(e.key==='Enter'){ e.preventDefault(); this.addNaverAccount(); } },
          addNaver:()=>this.addNaverAccount(), naverAddLabel:this.state.naverAdding?'연결 중…':'연결',
          openNaverPw:()=>this._openNaverPw(),
          naverError:this.state.naverError||'', hasNaverError:!!this.state.naverError,
          naverWorks:!!this.state.naverWorks, onNaverWorks:()=>this.setState({ naverWorks:!this.state.naverWorks }),
          naverWorksRing:this.state.naverWorks?acc:'var(--line,#D2D7E2)', naverWorksBox:this.state.naverWorks?acc:'var(--card,#fff)',
          naverFormTitle:this.state.naverWorks?'네이버웍스 캘린더 연결':'네이버 캘린더 연결',
          naverIdPlaceholder:this.state.naverWorks?'웍스 이메일 (예: name@회사)':'네이버 아이디',
          naverPwHelp:this.state.naverWorks?'네이버웍스 보안설정의':'네이버 2단계 인증의',
          // URL 인라인 폼
          icsName:this.state.icsName||'', icsUrl:this.state.icsUrl||'',
          onIcsName:(e)=>this.setState({icsName:e.target.value}), onIcsUrl:(e)=>this.setState({icsUrl:e.target.value}),
          onIcsKey:(e)=>{ if(e.key==='Enter'){ e.preventDefault(); this.addIcsSub(); } },
          addIcs:()=>this.addIcsSub(), icsAddLabel:this.state.icsAdding?'추가 중…':'추가',
          icsError:this.state.icsError||'', hasIcsError:!!this.state.icsError,
          // 연결됨
          cards, empty:cards.length===0,
          googleError:this.state.googleError||'', hasGoogleError:!!this.state.googleError,
          notionError:this.state.notionError||'', hasNotionError:!!this.state.notionError,
          opError:this.state.opError||'', hasOpError:!!this.state.opError,
          hasAcctSetupHint: !!((this.state.googleStatus && this.state.googleStatus.hasCredentials===false) || (this.state.msStatus && this.state.msStatus.hasCredentials===false)),
        };
      },
    });
  }
  global.PlanBCalendarRegisterSettingsAccountsHelpers = registerPlanBCalendarSettingsAccountsHelpers;
})(window);
