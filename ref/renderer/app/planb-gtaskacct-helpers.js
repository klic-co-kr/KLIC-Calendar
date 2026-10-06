// Purpose: 할 일 「연결 계정 지정」 UI — 설정 스위치(A) · 확인창 3종(B) · 전환 중(C) · 실패(D) · 끔(E).
//   마크업은 app.dc.html, 로직은 전부 이 파일(APP_DC_RULES 준수).
//   기능 정본: desktop-app/TODO_ACCOUNT_SELECTION_DESIGN.md · UI 정본: desktop-app/TODO_ACCOUNT_UI_GUIDE.md
//   전환 «절차» 자체(_gtasksSwitchTo)는 데이터 계층인 planb-gtasks-helpers.js 에 있다. 이 파일은
//   그 절차를 «언제 부를지»(확인창)와 «어떻게 보일지»(스켈레톤·실패 블록·라벨)만 맡는다.
(function (global) {
  const GT_OFF = '__off__';
  const SKEL_DELAY = 300;   // 이 안에 끝나면 스켈레톤이 번쩍하는 편이 더 거슬린다
  const SLOW_AFTER = 3000;  // 3초 넘기면 «패널에만» 한 줄 덧붙인다(캘린더엔 아무것도 안 한다)

  function registerPlanBCalendarGTaskAcctHelpers(Component) {
    if (!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {

      // 계정 라벨: 이메일 로컬파트(닉네임이 있으면 닉네임). 확인창·설명문에서 계정을 가리키는 이름.
      _gtAcctName(accountId) {
        if (!accountId) return '';
        const a = (this.state.googleAccounts || []).find((x) => x.id === accountId);
        const nick = ((this.state.acctNames || {})['g:' + accountId] || '').trim();
        if (nick) return nick;
        const email = (a && a.email) || accountId;
        return String(email).split('@')[0];
      },

      // 이 PC에만 있는(=아직 구글로 안 옮긴) 할 일 수. gt: 미러는 제외한다.
      _gtAcctLocalCount() {
        return (this.state.todos || []).filter((t) => t && t.text && !String(t.id || '').startsWith('gt:')).length;
      },

      // 그 계정이 할 일 권한(auth/tasks)을 이미 갖고 있는지. 없으면 스위치를 켤 때 재동의가 필요하다.
      //   ⚠️ 할 일 범위는 «옵트인»이라 기본 연결에는 들어 있지 않다 — 대부분의 계정이 false 다.
      _gtAcctHasScope(accountId) {
        const a = (this.state.googleAccounts || []).find((x) => x.id === accountId);
        return !!(a && a.tasks);
      },

      // 켜기 결과를 «한 곳»에서 알린다. 확인창을 거치는 경로와 바로 켜는 경로가 둘 다 이걸 쓴다 —
      //   분리해 두면 「옮길 것도 없고 동의도 필요 없어 바로 켠」 경로만 조용해진다(실제 발생:
      //   설정에서 스위치를 켰는데 실패해도 화면에 아무 말이 없고 사이드바에만 배너가 떴다).
      async _gtAcctTurnOn(accountId) {
        await this._gtasksSwitchTo(accountId);
        if (this._gtasksActive()) return true;
        this._snack(this.state.gtasksReconsent
          ? 'Google 할 일을 쓰려면 계정을 다시 연결해 주세요 — 할 일 목록의 배너에서 할 수 있습니다'
          : 'Google 할 일을 불러오지 못했습니다');
        return false;
      },

      // ── A. 설정 스위치를 눌렀을 때 — 어떤 확인창을 띄울지 가른다 ──
      _gtAcctToggle(accountId) {
        if (this.state.gtasksSwitching) return;            // 전환 중엔 양쪽 다 비활성
        const cur = this._gtasksAccountId();
        if (cur === accountId) {                            // 켬 → 끔
          this.setState({ gtAcctConfirm: { kind: 'off', accountId: null, from: this._gtAcctName(cur) } });
          return;
        }
        const consent = !this._gtAcctHasScope(accountId);   // 브라우저 동의가 한 번 필요한가
        if (cur) {                                          // 계정 A → 계정 B
          this.setState({ gtAcctConfirm: { kind: 'switch', accountId, consent, from: this._gtAcctName(cur), to: this._gtAcctName(accountId) } });
          return;
        }
        const n = this._gtAcctLocalCount();                  // 끔 → 켬
        // 물을 것도 없고 동의도 필요 없을 때만 바로 켠다. 동의가 필요하면 «브라우저가 열린다»는
        //   사실을 먼저 알려야 한다 — 설정에서 토글을 눌렀는데 갑자기 브라우저가 뜨면 놀란다.
        if (!n && !consent) { this._gtAcctTurnOn(accountId); return; }
        this.setState({ gtAcctConfirm: { kind: 'on', accountId, consent, to: this._gtAcctName(accountId), count: n } });
      },

      _gtAcctConfirmCancel() { this.setState({ gtAcctConfirm: null }); },

      async _gtAcctConfirmRun() {
        const c = this.state.gtAcctConfirm;
        if (!c) return;
        this.setState({ gtAcctConfirm: null });
        let target = c.accountId;
        // 할 일 권한이 없으면 «먼저» 브라우저 동의를 받는다(증분 동의 — 캘린더 권한은 다시 묻지 않는다).
        if (c.kind !== 'off' && c.consent) {
          const got = await this.connectGoogle({ withTasks: true });
          if (!got) return;                       // 취소·실패 → 스위치는 켜지지 않는다(원래 상태 유지)
          // 동의 화면에서 «다른 계정»을 고를 수 있다. 눌렀던 카드보다 실제로 동의한 계정이 우선이다.
          if (typeof got === 'string' && got !== target) {
            target = got;
            this._snack(this._gtAcctName(target) + ' 계정으로 연결했습니다');
          }
          if (!this._gtAcctHasScope(target)) { this._snack('할 일 권한을 받지 못했습니다'); return; }
        }
        if (c.kind === 'off') { await this._gtasksSwitchTo(GT_OFF); return; }
        if (!(await this._gtAcctTurnOn(target))) return;   // 실패 사유는 _gtAcctTurnOn 이 알린다
        // 켜기(B-1)는 승인 = 「옮기고 연결」이다. 로드가 성공했으면 이관까지 이어서 한다
        //   — 여기서 멈추면 인라인 배너가 같은 것을 또 묻는다.
        // ⚠️ plan_gtasks_migrated 로 막지 않는다. 그 플래그는 「한 번 이관을 마쳤다」는 뜻인데,
        //    끄기가 정식 선택지가 된 뒤로는 「끔 → 로컬에 새로 적음 → 다시 켬」이 정상 흐름이다.
        //    플래그로 막으면 확인창이 「N개를 옮깁니다」라고 해놓고 «0개»를 옮긴다. 승인이 곧 동의다.
        if (c.count) await this.runGTasksMigration();
      },

      // ── C. 전환 진행 표시 타이머(지연 300ms · 3초 초과 안내) ──
      //   ⚠️ 「보이는 것」만 늦춘다. 입력 비활성은 gtasksSwitching 이 서는 즉시 걸린다.
      _gtAcctArmProgress() {
        this._gtAcctDisarmProgress();
        this._gtSkelT = setTimeout(() => { this._gtSkelT = null; this.setState({ gtSkel: true }); }, SKEL_DELAY);
        this._gtSlowT = setTimeout(() => { this._gtSlowT = null; this.setState({ gtSlow: true }); }, SLOW_AFTER);
      },
      _gtAcctDisarmProgress() {
        if (this._gtSkelT) { clearTimeout(this._gtSkelT); this._gtSkelT = null; }
        if (this._gtSlowT) { clearTimeout(this._gtSlowT); this._gtSlowT = null; }
        if (this.state.gtSkel || this.state.gtSlow) this.setState({ gtSkel: false, gtSlow: false });
      },

      // 마지막 성공 조회 시각(오프라인 줄의 「기준」). 재시작해도 남아야 하므로 localStorage.
      _gtAcctMarkOk() { try { localStorage.setItem('plan_gtasks_last_ok', String(Date.now())); } catch (_) {} },
      _gtAcctLastOkLabel() {
        let ms = 0;
        try { ms = Number(localStorage.getItem('plan_gtasks_last_ok') || 0); } catch (_) { ms = 0; }
        if (!ms) return '오프라인 · 마지막 동기화 시각을 알 수 없습니다';
        const d = new Date(ms);
        const sameDay = this._ymd && this._ymd(d) === this._ymd(new Date());
        const when = sameDay ? this.fmt(d.getHours() + d.getMinutes() / 60) : ((d.getMonth() + 1) + '월 ' + d.getDate() + '일');
        return '오프라인 · ' + when + ' 기준';
      },

      // ── 지정한 계정의 할 일 목록을 달력에서 «다시 보이게» 한다 ──
      //   왜 필요한가: gt: 목록은 사이드바 캘린더 목록의 하위 행이라 「사용 안 함」(disabledCal) 으로
      //   꺼두면 «사이드바에서 행 자체가 사라져»(mkRow 가 필터한다) 다시 켤 스위치를 찾을 수 없다.
      //   그 상태로 그 계정을 할 일 계정으로 지정하면 패널에는 보이는데 달력에만 안 나오는 화면이 된다.
      //   「이 계정을 할 일 계정으로 삼는다」는 곧 「이 계정 할 일을 쓴다」이므로 옛 설정을 끌고 갈 이유가 없다.
      //   ⚠️ «지정/전환하는 순간»에만 부른다. 매 로드마다 부르면 사용자가 일부러 끈 목록을
      //      1분 동기화가 계속 되살려 싸우게 된다.
      _gtAcctUnhideLists(accountId) {
        if (!accountId) return;
        const ids = (this.gtaskLists || []).filter((l) => (l.accountId || 'default') === accountId).map((l) => 'gt:' + l.id);
        if (!ids.length) return;
        const patch = {}; let changed = false;
        const hc = { ...(this.state.hiddenCal || {}) }, dc = { ...(this.state.disabledCal || {}) };
        for (const id of ids) { if (hc[id]) { delete hc[id]; changed = true; } if (dc[id]) { delete dc[id]; changed = true; } }
        if (changed) { this._persist('plan_hidden_cal', hc); this._persist('plan_disabled_cal', dc); patch.hiddenCal = hc; patch.disabledCal = dc; }
        // 계정 레벨 토글도 할 일을 가린다(_visibleEventsRange 가 hidden[acct] 를 본다).
        const ak = 'g:' + accountId;
        if ((this.state.hidden || {})[ak]) { const h = { ...(this.state.hidden || {}) }; delete h[ak]; this._persist('plan_hidden', h); patch.hidden = h; changed = true; }
        if (changed) this.setState(patch);
      },

      // 패널의 목록 헤더에 붙는 「달력에 숨김」 — 지금은 어디서 껐는지 알 방법이 없다.
      //   누르면 그 목록이 달력에 보이는 데 필요한 것을 «전부» 되돌린다(한 번에 해결되어야 한다).
      _gtAcctListCalOff(l) {
        if (!l) return false;
        const cid = 'gt:' + l.id;
        return !!((this.state.hidden || {})['g:' + (l.accountId || 'default')] || (this.state.hiddenCal || {})[cid] || (this.state.disabledCal || {})[cid]);
      },
      _gtAcctListCalOn(l) {
        if (!l) return;
        const cid = 'gt:' + l.id;
        const hc = { ...(this.state.hiddenCal || {}) }; delete hc[cid];
        const dc = { ...(this.state.disabledCal || {}) }; delete dc[cid];
        const h = { ...(this.state.hidden || {}) }; delete h['g:' + (l.accountId || 'default')];
        this._persist('plan_hidden_cal', hc); this._persist('plan_disabled_cal', dc); this._persist('plan_hidden', h);
        this.setState({ hiddenCal: hc, disabledCal: dc, hidden: h });
      },

      // ── A. 설정 계정 카드의 「할 일 연결」 블록 뷰모델 ──
      _gtAcctCardVM(accountId, acc) {
        const sw = !!this.state.gtasksSwitching;
        const cur = this._gtasksAccountId();
        const on = !!accountId && cur === accountId;
        const multi = (this.state.googleAccounts || []).length > 1;
        // 「한 계정에서만」은 계정이 둘 이상일 때만 — 하나뿐인데 그 말을 하면 없는 제약을 알리는 셈이다.
        // 권한이 없으면 «브라우저가 열린다»는 것을 누르기 «전»에 알린다(할 일 범위는 옵트인이다).
        const needConsent = !!accountId && !this._gtAcctHasScope(accountId);
        const desc = sw ? '계정을 바꾸는 중…'
          : on ? (multi ? '할 일은 한 계정에서만 사용할 수 있습니다.' : '이 계정의 Google 할 일을 사용합니다.')
          : cur ? ('지금은 ' + this._gtAcctName(cur) + '의 할 일을 사용 중입니다.')
          : needConsent ? '켜면 Google 할 일 권한을 요청합니다.'
          : '켜면 이 계정의 Google 할 일을 사용합니다.';
        return {
          todoLink: true, todoLinkOn: on, todoLinkDesc: desc,
          todoLinkTrack: on ? acc : 'var(--line,#D2D7E2)', todoLinkKnobX: on ? 16 : 2,
          // 전환 중에는 «양쪽» 카드를 비활성한다. 켜는 쪽만 막으면 그 사이 다른 카드를 눌러 절차가 겹친다.
          todoLinkOpacity: sw ? '.55' : '1', todoLinkPE: sw ? 'none' : 'auto',
          todoLinkBadge: on && !sw,
          onTodoLink: () => this._gtAcctToggle(accountId),
        };
      },

      // ── B. 확인창 3종 — 셋 다 같은 모양·같은 accent 버튼. 빨강은 삭제에만 남긴다 ──
      _gtAcctConfirmVM() {
        const c = this.state.gtAcctConfirm;
        if (!c) return { gtAcctConfirmOn: false };
        const t = {
          on: c.count ? {
            title: '이 PC의 할 일 ' + c.count + '개를 Google로 옮깁니다',
            body: c.to + ' 계정으로 옮기면 다른 기기에서도 같은 할 일을 볼 수 있습니다. 원본은 복구용으로 이 PC에 보관됩니다.'
              + (c.consent ? '\n\n먼저 브라우저에서 Google 할 일 권한을 확인해 주세요.' : ''),
            ok: '옮기고 연결', reassure: '',
          } : {
            // 옮길 것이 없어도 «권한»은 받아야 한다 — 제목이 그 성격을 말한다(브라우저가 열린다).
            title: 'Google 할 일 권한이 필요합니다',
            body: c.to + ' 계정의 할 일을 쓰려면 브라우저에서 권한을 한 번 확인해야 합니다.\n\n캘린더 권한은 이미 있으므로 다시 묻지 않습니다.',
            ok: '권한 확인', reassure: '',
          },
          off: {
            title: 'Google 할 일 연동을 끕니다',
            body: '할 일은 Google에 그대로 남고 이 앱에서만 보이지 않습니다. 마감일 항목도 달력에서 사라집니다.\n\n앞으로 추가하는 할 일은 이 PC에만 저장됩니다.',
            // 안심 문장은 본문에서 «꺼내» 초록 블록으로. 성격이 다른 문장이라 섞여 있으면 안 읽힌다.
            ok: '끄기', reassure: '다시 켜면 그대로 돌아옵니다.',
          },
          switch: {
            title: '할 일 계정을 바꿉니다',
            body: c.from + '의 할 일은 이 앱에서 보이지 않게 되고, 대신 ' + c.to + '의 할 일이 표시됩니다.\n\n할 일은 계정 간에 옮길 수 없습니다.'
              + (c.consent ? '\n\n먼저 브라우저에서 ' + c.to + ' 의 할 일 권한을 확인해 주세요.' : ''),
            ok: '바꾸기', reassure: '',
          },
        }[c.kind];
        return {
          gtAcctConfirmOn: true, gtAcctTitle: t.title, gtAcctBody: t.body,
          gtAcctReassure: t.reassure, gtAcctHasReassure: !!t.reassure, gtAcctOkLabel: t.ok,
          gtAcctOkRun: () => this._gtAcctConfirmRun(), gtAcctCancel: () => this._gtAcctConfirmCancel(),
        };
      },

      // ── C·D·E. 할 일 패널의 상태 표시 ──
      //   지속 «상태»(실패·꺼짐)는 그 자리에 블록으로. 어두운 전역 스낵바는 이 화면들에서 쓰지 않는다.
      _gtAcctPanelVM(active, hasRows) {
        const sw = !!this.state.gtasksSwitching;
        // 지정된 계정이 없으면(끔·미지정·미연결 전부) 할 일은 이 PC에 저장된다 — 라벨의 뜻 그대로다.
        const off = !this._gtasksAccountId();
        const failed = this._gtasksLastLoadOk === false;
        const netOff = !!this.state.netOffline;
        const reconsent = !!this.state.gtasksReconsent && !!(this.state.googleStatus && this.state.googleStatus.connected);
        const vm = {
          gtSwitching: sw,
          gtSkelOn: sw && !!this.state.gtSkel,
          gtSlowOn: sw && !!this.state.gtSlow,
          // 「N개 남음」 자리를 그대로 쓴다 — 새 표면을 만들지 않는다.
          gtHeadNote: sw ? '계정을 바꾸는 중…' : '',
          gtLocalBadge: off && !sw,     // 「이 PC」 — 상태가 지속되는 한 표시도 지속한다
          gtOfflineOn: false, gtOfflineText: '',
          gtFailOn: false, gtFailBg: '', gtFailFg: '', gtFailText: '', gtFailSub: '',
          gtFailBtnOn: false, gtFailBtnRun: () => this.gtasksReconnect(),
          gtFailLinkOn: false, gtFailLinkRun: () => this.loadGTasks(),
          gtEmptyOn: false, gtEmptyTitle: '', gtEmptySub: '', gtEmptyLinkOn: false,
          gtEmptyLinkRun: () => this.setState({ screen: 'settings', settingsTab: 'accounts' }),
        };
        if (sw) return vm;

        // 오프라인: 목록을 «그대로 두고» 위에 한 줄. 데이터는 유효하고 신선도만 불확실하다.
        if (active && netOff && hasRows) { vm.gtOfflineOn = true; vm.gtOfflineText = this._gtAcctLastOkLabel(); }

        // 실패 블록은 보여줄 목록이 없을 때만 — 목록이 살아 있으면 오프라인 줄로 충분하다.
        if (!hasRows && failed && !off) {
          if (reconsent) {
            // ⚠️ 배너와 «겹치지 않는다». 가이드 D 는 「배너를 닫았을 때만 이 블록에 버튼」이었는데
            //    우리 배너에는 닫기가 없다 — 그래서 블록은 항상 같은 말을 반복하는 노란 덩어리가
            //    하나 더 쌓이기만 했다(실제 화면). 배너가 설명과 행동을 둘 다 갖고 있으므로 숨긴다.
            vm.gtFailOn = false;
          } else if (netOff) {
            vm.gtFailOn = true; vm.gtFailBg = 'var(--surface2,#F5F6FA)'; vm.gtFailFg = 'var(--text2,#4A4F60)';
            vm.gtFailText = '오프라인이라 할 일을 불러오지 못했습니다.'; vm.gtFailSub = '';
            vm.gtFailLinkOn = true;
          } else {
            // 중립 회색이다. 사용자 잘못이 아니고 다음 시도로 풀릴 일에 경고색을 쓰면 경고가 값싸진다.
            vm.gtFailOn = true; vm.gtFailBg = 'var(--surface2,#F5F6FA)'; vm.gtFailFg = 'var(--text2,#4A4F60)';
            vm.gtFailText = '할 일을 불러오지 못했습니다.'; vm.gtFailSub = '';
            vm.gtFailLinkOn = true;
          }
          return vm;
        }

        if (!hasRows) {
          vm.gtEmptyOn = true;
          if (off) {
            // 「할 일이 없습니다」로 끝내면 이관을 마친 사용자는 잃어버렸다고 믿는다. 실제로는 구글에 그대로 있다.
            vm.gtEmptyTitle = '이 PC에 저장된 할 일이 없습니다';
            vm.gtEmptySub = 'Google 할 일은 그대로 있습니다.';
            vm.gtEmptyLinkOn = true;
          } else {
            vm.gtEmptyTitle = '할 일이 없습니다';   // 연동이 켜진 채 비었으면 그때는 정말 없는 것이다
          }
        }
        return vm;
      },

    });
  }
  global.PlanBCalendarRegisterGTaskAcctHelpers = registerPlanBCalendarGTaskAcctHelpers;
})(window);
