//! # provider-api — provider port 계약 (PRD §9, Phase 1)
//!
//! 캘린더·할 일 provider가 구현하는 port의 trait·타입만 담는다. 구현체는
//! 없다 — Phase 3의 provider-* adapter crate가 구현한다 (PRD §6).
//!
//! ## 경계 계약
//!
//! - **특정 provider SDK 금지** (PRD §7): 의존은 domain·async-trait·serde뿐이다.
//! - **정규화는 adapter 몫** (PRD §9.3): 이 crate의 경계를 넘는 것은
//!   canonical domain 타입뿐이다 — raw DTO는 절대 통과하지 못한다.
//! - **오류 변환은 application 몫** (PRD §27): 이 crate의
//!   [`ProviderError`]를 `AppError`로 매핑하는 변환 계층은 application이
//!   소유한다.
//! - **HTTP는 주입** (PRD §9.4): provider가 HTTP client를 직접 생성하면
//!   프록시가 우회된다 — [`http::HttpTransport`] port만 쓴다.
//!
//! ## 모듈 지도 (PRD §24)
//!
//! | 모듈 | 내용 |
//! |---|---|
//! | [`capability`] | [`ProviderCapabilities`] — §9.1 단일 정의 |
//! | [`provider`] | [`ProviderDescriptor`]·[`EventReader`]·[`EventWriter`] — §9 |
//! | [`request`] | [`SyncRequest`]·생성/수정/삭제 입력 — §9.0.1 |
//! | [`task`] | [`TaskProvider`] — §9.0.2 |
//! | [`error`] | [`ProviderError`]·[`ProviderResult`] — §9·§27 |
//! | [`http`] | [`HttpTransport`] port — §9.4 |

pub mod capability;
pub mod error;
pub mod http;
pub mod provider;
pub mod request;
pub mod task;

pub use capability::ProviderCapabilities;
pub use error::{ProviderError, ProviderResult};
pub use http::{
    HttpMethod, HttpRequest, HttpResponse, HttpTransport, ProxySource, TransportOptions,
};
pub use provider::{Account, EventReader, EventWriter, ProviderDescriptor};
pub use request::{CreateEvent, DeleteEvent, SyncCursor, SyncPage, SyncRequest, UpdateEvent};
pub use task::{CreateTask, TaskList, TaskListId, TaskPage, TaskProvider, TaskRef, UpdateTask};
