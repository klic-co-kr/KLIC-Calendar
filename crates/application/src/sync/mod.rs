//! 동기화 엔진 — coordinator(계정별 실행·스레드 스폰), outbox drain,
//! conflict 감지 (PRD §10, §24 sync/).
//!
//! | 모듈 | 내용 |
//! |---|---|
//! | [`coordinator`] | 계정 동기화 본체 + `sync_all` 독립 스레드 스폰 (§10.4) |
//! | [`outbox`] | 오프라인 쓰기 큐 소비 — 재시도 backoff·failed·reset (§10.3) |
//! | [`conflict`] | 원격 변경 vs 로컬 미전송 변경 감지 — v1 감지·표시까지만 (§27) |

pub mod conflict;
pub mod coordinator;
pub mod outbox;

pub use coordinator::{sync_account, sync_all, AccountSyncOutcome, SyncContext, SyncReport};
pub use outbox::{DrainContext, DrainReport, OutboxOp, OutboxQueue, DRAIN_BATCH_LIMIT};
