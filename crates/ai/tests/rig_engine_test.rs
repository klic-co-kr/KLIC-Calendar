mod common;
use common::*;

use ai::bridge::Bridge;
use ai::engine::{Config, Consent, EngineEvent, LlmEngine};
use ai::rig_engine::RigEngine;
use application::command::{AppCommand, CommandEffect};
use application::error::AppResult;
use std::sync::{Arc, Mutex};
use domain::chrono::TimeZone;

struct FakeDispatch(Arc<Mutex<Vec<String>>>);
impl tooling::dispatch::Dispatch for FakeDispatch {
    fn dispatch(&self, c: AppCommand) -> AppResult<CommandEffect> {
        self.0.lock().unwrap().push(format!("{c:?}"));
        match c {
            AppCommand::SaveNote(n) => Ok(CommandEffect::Note(Some(n))),
            AppCommand::SearchNotes { .. } => Ok(CommandEffect::Notes(vec![])),
            _ => Ok(CommandEffect::Applied(true)),
        }
    }
}

fn bridge(events: Arc<dyn Fn(EngineEvent) + Send + Sync>, log: Arc<Mutex<Vec<String>>>) -> Bridge {
    let mut defs = tooling::notes::tools();
    defs.extend(tooling::writes::tools());
    Bridge::new(
        Arc::new(tooling::registry::Registry::new(defs)),
        Arc::new(FakeDispatch(log)),
        Arc::new(|s: &str| s.to_string()),
        Arc::new(|| {
            let tz = domain::chrono::FixedOffset::east_opt(9 * 3600).unwrap();
            ai::bridge::ClockNow {
                now: tz.with_ymd_and_hms(2026, 10, 4, 10, 0, 0).unwrap(),
                today: domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 4).unwrap(),
                tz,
            }
        }),
        events,
    )
}

fn engine(base: &str, proxy: Option<String>, consent: bool) -> RigEngine {
    let c = Consent::new();
    c.set(consent);
    RigEngine::new(
        Config {
            base_url: base.to_string(),
            api_key: "test-key".into(),
            model: "m".into(),
            proxy_url: proxy, wire: Default::default(), mcp_servers: Vec::new(),
        },
        c,
    )
    .expect("엔진 생성(프록시 오류는 여기서 드러난다)")
}

/// 엔진 Done 이벤트를 모은다 — run의 events 참조용(브리지 이벤트와 별개).
fn collector() -> (Arc<Mutex<Vec<String>>>, impl Fn(EngineEvent)) {
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let s = seen.clone();
    (seen, move |e| {
        if let EngineEvent::Done(t) = e {
            s.lock().unwrap().push(t);
        }
    })
}

/// 브리지 이벤트용 더미(제안 없는 단순 턴).
fn dummy_events() -> Arc<dyn Fn(EngineEvent) + Send + Sync> {
    Arc::new(|_| {})
}

#[test]
fn 단답_생성과_동의_게이트() {
    let (seen, done) = collector();
    let log = Arc::new(Mutex::new(vec![]));
    let b = bridge(dummy_events(), log);
    let server = MockServer::start(vec![text_response("안녕")]);

    // 동의 없음 → 전송 0건(수락 기준 C).
    let no = engine(&server.base_url(), None, false);
    assert!(no.run("ping", &b, &|_| {}).is_err());
    assert!(server.requests().is_empty(), "동의 전 서버 수신 0건");

    // 동의 후 → 정상 응답.
    let yes = engine(&server.base_url(), None, true);
    let out = yes.run("ping", &b, &done).unwrap();
    assert_eq!(out, "안녕");
    assert_eq!(server.requests().len(), 1);
    assert!(seen.lock().unwrap()[0].contains("안녕"), "Done 이벤트");
    let req = server.requests()[0].to_lowercase();
    assert!(req.contains("authorization: bearer test-key"), "행위 증거: {req}");
}

#[test]
fn 읽기_도구_호출이_모의서버_스크립트로_돈다() {
    let log = Arc::new(Mutex::new(vec![]));
    let b = bridge(dummy_events(), log);
    let server = MockServer::start(vec![
        tool_call_response("c1", "search_notes", r#"{"query":"회의"}"#),
        text_response("찾았다"),
    ]);
    let e = engine(&server.base_url(), None, true);
    let out = e.run("회의 노트 찾아줘", &b, &|_| {}).unwrap();
    assert_eq!(out, "찾았다");
    let second = server.requests()[1].clone();
    assert!(second.contains("c1"), "도구 결과가 두 번째 요청에 실린다: {second}");
}

#[test]
fn 프록시를_경유한다() {
    // 직접 연결이면 도달 불가능한 주소(포트 9 discard) — 성공하면 프록시 경유 증명.
    let proxy = MockServer::start(vec![text_response("프록시응답")]);
    let log = Arc::new(Mutex::new(vec![]));
    let b = bridge(dummy_events(), log);
    let e = engine("http://127.0.0.1:9/v1", Some(proxy.base_url()), true);
    let out = e.run("ping", &b, &|_| {}).unwrap();
    assert_eq!(out, "프록시응답", "프록시 모의 서버의 응답이 그대로 왔다");
    let reqs = proxy.requests();
    assert_eq!(reqs.len(), 1, "프록시가 요청 1건을 받았다(절대 URI)");
    assert!(reqs[0].contains("127.0.0.1:9"), "요청이 대상 호스트를 절대 URI로 담는다: {}", reqs[0]);
}

#[test]
fn 나쁜_프록시_url은_조용한_direct가_아니라_오류() {
    let server = MockServer::start(vec![text_response("x")]);
    let _b = bridge(dummy_events(), Arc::new(Mutex::new(vec![])));
    // fail-fast(2-1 리뷰): 나쁜 프록시는 엔진 생성 시점에 거부된다.
    let c = Consent::new();
    c.set(true);
    let err = RigEngine::new(
        Config { base_url: server.base_url(), api_key: "k".into(), model: "m".into(), proxy_url: Some("javascript:alert(1)".into()), wire: Default::default(), mcp_servers: Vec::new() },
        c,
    )
    .err()
    .expect("나쁜 프록시는 생성 거부");
    assert!(err.contains("프록시 URL 오류"), "{err}");
    assert!(server.requests().is_empty(), "DIRECT로 새지 않았다");
}
