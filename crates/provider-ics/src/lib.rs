//! provider-ics — ICS 구독 읽기 전용 provider (Phase 3 첫 contract provider).
//!
//! PRD §22: OAuth 없이 Event 정규화·시간대·반복·종일·읽기경로·캐싱 모델을
//! 검증하는 최소 provider다. 계약 원재료는
//! `docs/phase0/provider-api-contracts.md` §5 (레거시 ics.js 수제 파서의
//! 전수 관측)이며, 각 모듈 doc에 관측 유지/개선 판정을 기록한다.
//!
//! - [`parser`] — folding 해제·라인 분해·컴포넌트 트리 (RFC 5545).
//! - [`normalize`] — VEVENT → canonical `domain::Event` (TZID 해석, DTEND
//!   폴백, RRULE/EXDATE/RECURRENCE-ID 매핑, VALARM 알림).
//! - [`transport`] — [`provider_api::HttpTransport`]의 ureq 실구현 (§9.4 —
//!   프록시·타임아웃·리다이렉트는 주입받는다).
//! - [`provider`] — 단일 구독 provider: sync(조건부 GET·tombstone 후보
//!   리포트)·accounts·calendars.
//!
//! 소유권 경계: 이 crate는 `provider-api` port만 의존하며 raw ICS 텍스트는
//! crate 밖으로 나가지 않는다 (PRD §9.3 — 경계를 넘는 것은 canonical 타입
//! 뿐). HTTP client 직접 생성은 [`transport::UreqTransport::new`] 단 하나다.

pub mod export;
pub mod import;
pub mod normalize;
pub mod parser;
pub mod provider;
pub mod transport;

pub use normalize::{EventGroup, VEvent};
pub use parser::{Component, ContentLine, ParseStats};
pub use provider::{IcsProvider, IcsSubscription, SyncOutcome, ACCEPT, ICS_TIMEOUT, USER_AGENT};
pub use transport::{UreqTransport, MAX_RESPONSE_BYTES};
