//! 도구 정의와 등록 — 정책은 실행 경로에서도 강제된다(C1).

use std::collections::HashSet;

use application::command::{AppCommand, CommandEffect};
use application::tool_policy::{tool_policy, ToolPolicy};
use domain::chrono::{DateTime, FixedOffset, NaiveDate};
use serde_json::Value;

use crate::dispatch::Dispatch;

/// 도구 실행 문맥 — 시계·시간대·표시 필터를 주입받는다(테스트 가능, 모델에 "오늘"을 알려 주는 근거).
/// 원시 `Dispatch`는 노출하지 않는다 — 도구는 `dispatch_checked`로만 명령을 보내며,
/// 자신의 정책 범위를 벗어나면 `ToolError::Denied`가 된다(probe 일치 검사는 유지하되
/// 실행 경로까지 강제한다 — r2 C1).
pub struct Ctx<'a> {
    now: DateTime<FixedOffset>,
    today: NaiveDate,
    tz: FixedOffset,
    redact: &'a dyn Fn(&str) -> String,
    policy: ToolPolicy,
    dispatch: &'a dyn Dispatch,
}

impl<'a> Ctx<'a> {
    pub fn new(
        now: DateTime<FixedOffset>,
        today: NaiveDate,
        tz: FixedOffset,
        redact: &'a dyn Fn(&str) -> String,
        policy: ToolPolicy,
        dispatch: &'a dyn Dispatch,
    ) -> Self {
        Ctx { now, today, tz, redact, policy, dispatch }
    }

    pub fn now(&self) -> DateTime<FixedOffset> {
        self.now
    }
    pub fn today(&self) -> NaiveDate {
        self.today
    }
    pub fn tz(&self) -> FixedOffset {
        self.tz
    }
    pub fn redact(&self, s: &str) -> String {
        (self.redact)(s)
    }
    /// 이 문맥의 정책 — call_read·apply가 배선 버그를 잡는 데 쓴다(2차 검토).
    pub(crate) fn policy(&self) -> ToolPolicy {
        self.policy
    }

    /// 정책 범위 안에서만 명령을 보낸다 — Read 도구는 Read만, Write 도구는 Read·Write.
    /// `Excluded` 분류 명령은 어떤 도구도 보낼 수 없다.
    pub fn dispatch_checked(&self, cmd: AppCommand) -> Result<CommandEffect, ToolError> {
        let allowed = match (self.policy, tool_policy(&cmd)) {
            (ToolPolicy::Read, ToolPolicy::Read) => true,
            (ToolPolicy::Write, ToolPolicy::Read | ToolPolicy::Write) => true,
            _ => false,
        };
        if !allowed {
            return Err(ToolError::Denied(format!("{:?} 도구는 이 명령을 보낼 수 없습니다", self.policy)));
        }
        self.dispatch.dispatch(cmd).map_err(|e| ToolError::Failed(e.to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolError {
    InvalidArgs(String),
    Failed(String),
    /// 정책 위반 — 모델에는 "허용되지 않는 동작"으로만 말한다(내부 정책명 노출 금지).
    Denied(String),
}

impl ToolError {
    /// 모델에 돌려줄 문장 — 패닉 대신 모델이 인자를 고쳐 다시 부르게 한다.
    pub fn model_text(&self) -> String {
        match self {
            ToolError::InvalidArgs(m) => format!("인자 오류: {m}"),
            ToolError::Failed(m) => format!("실행 실패: {m}"),
            ToolError::Denied(_) => "허용되지 않는 동작입니다".to_string(),
        }
    }
}

pub type RunFn = fn(&Ctx, &Value) -> Result<Value, ToolError>;

pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: fn() -> Value,
    pub policy: ToolPolicy,
    /// 정책 교차 검증용 대표 명령 — `tool_policy(probe())`가 `policy`와 같아야 한다.
    pub probe: fn() -> AppCommand,
    pub run: RunFn,
}

/// 에이전트 루프가 쓰는 조작면 — 승인 동작이 보이지 않는다(타입이 "누가"를 묶는다, r5 V1).
pub struct Proposer<'a>(&'a Registry);

impl Proposer<'_> {
    /// 어댑터·MCP·CLI가 도구 목록을 얻는 유일한 창구 — &Registry만으로는
    /// describe를 못 얻게 해 승인 핸들 우회 유인을 줄인다(2차 검토).
    pub fn describe(&self) -> Vec<Value> {
        self.0.describe()
    }
    pub fn names(&self) -> Vec<&'static str> {
        self.0.names()
    }
    pub fn get(&self, name: &str) -> Option<&ToolDef> {
        self.0.get(name)
    }
    pub fn call_read(&self, name: &str, ctx: &Ctx, args: &Value) -> Result<Value, ToolError> {
        self.0.call_read(name, ctx, args)
    }
    pub fn propose(&self, name: &str, ctx: &Ctx, args: &Value) -> Result<crate::proposal::Proposal, ToolError> {
        self.0.propose(name, ctx, args)
    }
    pub fn apply(&self, p: &crate::proposal::ApprovedProposal, ctx: &Ctx) -> Result<Value, ToolError> {
        self.0.apply(p, ctx)
    }

}

/// 소유형 프론포저 — 엔진 어댑터처럼 'static 수명이 필요한 소비자용.
/// `Arc<Registry>`를 직접 나눠 주면 approver()까지 드러나므로(2-1 리뷰),
/// 승인 없이는 아무것도 못 하는 이 핸들만 나눠 준다.
pub struct ProposerHandle(std::sync::Arc<Registry>);

impl Clone for ProposerHandle {
    fn clone(&self) -> ProposerHandle {
        ProposerHandle(self.0.clone())
    }
}

impl ProposerHandle {
    pub fn from_registry(r: std::sync::Arc<Registry>) -> ProposerHandle {
        ProposerHandle(r)
    }
    pub fn describe(&self) -> Vec<Value> {
        self.0.describe()
    }
    pub fn names(&self) -> Vec<&'static str> {
        self.0.names()
    }
    pub fn call_read(&self, name: &str, ctx: &Ctx, args: &Value) -> Result<Value, ToolError> {
        self.0.call_read(name, ctx, args)
    }
    pub fn propose(&self, name: &str, ctx: &Ctx, args: &Value) -> Result<crate::proposal::Proposal, ToolError> {
        self.0.propose(name, ctx, args)
    }
    pub fn apply(&self, p: &crate::proposal::ApprovedProposal, ctx: &Ctx) -> Result<Value, ToolError> {
        self.0.apply(p, ctx)
    }

    /// 조합 루트용 승인 발급 — 크레이트 밖에서는 approve_for_apply로만 접근.
    pub(crate) fn approve_root(
        &self,
        proposal: crate::proposal::Proposal,
        approved_at: DateTime<FixedOffset>,
    ) -> crate::proposal::ApprovedProposal {
        self.0.approve(proposal, approved_at)
    }
}

/// 조합 루트용 승인 발급 — UI(Approver)와 같은 경로를 함수로 노출한다.
/// 브리지는 Registry를 소유하지 않으므로 이 함수로만 영수증을 만든다(2-1 리뷰 I4).
pub fn approve_for_apply(
    proposer: ProposerHandle,
    proposal: crate::proposal::Proposal,
    approved_at: DateTime<FixedOffset>,
) -> crate::proposal::ApprovedProposal {
    proposer.approve_root(proposal, approved_at)
}

/// UI가 쓰는 조작면 — 승인 동작만 있다. 루프가 Approver를 받는 배선은 컴파일된 코드에 존재할 수 없다.
pub struct Approver<'a>(&'a Registry);

impl Approver<'_> {
    pub fn approve(&self, p: crate::proposal::Proposal, approved_at: DateTime<FixedOffset>) -> crate::proposal::ApprovedProposal {
        self.0.approve(p, approved_at)
    }
}

/// 승인 유효 시간(초) — 승인 후 이 시간이 지나면 apply가 거부한다. 초안 수치(r7):
/// 근거는 아직 없다 — 실사용에서 승인 지연 분포가 나오면 설정으로 뺀다.
pub const APPROVAL_TTL_SECS: u64 = 300;
/// 멱등 토큰 보존 시간(초) — 같은 (도구, 토큰) 재적용을 이 기간 안에는 막는다(초안 24시간).
pub const IDEMPOTENCY_TTL_SECS: u64 = 24 * 60 * 60;

/// (도구, 토큰) → (적용 시각, 원래 결과) — 재시도에 원래 결과를 돌려준다(r3 R2·M2/W11).
/// 값: (적용 시각, 원래 결과, 제안 인자 원문) — 인자 원문이 "같은 내용"의 기준이다.
/// 명령 전체 비교는 불가: create_note는 build 때마다 새 노트 id를 발급한다(2차 검토 교정).
type AppliedMap = std::collections::HashMap<(&'static str, String), (DateTime<FixedOffset>, Value, String)>;

pub struct Registry {
    defs: Vec<ToolDef>,
    applied: std::sync::Mutex<AppliedMap>,
}

impl Registry {
    /// 이름 중복·`Excluded` 정책 도구는 허용하지 않는다(프로그래밍 오류 → 즉시 패닉, 부팅 시 발견).
    pub fn new(defs: Vec<ToolDef>) -> Registry {
        let mut seen = HashSet::new();
        for d in &defs {
            assert!(seen.insert(d.name), "도구 이름 중복: {}", d.name);
            assert!(
                !matches!(d.policy, ToolPolicy::Excluded(_)),
                "제외 정책 명령은 도구가 될 수 없다: {}",
                d.name
            );
        }
        Registry { defs, applied: std::sync::Mutex::new(std::collections::HashMap::new()) }
    }

    /// 에이전트 루프용 핸들 — propose·call_read·apply만 노출(r5 V1: approve는 못 본다).
    pub fn proposer(&self) -> Proposer<'_> {
        Proposer(self)
    }

    /// UI 층용 핸들 — 승인 동작만 노출한다. 어댑터 크레이트에는 Proposer만 건넨다.
    pub fn approver(&self) -> Approver<'_> {
        Approver(self)
    }

    /// 읽기 도구만 실행 — 쓰기 도구는 승인 경로(propose → approve → apply)로만 간다.
    /// (2차 검토) 문맥 정책 단언 — 어댑터가 Read 도구에 Write 문맥을 주면 조용히 통과하지
    /// 않고 배선 버그로 말한다.
    pub(crate) fn call_read(&self, name: &str, ctx: &Ctx, args: &Value) -> Result<Value, ToolError> {
        let d = self.get(name).ok_or_else(|| ToolError::InvalidArgs(format!("알 수 없는 도구: {name}")))?;
        if d.policy == ToolPolicy::Write {
            return Err(ToolError::Failed("쓰기 도구는 승인이 필요합니다".into()));
        }
        if ctx.policy() != ToolPolicy::Read {
            return Err(ToolError::Failed("도구 문맥 정책 불일치 — 어댑터가 읽기 도구에 읽기 문맥을 줘야 합니다".into()));
        }
        (d.run)(ctx, args)
    }

    /// 쓰기 도구의 인자를 검증하고 사람이 읽을 요약을 만든다. **저장소에 쓰지 않는다.**
    pub(crate) fn propose(&self, name: &str, ctx: &Ctx, args: &Value) -> Result<crate::proposal::Proposal, ToolError> {
        let d = self.get(name).ok_or_else(|| ToolError::InvalidArgs(format!("알 수 없는 도구: {name}")))?;
        if d.policy != ToolPolicy::Write {
            return Err(ToolError::Failed("읽기 도구는 제안 대상이 아닙니다".into()));
        }
        let (command, summary, token) = crate::writes::build(d.name, ctx, args)?;
        Ok(crate::proposal::Proposal::build(d.name, args.clone(), summary, command, token))
    }

    /// UI 승인 동작 — 이 함수를 거치지 않으면 `ApprovedProposal`을 만들 수 없다(r5 V1:
    /// "누가"는 배선이 맡는다. 어댑터 크레이트에는 Proposer만 노출하고 Approver는 UI 층만).
    pub(crate) fn approve(&self, p: crate::proposal::Proposal, approved_at: DateTime<FixedOffset>) -> crate::proposal::ApprovedProposal {
        crate::proposal::ApprovedProposal::new(p, approved_at)
    }

    /// 승인된 제안만 실행 — 만료 검사와 (도구, 토큰) 멱등 검사를 거친다.
    pub(crate) fn apply(&self, p: &crate::proposal::ApprovedProposal, ctx: &Ctx) -> Result<Value, ToolError> {
        // (2차 검토) 쓰기 적용에는 쓰기 문맥이 와야 한다 — 어댑터 배선 버그를 모델 오류로 둔갑시키지 않는다.
        if ctx.policy() != ToolPolicy::Write {
            return Err(ToolError::Failed("도구 문맥 정책 불일치 — 승인된 제안은 쓰기 문맥으로 적용해야 합니다".into()));
        }
        // 미래 시각 승인(UI 시계 오류)은 사실상 무만료 — 거부(2-1 리뷰).
        if p.approved_at() > ctx.now() {
            return Err(ToolError::Failed("승인 시각이 미래입니다 — 다시 승인받으세요".into()));
        }
        if (ctx.now() - p.approved_at()).num_seconds() > APPROVAL_TTL_SECS as i64 {
            return Err(ToolError::Failed("승인이 만료되었습니다 — 모델에게 다시 제안받으세요".into()));
        }
        let token_key = p.token().map(|t| (p.tool(), t.to_string()));
        if let Some(key) = &token_key {
            let applied = self.applied.lock().unwrap();
            if let Some((at, prior, stored_args)) = applied.get(key) {
                if (ctx.now() - *at).num_seconds() <= IDEMPOTENCY_TTL_SECS as i64 {
                    // (2차 검토) 같은 토큰으로 다른 내용이면 옛 결과로 속이지 않고 거부한다 —
                    // 사용자의 명시적 재승인이 조용히 버려지는 함정을 막는다.
                    if *stored_args != p.args_json().to_string() {
                        return Err(ToolError::InvalidArgs(
                            "같은 토큰으로 다른 내용이 제안되었습니다 — 새 client_token을 만들어 제안하세요".into(),
                        ));
                    }
                    // 재시도 — 저장소를 건드리지 않고 원래 결과를 돌려준다(W11: 다턴 지칭 재료).
                    let mut out = prior.clone();
                    out["already_applied"] = serde_json::Value::Bool(true);
                    out["applied_at"] = serde_json::Value::String(at.to_rfc3339());
                    return Ok(out);
                }
            }
        }
        let args_text = p.args_json().to_string();
        let result = ctx.dispatch_checked(p.command().clone())?;
        let out = crate::writes::result_json(p.tool(), result, &|t| ctx.redact(t))?;
        if let Some(key) = token_key {
            // 삽입 시 만료 항목 청소 — 맵이 앱 수명 내 무한 자라지 않게(2-1 리뷰).
            let mut applied = self.applied.lock().unwrap();
            applied.retain(|_, (at, _, _)| (ctx.now() - *at).num_seconds() <= IDEMPOTENCY_TTL_SECS as i64);
            applied.insert(key, (ctx.now(), out.clone(), args_text));
        }
        Ok(out)
    }

    pub(crate) fn get(&self, name: &str) -> Option<&ToolDef> {
        self.defs.iter().find(|d| d.name == name)
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.defs.iter().map(|d| d.name).collect()
    }

    /// 엔진·MCP·CLI가 쓰는 도구 목록 — name/description/input_schema/writes.
    pub fn describe(&self) -> Vec<Value> {
        self.defs
            .iter()
            .map(|d| {
                serde_json::json!({
                    "name": d.name,
                    "description": d.description,
                    "input_schema": (d.input_schema)(),
                    "writes": matches!(d.policy, ToolPolicy::Write),
                })
            })
            .collect()
    }

    /// 레지스트리 전체 점검(assert_policy_matches)이 쓴다 — 테스트 전용이라 릴리스 빌드에선 미사용.
    #[allow(dead_code)]
    pub(crate) fn defs(&self) -> &[ToolDef] {
        &self.defs
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::dispatch::Dispatch;
    use application::error::AppResult;
    use domain::chrono::TimeZone;

    struct Empty;
    impl Dispatch for Empty {
        fn dispatch(&self, _: AppCommand) -> AppResult<CommandEffect> {
            Ok(CommandEffect::Quiet)
        }
    }
    pub(crate) fn noop_ctx() -> Ctx<'static> {
        let now = domain::chrono::Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap().fixed_offset();
        let redact: &'static dyn Fn(&str) -> String = Box::leak(Box::new(|s: &str| s.to_string()));
        let dispatch: &'static Empty = Box::leak(Box::new(Empty));
        Ctx::new(now, now.date_naive(), *now.offset(), redact, ToolPolicy::Read, dispatch)
    }
    pub(crate) fn fixed_now() -> DateTime<FixedOffset> {
        domain::chrono::Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap().fixed_offset()
    }
    fn make_proposal() -> crate::proposal::Proposal {
        crate::proposal::Proposal::build("create_note", serde_json::json!({}), "s".into(), AppCommand::ListCalendars, None)
    }

    pub(crate) fn noop(_: &Ctx, _: &Value) -> Result<Value, ToolError> {
        Ok(Value::Null)
    }
    pub(crate) fn empty_schema() -> Value {
        serde_json::json!({"type":"object","properties":{}})
    }
    pub(crate) fn def(name: &'static str, policy: ToolPolicy) -> ToolDef {
        ToolDef { name, description: "d", input_schema: empty_schema, policy, probe: || AppCommand::ListCalendars, run: noop }
    }

    #[test]
    #[should_panic(expected = "도구 이름 중복")]
    fn 이름_중복은_거부한다() {
        Registry::new(vec![def("a", ToolPolicy::Read), def("a", ToolPolicy::Read)]);
    }

    #[test]
    #[should_panic(expected = "제외 정책")]
    fn 제외_정책은_도구가_될_수_없다() {
        Registry::new(vec![def("a", ToolPolicy::Excluded("x"))]);
    }

    #[test]
    fn describe는_쓰기_여부를_드러낸다() {
        let r = Registry::new(vec![def("r", ToolPolicy::Read), def("w", ToolPolicy::Write)]);
        let d = r.describe();
        assert_eq!(d[0]["writes"], false);
        assert_eq!(d[1]["writes"], true);
    }

    /// 모든 등록 도구는 선언한 정책이 application 분류와 같아야 한다 — 도구 모듈 테스트가 재사용.
    pub(crate) fn assert_policy_matches(r: &Registry) {
        for d in r.defs() {
            assert_eq!(tool_policy(&(d.probe)()), d.policy, "도구 `{}`의 정책이 tool_policy와 다르다", d.name);
        }
    }

    #[test]
    fn 핸들_분리_proposer와_approver로만_동작한다() {
        let r = Registry::new(vec![def("r", ToolPolicy::Read)]);
        let proposer = r.proposer();
        assert_eq!(proposer.call_read("r", &noop_ctx(), &serde_json::json!({})), Ok(Value::Null));
        let _approved = r.approver().approve(make_proposal(), fixed_now());
    }

    #[test]
    fn 정책_교차검증_헬퍼가_동작한다() {
        let r = Registry::new(vec![def("calendars", ToolPolicy::Read)]);
        assert_policy_matches(&r);
    }
}
