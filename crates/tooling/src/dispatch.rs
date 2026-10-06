//! 도구가 명령을 보내는 경계 — 실서비스와 테스트용 가짜가 같은 모양을 쓴다.

use application::command::{AppCommand, CommandEffect};
use application::error::AppResult;
use application::service::ApplicationService;

/// Send+Sync 상한 — 엔진(rig)이 도구 핸들러를 스레드 간 들고 가야 한다.
pub trait Dispatch: Send + Sync {
    fn dispatch(&self, c: AppCommand) -> AppResult<CommandEffect>;
}

impl Dispatch for ApplicationService {
    fn dispatch(&self, c: AppCommand) -> AppResult<CommandEffect> {
        ApplicationService::dispatch(self, c)
    }
}
