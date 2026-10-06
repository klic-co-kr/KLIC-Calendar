// Purpose: 주간/일 뷰 카드 hover 미리보기 팝오버 (OVERLAP_UX_GUIDE 개정 §hover).
//   마크업은 app.dc.html 단일 블록, 로직은 전부 이 파일(APP_DC_RULES 준수).
//
// 왜 팝오버인가: 이전 판의 '제자리에서 우측 확장'은 폭에 탈출구가 없다. 칸 안에 머물면
//   132px 이라 긴 제목이 여전히 잘리고, 칸을 넘으면 다른 요일 칸을 덮어 그 날 일정으로
//   오독된다. 카드는 그대로 두고 격자 위에 별개 표면을 띄우면 둘 다 피한다.
(function (global) {
  const W = 260;        // 팝오버 폭(규칙4)
  const GAP = 8;        // 카드와의 간격
  const EDGE = 12;      // 화면 가장자리 최소 여백
  const OPEN_MS = 250;  // 카드 사이를 지나갈 때 연달아 뜨지 않게(규칙2)
  const CLOSE_MS = 120; // hover bridge — 카드→팝오버 이동 여유(규칙7)
  const CURSOR_UP = 16; // 팝오버 상단 = 커서 y − 16
  const EST_H = 200;    // 첫 페인트용 추정 높이(직후 _evHoverAdjust 가 실측으로 덮는다)
  // ⚠️ 새 hover 대상을 추가할 땐 «반드시» 이 목록에도 넣어야 한다. onMouseEnter 만 달면 위임 추적기가
  //   closest(CARD_SEL) 실패로 보고 _evHoverLeave() 를 즉시 불러 «열기 타이머를 그 자리에서 지운다» —
  //   팝오버가 깜빡이지도 않아 원인을 찾기 어렵다.
  const CARD_SEL = '.wk-ev, .sbs-ev, .pbtd-row, .pb-hlbar-gt';  // 주간·일간(wk) / 나란히(sbs) 카드 + 사이드바 할 일 행 + 종일 밴드의 할 일 칩

  function registerPlanBCalendarEvHoverHelpers(Component) {
    if (!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {

      // 「카드에 다 담기지 못한 정보가 하나라도 있으면」 띄운다(규칙2 개정).
      //   제목만 보면, 제목이 짧아도 시간이 잘린 카드를 놓친다(실측: 폭 96px 「(제목 없음)」 +
      //   「오전 10:00 – 오…」. 제목이 플레이스홀더라 시간이 유일한 식별자인데 그게 잘렸다).
      //   판정 기준은 폭이 아니라 '잘렸는가'다 — 폭 90px 단독 조건은 제거했다.
      //     a) 카드 안 어느 텍스트 줄이든 잘림(제목·시간·장소 각각 실측)
      //     b)+c) 폭·높이 축약으로 아예 안 그려진 정보가 있음(data-evhidden, 렌더 때 계산)
      //   실측은 렌더 후에만 가능하므로 hover 시점에 훑되, 결과를 카드 크기 키로 캐시한다
      //   (크기가 바뀌면 키가 달라져 자동 무효화 — 매 hover 재측정 방지).
      _evHoverShouldOpen(cardEl) {
        if (!cardEl) return false;
        try {
          const r = cardEl.getBoundingClientRect();
          const key = Math.round(r.width) + 'x' + Math.round(r.height);
          if (cardEl._evHovKey === key) return cardEl._evHovVal;
          let v = cardEl.getAttribute('data-evhidden') === '1';
          if (!v) {
            const lines = cardEl.querySelectorAll('[data-evline]');
            for (let i = 0; i < lines.length; i++) {
              if (lines[i].scrollWidth > lines[i].clientWidth + 1) { v = true; break; }
            }
          }
          cardEl._evHovKey = key; cardEl._evHovVal = v;
          return v;
        } catch (_) { return false; }
      },

      _evHoverClearTimers() {
        if (this._evHoverOpenT) { clearTimeout(this._evHoverOpenT); this._evHoverOpenT = null; }
        if (this._evHoverCloseT) { clearTimeout(this._evHoverCloseT); this._evHoverCloseT = null; }
      },

      // 「지금 커서 아래에 무엇이 있는가」 하나로 생존을 판정한다(위임 추적).
      //   닫기를 카드 mouseleave·빈 곳·새 팝오버 열림에 나눠 걸었더니 「조건 미달인 넓은 카드로
      //   직행」 경로가 어디에도 안 걸려 옛 팝오버가 남았다. 정확히는 새 카드의 mouseenter 가
      //   맨 먼저 닫기 타이머를 지우는데, 그 카드가 조건 미달이라 열리지도 않아 아무도 닫지 않는다.
      //   그래서 판정을 한 곳으로 모은다 — 주인이 아닌 카드에 닿는 순간 조건 판정 이전에 닫는다.
      //   window 에 거는 이유: 뷰 3종(주간·일간·나란히)의 그리드가 각각이고 재렌더로 교체되므로,
      //   컨테이너에 붙이면 붙였다 떼는 관리가 늘어난다. '컨테이너 mouseleave' 자리는
      //   card===null 경로와 창 밖 mouseout(relatedTarget 없음)이 대신한다.
      //   ⚠️ 이 추적이 React 의 onMouseEnter 보다 먼저 온다고 가정하면 안 된다(_evHoverDropPopover
      //   주석 참조). 그래서 같은 판정을 _evHoverEnter 에도 두어 어느 쪽이 먼저 와도 결과가 같다.
      _evHoverInit() {
        if (this._evHovBound) return;
        this._evHovCY = 0;        // 최신 커서 y — 열릴 때 이 값으로 세로 위치를 잡고 그 뒤엔 고정
        this._evHovEl = null;     // 지금 뜬 팝오버의 주인 카드
        this._evHovOverEl = null; // 커서 아래 카드(열기 타이머 발화 시점 검증용)
        this._evHovMove = (e) => { this._evHovCY = e.clientY; };
        this._evHovOver = (e) => this._evHoverTrack(e);
        // 창(문서) 밖으로 나가는 경우 — relatedTarget 이 없다. 컨테이너 mouseleave 와 같은 자리.
        this._evHovOut = (e) => { if (!e.relatedTarget) { this._evHovOverEl = null; this._evHoverLeave(); } };
        global.addEventListener('mousemove', this._evHovMove, { passive: true });
        global.addEventListener('mouseover', this._evHovOver, true);
        global.addEventListener('mouseout', this._evHovOut, true);
        this._evHovBound = true;
      },

      _evHoverDispose() {
        if (!this._evHovBound) return;
        global.removeEventListener('mousemove', this._evHovMove, { passive: true });
        global.removeEventListener('mouseover', this._evHovOver, true);
        global.removeEventListener('mouseout', this._evHovOut, true);
        this._evHovBound = false;
      },

      // 닫기 예약만 취소한다. 열기 대기(OPEN_MS)까지 지우면 같은 카드 안에서 자식 요소를 지날 때
      //   재발화하는 mouseover 가 매번 대기를 없애 팝오버가 영영 안 뜬다.
      _evHoverKeepAlive() { if (this._evHoverCloseT) { clearTimeout(this._evHoverCloseT); this._evHoverCloseT = null; } },

      // 「지금 뜬 팝오버」만 즉시 거둔다. 열기 대기(OPEN_MS)는 건드리지 않는다 — 이게 핵심이다.
      //   ⚠️ React(18) 함정: onMouseEnter 는 native mouseover 가 아니라 native **mouseout** 에서
      //   leave 와 함께 디스패치된다(EnterLeave 플러그인이 relatedTarget 으로 to 를 안다).
      //   그래서 A→B 로 곧장 옮기면 순서가 「onMouseLeave(A) → onMouseEnter(B) → mouseover(B)」다.
      //   위임 추적이 도착한 시점엔 이미 B 의 열기 대기가 걸려 있어서, 대기를 근거로 살려두면
      //   B 가 조건 미달일 때 옛 팝오버가 그대로 남는다(느리게 옮기면 중간 빈 곳의 지연 닫기가
      //   먼저 끝나 닫히므로, 빠를 때만 남아 타이밍 버그처럼 보였다).
      //   그러니 '대기 중인 카드'는 생존 근거로 쓰지 않고, 닫기와 열기를 서로 독립으로 둔다.
      _evHoverDropPopover() {
        this._evHoverKeepAlive();   // 예약 닫기는 정리(여기서 즉시 닫으므로)
        this._evHovEl = null;
        if (this.state.evHover) this.setState({ evHover: null });
      },

      _evHoverTrack(e) {
        let t = null;
        try { t = e.target; } catch (_) {}
        if (!t || !t.closest) return;
        this._evHovCY = e.clientY;
        if (t.closest('.pb-evhov')) { this._evHoverKeepAlive(); return; }     // hover bridge(규칙7)
        const card = t.closest(CARD_SEL);
        this._evHovOverEl = card || null;
        // 빈 곳 — 유예 후 닫기. 띄울 것도 닫을 것도 없으면(달력 밖 화면 등) 타이머를 만들지 않는다.
        if (!card) { if (this.state.evHover || this._evHoverOpenT) this._evHoverLeave(); return; }
        if (card === this._evHovEl) { this._evHoverKeepAlive(); return; }     // 주인 위 — 유지
        this._evHoverDropPopover();  // 그 밖의 카드 — 조건 판정 이전에 무조건 닫는다
      },

      _evHoverEnter(domEv, eid) {
        this._evHoverClearTimers();
        let el = null;
        try { el = domEv && (domEv.currentTarget || domEv.target); } catch (_) {}
        if (!el) return;
        // 위임 추적과 같은 판정을 여기서도 한 번 — 순서에 기대지 않으려는 것이다(위 React 함정).
        //   다른 카드에 들어온 순간 옛 팝오버는 끝이다. 이 카드가 조건에 맞는지는 그다음 문제다.
        if (el !== this._evHovEl) this._evHoverDropPopover();
        // 이미 이 카드의 팝오버가 떠 있으면 다시 열지 않는다 — 팝오버에서 카드로 되돌아올 때
        //   mouseenter 가 재발화하는데, 그때 다시 열면 세로 위치가 새 커서 y 로 옮겨간다(고정 위반).
        else if (this.state.evHover) return;
        this._evHoverOpenT = setTimeout(() => {
          this._evHoverOpenT = null;
          if (this._evHovOverEl && this._evHovOverEl !== el) return;  // 대기 중 커서가 떠났다
          if (!this._evHoverShouldOpen(el)) return;
          let r = null;
          try { r = el.getBoundingClientRect(); } catch (_) {}
          if (!r) return;
          this._evHovEl = el;
          // cy 는 '열리는 순간'의 커서 높이. state 에 박아두므로 이후 마우스를 움직여도 흔들리지 않는다.
          this.setState({ evHover: { eid, l: r.left, t: r.top, r: r.right, b: r.bottom, cy: this._evHovCY } });
        }, OPEN_MS);
      },

      _evHoverLeave() {
        if (this._evHoverOpenT) { clearTimeout(this._evHoverOpenT); this._evHoverOpenT = null; }
        if (this._evHoverCloseT) clearTimeout(this._evHoverCloseT);
        this._evHoverCloseT = setTimeout(() => {
          this._evHoverCloseT = null;
          this._evHovEl = null;
          if (this.state.evHover) this.setState({ evHover: null });
        }, CLOSE_MS);
      },

      _evHoverClose() {
        this._evHoverClearTimers();
        this._evHovEl = null;
        if (this.state.evHover) this.setState({ evHover: null });
      },

      // 세로는 커서 y 기준(카드 상단 정렬 폐기). 3시간짜리 카드의 아래쪽을 hover 하면
      //   팝오버가 한참 위에 떠 시선이 튀었다. 기준점 a.cy 는 '열린 순간'의 커서 y 로 고정이라
      //   읽는 중에 따라 움직이지 않는다.
      // 가로는 규칙3 그대로 — 요일 칸이 아니라 화면 경계 기준으로 flip. 팝오버가 칸을 넘는 건
      //   문제가 아니다(격자 위에 뜬 별개 표면이고 그림자·1px 테두리가 그것을 말한다).
      _evHoverStyle() {
        const a = this.state.evHover; if (!a) return 'display:none;';
        const vw = global.innerWidth || 1280, vh = global.innerHeight || 800;
        let left = a.r + GAP;
        if (left + W > vw - EDGE) left = a.l - GAP - W;      // 우측 공간 없으면 좌측으로
        if (left < EDGE) left = EDGE;
        const maxH = Math.max(120, vh - EDGE * 2);
        const top = this._evHoverTop(EST_H);
        return `position:fixed;left:${Math.round(left)}px;top:${Math.round(top)}px;width:${W}px;max-height:${Math.round(maxH)}px;`;
      },

      // 커서 y − 16, 화면 밖으로 나가는 만큼만 clamp.
      _evHoverTop(h) {
        const a = this.state.evHover; if (!a) return EDGE;
        const vh = global.innerHeight || 800;
        const base = (typeof a.cy === 'number') ? a.cy : a.t;
        let top = base - CURSOR_UP;
        if (top + h > vh - EDGE) top = vh - EDGE - h;   // 하단이 잘리면 위로 당김
        if (top < EDGE) top = EDGE;                     // 상단은 그다음 — 짧은 화면에서 상단 우선
        return top;
      },

      // 높이는 내용에 따라 달라져 렌더 전에는 모른다. 추정치(EST_H)로 먼저 그린 뒤 같은 프레임에서
      //   실측으로 덮는다 — 페인트 전이라 깜빡이지 않는다.
      _evHoverAdjust() {
        if (!this.state.evHover) return;
        try {
          const el = document.querySelector('.pb-evhov');
          if (!el) return;
          const h = el.offsetHeight;
          if (!h) return;
          el.style.top = Math.round(this._evHoverTop(h)) + 'px';
        } catch (_) {}
      },

      // 내용은 상세 사이드바의 압축판(규칙5). 편집·삭제·RSVP 는 넣지 않는다.
      _evHoverView() {
        const h = this.state.evHover;
        // 사이드바 할 일 행도 이 팝오버를 쓴다(TODO_PANEL_GUIDE §8) — 제목 전문 + 「8월 20일 (목) 마감 · Work」 한 줄.
        if (h && String(h.eid).startsWith('todo:')) {
          const tv = this._todoHoverView ? this._todoHoverView(h.eid) : null;
          if (!tv) return { evHoverOn: false };
          return {
            evHoverOn: true, evHoverStyle: this._evHoverStyle(),
            evHoverHasChip: false,   // 시안대로 «제목 + 한 줄»만 — 칩을 두면 목록명이 두 번 나온다
            evHoverTitle: tv.title,
            evHoverHasTime: !!tv.sub, evHoverTime: tv.sub,   // 마감일도 목록명도 없으면 줄 자체를 두지 않는다
            evHoverKeep: () => { this._evHoverKeepAlive(); }, evHoverOut: () => this._evHoverLeave(),
            evHoverClick: () => this._evHoverClose(),
          };
        }
        const e = h ? this.findEv(h.eid) : null;
        if (!e) return { evHoverOn: false };
        const ci = this._eventCalInfo(e);
        const mi = this._meetInfo ? this._meetInfo(e) : { isMeeting: false, provider: '' };
        const core = global.PlanBCalendarCore;
        const locRaw = String(e.loc || '').trim();
        const locIsMeet = core.isMeetingLocation ? core.isMeetingLocation(e.loc, mi.url) : false;
        const att = Array.isArray(e.attendees) ? e.attendees : [];
        return {
          evHoverOn: true, evHoverHasTime: true, evHoverHasChip: true,
          evHoverStyle: this._evHoverStyle(),
          evHoverCalDot: ci.color,
          evHoverCalName: ci.name,
          evHoverCalNick: ci.nick || '',
          // 상세 사이드바 칩과 동일 구성(색 점 + provider 로고 + 캘린더명 + 닉네임) — 두 화면이 같아야 같은 것으로 읽힌다
          evHoverIsGoogle: e.source==='google'||e.source==='gtask',
          evHoverIsMs: e.source==='ms',
          evHoverIsApple: e.source==='caldav' && !this._isNaverAcct(e.acct) && !this._isWorksAcct(e.acct),
          evHoverIsNaver: e.source==='caldav' && this._isNaverAcct(e.acct),
          evHoverIsWorks: e.source==='caldav' && this._isWorksAcct(e.acct),
          evHoverIsNotion: e.source==='notion',
          evHoverIsIcs: e.source==='ics',
          // 일정 색 칩 — 상세 사이드바와 같은 조건(캘린더 색을 실제로 덮어썼을 때만).
          //   상속이면 소속 칩의 점이 이미 그 색이라 원이 둘로 보인다.
          evHoverHasColor: !!this._colorName(e.color) && String(e.color||'').toLowerCase()!==String(ci.color||'').toLowerCase(),
          evHoverColorDot: this._eventDot(e),
          evHoverColorName: this._colorName(e.color) || '',
          evHoverTitle: e.title || '(제목 없음)',
          evHoverTime: (this._isTaskEvent(e)
            ? ('할 일 · ' + (e.realDate.getMonth()+1) + '월 ' + e.realDate.getDate() + '일 마감')
            : (e.allDay ? '종일' : (this.fmt(e.start) + ' – ' + this.fmt(e.end)))),
          evHoverHasLoc: !!locRaw && !locIsMeet,
          evHoverLoc: locRaw,
          evHoverHasMeet: !!mi.isMeeting,
          evHoverMeet: mi.provider || '웹미팅',
          evHoverHasAtt: att.length > 0,
          evHoverAtt: '참석자 ' + att.length + '명',
          evHoverKeep: () => { this._evHoverKeepAlive(); },   // hover bridge
          evHoverOut: () => this._evHoverLeave(),
          evHoverClick: () => { this._evHoverClose(); this._evOpen(h.eid); },
        };
      },
    });
  }
  global.PlanBCalendarRegisterEvHoverHelpers = registerPlanBCalendarEvHoverHelpers;
})(window);
