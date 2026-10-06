//! Sync coordinator — 계정별 동기화 실행과 독립 스레드 스폰 (PRD §10.2,
//! §10.4, §24 sync/coordinator.rs).
//!
//! ## 실행 모델
//!
//! - **계정별 독립**: §10.4 "계정별 sync는 독립 task로 실행" +
//!   "한 Provider 장애가 전체 앱을 blocking하지 않는다". `sync_all`은
//!   계정마다 std::thread를 하나 띄워 동기화하고 결과를 채널로 모은다 —
//!   한 계정 실패는 그 계정의 [`AccountSyncOutcome::result`]에 담길 뿐
//!   다른 계정에 흘러가지 않는다.
//! - **offline-first**: 이 모듈은 네트워크를 기다리지 않는다(§4.6) —
//!   동기화 실패 시 SQLite 스냅샷은 그대로다(읽기 경로와 분리).
//! - **승격 규약**: 전체 조회 실패는 오류로 승격하고 빈 결과를 정상으로
//!   위장하지 않는다(계약 문서 §0.1/§0.2 — provider가 그 규약을 지키는
//!   것을 전제로, application도 오류를 삼키지 않는다).
//! - **tombstone**: 원격 삭제 반영의 부재 기반 추론은 하지 않는다 — port
//!   (`SyncPage`)에 삭제 채널이 없어 "응답에 없음"을 삭제로 해석하면
//!   부분 실패가 대량 삭제로 번질 수 있다(§0.2 계열 사고). 판정 기록:
//!   provider 계층의 삭제 리포트(ICS/MS 선례의 구체 타입 확장)의 port
//!   승격이 선행 과제다. tombstone은 로컬 삭제 표식·부활 방지로만
//!   동작한다(§10.3).
//! - **cursor invalidation**: cursor를 쓴 동기화가
//!   `InvalidRemoteData`(Google 410, MS delta 만료의 정규화형)로
//!   실패하면 cursor를 지우고 창 전체로 1회 재시도한다(§10.4 full resync
//!   fallback). 네트워크 계열 오류는 재시도하지 않는다 — 폴백이 오류를
//!   가릴 뿐이다.

use std::collections::{HashMap, HashSet};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;

use domain::chrono::{DateTime, FixedOffset};
use domain::{AccountId, EventId, ProviderKind, TimeRange, TzName};
use provider_api::{ProviderError, SyncCursor, SyncRequest};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::executor::block_on;
use crate::ports::event_repository::EventRepository;
use crate::ports::notification::{NotificationQueue, NotificationSink};
use crate::ports::provider_registry::ProviderRegistry;
use crate::state::{AccountSyncState, AccountSyncStatus, OpKey, ServiceState};
use crate::sync::conflict::{decide_incoming, IncomingDecision};
use crate::usecases::notifications;

/// sync 유스케이스가 공유하는 port·상태 묶음 — 계정별 스레드로 복제
/// (`Arc` clone)해 이동한다.
#[derive(Clone)]
pub struct SyncContext {
    pub events: Arc<dyn EventRepository>,
    pub providers: Arc<dyn ProviderRegistry>,
    pub queue: Arc<dyn NotificationQueue>,
    pub sink: Arc<dyn NotificationSink>,
    /// service 상태 — 계정 스레드가 갱신한다.
    pub state: Arc<Mutex<ServiceState>>,
    /// 실행 대기 outbox op — 충돌 판정의 "로컬 미전송 변경" 근거.
    pub pending_ops: Arc<Mutex<HashSet<OpKey>>>,
    /// 표시 해석 존 — 종일 회차 절대화·알림 계산에 쓴다(§8.3).
    pub view_tz: TzName,
}

/// 계정 1회 동기화 결과 요약.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SyncReport {
    /// 반영한 캘린더 수.
    pub calendars: usize,
    /// upsert한 이벤트 수(원격 신규·갱신).
    pub upserted: usize,
    /// tombstone으로 부활 방지된 수신(§10.3).
    pub suppressed_tombstones: usize,
    /// 페이지 내 중복으로 병합한 수(§10.4 duplicate suppression).
    pub duplicates_merged: usize,
    /// 감지해 보류한 충돌 수(§27 — 자동해결 없음).
    pub conflicts: usize,
    /// cursor가 갱신됐는지.
    pub cursor_updated: bool,
    /// cursor 만료로 창 전체 재동기화로 폴백했는지(§10.4).
    pub full_resync_fallback: bool,
}

/// 계정별 동기화 결과 — `account_id: None`은 계정 나열 자체의 실패다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountSyncOutcome {
    pub account_id: Option<AccountId>,
    pub provider: ProviderKind,
    pub result: Result<SyncReport, AppError>,
}

/// 계정 1건을 동기화한다 — 상태(Syncing → Synced/Failed)를 갱신하고
/// 결과를 반환한다.
pub fn sync_account(
    ctx: &SyncContext,
    account: AccountId,
    window: TimeRange,
    now: DateTime<FixedOffset>,
) -> AppResult<SyncReport> {
    set_status(ctx, account, AccountSyncStatus::Syncing);
    let result = sync_account_inner(ctx, account, window, now);
    match &result {
        Ok(_) => {
            set_status(ctx, account, AccountSyncStatus::Synced { at: now });
            // 확보 창 갱신 — load_range의 근접창 재요청 억제 근거(§10.4).
            if let Ok(mut state) = ctx.state.lock() {
                state.covered_window = Some(match state.covered_window {
                    Some(covered) => union(&covered, &window),
                    None => window,
                });
            }
        }
        Err(error) => set_status(ctx, account, AccountSyncStatus::Failed { error: error.clone() }),
    }
    result
}

/// 계정 목록 전체를 독립 스레드로 동기화한다 (§10.4). 결과는 account_id
/// 정렬로 돌아온다 — 호출자(테스트 포함)가 결정적으로 검사할 수 있게.
pub fn sync_all(
    ctx: &SyncContext,
    window: TimeRange,
    now: DateTime<FixedOffset>,
) -> Vec<AccountSyncOutcome> {
    let (tx, rx) = mpsc::channel::<AccountSyncOutcome>();
    let mut handles = Vec::new();

    for instance in ctx.providers.instances() {
        let provider = instance.descriptor.provider;
        let accounts = match block_on(instance.reader.accounts()) {
            Ok(accounts) => accounts,
            Err(error) => {
                // 계정 나열 실패 — 이 provider의 실패로 기록하고 다른
                // provider는 계속한다(§10.4 부분 실패 격리).
                let _ = tx.send(AccountSyncOutcome {
                    account_id: None,
                    provider,
                    result: Err(AppError::from(error)),
                });
                continue;
            }
        };
        for account in accounts {
            let ctx_thread = ctx.clone();
            let tx_thread = tx.clone();
            handles.push(thread::spawn(move || {
                let result = sync_account(&ctx_thread, account.account_id, window, now);
                let _ = tx_thread.send(AccountSyncOutcome {
                    account_id: Some(account.account_id),
                    provider: account.provider,
                    result,
                });
            }));
        }
    }
    drop(tx); // 모든 발신자가 닫혀야 recv 루프가 끝난다.
    let mut outcomes: Vec<AccountSyncOutcome> = rx.into_iter().collect();
    for handle in handles {
        let _ = handle.join();
    }
    outcomes.sort_by_key(|o| (o.provider.as_str(), o.account_id.map(|a| a.to_string())));
    outcomes
}

/// 단일 계정 동기화 본체 — 오류 승격·cursor 폴백·tombstone·충돌·중복
/// 억제의 실제 순서다.
fn sync_account_inner(
    ctx: &SyncContext,
    account: AccountId,
    window: TimeRange,
    now: DateTime<FixedOffset>,
) -> AppResult<SyncReport> {
    let instance = ctx
        .providers
        .instance_for_account(account)?
        .ok_or(AppError::ProviderUnavailable)?;
    if !instance.reader.capabilities().read {
        return Err(AppError::UnsupportedOperation);
    }
    let provider = instance.descriptor.provider;

    // 계정 나열 검증 — provider가 모르는 계정 동기화는 미연결 계정을
    // "빈 결과"로 위장하는 길이다(§0.2 규약의 계정 버전).
    let accounts = block_on(instance.reader.accounts())?;
    if !accounts.iter().any(|a| a.account_id == account) {
        return Err(AppError::ProviderUnavailable);
    }
    ctx.events.ensure_account(account, provider, Some(&accounts_title(&accounts, account)))?;

    // 캘린더 먼저 — events.calendar_id FK가 calendars 행을 요구한다(§10.3).
    let calendars = block_on(instance.reader.calendars(account))?;
    ctx.events.upsert_calendars(&calendars)?;

    let mut report = SyncReport { calendars: calendars.len(), ..SyncReport::default() };

    // cursor + 창 → SyncRequest (§9.0.1, §10.4 ±120일 기본 창).
    let cursor = ctx.events.get_cursor(account)?;
    let request = SyncRequest {
        account_id: account,
        time_min: window.start,
        time_max: window.end,
        cursor: cursor.as_deref().and_then(SyncCursor::new),
        // 보존 정책(§10.4): 근접창 동기화는 캐시 확장만 — trim은 사용자의
        // 명시적 범위 정리에서만 의미가 있다. v1 명시 경로 미보유로 상시 false.
        trim_window: false,
    };

    let page = match block_on(instance.reader.sync(request.clone())) {
        Ok(page) => page,
        Err(ProviderError::InvalidRemoteData) if cursor.is_some() => {
            // cursor invalidation → full resync fallback (§10.4).
            ctx.events.clear_cursor(account)?;
            report.full_resync_fallback = true;
            block_on(instance.reader.sync(SyncRequest { cursor: None, ..request }))?
        }
        Err(err) => return Err(AppError::from(err)),
    };

    // 병합 원본 — 중복 억제·충돌 판정의 로컬 쪽(§10.4 duplicate suppression).
    let existing = ctx.events.query_range(&window)?;
    let mut by_remote: HashMap<(ProviderKind, String), EventId> = HashMap::new();
    for event in &existing {
        if let Some(remote_id) = &event.source.remote_id {
            by_remote.insert((event.source.provider, remote_id.clone()), event.id);
        }
    }
    let tombstone_rows = ctx.events.tombstones()?;
    let tombstoned_ids: HashSet<EventId> = tombstone_rows.iter().map(|t| t.event_id).collect();
    let tombstoned_remote: HashSet<(ProviderKind, String)> = tombstone_rows
        .iter()
        .filter_map(|t| t.remote_id.clone().map(|r| (t.provider, r)))
        .collect();
    let pending = ctx.pending_ops.lock().expect("pending 잠금");

    let mut seen_remote: HashSet<(ProviderKind, String)> = HashSet::new();
    for mut incoming in page.events {
        // 페이지 내 중복 — 같은 원격 항목의 두 번째 수신은 첫 수신과 병합.
        if let Some(remote_id) = &incoming.source.remote_id {
            let key = (incoming.source.provider, remote_id.clone());
            if !seen_remote.insert(key.clone()) {
                report.duplicates_merged += 1;
                continue;
            }
        }
        // 부활 방지(§10.3) — 삭제 확정 항목의 재수신은 데이터가 아니다.
        if tombstoned_ids.contains(&incoming.id)
            || incoming
                .source
                .remote_id
                .as_ref()
                .is_some_and(|r| tombstoned_remote.contains(&(incoming.source.provider, r.clone())))
        {
            report.suppressed_tombstones += 1;
            continue;
        }

        // 로컬 매핑 + 충돌 판정(§10.4, §27).
        if let Some(remote_id) = &incoming.source.remote_id {
            if let Some(&local_id) = by_remote.get(&(incoming.source.provider, remote_id.clone()))
            {
                if let Some(local) = existing.iter().find(|e| e.id == local_id) {
                    let has_pending = pending.contains(&("event.update".to_string(), local_id.to_string()))
                        || pending.contains(&("event.create".to_string(), local_id.to_string()));
                    let (decision, record) = decide_incoming(local, &incoming, has_pending, now);
                    match decision {
                        IncomingDecision::HoldAsConflict => {
                            report.conflicts += 1;
                            if let (Ok(mut state), Some(record)) = (ctx.state.lock(), record) {
                                state.conflicts.push(record);
                            }
                            continue;
                        }
                        IncomingDecision::Upsert => {
                            // 로컬 id를 유지해 upsert — 재수신마다 행이
                            // 늘어나는 것을 막는 중복 억제(§10.4).
                            incoming.id = local_id;
                        }
                    }
                }
            }
        }

        ctx.events.upsert(&incoming)?;
        report.upserted += 1;
    }
    drop(pending);

    // cursor 갱신 — None이면 provider 비증분/종료로 다음 동기화는 창 전체.
    if let Some(next) = page.next_cursor {
        ctx.events.set_cursor(account, &next.0)?;
        report.cursor_updated = true;
    }

    // 알림 재계산(§32.1 — 이벤트 저장·변경 시 큐 반영). 실패는 동기화
    // 실패로 승격한다 — 조용히 삼키면 "빈 큐 = 정상" 위장이 된다(§0.2
    // 계열 사고의 알림 버전).
    notifications::schedule_for_window(&*ctx.events, &*ctx.queue, &window, &ctx.view_tz)?;

    Ok(report)
}

fn accounts_title(accounts: &[provider_api::Account], account: AccountId) -> String {
    accounts
        .iter()
        .find(|a| a.account_id == account)
        .map(|a| a.title.clone())
        .unwrap_or_else(|| account.to_string())
}

fn set_status(ctx: &SyncContext, account: AccountId, status: AccountSyncStatus) {
    let provider = ctx
        .providers
        .instance_for_account(account)
        .ok()
        .flatten()
        .map(|i| i.descriptor.provider)
        .unwrap_or(ProviderKind::Local);
    if let Ok(mut state) = ctx.state.lock() {
        state.set_account(AccountSyncState { account_id: account, provider, status });
    }
}

/// 두 창의 합집합(구간 병합) — 확보 창 확장용.
fn union(a: &TimeRange, b: &TimeRange) -> TimeRange {
    TimeRange {
        start: a.start.min(b.start),
        end: a.end.max(b.end),
    }
}
