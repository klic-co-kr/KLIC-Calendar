//! AI 패널·CLI·MCP가 공유하는 도구 레지스트리 — 엔진(LLM)을 모르는 동기 라이브러리.
//!
//! 분류의 단일 원본은 `application::tool_policy`다. 도구는 정책 범위 안에서만 명령을
//! 보낼 수 있고(`dispatch_checked`), 쓰기는 제안 → 승인 → 적용 순서로만 실행된다.

pub mod args;
pub mod categories;
pub mod dispatch;
pub mod events;
pub mod notes;
pub mod proposal;
pub mod registry;
pub mod writes;
pub mod wrap;

pub use application::tool_policy::ToolPolicy;
pub use registry::approve_for_apply;
