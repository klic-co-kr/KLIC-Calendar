//! 설정 → AI 탭 — 공급자 카드(ChatGPT·Claude·Gemini·로컬)·모델·API 키(키체인)·동의.
//! 구조화(2026-10-05): 공급자 선택 → 모델(추천+직접 입력) → 연결 → 동의 한 화면.

#![allow(non_snake_case)]

use dioxus::prelude::*;

use crate::ai_settings::{self, AiConfig, PROVIDERS};
use crate::state::UiState;

pub fn AiSettingsPanel() -> Element {
    let ui = use_context::<UiState>();
    let cfg = use_hook(ai_settings::read_config);
    let mut f_provider = use_signal(|| {
        // 기존 저장값이 이름(구버전)이면 id로 정규화, 없으면 openai.
        let raw = cfg.provider.as_str();
        if PROVIDERS.iter().any(|p| p.id == raw) {
            raw.to_string()
        } else if raw.is_empty() {
            "openai".into()
        } else {
            // 구버전 이름 → 매칭 시도, 실패 시 base_url로 추정.
            match raw {
                s if s.contains("Ollama") => "ollama".to_string(),
                s if s.contains("OpenAI") => "openai".to_string(),
                s if s.contains("직접") => "custom".to_string(),
                _ => {
                    if ai_settings::is_local_base_url(&cfg.base_url) { "ollama".into() } else { "custom".into() }
                }
            }
        }
    });
    let prov = ai_settings::provider(&f_provider.read());
    let mut f_base = use_signal(|| if cfg.base_url.is_empty() { prov.base_url.to_string() } else { cfg.base_url.clone() });
    let mut f_model = use_signal(|| cfg.model.clone());
    let mut f_key = use_signal(String::new);
    let mut f_agree = use_signal(|| false);
    let mut status = use_signal(|| None::<Result<String, String>>);
    let consented = use_hook(|| ai_settings::consent_granted(&cfg));
    let mut mcp = use_signal(ai_settings::read_mcp_servers);
    let mut mcp_dirty = use_signal(|| false);
    let mut mcp_status = use_signal(|| None::<Result<String, String>>);
    let mut m_name = use_signal(String::new);
    let mut m_cmd = use_signal(String::new);
    let mut m_tok = use_signal(String::new);
    let is_local = prov.local || ai_settings::is_local_base_url(&f_base.read());
    let mcp_rows: Vec<(String, String)> = mcp
        .read()
        .iter()
        .map(|m| (m.name.clone(), m.url.clone()))
        .collect();

    rsx! {
        div { class: "sc-page", "data-testid": "ai-settings",
            div { class: "sc has-aside",
                {head("공급자", "AI 비서 연결",
                    "질문과 조회된 노트·일정 내용(개인정보 필터와 길이 제한 적용 후)이 선택한 공급자로 전송됩니다. \
                     데이터 보존·학습 정책은 공급자 소관이며 앱이 보장하지 않습니다. 철회 즉시 전송은 0건이 됩니다.")}
                if consented {
                    div { class: "sc-aside",
                        button { class: "btn sc-btn", "data-testid": "ai-revoke",
                            onclick: move |_| {
                                match ai_settings::revoke_consent() {
                                    Ok(()) => status.set(Some(Ok("동의를 철회했습니다 — 전송이 즉시 멈춥니다".into()))),
                                    Err(e) => status.set(Some(Err(e))),
                                }
                            },
                            "동의 철회" }
                    }
                }
                // ── 1단계: 공급자 카드 ──
                div { class: "sc-prov",
                    for p in PROVIDERS {
                        {
                            let sel = p.id == *f_provider.read();
                            let id = p.id;
                            let name = p.name;
                            let models = p.models.join(" · ");
                            let pid = p.id;
                            rsx! {
                                button { key: "{id}", class: if sel { "sc-prov-btn active" } else { "sc-prov-btn" },
                                    "data-testid": "ai-prov-{id}",
                                    onclick: move |_| {
                                        f_provider.set(pid.to_string());
                                        let def = ai_settings::provider(pid);
                                        if !def.base_url.is_empty() { f_base.set(def.base_url.to_string()); }
                                        if !def.models.is_empty() { f_model.set(def.models[0].to_string()); }
                                        f_agree.set(false); // 공급자 변경 → 재동의
                                    },
                                    div { class: "sc-prov-text",
                                        div { class: "sc-prov-name", "{name}" }
                                        if !models.is_empty() {
                                            div { class: "sc-prov-sub", "{models}" }
                                        }
                                    }
                                    crate::icons::IcChevronRight {}
                                }
                            }
                        }
                    }
                }
                // ── 2단계: 모델·주소·키 ──
                div { class: "sc-box",
                    div { class: "sc-line",
                        label { class: "sc-line-main", r#for: "ai-model",
                            div { class: "sc-line-title", "모델" }
                            div { class: "sc-line-desc", "추천 목록에서 고르거나 직접 입력한다." }
                        }
                        input { id: "ai-model", class: "set-input", list: "ai-models", placeholder: "모델명",
                            value: "{f_model}",
                            onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                            oncompositionstart: move |_| ui.set_composing(true),
                            oncompositionend: move |_| ui.set_composing(false),
                            oninput: move |e| { f_model.set(e.value()); f_agree.set(false); } }
                        datalist { id: "ai-models",
                            for m in prov.models {
                                option { value: "{m}" }
                            }
                        }
                    }
                    div { class: "sc-line",
                        label { class: "sc-line-main", r#for: "ai-base",
                            div { class: "sc-line-title", "API 주소" }
                            div { class: "sc-line-desc", if prov.id == "custom" { "OpenAI 호환 게이트웨이 주소" } else { "기본값 그대로 두는 것을 권장" } }
                        }
                        input { id: "ai-base", class: "set-input", placeholder: "https://…/v1", value: "{f_base}",
                            onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                            oncompositionstart: move |_| ui.set_composing(true),
                            oncompositionend: move |_| ui.set_composing(false),
                            oninput: move |e| { f_base.set(e.value()); f_agree.set(false); } }
                    }
                    div { class: "sc-line",
                        label { class: "sc-line-main", r#for: "ai-key",
                            div { class: "sc-line-title", "API 키" }
                            div { class: "sc-line-desc", "macOS 키체인에만 저장된다. 로컬 모델은 필요 없다." }
                        }
                        input { id: "ai-key", class: "set-input", r#type: "password", placeholder: "sk-…",
                            value: "{f_key}",
                            onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                            oncompositionstart: move |_| ui.set_composing(true),
                            oncompositionend: move |_| ui.set_composing(false),
                            oninput: move |e| f_key.set(e.value()) }
                    }
                }
                // ── 3단계: 동의 ──
                if !is_local {
                    div { class: "sc-box",
                        div { class: "sc-line",
                            input { id: "ai-consent", class: "set-check", r#type: "checkbox", "data-testid": "ai-consent",
                                checked: *f_agree.read(), onchange: move |e| f_agree.set(e.checked()) }
                            label { class: "sc-line-main", r#for: "ai-consent",
                                div { class: "sc-line-title", "외부 전송 동의" }
                                div { class: "sc-line-desc",
                                    "위 설명을 이해했고 {prov.name} 전송에 동의합니다. 공급자·주소·모델이 바뀌면 다시 동의합니다."
                                }
                            }
                        }
                    }
                }
                // ── 외부 도구(MCP) — stdio 서버 목록 ──
                div { class: "sc",
                    {head("외부 도구", "MCP 서버(원격)",
                        "HTTP(streamable) MCP 서버의 도구를 AI 비서가 함께 쓴다 — 로컬 설치·실행파일 없이 OS 무관 동일(예: https://mcp.example.com/mcp). \
                         턴마다 접속하며, 한 서버 실패는 응답 앞 노트로만 알린다.")}
                    div { class: "sc-box", "data-testid": "ai-mcp-list",
                        for (i, (name, desc)) in mcp_rows.iter().enumerate() {
                            div { key: "m{i}", class: "sc-line",
                                div { class: "sc-line-main",
                                    div { class: "sc-line-title", "{name}" }
                                    div { class: "sc-line-desc", "{desc}" }
                                }
                                button { class: "btn", title: "삭제",
                                    onclick: move |_| { mcp.with_mut(|v| { v.remove(i); }); mcp_dirty.set(true); }, "✕" }
                            }
                        }
                        if mcp.read().is_empty() {
                            div { class: "sc-line",
                                div { class: "sc-line-main",
                                    div { class: "sc-line-title", "등록된 서버 없음" }
                                    div { class: "sc-line-desc", "아래에서 명령을 추가한다." }
                                }
                            }
                        }
                    }
                    div { class: "aip-fields",
                        input { class: "set-input", placeholder: "이름(예: 사내위키)",
                            value: "{m_name}",
                            onfocus: move |_| ui.set_input_focused(true), onblur: move |_| ui.set_input_focused(false),
                            oninput: move |e| m_name.set(e.value()) }
                        input { class: "set-input", placeholder: "서버 주소(https://…/mcp)",
                            value: "{m_cmd}",
                            onfocus: move |_| ui.set_input_focused(true), onblur: move |_| ui.set_input_focused(false),
                            oninput: move |e| m_cmd.set(e.value()) }
                        input { class: "set-input", r#type: "password", placeholder: "Bearer 토큰(선택)",
                            value: "{m_tok}",
                            onfocus: move |_| ui.set_input_focused(true), onblur: move |_| ui.set_input_focused(false),
                            oninput: move |e| m_tok.set(e.value()) }
                        button { class: "btn",
                            disabled: m_name.read().trim().is_empty() || !m_cmd.read().starts_with("http"),
                            onclick: move |_| {
                                let url = m_cmd.read().trim().to_string();
                                if url.starts_with("http") {
                                    let tok = m_tok.read().trim().to_string();
                                    mcp.with_mut(|v| v.push(ai::mcp::McpServerCfg {
                                        name: m_name.read().trim().to_string(),
                                        url,
                                        token: (!tok.is_empty()).then(|| tok.clone()),
                                    }));
                                    mcp_dirty.set(true);
                                    m_name.set(String::new());
                                    m_cmd.set(String::new());
                                    m_tok.set(String::new());
                                }
                            },
                            "추가" }
                        if *mcp_dirty.read() {
                            button { class: "btn primary", "data-testid": "ai-mcp-save",
                                onclick: move |_| {
                                    match ai_settings::write_mcp_servers(&mcp.read()) {
                                        Ok(()) => { mcp_status.set(Some(Ok("MCP 서버 목록 저장 — 다음 턴부터 적용".into()))); mcp_dirty.set(false); }
                                        Err(e) => mcp_status.set(Some(Err(e))),
                                    }
                                },
                                "서버 목록 저장" }
                        }
                        {match mcp_status.read().clone() {
                            Some(Ok(m)) => rsx! { div { class: "acct-status ok", "✓ {m}" } },
                            Some(Err(e)) => rsx! { div { class: "acct-status err", "⚠ {e}" } },
                            None => rsx! {},
                        }}
                    }
                }
                div { class: "sc-foot",
                    {match status.read().clone() {
                        Some(Ok(m)) => rsx! { div { class: "acct-status ok", role: "status", "✓ {m}" } },
                        Some(Err(e)) => rsx! { div { class: "acct-status err", role: "alert", "⚠ {e}" } },
                        None => rsx! {},
                    }}
                    button { class: "btn primary", "data-testid": "ai-settings-save",
                        onclick: move |_| {
                            let key = f_key.read().trim().to_string();
                            let local_now = ai_settings::provider(&f_provider.read()).local || ai_settings::is_local_base_url(&f_base.read());
                            if f_base.read().trim().is_empty() || f_model.read().trim().is_empty() {
                                status.set(Some(Err("API 주소와 모델명이 필요합니다".into())));
                                return;
                            }
                            if !local_now && key.is_empty() && ai_settings::read_api_key().is_none() {
                                status.set(Some(Err("외부 공급자에는 API 키가 필요합니다".into())));
                                return;
                            }
                            if !local_now && !*f_agree.read() {
                                status.set(Some(Err("외부 전송 동의에 체크해야 합니다".into())));
                                return;
                            }
                            if !key.is_empty() {
                                if let Err(e) = ai_settings::write_api_key(&key) {
                                    status.set(Some(Err(e)));
                                    return;
                                }
                            }
                            let new_cfg = AiConfig {
                                provider: f_provider.read().clone(),
                                base_url: f_base.read().trim().to_string(),
                                model: f_model.read().trim().to_string(),
                            };
                            match ai_settings::save_config(&new_cfg, local_now || *f_agree.read()) {
                                Ok(()) => status.set(Some(Ok("저장했습니다 — 패널에서 바로 씁니다".into()))),
                                Err(e) => status.set(Some(Err(e))),
                            }
                        },
                        "저장" }
                }
            }
        }
    }
}

fn head(badge: &str, title: &str, desc: &str) -> Element {
    rsx! {
        div { class: "sc-head",
            span { class: "sc-badge", "{badge}" }
            div { class: "sc-title", "{title}" }
            div { class: "sc-desc", "{desc}" }
        }
    }
}
