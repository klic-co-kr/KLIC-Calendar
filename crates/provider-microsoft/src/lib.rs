//! provider-microsoft — MS Graph Calendar adapter (Phase 3).
//!
//! 계약 원천: `docs/phase0/provider-api-contracts.md` §3(Microsoft Graph
//! 전체) + §0 공통 승격. 인증은 공개 클라이언트 PKCE(S256)·테넌트
//! `common`(§3.1), 동기화는 레거시에 없던 delta [갭]을 PRD §9.2 요구로
//! 신규 구현하되 창 의미는 legacy calendarView와 공유한다(§3.3).
//!
//! - [`oauth`] — PKCE(S256)·토큰 교환/갱신·[`oauth::TokenStore`]·
//!   [`oauth::LoopbackListener`] port. HTTP는 [`provider_api::HttpTransport`]
//!   주입만 쓴다(§9.4 — 자체 client 생성 금지, ureq/reqwest 미사용).
//! - [`mapping`] — Graph event DTO → canonical [`domain::Event`](§3.4),
//!   `changeKey` → `Revision::ChangeKey`(§3.6 [PRD 요구]), 쓰기 본문 작성.
//! - [`graph`] — endpoint 작성·`Prefer: outlook.timezone`(§3.2)·nextLink
//!   페이지네이션(§3.3-2, 가드 20000)·상태 정규화(§3.5·§0.3).
//! - [`provider`] — [`provider::MsGraphProvider`]: delta 증분(§3.3 [갭])·
//!   deltaLink 만료(410)/부재 → full sync 폴백 시그널·`@removed` tombstone
//!   후보·§0.2 빈 목록 승격 방어·EventReader/EventWriter.
//!
//! 소유권 경계: raw Graph JSON은 crate 밖으로 나가지 않는다(§9.3 — 경계를
//! 넘는 것은 canonical 타입뿐). 네트워크 단절은 승격으로만 다룬다(§0.1 —
//! "빈 목록 = 성공" 해석 금지).
//!
//! ## 판정 기록(계약 문서에 열거되지 않아 이 crate이 정한 것)
//!
//! 1. **카테고리 preset→hex 실측표**(ms-graph.js:461-471)는 계약 문서에
//!    값이 열거되지 않았다 — 실측 없는 hex를 지어내지 않고
//!    [`mapping::GraphCategory`]는 preset 인덱스까지만 정규화한다.
//!    hex 환산은 서버 정본 확보 후 보강 과제다.
//! 2. **조건부 쓰기(If-Match changeKey) 보류** — `ProviderError`에
//!    Conflict variant가 없어 412를 정직하게 표현할 수 없다. 레거시도
//!    changeKey를 쓰지 않았으므로(§3.6) v1은 패리티 유지. provider-api
//!    오류 계약 확장이 선행 과제다.
//! 3. **RSVP·폴백 신호의 port 밖 제공** — [`provider::RsvpResponse`]·
//!    [`provider::MsSyncOutcome`]은 구체 타입 메서드로만 접근한다(ICS
//!    `sync_with_report`와 같은 과도 패턴).
//! 4. **존 정보는 `start.timeZone` 필드뿐**(§3.8-1) — 무효 존 이름은 이벤트
//!    스킵+통계(degrade), 전량 오염 시 §0.2 승격 판정은 provider가 한다.
//! 5. **그룹 캘린더(`/me/memberOf`)는 v1 delta 범위 밖** — 관리자 동의
//!    안내([`oauth::GROUP_SCOPE_ADMIN_NOTICE`])만 노출한다. 개인·공유
//!    캘린더(/me/calendars, Calendars.ReadWrite.Shared)가 v1 대상이다.

pub mod graph;
pub mod mapping;
pub mod oauth;
pub mod provider;

pub use graph::{
    DeltaExpired, DeltaStream, GraphClient, ParsedPage, PageOutcome, RejectedResponse,
    WriteOutcome, CALENDAR_TOP, EVENT_PAGE_TOP, EVENT_SELECT, FALLBACK_CALENDAR_COLOR,
    GRAPH_BASE, MAX_PAGES,
};
pub use mapping::{build_event_body, parse_event_value, GraphCalendarDto, GraphCategory, ParsedGraphItem, UNTITLED_SUBJECT};
pub use oauth::{
    exchange_code, refresh_tokens, MsAuthConfig, Pkce, TokenSet, TokenStore, LoopbackCode,
    LoopbackListener, GROUP_SCOPE_ADMIN_NOTICE, MS_SCOPES, MS_TENANT_DEFAULT,
    TOKEN_REFRESH_MARGIN_SECS,
};
pub use provider::{
    ConnectSession, MsGraphProvider, MsSyncOutcome, RsvpResponse, SkippedCalendar,
};
