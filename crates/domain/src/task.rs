//! 할 일(Task) canonical 모델 (PRD §9.0.2, §10.3 `tasks`).
//!
//! 할 일 데이터의 정본은 SQLite `tasks` 테이블이고 Google Tasks는 동기화
//! 대상 중 하나다 — provider 연결 없이도 생성·수정·완료가 동작한다
//! (PRD §9.0.2 로컬 할 일 정본).

use crate::id::{AccountId, TaskId};
use crate::revision::Revision;
use crate::source::{ProviderKind, SourceRef};
use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};

/// 할 일 완료 상태. Google Tasks `status` 정규화:
/// `'completed'`만 Completed, 그 외는 NeedsAction (계약 문서 §2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskStatus {
    NeedsAction,
    Completed,
}

/// 할 일의 출처 — 로컬 정본이거나 provider 원격 항목.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskOrigin {
    /// 로컬 계정 소유 (ProviderKind::Local + AccountId, PRD §8.1).
    Local(AccountId),
    /// 원격 provider 항목.
    Remote(SourceRef),
}

impl TaskOrigin {
    /// SourceRef 표현 (Local은 ProviderKind::Local로 승격).
    pub fn as_source_ref(&self) -> SourceRef {
        match self {
            TaskOrigin::Local(account_id) => SourceRef::local(*account_id),
            TaskOrigin::Remote(source) => source.clone(),
        }
    }

    pub fn provider(&self) -> ProviderKind {
        match self {
            TaskOrigin::Local(_) => ProviderKind::Local,
            TaskOrigin::Remote(s) => s.provider,
        }
    }
}

/// canonical 할 일 (PRD §30.2 추가 필드 — status/due 날짜 전용/tasklist
/// 계층/position 정렬, ref/google-tasks.js 정규화 준거).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: TaskId,
    pub title: String,
    pub notes: Option<String>,
    pub status: TaskStatus,
    /// 마감일 — **날짜 전용** (EC-LG-03: Google Tasks due는 시각을 서버가
    /// 버린다. canonical 타입이 애초에 `NaiveDate`만 담아 시각 성분이
    /// 스며들 여지를 원천 차단한다).
    pub due: Option<NaiveDate>,
    /// 완료 시각 (UTC 절대). 완료 해제 시 `None`으로 되돌린다
    /// (레거시 관측: 완료 해제 시 `completed:null` 명시 — 계약 문서 §2.7-5).
    pub completed_at: Option<DateTime<FixedOffset>>,
    pub origin: TaskOrigin,
    /// 원격 tasklist 계층 (Google Tasks 전용, 로컬은 None).
    pub tasklist: Option<String>,
    /// tasklist 내 정렬 키 (Google Tasks `position` — 로컬 정렬은 앱 소유,
    /// 계약 문서 §2.7-3).
    pub position: Option<String>,
    pub revision: Revision,
    /// 보드의 "진행 중" 칸(로컬 전용 — Google Tasks에는 대응 필드가 없어 동기화 시
    /// 로컬 값을 보존한다). 완료 상태에서는 의미가 없고 `complete`가 끈다.
    #[serde(default)]
    pub in_progress: bool,
    /// 상위 할 일(하위 할 일 **한 단계**만 — 상위의 상위는 두지 않는다). 로컬 전용.
    #[serde(default)]
    pub parent: Option<TaskId>,
}

impl Task {
    /// 할 일을 완료 상태로 전환한다. 이전 상태가 이미 Completed면
    /// `completed_at`을 덮어쓰지 않는다(멱등).
    pub fn complete(&mut self, at: DateTime<FixedOffset>) {
        if self.status != TaskStatus::Completed {
            self.status = TaskStatus::Completed;
            self.completed_at = Some(at);
        }
        self.in_progress = false;
    }

    /// 완료를 해제한다 (completed_at까지 명시적으로 청소 — 계약 문서 §2.7-5).
    pub fn reopen(&mut self) {
        self.status = TaskStatus::NeedsAction;
        self.completed_at = None;
    }

    pub fn is_completed(&self) -> bool {
        self.status == TaskStatus::Completed
    }

    /// due가 지났는가 (기준일 포함, 미완료 항목 한정).
    /// due가 없으면 `false`.
    pub fn is_overdue(&self, today: NaiveDate) -> bool {
        match (self.due, self.is_completed()) {
            (Some(due), false) => today > due,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Task {
        Task {
            id: TaskId::generate(),
            title: "회의 자료".to_string(),
            notes: None,
            status: TaskStatus::NeedsAction,
            due: Some(NaiveDate::from_ymd_opt(2026, 10, 15).unwrap()),
            completed_at: None,
            origin: TaskOrigin::Local(AccountId::generate()),
            tasklist: None,
            position: None,
            revision: Revision::Unversioned,
            in_progress: false,
            parent: None,
        }
    }

    fn now_kst() -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339("2026-09-08T12:00:00+09:00").unwrap()
    }

    /// EC-LG-03 — Tasks due는 날짜 전용. canonical 타입 자체가 NaiveDate라
    /// 시각 성분이 존재할 수 없음을 타입 수준에서 보장한다.
    #[test]
    fn ec_lg_03_due_is_date_only() {
        let mut t = sample();
        t.due = Some(NaiveDate::from_ymd_opt(2026, 10, 15).unwrap());
        // due 필드에 시각 개념 부재 — 포맷은 항상 YYYY-MM-DD.
        assert_eq!(t.due.unwrap().to_string(), "2026-10-15");
    }

    /// 완료 상태 전이 — 완료 시 completed_at 기록, 해제 시 명시적 청소.
    #[test]
    fn task_completion_transitions_clear_completed_at() {
        let mut t = sample();
        t.complete(now_kst());
        assert!(t.is_completed());
        assert_eq!(t.completed_at, Some(now_kst()));

        // 멱등: 재완료는 completed_at을 덮어쓰지 않는다.
        let later = now_kst() + chrono::Duration::hours(3);
        t.complete(later);
        assert_eq!(t.completed_at, Some(now_kst()));

        // 진행 중 표식은 완료로 꺼진다.
        t.reopen();
        t.in_progress = true;
        t.complete(later);
        assert!(!t.in_progress);
        t.reopen();
        assert!(!t.is_completed());
        assert_eq!(t.completed_at, None, "완료 해제 시 completed_at 잔류 금지 (§2.7-5)");
    }

    #[test]
    fn overdue_check_uses_date_boundary_inclusive() {
        let mut t = sample();
        t.due = Some(NaiveDate::from_ymd_opt(2026, 10, 15).unwrap());
        assert!(!t.is_overdue(NaiveDate::from_ymd_opt(2026, 10, 15).unwrap()));
        assert!(t.is_overdue(NaiveDate::from_ymd_opt(2026, 10, 16).unwrap()));
        t.complete(now_kst());
        assert!(!t.is_overdue(NaiveDate::from_ymd_opt(2026, 10, 16).unwrap()));
    }

    #[test]
    fn local_origin_maps_to_local_provider_kind() {
        let t = sample();
        assert_eq!(t.origin.provider(), ProviderKind::Local);
        assert!(t.origin.as_source_ref().is_local_only());
    }
}
