//! SyncAccount·SyncAll 유스케이스 — coordinator의 얇은 진입점 (PRD §10.2,
//! §10.4, §24 usecases/sync_account.rs).
//!
//! 기본 동기화 창은 표시 창 `[now − 120일, now + 120일]`이다(§10.4
//! 기본 표시 창). 네비게이션 트리거의 근접창 창은 load_range 제안
//! (`LoadRangeResult::sync_required`)을 받은 app이 command로 넣어준다.

use domain::chrono::{DateTime, FixedOffset};
use domain::{AccountId, TimeRange};

use crate::error::AppResult;
use crate::sync::coordinator::{self, AccountSyncOutcome, SyncContext, SyncReport};

/// 기본 동기화 창 — 표시 창(±120일, §10.4).
#[must_use]
pub fn default_sync_window(now: DateTime<FixedOffset>) -> TimeRange {
    TimeRange::default_display_window(now)
}

/// 계정 1건 동기화.
pub fn sync_account(
    ctx: &SyncContext,
    account: AccountId,
    window: TimeRange,
    now: DateTime<FixedOffset>,
) -> AppResult<SyncReport> {
    coordinator::sync_account(ctx, account, window, now)
}

/// 전체 동기화 — 계정별 독립 스레드, 부분 실패 격리 (§10.4).
pub fn sync_all(
    ctx: &SyncContext,
    window: TimeRange,
    now: DateTime<FixedOffset>,
) -> Vec<AccountSyncOutcome> {
    coordinator::sync_all(ctx, window, now)
}
