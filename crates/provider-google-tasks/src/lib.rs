//! provider-google-tasks — Google Tasks adapter (Phase 3 네 번째 contract
//! provider).
//!
//! 계약 원재료는 `docs/phase0/provider-api-contracts.md` §2 (레거시
//! google-tasks.js의 전수 관측) + §0 (공통 승격 계약)이며, 각 모듈 doc에
//! 관측 유지/판정을 기록한다. PRD §9.0.2 — 할 일은 캘린더 Event에
//! 우겨넣지 않는 별도 port([`TaskProvider`])로 간다.
//!
//! - [`normalize`] — Tasks API v1 DTO ↔ canonical [`domain::Task`](§2.4)와
//!   쓰기 방향 body 조립(§2.4/§2.7 — due 자정 UTC 조립, completed:null).
//! - [`provider`] — tasklists.list·tasks.list 페이지네이션(§2.2),
//!   insert/patch/delete(§2.2), fan-out 집계와 "빈 목록 = 성공" 방지
//!   (§0.1/§0.2/§2.5)를 [`provider_api::TaskProvider`]로 구현.
//!
//! ## NEED_RECONSENT 규약 (이 provider의 핵심 경로 — §2.5, PRD §9.0.2)
//!
//! tasks 스코프는 옵트인(§1.1 — sensitive 범위)이므로 기존 연결 계정은
//! 스코프를 못 가진 상태가 흔하다. 이 crate은 세 경로를 모두
//! [`provider_api::ProviderError::ReconsentRequired { account_id }`]로
//! 정규화한다 — ①저장 토큰 scope 문자열에 tasks 부재(fetch 전 차단),
//! ②응답 403 insufficient 본문(서버 정본, §1.8-4), ③invalid_grant 등
//! 토큰 사망(§2.5 isAuthErr — "스코프 오류와 구분하되 사용자가 할 일은
//! 같다"). 일반 오류로 흘리면 계정별 실패가 조용히 스킵되어 "빈 목록 =
//! 성공" 사고가 재현된다. 재동의 흐름은 OAuth client의
//! `include_granted_scopes=true`(§1.1)를 전제로 하며 authorize URL은
//! provider-google이 계약대로 조립한다.
//!
//! ## 재사용 경계
//!
//! OAuth 자산(provider-google `TokenStore`·`refresh_token`·`ensure_scopes`·
//! §2.5 판정표)은 **주입·호출만** 한다 — 레거시 google-tasks.js가
//! google-calendar.js의 클라이언트를 재사용한 관측(§2.1)의 port 분리판.
//! 스코프는 tasks만 요구한다.
//!
//! ## 소유권 경계
//!
//! - HTTP는 [`provider_api::HttpTransport`] port로만 수행한다(§9.4 —
//!   transport 실구현은 application이 주입, 테스트는 mock).
//! - 토큰 저장은 `TokenStore` port 너머(secure-store)다 — 이 crate은
//!   저장하지 않는다(PRD §16).
//! - googleapis SDK는 쓰지 않는다(PRD §7 — 계약 문서 관측 기반 직접 구현).
//! - 증분 동기화는 미구현이다 — Google Tasks는 sync token이 없고 레거시는
//!   `updated`를 저장만 했다(§2.6 delta X, [`Revision::Opaque`]로 보존).

pub mod normalize;
pub mod provider;

pub use normalize::{
    build_due_value, build_task_body, normalize_batch, normalize_completed, normalize_due,
    normalize_task, normalize_tasklist, GoogleTask, GoogleTaskPage, GoogleTasklist,
    GoogleTasklistPage, TaskStats, WriteMode, TASK_TITLE_FALLBACK, TASKLIST_TITLE_FALLBACK,
};
pub use provider::{
    percent_encode, GoogleTasksAccount, TasksOutcome, TasksProvider, DEFAULT_TASKLIST, SCOPE_TASKS,
    TASKLISTS_MAX_PAGES, TASKLISTS_MAX_RESULTS, TASKS_MAX_PAGES, TASKS_MAX_RESULTS,
};
