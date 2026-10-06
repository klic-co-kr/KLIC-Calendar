//! 애플리케이션 상태 — UI가 구독하는 스냅샷([`AppState`])과 service 내부
//! 상태([`ServiceState`])의 경계 (PRD §11.1 "Sync state — Application
//! Service", §25 "결과 state를 구독").
//!
//! 소유 규칙 (§3 P0 State Ownership): 동기화 상태·충돌·overlay 모드의
//! 정본은 application service다. SQLite는 영속 도메인 데이터, settings는
//! 영속 preferences — 이 스냅샷은 **일시 상태**다. 단 overlay 모드·배치는
//! 재부팅 복원(§15) 대상이라 settings에도 기록한다(정본은 여전히
//! service 전이 검증을 통과한 값).

use std::collections::HashMap;

use domain::chrono::{DateTime, FixedOffset};
use domain::{AccountId, EventId, ProviderKind, Revision, SourceRef, TimeRange};
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::overlay::OverlayMode;

/// 계정 동기화 상태.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSyncState {
    pub account_id: AccountId,
    pub provider: ProviderKind,
    pub status: AccountSyncStatus,
}

/// 계정별 동기화 진행 상태 (§11.1 — syncing, error, last success).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccountSyncStatus {
    /// 아직 동기화가 없다.
    Idle,
    /// 실행 중.
    Syncing,
    /// 마지막 동기화 성공 시각.
    Synced {
        /// 완료 시각.
        at: DateTime<FixedOffset>,
    },
    /// 마지막 동기화 실패 — `ReconsentRequired`는 배너로 안내한다(§9.0.2).
    Failed {
        /// 실패 오류.
        error: AppError,
    },
}

/// outbox 대략 상태 — 스냅샷용 카운트.
///
/// 판정 기록: 정밀 조회는 outbox 테이블 질의 몫이지만 스냅샷은 service가
/// enqueue·drain에서 관측한 카운트로 충분하다(v1). 프로세스 재시작 후
/// `failed` 카운트는 0으로 시작한다 — failed 목록 조회는 storage 확장
/// 과제로 기록해 둔다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct OutboxState {
    /// 실행 대기(백오프 포함) op 수.
    pub pending: usize,
    /// 최대 시도 초과로 확정된 op 수(사용자 노출 상태, §10.4).
    pub failed: usize,
}

/// 충돌 기록 — v1은 감지·표시까지만이며 자동해결이 없다(PRD §27, §10.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConflictRecord {
    /// 로컬 변경이 진행 중인 이벤트.
    pub event_id: EventId,
    /// 이벤트의 원격 출처.
    pub source: SourceRef,
    /// 로컬에서 진행 중인 변경 내용 요약(예: "event.update").
    pub local_change: String,
    /// 원격이 보고한 개정 — 로컬 개정과 다름이 감지 근거다(§8.2).
    pub remote_revision: Option<Revision>,
    pub detected_at: DateTime<FixedOffset>,
}

/// UI가 구독하는 상태 스냅샷(읽기 전용 뷰).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AppState {
    /// overlay 현재 모드 (§26).
    pub overlay: OverlayMode,
    /// 계정별 동기화 상태.
    pub accounts: Vec<AccountSyncState>,
    /// 감지된 충돌 (§27 Conflict — 사용자 노출 상태).
    pub conflicts: Vec<ConflictRecord>,
    /// outbox 대략 상태.
    pub outbox: OutboxState,
}

/// outbox op의 중복 억제 키 — `(op 종류, 대상 식별자)`.
pub type OpKey = (String, String);

/// service 내부 상태 — [`AppState`] 스냅샷의 원본. 스레드 간 공유는
/// `Arc<Mutex<ServiceState>>`로 한다(sync coordinator가 계정별 스레드에서
/// 갱신).
///
/// outbox 카운터는 이 안에 두지 않는다 — drain이 상태 잠금과 무관하게
/// 갱신할 수 있게 service가 별도 공유 핸들로 들고 있다(판정: drain이
/// sync 스레드·디스패치 양쪽에서 일어나므로 잠금 범위를 분리한다).
#[derive(Debug, Default)]
pub struct ServiceState {
    /// 현재 overlay 모드 (§26 전이 검증의 대상).
    pub overlay: OverlayMode,
    /// 계정별 동기화 상태.
    pub accounts: HashMap<AccountId, AccountSyncState>,
    /// 감지된 충돌 목록.
    pub conflicts: Vec<ConflictRecord>,
    /// 이미 동기화를 확보한(또는 확보 요청 중인) 창 — `load_range`의
    /// 근접창 재요청 억제(§10.4 디바운스의 application 쪽 절반).
    pub covered_window: Option<TimeRange>,
}

impl ServiceState {
    /// 계정 상태를 갱신한다.
    pub fn set_account(&mut self, state: AccountSyncState) {
        self.accounts.insert(state.account_id, state);
    }

    /// [`AppState`] 스냅샷을 만든다(읽기 전용 뷰). outbox 카운터는
    /// 공유 핸들에서 읽어 붙인다.
    pub fn snapshot(&self, outbox: OutboxState) -> AppState {
        AppState {
            overlay: self.overlay,
            accounts: {
                let mut v: Vec<AccountSyncState> = self.accounts.values().cloned().collect();
                v.sort_by_key(|a| a.account_id);
                v
            },
            conflicts: self.conflicts.clone(),
            outbox,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 스냅샷은_계정_id로_정렬된다() {
        let mut state = ServiceState::default();
        let a = AccountId::generate();
        let b = AccountId::generate();
        state.set_account(AccountSyncState {
            account_id: b,
            provider: ProviderKind::Local,
            status: AccountSyncStatus::Idle,
        });
        state.set_account(AccountSyncState {
            account_id: a,
            provider: ProviderKind::GoogleCalendar,
            status: AccountSyncStatus::Syncing,
        });
        let snap = state.snapshot(OutboxState::default());
        let ids: Vec<_> = snap.accounts.iter().map(|s| s.account_id).collect();
        let mut sorted = ids.clone();
        sorted.sort();
        assert_eq!(ids, sorted);
        // AppError도 상태에 직렬화 가능해야 한다(§11.1 error 노출).
        state.set_account(AccountSyncState {
            account_id: a,
            provider: ProviderKind::GoogleCalendar,
            status: AccountSyncStatus::Failed { error: AppError::NetworkUnavailable },
        });
        let json = serde_json::to_string(&state.snapshot(OutboxState::default())).expect("serialize");
        assert!(json.contains("NetworkUnavailable"));
    }
}
