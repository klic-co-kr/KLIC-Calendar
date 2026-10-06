//! AI 패널 설정 — 동의 서명·공급자 구성·키체인 API 키.
//! 동의는 (provider, base_url, model) 조합에 서명한다 — 공급자를 바꾸면 재동의(수락 기준 C).

use application::{AppCommand, CommandEffect, SecretKey, SecretValue, UpdateSettingsInput};
use serde_json::Value;

use crate::accounts_store::KeychainStore;
use crate::context;

pub const KEY_PROVIDER: &str = "aiProvider";
pub const KEY_MODEL: &str = "aiModel";
pub const KEY_BASE_URL: &str = "aiBaseUrl";
pub const KEY_CONSENT: &str = "aiConsent";
pub const KEYCHAIN_API_KEY: &str = "ai-api-key";
pub const KEY_MCP_SERVERS: &str = "aiMcpServers";

/// 공급자 정의 — 이름·와이어·기본 주소·추천 모델(2026-10-05 구조화·확장).
/// 와이어는 rig 공급자 클라이언트와 1:1(OpenAi=chat/completions, Anthropic=Messages, Gemini=generateContent).
pub struct ProviderDef {
    pub id: &'static str,
    pub name: &'static str,
    pub wire: Wire,
    pub base_url: &'static str,
    pub models: &'static [&'static str],
    /// 외부 전송 없음(동의 간소).
    pub local: bool,
}

pub use ai::engine::Wire;

/// 추천 모델 — 2026-10 기준 최신(검색 확정). 정확한 id는 각 공급자 문서에서 드러나므로
/// datalist는 제안일 뿐, 직접 입력이 언제든 가능하다.
pub const PROVIDERS: &[ProviderDef] = &[
    ProviderDef { id: "openai", name: "OpenAI · ChatGPT", wire: Wire::OpenAi,
        base_url: "https://api.openai.com/v1",
        models: &["gpt-6-astra", "gpt-6-sol", "gpt-6-luna", "gpt-5.6-sol"], local: false },
    ProviderDef { id: "anthropic", name: "Anthropic · Claude", wire: Wire::Anthropic,
        base_url: "https://api.anthropic.com/v1",
        models: &["claude-opus-5-5", "claude-sonnet-5-5", "claude-fable-5"], local: false },
    ProviderDef { id: "gemini", name: "Google · Gemini", wire: Wire::Gemini,
        base_url: "https://generativelanguage.googleapis.com/v1beta",
        models: &["gemini-3.8-flash", "gemini-3-pro", "gemini-3.7-flash"], local: false },
    ProviderDef { id: "ollama", name: "로컬 Ollama(이 기기에서만)", wire: Wire::OpenAi,
        base_url: "http://127.0.0.1:11434/v1",
        models: &["qwen3.8:27b", "qwen3.8", "gpt-oss:20b"], local: true },
    ProviderDef { id: "custom", name: "직접 입력(OpenAI 호환 게이트웨이)", wire: Wire::OpenAi,
        base_url: "", models: &[], local: false },
];

/// 공급자 id → 정의(없으면 custom 취급).
pub fn provider(id: &str) -> &'static ProviderDef {
    PROVIDERS.iter().find(|p| p.id == id).unwrap_or(&PROVIDERS[4])
}

/// 하위호환 — 기존 호출처럼 (이름, base, 모델) 튜플로.
pub const PRESETS: &[(&str, &str, &str)] = &[];

/// 동의 서명 — 설정 조합의 지문. 조합이 바뀌면 서명이 달라져 재동의가 필요해진다.
/// 순수 — 테스트 대상.
pub fn consent_signature(provider: &str, base_url: &str, model: &str) -> String {
    // FNV-1a — 짧고 의존성 없는 비암호 해시(동의 무효화 판별용이지 보안이 아니다).
    let mut h: u64 = 0xcbf29ce484222325;
    for b in format!("{provider}\u{1}{base_url}\u{1}{model}").bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// 로컬(외부 전송 없음) 공급자 판별 — 동의 화면 생략 근거(수락 기준 C 예외).
/// 순수 — 테스트 대상.
pub fn is_local_base_url(base_url: &str) -> bool {
    let host = base_url
        .strip_prefix("http://")
        .or_else(|| base_url.strip_prefix("https://"))
        .unwrap_or(base_url)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let host = host.rsplit_once(':').map_or(host, |(h, _)| h);
    matches!(host, "127.0.0.1" | "localhost" | "[::1]" | "::1")
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AiConfig {
    pub provider: String,
    pub base_url: String,
    pub model: String,
}

/// 설정 읽기(순수 아님 — dispatch). 값 없으면 빈 문자열.
pub fn read_config() -> AiConfig {
    let keys = [KEY_PROVIDER, KEY_MODEL, KEY_BASE_URL];
    let kv = match context::ctx().service.dispatch(AppCommand::ReadSettings(keys.iter().map(|s| s.to_string()).collect())) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv,
        _ => return AiConfig::default(),
    };
    let get = |k: &str| kv.iter().find(|(key, _)| key == k).and_then(|(_, v)| v.clone()).and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
    AiConfig { provider: get(KEY_PROVIDER), base_url: get(KEY_BASE_URL), model: get(KEY_MODEL) }
}

/// 동의 여부 — 저장된 서명이 현재 조합 서명과 같고 비어 있지 않아야 한다.
pub fn consent_granted(cfg: &AiConfig) -> bool {
    let stored = match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![KEY_CONSENT.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| k == KEY_CONSENT)
            .and_then(|(_, v)| v)
            .and_then(|v| v.as_str().map(str::to_string)),
        _ => None,
    };
    match stored {
        Some(sig) if !sig.is_empty() => {
            if is_local_base_url(&cfg.base_url) {
                true // 로컬은 외부 전송 없음 — 한번 동의했으면 유지
            } else {
                sig == consent_signature(&cfg.provider, &cfg.base_url, &cfg.model)
            }
        }
        _ => false,
    }
}

fn save_setting(key: &str, value: Value) -> Result<(), String> {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(UpdateSettingsInput { key: key.into(), value, expected_version: None }))
        .map(|_| ())
        .map_err(|e| format!("{e:?}"))
}

/// 구성 저장 + (동의한 경우) 현재 조합 서명 기록.
pub fn save_config(cfg: &AiConfig, consent: bool) -> Result<(), String> {
    save_setting(KEY_PROVIDER, Value::String(cfg.provider.clone()))?;
    save_setting(KEY_BASE_URL, Value::String(cfg.base_url.clone()))?;
    save_setting(KEY_MODEL, Value::String(cfg.model.clone()))?;
    let sig = if consent { Value::String(consent_signature(&cfg.provider, &cfg.base_url, &cfg.model)) } else { Value::Null };
    save_setting(KEY_CONSENT, sig)
}

/// 동의 철회 — 서명을 지운다. 전송 계층 게이트가 즉시 0건으로 만든다.
pub fn revoke_consent() -> Result<(), String> {
    save_setting(KEY_CONSENT, Value::Null)
}

/// API 키 — 키체인에만. 로컬 공급자는 키가 없어도 된다.
/// 프로세스 공용 저장소 — mem 모드(uitest·비mac)에서 new()마다 빈 지도가 나와
/// 키가 사라졌다(2-2 리뷰). 계정(accounts)과 같은 1회 생성 재사용.
fn store() -> &'static KeychainStore {
    static STORE: std::sync::OnceLock<KeychainStore> = std::sync::OnceLock::new();
    STORE.get_or_init(KeychainStore::new)
}

pub fn read_api_key() -> Option<String> {
    application::SecureStore::get(store(), &SecretKey(KEYCHAIN_API_KEY.into()))
        .ok()
        .flatten()
        .map(|SecretValue(s)| s)
}

pub fn write_api_key(key: &str) -> Result<(), String> {
    application::SecureStore::set(store(), &SecretKey(KEYCHAIN_API_KEY.into()), &SecretValue(key.into()))
        .map_err(|e| format!("{e:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 동의_서명은_조합마다_다르다() {
        let a = consent_signature("OpenAI 호환", "https://api.openai.com/v1", "gpt-4o-mini");
        let b = consent_signature("OpenAI 호환", "https://api.openai.com/v1", "gpt-4o");
        let c = consent_signature("OpenAI 호환", "https://api.openai.com/v1", "gpt-4o-mini");
        assert_ne!(a, b, "모델이 바뀌면 재동의");
        assert_eq!(a, c);
        assert_eq!(a.len(), 16);
    }

    #[test]
    fn 로컬_판별() {
        assert!(is_local_base_url("http://127.0.0.1:11434/v1"));
        assert!(is_local_base_url("http://localhost:11434/v1"));
        assert!(!is_local_base_url("https://api.openai.com/v1"));
        assert!(!is_local_base_url("https://vault.example.com"));
    }
}

/// MCP 서버 목록 읽기/쓰기 — ai 크레이트의 구성형을 그대로 설정 KV에 JSON으로.
pub fn read_mcp_servers() -> Vec<ai::mcp::McpServerCfg> {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![KEY_MCP_SERVERS.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| k == KEY_MCP_SERVERS)
            .and_then(|(_, v)| v)
            .and_then(|v| v.as_str().map(str::to_string))
            .map(|raw| ai::mcp::from_json(&raw))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

pub fn write_mcp_servers(list: &[ai::mcp::McpServerCfg]) -> Result<(), String> {
    save_setting(KEY_MCP_SERVERS, Value::String(ai::mcp::to_json(list)))
}

#[cfg(test)]
mod mcp_tests {
    use super::*;

    #[test]
    fn mcp_목록_json_왕복() {
        let list = vec![ai::mcp::McpServerCfg {
            name: "사내위키".into(),
            url: "https://mcp.internal/mcp".into(),
            token: Some("tk".into()),
        }];
        let raw = ai::mcp::to_json(&list);
        assert_eq!(ai::mcp::from_json(&raw), list);
    }
}
