// Purpose: 일정 폼 팝오버 공용 컴포넌트 — 시간·캘린더·색·알림 4종의 컨테이너/배치/닫기를 한 곳으로 통합.
//   (EVENT_FORM_GUIDE_V2 A-0·A-1·A-4·A-5. 마크업은 app.dc.html 단일 블록, 로직은 전부 이 파일 — APP_DC_RULES 준수)
//
// 왜 fixed 인가: 기존에는 팝오버가 #planb-create-scroll(사이드바 스크롤 컨테이너) 안에
//   position:absolute 로 있어 컨테이너 밖으로 한 픽셀도 못 나갔다. 방향만 뒤집어도
//   240px 짜리가 100px 공간에 들어가야 하는 상황은 그대로여서, 화면 기준 배치로 뺀다.
//   대신 앵커와 어긋나므로 스크롤이 시작되면 닫는다.
(function (global) {
  const GAP = 6;      // 앵커와 팝오버 사이
  const EDGE = 12;    // 화면 가장자리 최소 여백
  const MAXH = 240;   // 규격 상한(A-1)
  const MAXH_COLOR = 280; // 색만 예외 — 스와치+이름 3줄이 267px 라 240 이면 스크롤이 생기고 하단 고정 행이 마지막 줄을 가린다
  const W_TIME = 132; // 시간은 288개 목록이라 좁아야 세로 스캔이 빠름(A-5③ 예외)
  const W_WIDE = 300; // 캘린더·색·알림 — 패널(284) 밖으로 확장
  const W_DUE = 224;  // 할 일 마감일(TODO_PANEL_GUIDE §3) — 시안 규격
  const W_TMENU = 196; // 할 일 목록 관리 ⋯ 메뉴(§5)
  const W_TLIST = 228; // 할 일 추가 대상 선택 — 카드 안쪽 폭(사이드바 284 밖으로 나가지 않는다)
  const MAXH_DUE = 320; // 프리셋 3 + 미니 달력 6주 + 지우기가 잘리지 않는 높이

  function registerPlanBCalendarPopoverHelpers(Component) {
    if (!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      // 현재 열린 종류: 'time' | 'cal' | 'color' | 'remind' | null (기존 4개 플래그에서 파생)
      _popKind() {
        const s = this.state;
        if (s.timePickOpen) return 'time';
        if (s.calPickOpen) return 'cal';
        if (s.colorPickOpen) return 'color';
        if (s.remindPickOpen) return 'remind';
        // 사이드바 할 일 패널도 이 컨테이너를 쓴다(TODO_PANEL_GUIDE §3·§5 — 새 컴포넌트를 만들지 않는다).
        //   fixed + 앵커 rect 기준이라 「그 행 아래 6px」이 그대로 나오고, 사이드바 스크롤
        //   컨테이너에 잘리지도 않는다(전용 absolute 팝오버였다면 아래쪽 행에서 잘렸다).
        if (s.todoDue) return 'due';
        if (s.todoMenu) return 'todomenu';
        if (s.todoListPick) return 'todolist';
        return null;
      },
      _popOpen() { return !!this._popKind(); },

      // 열 때 앵커(트리거 요소)의 화면 좌표를 기억 → fixed 배치의 기준
      _popAnchor(e) {
        let r = null;
        try { const el = e && (e.currentTarget || e.target); if (el && el.getBoundingClientRect) r = el.getBoundingClientRect(); } catch (_) {}
        return r ? { l: r.left, t: r.top, r: r.right, b: r.bottom, w: r.width } : null;
      },
      _setPopAnchor(e, patch) {
        const a = this._popAnchor(e);
        this.setState({ ...patch, popAnchor: a || this.state.popAnchor || null });
        this._centerPopSel();
      },

      // 열릴 때 '선택된 항목'이 팝오버 세로 한가운데 오게 한다.
      //   시간(288개)뿐 아니라 알림·캘린더도 목록이 상한을 넘으면 선택값이 화면 밖/가장자리에 걸린다.
      //   scrollIntoView 는 컨테이너에 따라 어긋나므로 scrollTop 을 직접 계산.
      //   여기서 난 스크롤은 .pb-pop 안이라 _onPopScroll 이 무시한다(닫히지 않음).
      _centerPopSel() {
        setTimeout(() => {
          try {
            const doc = global.document; if (!doc) return;
            const pop = doc.querySelector('.pb-pop'); if (!pop) return;
            if (pop.scrollHeight <= pop.clientHeight) return;              // 스크롤이 없으면 건드릴 것 없음
            const el = pop.querySelector('.pb-pop-sel') || pop.querySelector('.tp-anchor');
            if (!el) return;
            pop.scrollTop = Math.max(0, el.offsetTop - (pop.clientHeight - el.offsetHeight) / 2);
          } catch (_) {}
        }, 0);
      },
      _closePop() {
        this.setState({ timePickOpen: null, calPickOpen: false, colorPickOpen: false, remindPickOpen: false, todoDue: null, todoMenu: false, todoListPick: false });
      },

      // 바깥이 스크롤되면 닫는다(앵커와 어긋나므로). componentDidMount 에서 1회 등록.
      //   ★ 팝오버 "안"에서 난 스크롤은 제외해야 한다 — 목록을 훑는 정상 조작이고,
      //     시간 팝오버는 열릴 때 scrollIntoView(자동 스크롤)를 하므로 그대로 두면 열리자마자 닫힌다.
      _initPopWatch() {
        if (this._popWatchInit) return; this._popWatchInit = true;
        this._onPopScroll = (ev) => {
          if (!this._popOpen()) return;
          try { const t = ev && ev.target; if (t && t.closest && t.closest('.pb-pop')) return; } catch (_) {}
          this._closePop();
        };
        try { global.addEventListener('scroll', this._onPopScroll, true); } catch (_) {}   // capture=true → 내부 스크롤 컨테이너도 잡음
        try { global.addEventListener('resize', () => { if (this._popOpen()) this._closePop(); }); } catch (_) {}
      },

      // 위/아래 자동 결정 + 화면 안으로 클램프 (A-5②)
      //   위 여유 = 앵커 top / 아래 여유 = 화면 높이 − 앵커 bottom
      //   기본 아래. 아래가 부족하고 위가 더 넓으면 위로 뒤집는다. max-height 는 선택된 쪽 여유에 맞춤.
      _popStyle() {
        const kind = this._popKind(); if (!kind) return '';
        const a = this.state.popAnchor;
        const vw = global.innerWidth || 1280, vh = global.innerHeight || 800;
        const W = kind === 'time' ? W_TIME : (kind === 'due' ? W_DUE : (kind === 'todomenu' ? W_TMENU : (kind === 'todolist' ? W_TLIST : W_WIDE)));
        const maxSpec = kind === 'color' ? MAXH_COLOR : (kind === 'due' ? MAXH_DUE : MAXH);
        if (!a) return `position:fixed;left:${EDGE}px;top:${EDGE}px;width:${W}px;max-height:${maxSpec}px;`;
        const below = vh - a.b - GAP - EDGE;
        const above = a.t - GAP - EDGE;
        const up = below < Math.min(maxSpec, 160) && above > below;
        const maxH = Math.max(120, Math.min(maxSpec, up ? above : below));
        // 할 일 패널은 앵커(배지·⋯)가 행 오른쪽 끝에 있어 «오른쪽 정렬»이라야 카드 안에 들어온다.
        //   왼쪽 정렬하면 좁은 앵커에서 팝오버가 사이드바 밖으로 뻗어 어느 행의 것인지 흐려진다.
        let left = (kind === 'due' || kind === 'todomenu') ? (a.r - W) : a.l;   // 목록 선택(todolist)은 칩 왼쪽 정렬
        if (left + W > vw - EDGE) left = vw - EDGE - W;   // 오른쪽으로 넘치면 당김
        if (left < EDGE) left = EDGE;
        const v = up ? `bottom:${Math.round(vh - a.t + GAP)}px` : `top:${Math.round(a.b + GAP)}px`;
        return `position:fixed;left:${Math.round(left)}px;${v};width:${W}px;max-height:${Math.round(maxH)}px;`;
      },

      // 마크업(app.dc.html 단일 블록)이 쓰는 뷰모델. 항목 배열은 기존 계산 결과를 그대로 받아 넘긴다.
      _popoverView(parts) {
        const kind = this._popKind();
        return {
          popOpen: !!kind,
          popIsTime: kind === 'time', popIsCal: kind === 'cal',
          popIsColor: kind === 'color', popIsRemind: kind === 'remind',
          popIsDue: kind === 'due', popIsTodoMenu: kind === 'todomenu', popIsTodoList: kind === 'todolist',
          popStyle: this._popStyle(),
          popClose: () => this._closePop(),
          ...(parts || {}),
        };
      },
    });
  }
  global.PlanBCalendarRegisterPopoverHelpers = registerPlanBCalendarPopoverHelpers;
})(window);
