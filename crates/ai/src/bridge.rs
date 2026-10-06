//! 도구 브리지 — tooling::Registry를 엔진 도구로 연결한다.
//! 읽기는 자동 실행, 쓰기는 제안 이벤트 → 승인 대기 → 적용(G3 검증 패턴).

use std::sync::Arc;

/// 승인 대기 상한 — 무응답 방치가 런타임을 영원히 붙잡지 않게(2-1 리뷰 I3).
/// 초안 수치: Phase 2-2 카드 카운트다운과 맞춘 뒤 설정으로 뺀다.
pub const APPROVAL_WAIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// 승인 판정 — UI가 제안 핸들로 보낸다.
pub enum ApprovalDecision {
    Approve,
    Deny,
}

/// 제안 핸들 — UI 승인 카드가 쓰는 값(도구·요약·전문)과 승인 응답 송신자.
/// 송신측이 drop되면 수신측은 중단으로 본다(r6 W3). 단 mpsc는 **모든** Sender가
/// 사라져야 끊긴다 — UI는 핸들 클론을 전부 버려야 "패널 닫힘=중단"이 성립한다.
pub struct ProposalHandle {
    pub tool: &'static str,
    pub summary: String,
    pub args_json: serde_json::Value,
    pub reply: std::sync::mpsc::Sender<ApprovalDecision>,
}

impl Clone for ProposalHandle {
    fn clone(&self) -> Self {
        ProposalHandle {
            tool: self.tool,
            summary: self.summary.clone(),
            args_json: self.args_json.clone(),
            reply: self.reply.clone(),
        }
    }
}

impl ProposalHandle {
    /// UI 승인 — 채널이 닫혔으면 false(수신측 이미 끝남).
    pub fn approve(&self) -> bool {
        self.reply.send(ApprovalDecision::Approve).is_ok()
    }
    pub fn deny(&self) -> bool {
        self.reply.send(ApprovalDecision::Deny).is_ok()
    }
}

/// Registry와 승인 흐름을 묶은 브리지. 엔진은 읽기·쓰기 핸들러만 부른다.
pub struct Bridge {
    proposer: tooling::registry::ProposerHandle,
    dispatch: Arc<dyn tooling::dispatch::Dispatch>,
    redact: Arc<dyn Fn(&str) -> String + Send + Sync>,
    clock: Arc<dyn Fn() -> ClockNow + Send + Sync>,
    events: Arc<dyn Fn(crate::engine::EngineEvent) + Send + Sync>,
    wait_timeout: std::time::Duration,
}

/// 현재 시각 묶음 — Ctx 주조 재료.
pub struct ClockNow {
    pub now: domain::chrono::DateTime<domain::chrono::FixedOffset>,
    pub today: domain::chrono::NaiveDate,
    pub tz: domain::chrono::FixedOffset,
}

impl Clone for Bridge {
    fn clone(&self) -> Bridge {
        Bridge {
            proposer: self.proposer.clone(),
            dispatch: self.dispatch.clone(),
            redact: self.redact.clone(),
            clock: self.clock.clone(),
            events: self.events.clone(),
            wait_timeout: self.wait_timeout,
        }
    }
}

impl Bridge {
    /// 엔진이 도구 목록(이름·설명·스키마·쓰기 여부)을 얻는 창구 — Proposer 경유.
    pub fn tool_specs(&self) -> Vec<serde_json::Value> {
        self.proposer.describe()
    }

    /// 시스템 프롬프트에 넣을 오늘 표기 — 상대 날짜 해석 재료.
    pub fn today_str(&self) -> String {
        let c = (self.clock)();
        format!("{} (UTC{}{})", c.today, if c.tz.local_minus_utc() < 0 { '-' } else { '+' }, {
            let abs = c.tz.local_minus_utc().abs();
            format!("{:02}:{:02}", abs / 3600, (abs % 3600) / 60)
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        registry: Arc<tooling::registry::Registry>,
        dispatch: Arc<dyn tooling::dispatch::Dispatch>,
        redact: Arc<dyn Fn(&str) -> String + Send + Sync>,
        clock: Arc<dyn Fn() -> ClockNow + Send + Sync>,
        events: Arc<dyn Fn(crate::engine::EngineEvent) + Send + Sync>,
    ) -> Bridge {
        Bridge {
            proposer: tooling::registry::ProposerHandle::from_registry(registry),
            dispatch,
            redact,
            clock,
            events,
            wait_timeout: APPROVAL_WAIT_TIMEOUT,
        }
    }

    /// 대기 상한 재정의 — 테스트 전용.
    #[cfg(test)]
    pub fn set_wait_timeout(&mut self, d: std::time::Duration) {
        self.wait_timeout = d;
    }

    fn ctx<'a>(&'a self, policy: tooling::ToolPolicy) -> tooling::registry::Ctx<'a> {
        let c = (self.clock)();
        let redact: &'a dyn Fn(&str) -> String = self.redact.as_ref();
        let dispatch: &'a dyn tooling::dispatch::Dispatch = self.dispatch.as_ref();
        tooling::registry::Ctx::new(c.now, c.today, c.tz, redact, policy, dispatch)
    }

    /// 읽기 도구 — 자동 실행. 오류는 모델에 돌려줄 문장(JSON 문자열)이 된다.
    pub fn handle_read(&self, name: &str, args: &serde_json::Value) -> Result<serde_json::Value, serde_json::Value> {
        let ctx = self.ctx(tooling::ToolPolicy::Read);
        match self.proposer.call_read(name, &ctx, args) {
            Ok(v) => Ok(v),
            Err(e) => Err(serde_json::Value::String(e.model_text())),
        }
    }

    /// 쓰기 도구 — 제안 이벤트를 내보내고 승인을 기다린 뒤 적용한다.
    /// 승인 채널은 이 함수가 만들고 송신자는 제안 핸들이 든다(UI가 누른다).
    /// 반환값은 항상 모델에게 돌아가는 JSON(오류도 문장 값).
    pub fn handle_write(&self, name: &str, args: &serde_json::Value) -> serde_json::Value {
        let propose_ctx = self.ctx(tooling::ToolPolicy::Write);
        let proposal = match self.proposer.propose(name, &propose_ctx, args) {
            Ok(p) => p,
            Err(e) => return serde_json::Value::String(e.model_text()),
        };
        let (tx, rx) = std::sync::mpsc::channel::<ApprovalDecision>();
        let handle = ProposalHandle {
            tool: proposal.tool(),
            summary: proposal.summary().to_string(),
            args_json: proposal.args_json().clone(),
            reply: tx,
        };
        (self.events)(crate::engine::EngineEvent::Proposal(handle));
        match rx.recv_timeout(self.wait_timeout) {
            Ok(ApprovalDecision::Approve) => {}
            Ok(ApprovalDecision::Deny) => {
                return serde_json::Value::String("사용자가 거부했습니다 — 실행하지 않았습니다".into())
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                // 무응답 방치도 중단 — 대기 상한(2-1 리뷰 I3).
                return serde_json::Value::String("승인 대기 중에 중단되었습니다 — 실행하지 않았습니다".into());
            }
            Err(_) => {
                // 송신측(패널)이 사라졌다 — 거부와 다른 중단 문구(r6 W3).
                return serde_json::Value::String("승인 대기 중에 중단되었습니다 — 실행하지 않았습니다".into());
            }
        }
        // 승인 후 새 문맥으로 적용 — 대기로 흐른 시간이 만료(TTL) 계산에 반영돼야
        // 한다(2-1 리뷰 I2: 기존 문맥 재사용 시 now가 승인보다 앞서 만료가 절대
        // 발동하지 않는다). 승인 영수증은 조립 루트 함수로만(브리지는 approver가 없다).
        let approved_at = (self.clock)().now;
        let apply_ctx = self.ctx(tooling::ToolPolicy::Write);
        let receipt = tooling::approve_for_apply(self.proposer.clone(), proposal, approved_at);
        match self.proposer.apply(&receipt, &apply_ctx) {
            Ok(v) => v,
            Err(e) => serde_json::Value::String(e.model_text()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::command::{AppCommand, CommandEffect};
    use application::error::AppResult;
    use domain::chrono::{FixedOffset, NaiveDate, TimeZone};
    use serde_json::json;
    use std::sync::Mutex;

    type Log = Arc<Mutex<Vec<String>>>;

    struct FakeDispatch(Log);
    impl tooling::dispatch::Dispatch for FakeDispatch {
        fn dispatch(&self, c: AppCommand) -> AppResult<CommandEffect> {
            self.0.lock().unwrap().push(format!("{c:?}"));
            match c {
                AppCommand::SaveNote(n) => Ok(CommandEffect::Note(Some(n))),
                AppCommand::GetNote(_) => Ok(CommandEffect::Note(None)),
                AppCommand::SearchNotes { .. } => Ok(CommandEffect::Notes(vec![])),
                _ => Ok(CommandEffect::Applied(true)),
            }
        }
    }

    fn fixed_now() -> domain::chrono::DateTime<FixedOffset> {
        FixedOffset::east_opt(9 * 3600).unwrap().with_ymd_and_hms(2026, 10, 4, 10, 0, 0).unwrap()
    }

    /// 싱크 동작 — 제안이 오는 즉시 승인/거부/버림(중단) 중 하나를 한다.
    enum OnProposal {
        Approve,
        Deny,
        Drop,
    }

    fn bridge(
        log: Log,
        on: OnProposal,
        seen: Arc<Mutex<Vec<ProposalHandle>>>,
    ) -> Bridge {
        let mut defs = tooling::notes::tools();
        defs.extend(tooling::writes::tools());
        let events: Arc<dyn Fn(crate::engine::EngineEvent) + Send + Sync> = {
            let seen = seen.clone();
            Arc::new(move |e| {
                if let crate::engine::EngineEvent::Proposal(h) = e {
                    match on {
                        OnProposal::Approve => {
                            seen.lock().unwrap().push(h.clone());
                            let _ = h.approve();
                        }
                        OnProposal::Deny => {
                            seen.lock().unwrap().push(h.clone());
                            let _ = h.deny();
                        }
                        // Drop: 클론을 남기면 송신자가 살아 채널이 안 끊긴다 — 남기지 않는다.
                        OnProposal::Drop => {}
                    }
                }
            })
        };
        Bridge {
            proposer: tooling::registry::ProposerHandle::from_registry(Arc::new(
                tooling::registry::Registry::new(defs),
            )),
            dispatch: Arc::new(FakeDispatch(log)),
            redact: Arc::new(|s: &str| s.to_string()),
            clock: Arc::new(|| ClockNow {
                now: fixed_now(),
                today: NaiveDate::from_ymd_opt(2026, 10, 4).unwrap(),
                tz: *fixed_now().offset(),
            }),
            events,
            wait_timeout: crate::bridge::APPROVAL_WAIT_TIMEOUT,
        }
    }

    fn kit(on: OnProposal) -> (Bridge, Log, Arc<Mutex<Vec<ProposalHandle>>>) {
        let log: Log = Arc::new(Mutex::new(vec![]));
        let seen: Arc<Mutex<Vec<ProposalHandle>>> = Arc::new(Mutex::new(vec![]));
        (bridge(log.clone(), on, seen.clone()), log, seen)
    }

    #[test]
    fn 읽기는_자동_실행된다() {
        let (b, _log, _seen) = kit(OnProposal::Approve);
        let out = b.handle_read("search_notes", &json!({"query":"회의"})).unwrap();
        assert!(out.get("notes").is_some(), "{out}");
    }

    #[test]
    fn 읽기_오류는_model_text로() {
        let (b, _log, _seen) = kit(OnProposal::Approve);
        let out = b.handle_read("search_notes", &json!({})).unwrap_err();
        assert!(out.as_str().unwrap().contains("인자 오류"), "{out}");
        let out = b.handle_read("없는도구", &json!({})).unwrap_err();
        assert_eq!(out.as_str().unwrap(), "인자 오류: 알 수 없는 도구: 없는도구");
    }

    #[test]
    fn 승인하면_적용한다() {
        let (b, log, seen) = kit(OnProposal::Approve);
        let out = b.handle_write("create_note", &json!({"title":"t","body":"b"}));
        assert_eq!(out["applied"], true, "{out}");
        assert_eq!(log.lock().unwrap().len(), 1, "SaveNote 1건");
        let handles = seen.lock().unwrap();
        assert_eq!(handles.len(), 1);
        assert!(handles[0].summary.contains("노트 생성"), "{}", handles[0].summary);
    }

    #[test]
    fn 거부하면_실행하지_않는다() {
        let (b, log, _seen) = kit(OnProposal::Deny);
        let out = b.handle_write("create_note", &json!({"title":"t","body":"b"}));
        assert!(out.as_str().unwrap().contains("사용자가 거부"), "{out}");
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn 패널이_사라지면_중단_문구로_끝난다() {
        let (b, log, _seen) = kit(OnProposal::Drop);
        let out = b.handle_write("create_note", &json!({"title":"t","body":"b"}));
        assert!(out.as_str().unwrap().contains("중단"), "W3 중단 문구: {out}");
        assert!(log.lock().unwrap().is_empty(), "저장소 0건");
    }

    #[test]
    fn 승인_대기가_길어지면_만료된다() {
        // 시계가 호출마다 200초씩 흐른다 — propose(t0) → 승인(t0+200) → 적용 문맥(t0+400).
        // 적용 시점 now-approved_at = 200초… approve 시각은 두 번째 호출이므로:
        // approved_at=t0+200, apply ctx now=t0+400 → 차이 200초 <300 통과.
        // 네 배로 흐르게 하면 만료가 발동해야 한다(I2).
        let step = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let log: Log = Arc::new(Mutex::new(vec![]));
        let seen: Arc<Mutex<Vec<ProposalHandle>>> = Arc::new(Mutex::new(vec![]));
        let mut defs = tooling::notes::tools();
        defs.extend(tooling::writes::tools());
        let events: Arc<dyn Fn(crate::engine::EngineEvent) + Send + Sync> = {
            let seen = seen.clone();
            Arc::new(move |e| {
                if let crate::engine::EngineEvent::Proposal(h) = e {
                    let _ = h.approve();
                    seen.lock().unwrap().push(h);
                }
            })
        };
        let b = Bridge {
            proposer: tooling::registry::ProposerHandle::from_registry(Arc::new(
                tooling::registry::Registry::new(defs),
            )),
            dispatch: Arc::new(FakeDispatch(log.clone())),
            redact: Arc::new(|s: &str| s.to_string()),
            clock: {
                let step = step.clone();
                Arc::new(move || {
                    let n = step.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let base = fixed_now();
                    ClockNow { now: base + domain::chrono::Duration::seconds(400 * n as i64), today: base.date_naive(), tz: *base.offset() }
                })
            },
            events,
            wait_timeout: crate::bridge::APPROVAL_WAIT_TIMEOUT,
        };
        let out = b.handle_write("create_note", &serde_json::json!({"title":"t","body":"b"}));
        // t0=0: propose. 승인 시각 = 두번째 호출 = +400. 적용 ctx = 세번째 = +800.
        // now(800) - approved_at(400) = 400초 > 300 → 만료.
        assert!(out.as_str().unwrap().contains("만료"), "만료 발동(I2): {out}");
        assert!(log.lock().unwrap().is_empty(), "만료라면 저장소 0건");
    }

    #[test]
    fn 무응답_방치는_대기_상한으로_중단된다() {
        // 싱크는 핸들을 붙잡고(송신자 생존) 아무 응답도 안 한다 — 타임아웃 경로(I3).
        let log: Log = Arc::new(Mutex::new(vec![]));
        let mut defs = tooling::notes::tools();
        defs.extend(tooling::writes::tools());
        let holder: Arc<Mutex<Option<ProposalHandle>>> = Arc::new(Mutex::new(None));
        let events: Arc<dyn Fn(crate::engine::EngineEvent) + Send + Sync> = {
            let holder = holder.clone();
            Arc::new(move |e| {
                if let crate::engine::EngineEvent::Proposal(h) = e {
                    *holder.lock().unwrap() = Some(h); // 생존 — 채널 안 끊김
                }
            })
        };
        let b = Bridge {
            proposer: tooling::registry::ProposerHandle::from_registry(Arc::new(
                tooling::registry::Registry::new(defs),
            )),
            dispatch: Arc::new(FakeDispatch(log.clone())),
            redact: Arc::new(|s: &str| s.to_string()),
            clock: Arc::new(|| ClockNow { now: fixed_now(), today: NaiveDate::from_ymd_opt(2026, 10, 4).unwrap(), tz: *fixed_now().offset() }),
            events,
            wait_timeout: std::time::Duration::from_millis(50),
        };
        let out = b.handle_write("create_note", &serde_json::json!({"title":"t","body":"b"}));
        assert!(out.as_str().unwrap().contains("중단"), "타임아웃 중단(I3): {out}");
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn 제안_전_검증_실패는_채널을_안_연다() {
        let (b, log, seen) = kit(OnProposal::Approve);
        let out = b.handle_write("create_note", &json!({"body":"제목 없음"}));
        assert!(out.as_str().unwrap().contains("인자 오류"), "{out}");
        assert!(log.lock().unwrap().is_empty());
        assert!(seen.lock().unwrap().is_empty(), "제안 이벤트도 없다");
    }
}
