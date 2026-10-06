//! AI 엔진 어댑터 — rig를 LlmEngine 뒤에 숨긴다(계획 2026-10-04-ai-engine-adapter).
//! app·application은 async 금지 규약 유지: rig 호출은 이 크레이트 안의 전용 런타임에서만.

pub mod bridge;
pub mod engine;
pub mod http;
pub mod mcp;
pub mod rig_engine;
pub mod runtime;
