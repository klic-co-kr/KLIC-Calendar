//! provider-google — Google Calendar adapter (Phase 3 두 번째 contract provider).
//!
//! 계약 원재료는 `docs/phase0/provider-api-contracts.md` §1 (레거시
//! google-calendar.js의 전수 관측) + §0 (공통 승격 계약)이며, 각 모듈 doc에
//! 관측 유지/개선 판정을 기록한다. 레거시에 없던 syncToken 증분 동기화는
//! 계약 문서 §1.3 [PRD 요구 갭]의 해소다(Google API 문서 기준 설계).
//!
//! - [`oauth`] — 루프백 PKCE OAuth 2.0(§1.1). authorize URL 생성, 코드
//!   교환·갱신, scope 판정, [`oauth::TokenStore`]·[`oauth::LoopbackListener`]
//!   port trait. 실 listen·실 저장은 application/platform이 주입한다.
//! - [`normalize`] — Google Event DTO → canonical [`domain::Event`](§1.4)와
//!   쓰기 방향 body 조립(§1.4 buildRequestBody 규칙).
//! - [`provider`] — events.list 페이지네이션·syncToken 증분(§1.3)·
//!   insert/patch/delete(§1.2)를 [`provider_api::EventReader`]/
//!   [`provider_api::EventWriter`]로 구현.
//!
//! ## 소유권 경계
//!
//! - HTTP는 [`provider_api::HttpTransport`] port로만 수행한다(§9.4 —
//!   이 crate에 HTTP client 의존이 없다. transport 실구현은 application이
//!   주입하고 테스트는 mock으로 대체한다).
//! - 토큰 저장은 [`oauth::TokenStore`] port 너머(secure-store)다 — 이
//!   crate은 저장하지 않는다(PRD §16).
//! - googleapis SDK는 쓰지 않는다(PRD §7 — 계약 문서 관측 기반 직접 구현).
//!
//! provider-ics 판단 3 선례 준용: `SyncPage`는 provider-api 소유라 리포트
//! 필드를 넣을 수 없으므로, 확장 결과는 [`provider::GoogleSyncOutcome`]으로
//! 반환하는 `sync_with_report` 구체 메서드를 제공한다.

pub mod account;
pub mod normalize;
pub mod oauth;
pub mod provider;

pub use account::GoogleAccountProvider;
pub use normalize::{NormalizeStats, SyncStats};
pub use oauth::{
    ensure_scopes, exchange_code, fetch_account_email, generate_state, refresh_token, OAuthConfig, Pkce,
    TokenSet, TokenStore, LoopbackListener, LoopbackRedirect, DEFAULT_SCOPES, SCOPE_CALENDAR_EVENTS,
    SCOPE_CALENDAR_READONLY, SCOPE_USERINFO_EMAIL, TOKEN_ENDPOINT, USERINFO_ENDPOINT,
    AUTH_ENDPOINT,
};
pub use provider::{
    GoogleCalendarBinding, GoogleCalendarProvider, GoogleSyncOutcome, RemoteCalendarInfo,
    CALENDAR_LIST_MAX_RESULTS, MAX_PAGES, MAX_RESULTS,
};
