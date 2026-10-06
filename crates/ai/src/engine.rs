//! 엔진 계약 — 동의 게이트와 이벤트. rig 구현은 rig_engine, 스크립트 재생은 bridge 테스트.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// 외부 전송 동의 — 수락 기준 C: 동의 없이 엔진이 보내는 요청은 0건이어야 한다.
#[derive(Clone, Default)]
pub struct Consent(Arc<AtomicBool>);

impl Consent {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set(&self, granted: bool) {
        self.0.store(granted, Ordering::SeqCst);
    }
    pub fn granted(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// 공급자 와이어 — rig의 공급자별 클라이언트에 대응(2026-10-05 확장).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Wire {
    /// OpenAI 호환 chat/completions — OpenAI·Ollama·게이트웨이.
    #[default]
    OpenAi,
    /// Anthropic Messages API.
    Anthropic,
    /// Google Gemini generateContent.
    Gemini,
}

/// 엔진 구성 — 앱이 주입한다(키체인·프록시 결정은 app 계층, Phase 2-2).
#[derive(Clone)]
pub struct Config {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub wire: Wire,
    /// 프록시 — None이면 직접 연결. app은 net::options 결과에서 뽑아 넣는다.
    pub proxy_url: Option<String>,
    /// 외부 MCP 서버(stdio) — 턴마다 접속해 도구를 합친다(2026-10-05).
    pub mcp_servers: Vec<crate::mcp::McpServerCfg>,
}

/// 루프가 UI로 흘리는 사건 — 제안 카드·델타·완료·실패.
pub enum EngineEvent {
    Delta(String),
    Proposal(crate::bridge::ProposalHandle),
    Done(String),
    Failed(String),
}

/// LLM 엔진 경계 — 패널·CLI는 이 트레이트만 본다(rig 숨김).
pub trait LlmEngine: Send + Sync {
    /// 프롬프트 1턴. 동의 게이트는 구현 첫머리에서 강제한다.
    fn run(
        &self,
        prompt: &str,
        bridge: &crate::bridge::Bridge,
        events: &dyn Fn(EngineEvent),
    ) -> Result<String, String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(dead_code)]
    struct Refusing;

    impl LlmEngine for Refusing {
        fn run(&self, _: &str, _: &crate::bridge::Bridge, _: &dyn Fn(EngineEvent)) -> Result<String, String> {
            Err("동의 필요".into())
        }
    }

    #[test]
    fn 동의는_기본_거부() {
        let c = Consent::new();
        assert!(!c.granted());
        c.set(true);
        assert!(c.granted());
        c.set(false);
        assert!(!c.granted(), "철회 가능");
    }
}
