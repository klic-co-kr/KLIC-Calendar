//! 우측 AI 패널 — 대화·승인 카드·동의 화면(Phase 2-2).
//!
//! 계약(계획 2026-10-04-ai-panel-ui):
//! - approve()는 승인 버튼 onclick에서만(W6 — 리뷰 체크리스트).
//! - 패널 닫힘 = 대기 카드 drop = 중단 문구(bridge mpsc 계약: 모든 Sender가 사라져야 끊긴다).
//! - 엔진 실패는 run의 Err(EngineEvent::Failed 아님).
//! - 적용 결과는 도구 응답으로 모델에게 돌아가 대화에 이어진다 — 카드는 '승인됨'
//!   상태만 표시한다(v1; 카드 인라인 결과는 스트리밍 도입 시).
//! - 히스토리는 이 신호(메모리)에만 산다 — 디스크 persist 금지(r4 U8).

#![allow(non_snake_case)]

use std::sync::Arc;

use ai::bridge::{Bridge, ClockNow, ProposalHandle, APPROVAL_WAIT_TIMEOUT};
use ai::engine::{Config as EngineConfig, Consent, EngineEvent, LlmEngine};
use ai::rig_engine::RigEngine;
use dioxus::prelude::*;

use crate::ai_settings;
use crate::context;
use crate::state::UiState;

/// 패널 내부 턴 상태 — 어시스턴트 1턴 단위(r4 U2·V7).
#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Idle,
    Running,
    Awaiting,
    Done,
    Error(String),
}

/// 대화 전사 — 메모리 only(r4 U8). untrusted 원문이 남을 수 있어 내보내지 않는다.
#[derive(Debug, Clone)]
pub struct TurnRecord {
    pub who: bool, // true = 사용자
    pub text: String,
}

/// 승인 대기 카드 — 제안 핸들을 소유한다. drop이 곧 중단(bridge 계약).
#[derive(Clone)]
pub struct Card {
    pub id: u64,
    pub summary: String,
    pub args_pretty: String,
    /// 만료 시 None — 송신자를 버려 채널이 끊기고 bridge 대기가 중단으로 끝난다.
    pub handle: Option<ProposalHandle>,
    pub expires_at: std::time::Instant,
    pub state: CardState,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CardState {
    Waiting,
    Approved,
    Denied,
    Expired,
}

/// 엔진 스레드 → UI 메시지.
enum UiMsg {
    Proposal(ProposalHandle),
    Finished(Result<String, String>),
}

pub fn AiPanel() -> Element {
    let mut ui = use_context::<UiState>();
    let cfg = use_hook(ai_settings::read_config);
    // 구성 상태 — 렌더마다 판정(설정 탭에서 저장하면 다음 렌더에 반영).
    let needs_setup = !ai_settings::consent_granted(&cfg)
        || (ai_settings::read_api_key().is_none() && !ai_settings::is_local_base_url(&cfg.base_url));

    let transcript = use_signal(Vec::<TurnRecord>::new);
    let phase = use_signal(|| Phase::Idle);
    let cards = use_signal(Vec::<Card>::new);
    let mut input = use_signal(String::new);
    let rx_slot = use_signal(|| None::<Arc<std::sync::Mutex<std::sync::mpsc::Receiver<UiMsg>>>>);
    let card_seq = use_signal(|| 0u64);
    let now_tick = use_signal(std::time::Instant::now);
    let mut expanded = use_signal(|| None::<u64>);

    // 1초 틱 — 만료 갱신(신호 쓰기는 이 future 안에서만; 렌더 중 쓰기 금지 P6).
    {
        let mut cards = cards;
        let mut now_tick = now_tick;
        use_future(move || async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                // 대기 카드가 있을 때만 쓴다 — 매초 전판 리렌더 방지(2-2 리뷰).
                let has_waiting = cards.read().iter().any(|c| c.state == CardState::Waiting);
                if !has_waiting {
                    continue;
                }
                now_tick.set(std::time::Instant::now());
                cards.with_mut(|v| {
                    for c in v.iter_mut() {
                        if c.state == CardState::Waiting && std::time::Instant::now() >= c.expires_at {
                            c.state = CardState::Expired;
                            c.handle = None; // 송신자 drop — 채널 단절 = 중단(bridge 계약)
                        }
                    }
                });
            }
        });
    }

    // 엔진 이벤트 폴링(계정 패널 패턴).
    {
        let mut cards = cards;
        let mut phase = phase;
        let mut transcript = transcript;
        let mut card_seq = card_seq;
        use_future(move || async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(120)).await;
                let rx = rx_slot.read().clone();
                let Some(rx) = rx else { continue };
                let rx = rx.lock().expect("폴링 락");
                while let Ok(msg) = rx.try_recv() {
                    match msg {
                        UiMsg::Proposal(h) => {
                            card_seq.with_mut(|s| *s += 1);
                            let id = *card_seq.read();
                            let args_pretty = serde_json::to_string_pretty(&h.args_json).unwrap_or_default();
                            cards.with_mut(|v| {
                                v.push(Card {
                                    id,
                                    summary: h.summary.clone(),
                                    args_pretty,
                                    handle: Some(h),
                                    expires_at: std::time::Instant::now() + APPROVAL_WAIT_TIMEOUT,
                                    state: CardState::Waiting,
                                })
                            });
                            phase.set(Phase::Awaiting);
                        }
                        UiMsg::Finished(Ok(text)) => {
                            transcript.with_mut(|v| v.push(TurnRecord { who: false, text }));
                            phase.set(Phase::Done);
                        }
                        UiMsg::Finished(Err(e)) => {
                            phase.set(Phase::Error(e));
                        }
                    }
                }
            }
        });
    }

    let send = move |_| {
        let prompt = input.read().trim().to_string();
        if prompt.is_empty() || matches!(*phase.read(), Phase::Running | Phase::Awaiting) {
            return;
        }
        dispatch_turn(prompt, input, phase, transcript, rx_slot);
    };


    // 카드 뷰 데이터 — 렌더 전 값으로 복사(클로저 캡처 안전).
    let card_views: Vec<(u64, String, String, CardState, u64, bool)> = cards
        .read()
        .iter()
        .map(|c| {
            (
                c.id,
                c.summary.clone(),
                c.args_pretty.clone(),
                c.state.clone(),
                c.expires_at.saturating_duration_since(*now_tick.read()).as_secs(),
                *expanded.read() == Some(c.id),
            )
        })
        .collect();

    rsx! {
        div { class: "aip", "data-testid": "ai-panel",
            div { class: "aip-head",
                crate::icons::IcLightbulb {}
                span { class: "aip-title", "AI 비서" }
                button { class: "settings-close", title: "닫기(Esc)", "data-testid": "ai-close",
                    onclick: move |_| ui.ai_open.set(false), "✕" }
            }
            // 경계 원형 닫기 — 패널/본문 경계의 수직 중앙. 완전히 닫는다(레일 없음).
            // 재개: 닫힘 상태에서 오른쪽 가장자리 중앙 호버 → 같은 원형 손잡이(AiEdgeHandle).
            button { class: "aip-boundary", "data-testid": "ai-fold",
                title: "AI 비서 닫기 — 오른쪽 가장자리 호버로 다시 열기",
                "aria-label": "AI 비서 닫기",
                onclick: move |_| ui.ai_open.set(false),
                crate::icons::IcChevronRight {}
            }
            if needs_setup {
                // 구성은 설정 → AI 탭으로 이동(요청 2026-10-05). 여기선 안내만.
                div { class: "aip-setup aip-empty", "data-testid": "ai-needs-setup",
                    crate::icons::IcLightbulb {}
                    div { "아직 연결되지 않았습니다" }
                    div { class: "set-hint", "공급자·API 키·외부 전송 동의는 설정의 AI 탭에서 구성합니다." }
                    button { class: "btn primary", "data-testid": "ai-open-settings",
                        onclick: move |_| {
                            ui.settings_tab.set(Some(4)); // "AI" 탭(viewmodel 테스트 핀)
                            ui.settings_open.set(true);
                        },
                        "설정 열기" }
                }
            } else {
                div { class: "aip-scroll", "data-testid": "ai-transcript",
                    for (i, t) in transcript.read().iter().enumerate() {
                        div { key: "t{i}",
                            class: if t.who { "aip-bubble user" } else { "aip-bubble model" },
                            "{t.text}" }
                    }
                    match phase.read().clone() {
                        Phase::Running => {
                            rsx! { div { class: "aip-bubble sys", "생각 중…" } }
                        }
                        Phase::Error(e) => {
                            rsx! { div { class: "aip-bubble err", role: "alert", "⚠ {e}" } }
                        }
                        _ => rsx! {},
                    }
                    for (id, summary, args_pretty, state, remaining, is_expanded) in card_views {
                        div { key: "c{id}", class: "aip-card", "data-testid": "ai-card",
                            div { class: "aip-card-head",
                                span { class: "aip-card-sum", "{summary}" }
                                match state {
                                    CardState::Waiting => rsx! {
                                        span { class: "aip-ttl", title: "지나면 자동 중단", "{remaining}s" }
                                    },
                                    CardState::Approved => rsx! { span { class: "aip-state ok", "승인됨 — 결과는 대화에 이어집니다" } },
                                    CardState::Denied => rsx! { span { class: "aip-state", "거부됨" } },
                                    CardState::Expired => rsx! { span { class: "aip-state", "만료 — 다시 물어보세요" } },
                                }
                            }
                            if is_expanded {
                                pre { class: "aip-card-args", "{args_pretty}" }
                            }
                            if state == CardState::Waiting {
                                button { class: "set-link", onclick: move |_| {
                                    expanded.set(if *expanded.peek() == Some(id) { None } else { Some(id) });
                                }, if is_expanded { "전문 접기" } else { "전문 보기" } }
                                // 승인/거부 — 이 onclick들이 유일한 approve/deny 경로다(W6).
                                button { class: "btn primary", "data-testid": "ai-approve",
                                    onclick: move |_| {
                                        approve_card(&cards, id);
                                    }, "승인" }
                                button { class: "btn", "data-testid": "ai-deny",
                                    onclick: move |_| {
                                        deny_card(&cards, id);
                                    }, "거부" }
                            }
                        }
                    }
                }
                div { class: "aip-input",
                    input { class: "set-input", r#type: "text", placeholder: "예: 이번 주 회의 노트 찾아줘",
                        value: "{input}", disabled: *phase.read() == Phase::Running || *phase.read() == Phase::Awaiting,
                        onfocus: move |_| ui.set_input_focused(true), onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                        oncompositionstart: move |_| ui.set_composing(true),
                        oncompositionend: move |_| ui.set_composing(false),
                        oninput: move |e| input.set(e.value()),
                        onkeydown: move |e| { if e.key() == Key::Enter && !*ui.composing.read() { enter_send(input, phase, transcript, rx_slot); } } }
                    button { class: "btn primary", "data-testid": "ai-send",
                        disabled: matches!(*phase.read(), Phase::Running | Phase::Awaiting),
                        onclick: send, "보내기" }
                }
            }
        }
    }
}


/// Enter 경로 — 버튼과 같은 절차를 탄다(신호 참조로).
fn enter_send(
    input: Signal<String>,
    phase: Signal<Phase>,
    transcript: Signal<Vec<TurnRecord>>,
    rx_slot: Signal<Option<Arc<std::sync::Mutex<std::sync::mpsc::Receiver<UiMsg>>>>>,
) {
    let prompt = input.read().trim().to_string();
    if prompt.is_empty() || *phase.read() == Phase::Running {
        return;
    }
    dispatch_turn(prompt.clone(), input, phase, transcript, rx_slot);
}

/// 공용 전송 절차 — 버튼·Enter 양쪽이 쓴다.
fn dispatch_turn(
    prompt: String,
    mut input: Signal<String>,
    mut phase: Signal<Phase>,
    mut transcript: Signal<Vec<TurnRecord>>,
    mut rx_slot: Signal<Option<Arc<std::sync::Mutex<std::sync::mpsc::Receiver<UiMsg>>>>>,
) {
    input.set(String::new());
    transcript.with_mut(|v| v.push(TurnRecord { who: true, text: prompt.clone() }));
    phase.set(Phase::Running);
    let (tx, rx) = std::sync::mpsc::channel::<UiMsg>();
    rx_slot.set(Some(Arc::new(std::sync::Mutex::new(rx))));
    std::thread::spawn(move || {
        // 패닉으로 침묵하면 phase가 Running에 갇힌다 — 반드시 Finished를 보낸다(2-2 리뷰).
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_engine_turn(&prompt, &tx)))
            .unwrap_or_else(|_| Err("엔진 스레드가 예기치 않게 죽었습니다".into()));
        let _ = tx.send(UiMsg::Finished(result));
    });
}

fn approve_card(cards: &Signal<Vec<Card>>, id: u64) {
    let mut cards = *cards;
    cards.with_mut(|v| {
        if let Some(c) = v.iter_mut().find(|c| c.id == id && c.state == CardState::Waiting) {
            if let Some(h) = &c.handle {
                let _ = h.approve();
            }
            c.state = CardState::Approved;
        }
    });
}

fn deny_card(cards: &Signal<Vec<Card>>, id: u64) {
    let mut cards = *cards;
    cards.with_mut(|v| {
        if let Some(c) = v.iter_mut().find(|c| c.id == id && c.state == CardState::Waiting) {
            if let Some(h) = &c.handle {
                let _ = h.deny();
            }
            c.state = CardState::Denied;
        }
    });
}

fn run_engine_turn(prompt: &str, tx: &std::sync::mpsc::Sender<UiMsg>) -> Result<String, String> {
    let cfg = ai_settings::read_config();
    let consent = Consent::new();
    consent.set(ai_settings::consent_granted(&cfg));
    let api_key = ai_settings::read_api_key().unwrap_or_default();
    let prov = ai_settings::provider(&cfg.provider);
    let engine = RigEngine::new(
        EngineConfig {
            base_url: cfg.base_url,
            api_key,
            model: cfg.model,
            wire: prov.wire,
            proxy_url: crate::net::options(std::time::Duration::from_secs(60)).proxy_url,
            mcp_servers: ai_settings::read_mcp_servers(),
        },
        consent,
    )?;
    let events_tx = tx.clone();
    let events: Arc<dyn Fn(EngineEvent) + Send + Sync> = Arc::new(move |e| {
        if let EngineEvent::Proposal(h) = e {
            let _ = events_tx.send(UiMsg::Proposal(h));
        }
        // Done은 run 반환값으로 간다(엔진 계약).
    });
    let pcfg = crate::privacy::load();
    let registry = Arc::new(tooling::registry::Registry::new(panel_tools()));
    let bridge = Bridge::new(
        registry,
        context::ctx().service.clone(),
        Arc::new(move |s: &str| crate::privacy::mask_text(s, &pcfg)),
        Arc::new(|| {
            let now = application::chrono::Utc::now().fixed_offset();
            ClockNow { now, today: crate::viewmodel::today(&context::ctx().view_tz), tz: *now.offset() }
        }),
        events,
    );
    engine.run(prompt, &bridge, &|_| {})
}

#[cfg(test)]
mod tests {
    #[test]
    fn 패널_도구에는_일정_조회가_있다() {
        let names: Vec<&str> = super::panel_tools().iter().map(|d| d.name).collect();
        assert!(names.contains(&"list_events"), "일정 구간 조회 누락: {names:?}");
        assert!(names.contains(&"search_events"), "일정 검색 누락: {names:?}");
        assert!(names.contains(&"search_notes"), "노트 검색 누락: {names:?}");
        assert!(names.contains(&"create_note"), "쓰기 누락: {names:?}");
        assert!(names.contains(&"list_categories"), "카테고리 조회 누락: {names:?}");
        assert!(names.contains(&"set_event_category"), "카테고리 배정 누락: {names:?}");
    }
}

/// 패널이 노출하는 도구 전체 — 노트·일정·쓰기·카테고리. 새 도구 모듈이 생기면 여기만 고친다.
/// (회귀: 2-2 초기에 events를 빼먹어 모델이 "캘린더 접근 불가"를 답했다 — 테스트로 핀.)
pub(crate) fn panel_tools() -> Vec<tooling::registry::ToolDef> {
    let mut defs = tooling::notes::tools();
    defs.extend(tooling::events::tools());
    defs.extend(tooling::writes::tools());
    defs.extend(tooling::categories::tools());
    defs
}

/// 닫힘 상태의 오른쪽 가장자리 손잡이 — 중앙 높이에 호버하면 원형 버튼(왼쪽 화살표)이
/// 뜨고 누르면 패널이 연다. 열려 있을 때의 경계 버튼과 같은 모양(요청 2026-10-05).
pub fn AiEdgeHandle() -> Element {
    let mut ui = use_context::<UiState>();
    rsx! {
        div { class: "aip-edge", "data-testid": "ai-edge",
            button { class: "aip-boundary aip-edge-btn", title: "AI 비서 열기", "aria-label": "AI 비서 열기",
                "data-testid": "ai-open",
                onclick: move |_| ui.ai_open.set(true),
                crate::icons::IcChevronLeft {}
            }
        }
    }
}
