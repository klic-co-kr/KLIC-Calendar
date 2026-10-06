//! 쓰기 제안과 승인 영수증 — propose로 만들고 approve로만 열리는 타입 경계(r2 H1·r5 V1).

use application::command::AppCommand;
use domain::chrono::{DateTime, FixedOffset};
use serde_json::Value;

/// 모델이 내린 쓰기 제안 — 승인 전까지는 저장소에 아무 영향이 없다.
/// 필드는 전부 private다(토큰은 build가 반환해 내부 보관 — r3 R1).
#[derive(Debug, Clone)]
pub struct Proposal {
    tool: &'static str,
    /// 감사 로그용 원문 인자 — 실행에는 쓰지 않는다.
    args_json: Value,
    summary: String,
    /// 검증·정규화가 끝난 명령 — apply는 이것만 실행한다(이중 파싱 금지, r2 M1).
    command: AppCommand,
    token: Option<String>,
}

impl Proposal {
    pub(crate) fn build(
        tool: &'static str,
        args_json: Value,
        summary: String,
        command: AppCommand,
        token: Option<String>,
    ) -> Proposal {
        Proposal { tool, args_json, summary, command, token }
    }

    pub fn tool(&self) -> &'static str {
        self.tool
    }
    /// 승인 카드가 보여줄 요약 + 전문(r2 S2 — UI는 전문 펼치기에서 args_json을 쓴다).
    pub fn summary(&self) -> &str {
        &self.summary
    }
    pub fn args_json(&self) -> &Value {
        &self.args_json
    }
    pub(crate) fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }
}

/// 승인 영수증 — `Registry::approve`로만 만들 수 있고 `apply`는 이것만 받는다.
#[derive(Debug, Clone)]
pub struct ApprovedProposal {
    proposal: Proposal,
    approved_at: DateTime<FixedOffset>,
}

impl ApprovedProposal {
    pub(crate) fn new(proposal: Proposal, approved_at: DateTime<FixedOffset>) -> ApprovedProposal {
        ApprovedProposal { proposal, approved_at }
    }

    pub fn tool(&self) -> &'static str {
        self.proposal.tool
    }
    pub fn summary(&self) -> &str {
        &self.proposal.summary
    }
    pub fn args_json(&self) -> &Value {
        &self.proposal.args_json
    }
    pub fn approved_at(&self) -> DateTime<FixedOffset> {
        self.approved_at
    }
    pub(crate) fn command(&self) -> &AppCommand {
        &self.proposal.command
    }
    pub(crate) fn token(&self) -> Option<&str> {
        self.proposal.token()
    }
}
