//! ManageTasks 유스케이스 — 로컬 할 일 CRUD + Google Tasks 동기 (PRD
//! §9.0.2, §24 usecases/tasks.rs).
//!
//! ## 정본 규칙 (§9.0.2 — 로컬 할 일 정본)
//!
//! 할 일 데이터의 정본은 SQLite `tasks`고 Google Tasks는 동기화 대상 중
//! 하나다. 그래서 모든 CRUD는 **항상 SQLite를 먼저** 쓰고, 원격 연결
//! 계정이면 outbox로 원격 반영을 예약한다 — provider 연결이 없어도
//! 생성·수정·완료가 동작한다.
//!
//! ## 중복 억제 판정
//!
//! tasks 테이블에 (account, remote_id) UNIQUE가 없어 재동기화마다 행이
//! 늘어날 수 있다. application이 동기화 시 원격 id → 로컬 id 매핑으로
//! 기존 행을 재사용한다(§10.4 duplicate suppression 명시). 이벤트 쪽
//! (coordinator)과 같은 규약이다.
//!
//! ## 오류 승격 규약
//!
//! 계정 실패는 `ReconsentRequired` 등으로 그대로 승격된다 — 실패를 빈
//! 목록으로 위장하지 않는다(§9.0.2 NEED_RECONSENT 규약, 레거시 invalid_
//! grant 사고 재발 방지).

use domain::chrono::{DateTime, FixedOffset};
use domain::{AccountId, ProviderKind, SourceRef, Task, TaskId, TaskOrigin, TaskStatus};

use crate::error::{AppError, AppResult};
use crate::executor::block_on;
use crate::ports::provider_registry::resolve_task_provider;
use crate::sync::OutboxOp;
use crate::usecases::{enqueue_op, Usecases};

/// 할 일 생성 입력.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CreateTaskInput {
    /// 소유 계정 — 로컬 계정이면 `ProviderKind::Local` 정본, Google
    /// Tasks 연결 계정이면 원격 반영이 예약된다.
    pub account_id: AccountId,
    pub title: String,
    pub notes: Option<String>,
    /// 마감일 — **날짜 전용**(EC-LG-03: Google Tasks due는 시각을 서버가
    /// 버린다 — canonical 타입이 애초에 날짜만 담는다).
    pub due: Option<domain::chrono::NaiveDate>,
    /// 원격 tasklist 표시명/식별자(Google 계정 한정).
    pub tasklist: Option<String>,
    /// 상위 할 일 — 하위 할 일은 한 단계만(상위가 이미 하위면 거부).
    #[serde(default)]
    pub parent: Option<TaskId>,
}

/// 할 일을 생성한다 — SQLite 먼저, 원격 연결 계정이면 outbox 예약.
pub fn create_task(uc: &Usecases<'_>, input: CreateTaskInput) -> AppResult<Task> {
    if input.title.trim().is_empty() {
        return Err(AppError::InvalidInput("할 일 제목이 비어 있다".to_string()));
    }
    // 소유 provider 판정 — task provider를 보유한 인스턴스가 이 계정을
    // 서비스하는지가 원격 연결의 기준이다(캘린더 인스턴스와 tasks
    // 인스턴스는 따로 등록될 수 있다 — resolve_task_provider 판정 기록).
    let task_instance = uc
        .providers
        .instances()
        .into_iter()
        .find(|i| i.task_provider.is_some() && i.serves_account(input.account_id));
    let (origin, tasklist) = match task_instance {
        // 로컬 정본 — provider 없는 단말 고유 데이터(§8.1).
        None => (TaskOrigin::Local(input.account_id), None),
        Some(instance) => (
            TaskOrigin::Remote(SourceRef::new(
                instance.descriptor.provider,
                input.account_id,
                None,
            )),
            input.tasklist.clone(),
        ),
    };

    if let Some(pid) = input.parent {
        let parent = uc
            .tasks
            .get(pid)?
            .ok_or_else(|| AppError::NotFound(format!("tasks:{pid}")))?;
        if parent.parent.is_some() {
            return Err(AppError::InvalidInput("하위 할 일 아래에는 다시 하위를 둘 수 없다".to_string()));
        }
    }
    let task = Task {
        id: TaskId::generate(),
        title: input.title.trim().to_string(),
        notes: input.notes,
        status: TaskStatus::NeedsAction,
        due: input.due,
        completed_at: None,
        origin,
        tasklist,
        position: None,
        revision: domain::Revision::Unversioned,
        in_progress: false,
        parent: input.parent,
    };
    uc.tasks.upsert(&task)?;

    if task.origin.as_source_ref().remote_id.is_none()
        && task.origin.provider() != ProviderKind::Local
    {
        // 원격 연결 계정의 신규 항목 — drain이 생성한다.
        enqueue_op(
            uc,
            OutboxOp::TaskCreate { task_id: task.id, tasklist: task.tasklist.clone() },
        )?;
    }
    Ok(task)
}

/// 저장소의 전체 할 일 목록 — [`TaskRepository::list`]의 유스케이스
/// 재수출(§25 `ListTasks`, 할 일 패널 읽기 경로). 필터링은 UI 몫이다.
pub fn list_tasks(uc: &Usecases<'_>) -> AppResult<Vec<Task>> {
    uc.tasks.list()
}

/// 할 일 수정 입력 (§25 `AppCommand::UpdateTask`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UpdateTaskInput {
    pub task: Task,
}

/// 할 일을 수정한다 — SQLite 먼저, 원격 항목이면 outbox 예약.
pub fn update_task(uc: &Usecases<'_>, input: UpdateTaskInput) -> AppResult<()> {
    if input.task.title.trim().is_empty() {
        return Err(AppError::InvalidInput("할 일 제목이 비어 있다".to_string()));
    }
    let existing = uc
        .tasks
        .get(input.task.id)?
        .ok_or_else(|| AppError::NotFound(format!("tasks:{}", input.task.id)))?;
    // 개정 사전조건 보존 — 이벤트 유스케이스와 동일 규약(§8.2).
    let mut task = input.task;
    if !task.revision.is_versioned() && existing.revision.is_versioned() {
        task.revision = existing.revision.clone();
    }
    uc.tasks.upsert(&task)?;

    if existing.origin.as_source_ref().remote_id.is_some() {
        enqueue_op(uc, OutboxOp::TaskUpdate { task_id: task.id })?;
    }
    Ok(())
}

/// 완료 상태 전환 — `complete`(§30.2 완료 시각 기록, 멱등).
pub fn complete_task(
    uc: &Usecases<'_>,
    id: TaskId,
    at: DateTime<FixedOffset>,
) -> AppResult<()> {
    let mut task = uc
        .tasks
        .get(id)?
        .ok_or_else(|| AppError::NotFound(format!("tasks:{id}")))?;
    task.complete(at);
    uc.tasks.upsert(&task)?;
    if task.origin.as_source_ref().remote_id.is_some() {
        enqueue_op(uc, OutboxOp::TaskUpdate { task_id: id })?;
    }
    Ok(())
}

/// 완료 해제 — completed_at까지 명시 청소(계약 문서 §2.7-5).
pub fn reopen_task(uc: &Usecases<'_>, id: TaskId) -> AppResult<()> {
    let mut task = uc
        .tasks
        .get(id)?
        .ok_or_else(|| AppError::NotFound(format!("tasks:{id}")))?;
    task.reopen();
    uc.tasks.upsert(&task)?;
    if task.origin.as_source_ref().remote_id.is_some() {
        enqueue_op(uc, OutboxOp::TaskUpdate { task_id: id })?;
    }
    Ok(())
}

/// 할 일을 삭제한다 — 로컬은 hard delete(storage 판정), 원격 항목이면
/// outbox 예약(스냅샷 op — 행이 지워진 뒤엔 읽을 수 없다).
pub fn delete_task(uc: &Usecases<'_>, id: TaskId) -> AppResult<bool> {
    let task = uc
        .tasks
        .get(id)?
        .ok_or_else(|| AppError::NotFound(format!("tasks:{id}")))?;
    let source = task.origin.as_source_ref();

    if source.remote_id.is_some() {
        // capability 게이트 — 원격 삭제는 task provider 보유가 조건이다.
        resolve_task_provider(uc.providers, source.account_id)?;
    }

    // 하위 할 일은 상위와 함께 지운다(고아 방지) — 각자 원격 삭제 예약 경로를 탄다.
    let children: Vec<TaskId> =
        uc.tasks.list()?.into_iter().filter(|t| t.parent == Some(id)).map(|t| t.id).collect();
    for child in children {
        delete_task(uc, child)?;
    }
    let deleted = uc.tasks.delete(id)?;
    if source.remote_id.is_some() {
        enqueue_op(
            uc,
            OutboxOp::TaskDelete { task_id: id, source, tasklist: task.tasklist.clone() },
        )?;
    }
    Ok(deleted)
}

/// 할 일 동기화 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct TaskSyncReport {
    /// 반영한 항목 수(신규·갱신).
    pub upserted: usize,
    /// 기존 행을 재사용해 병합한 수(중복 억제).
    pub merged: usize,
}

/// 지정 계정의 할 일을 동기화한다 (§9.0.2 — 지정 계정 1개만).
///
/// 오류는 승격된다 — 계정 실패를 빈 목록으로 위장하지 않는다(모듈 문서
/// 규약). 지정 계정이 provider에 없으면 `ProviderUnavailable`이다.
pub fn sync_tasks(
    uc: &Usecases<'_>,
    account: AccountId,
) -> AppResult<TaskSyncReport> {
    let provider = resolve_task_provider(uc.providers, account)?;

    // 원격 목록 → canonical (provider가 정규화를 끝낸다, §9.3).
    let page = block_on(provider.list(account, None))?;

    // 중복 억제 — 계정 소속 기존 행의 원격 id → 로컬 id 매핑.
    let existing = uc.tasks.list()?;
    let mut by_remote = std::collections::HashMap::new();
    for task in &existing {
        let source = task.origin.as_source_ref();
        if source.account_id == account {
            if let Some(remote_id) = source.remote_id {
                by_remote.insert(remote_id, task.id);
            }
        }
    }

    let mut report = TaskSyncReport::default();
    let mut seen = std::collections::HashSet::new();
    for mut task in page.tasks {
        let source = task.origin.as_source_ref();
        let Some(remote_id) = source.remote_id else {
            // provider가 원격 id 없이 정규화한 항목은 계약 위밈다 — 조용히
            // 삼키지 않는다(§9.3 역방향 방어).
            return Err(AppError::InvalidRemoteData);
        };
        if !seen.insert(remote_id.clone()) {
            continue; // 페이지 내 중복 병합.
        }
        if let Some(&local_id) = by_remote.get(&remote_id) {
            task.id = local_id;
            // 로컬 전용 필드(보드 칸·상위)는 원격에 없다 — 기존 행 값을 보존한다.
            if let Some(prev) = existing.iter().find(|t| t.id == local_id) {
                task.in_progress = prev.in_progress && !task.is_completed();
                task.parent = prev.parent;
            }
            report.merged += 1;
        }
        uc.tasks.upsert(&task)?;
        report.upserted += 1;
    }
    Ok(report)
}
