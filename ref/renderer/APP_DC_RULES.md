<!-- Purpose: app.dc.html 수정 절대 룰. 이 파일을 편집하는 모든 사람/세션이 착수 전 반드시 읽는다. -->

# app.dc.html 수정 절대 룰 (ABSOLUTE — 세션·담당자 바뀌어도 유지)

`renderer/app.dc.html` 은 단일 파일 DC 렌더러다(현재 ~2,880줄). 비대화가 이 프로젝트의 핵심 통증 지점이라, 아래 룰을 **반드시** 지킨다.

## 1. 신규 기능 — app.dc.html 에 로직 인라인 금지

새 기능을 추가할 때 `app.dc.html` 에 넣어도 되는 것은 **오직 이 4가지뿐**:

1. **마크업 블록** — 프레임워크상 불가피(§3 참조). 압축된 한 블록 + 주석으로.
2. **state 필드** 몇 줄 — `class Component` 의 state 초기화 객체.
3. `<head>` 에 `<script src="./app/planb-<기능>-helpers.js"></script>` **1줄**.
4. 파일 하단(현재 ~2872–2877줄)에 `window.PlanBCalendarRegister<기능>(Component);` **등록 1줄**.

기능 **로직 전체**는 전용 파일로:

```
renderer/app/planb-<기능>-helpers.js
────────────────────────────────────
// Purpose: <기능> ...
(function (global) {
  function register<기능>(Component) {
    Object.assign(Component.prototype, {
      // …이 기능의 메서드 전부…
    });
  }
  global.PlanBCalendarRegister<기능> = register<기능>;
})(window);
```

- 순수/무상태 계산은 `planb-core-*.js` 의 `window.PlanBCalendarCore` 에 둔다.
- 다이얼로그/뷰 필드는 state 가 자동 노출되지 않으므로, 기존 `leaveConfirm` 처럼 **view-helper 반환값으로 명시 노출**한다.

## 2. 버그 수정 — 예외

기존 인라인 코드의 **버그 수정**은 그 자리에서 고쳐도 된다. 이 룰은 "새 로직 축적"을 막는 것이지, 기존 코드 수정을 막는 게 아니다.

## 3. 마크업은 파일 분리 불가 (프레임워크 한계)

`support.js` 가 `<x-dc>…</x-dc>` 의 innerHTML 을 **통째로** 템플릿으로 사용한다 — include / partial / slot 이 **없다**. 따라서 마크업은 `app.dc.html` 에 있어야 한다.
- `x-import`/`dc-import` 류 로딩이 dev·패키지 빌드 양쪽에서 검증되기 전까지 마크업을 외부로 옮기지 않는다.
- 대신 반복 인라인 스타일은 CSS 클래스로 빼서 마크업 줄 수를 줄인다.

## 4. 세부 룰

- 모든 파일 첫 줄에 `// Purpose: …` 헤더.
- 파일당 **500줄 이하**.
- 모듈 추가/삭제 시 [`app/README.md`](app/README.md) 모듈 목록을 **같은 커밋에서** 갱신.
- 헬퍼 분리가 로드 순서/등록 계약을 바꾸면 `app.dc.html`, `tests/load-planb-core.js`, `tests/planb-core-smoke.js` 를 동시 갱신.
- DC 런타임/템플릿 규칙은 [`DC_RUNTIME_RULES.md`](DC_RUNTIME_RULES.md) 참조.

## 착수 전 자문

> "이 로직이 app.dc.html 에 들어가나?" → 들어간다면 **전용 `planb-*-helpers.js` 부터 만들고 거기에 작성한다.**
