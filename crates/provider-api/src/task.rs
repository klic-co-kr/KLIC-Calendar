//! 할 일(Task) provider port (PRD §9.0.2 — Phase 1).
//!
//! Google Tasks는 캘린더 이벤트와 표현력이 다르다 — due는 날짜만 유효하고
//! (시각은 서버가 버린다), 완료 상태·tasklist 계층·position 정렬이 있다.
//! 캘린더 trait에 우겨넣지 않고 별도 port로 정의한다 (PRD §9.0.2).
//!
//! 항목 표현은 domain [`Task`](domain::task::Task)를 재사용한다 — raw DTO
//! 금지 (PRD §9.3). 로컬 할 일과 원격 할 일의 구분은 domain
//! [`TaskOrigin`](domain::task::TaskOrigin)(Local(AccountId) / Remote
//! (SourceRef))이 담당한다.

use crate::error::ProviderResult;
use crate::request::SyncCursor;
use async_trait::async_trait;
use domain::{AccountId, Revision, SourceRef, Task};
use serde::{Deserialize, Serialize};

/// 원격 tasklist 식별자 (Google Tasks tasklist id 등).
///
/// 로컬 정본 키는 ULID이지만 원격 식별자는 문자열이므로 PRD §8.1 원칙에
/// 따라 원격 값은 이렇게 불투명 문자열 newtype으로 둔다 — 할 일 항목
/// 자체의 원격 식별자는 [`SourceRef::remote_id`]가 담당한다.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TaskListId(pub String);

/// 원격 tasklist (PRD §9.0.2 `TaskProvider::tasklists`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskList {
    pub id: TaskListId,
    pub account_id: AccountId,
    /// 표시명. trim 후 빈 값은 provider adapter가
    /// [`crate::error::ProviderError::InvalidRemoteData`] 또는 기본명
    /// 폴백으로 처리해야 한다 (계약 문서 §2.7-6: 레거시는 trim 후 빈 값
    /// 에러 관측).
    pub title: String,
    /// 개정 토큰 — Google Tasks는 `updated`를 저장만 하고 증분 판정에는
    /// 쓰지 않았다 (계약 문서 §0.5 → `Revision::Opaque`).
    pub revision: Revision,
}

/// [`TaskProvider::list`]의 한 페이지 결과.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskPage {
    /// 정규화를 마친 canonical 할 일 목록 — 로컬/원격 구분은 각 항목의
    /// `origin`이 담는다 (PRD §9.0.2 로컬 할 일 정본).
    pub tasks: Vec<Task>,
    /// 다음 증분 커서. Google Tasks `updated` 태그 기반 증분은 신규 구현
    /// 대상이라 (계약 문서 §2.6 [갭]) 당분간 `None`일 수 있다 — 그 경우
    /// 다음 동기화는 전체 목록 재조회로 폴백한다.
    pub next_cursor: Option<SyncCursor>,
}

/// 할 일 삭제 입력 (PRD §9.0.2 `TaskProvider::delete_task`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRef {
    /// 삭제 대상 할 일의 출처 — `remote_id`로 원격 항목을 가리킨다.
    pub source: SourceRef,
    /// 대상이 속한 tasklist (Google Tasks 삭제는 tasklist 경로가 필요).
    pub tasklist: Option<TaskListId>,
}

/// 할 일 생성 입력.
///
/// `task.origin`은 로컬 드래프트(`TaskOrigin::Local`)여야 하고 adapter가
/// 원격 생성에 성공하면 remote 식별자와 revision을 채운 [`Task`]를
/// 반환한다. `task.due`는 날짜 전용이다 — 시각 성분은 domain 타입이 애초에
/// 담지 못한다 (EC-LG-03).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateTask {
    /// 생성할 tasklist. `None`이면 provider의 기본 목록을 쓴다.
    pub tasklist: Option<TaskListId>,
    pub task: Task,
}

/// 할 일 수정 입력. `task.revision`은 사전조건이다.
///
/// 계약 문서 §2.7-5: 완료 해제 시 `completed:null` 명시가 필요하다(안
/// 하면 완료시각 잔류) — domain [`Task::reopen`](domain::task::Task::reopen)이
/// `completed_at`을 청소하며 adapter는 이를 원격 패치로 반영한다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateTask {
    pub task: Task,
}

/// 할 일 provider port (PRD §9.0.2 구조 그대로).
///
/// ## NEED_RECONSENT 규약 (PRD §9.0.2, 계약 문서 §2.5)
///
/// 기존 refresh token에 tasks 스코프가 없어 403 insufficient가 반환되면
/// [`crate::error::ProviderError::ReconsentRequired`]로 정규화하고 UI는
/// "계정 다시 연결" 배너를 띄운다. 일반 오류로 흘려보내면 계정별 실패가
/// 조용히 스킵되어 "빈 목록 = 성공"으로 보이는 사고(레거시에서
/// invalid_grant로 실제 발생)가 재현된다.
///
/// ## 지정 계정 없음 = 빈 결과
///
/// 계약 문서 §2.1: 지정한 계정이 목록에 없으면 에러가 아니라 **빈
/// 결과**를 반환한다(레거시 google-tasks.js:51-57 준거) — 첫 계정으로
/// 흘리면 사용자가 지정하지 않은 계정을 조회하게 된다.
#[async_trait]
pub trait TaskProvider: Send + Sync {
    async fn tasklists(&self, account: AccountId) -> ProviderResult<Vec<TaskList>>;

    async fn list(
        &self,
        account: AccountId,
        list: Option<TaskListId>,
    ) -> ProviderResult<TaskPage>;

    async fn create_task(&self, request: CreateTask) -> ProviderResult<Task>;

    async fn update_task(&self, request: UpdateTask) -> ProviderResult<Task>;

    async fn delete_task(&self, request: TaskRef) -> ProviderResult<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_list_roundtrips_through_json() {
        let l = TaskList {
            id: TaskListId("list-1".to_string()),
            account_id: AccountId::generate(),
            title: "기본 목록".to_string(),
            revision: Revision::Opaque("2026-09-08T00:00:00Z".to_string()),
        };
        let json = serde_json::to_string(&l).expect("serialize");
        let back: TaskList = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(l, back);
    }

    #[test]
    fn task_ref_keeps_remote_id_only_via_source_ref() {
        // PRD §8.1 — 빈 remote_id는 SourceRef 생성 시 None으로 정규화된다.
        let r = TaskRef {
            source: SourceRef::new(
                domain::ProviderKind::GoogleTasks,
                AccountId::generate(),
                Some("  ".to_string()),
            ),
            tasklist: Some(TaskListId("list-1".to_string())),
        };
        assert!(r.source.is_local_only());
    }
}
