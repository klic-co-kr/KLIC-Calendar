//! Outbox repository — offline create/update/delete retry queue
//! (PRD §10.3 `outbox`, §10.4 "outbox에는 retry backoff를 적용").
//!
//! backoff 계약: 실패할 때마다 `attempts`가 1 늘고, 다음 시도는
//! `next_attempt_at = now + min(base × 2^attempts, cap)`로 스케줄된다(지수
//! backoff). `attempts >= max_attempts`에 도달하면 상태를 `failed`로 바꿔
//! 무한 재시도를 끊는다 — 재개는 application이 명시적으로 [`reset`]을
//! 호출할 때만이다.
//!
//! 항목 id는 임의 문자열이다 — outbox에는 event뿐 아니라 task·calendar 변경
//! op도 들어가므로 특정 도메인 ID 타입을 강제하지 않는다. ULID 문자열을
//! 권장하며 도메인 ID는 `Display`로 넘기면 된다.

use domain::chrono::{DateTime, Duration, FixedOffset, Utc};
use rusqlite::{params, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};

use crate::calendar_repository::now_iso;
use crate::db::Store;
use crate::encoding::{parse_rfc3339, utc_key};
use crate::error::{StorageError, StorageResult};

/// 지수 backoff 기저(초) — 첫 재시도는 30s 후.
pub const BACKOFF_BASE_SECS: i64 = 30;
/// backoff 상한(초) — 30분. 무한 증가를 끊는다.
pub const BACKOFF_CAP_SECS: i64 = 1800;
/// 신규 항목의 기본 최대 시도 수.
pub const DEFAULT_MAX_ATTEMPTS: i64 = 8;

/// outbox 항목의 관측 표현.
#[derive(Debug, Clone, PartialEq)]
pub struct OutboxEntry<T> {
    pub id: String,
    /// 작업 종류 — "event.create" 등 application 계약 문자열.
    pub op: String,
    pub payload: T,
    pub status: OutboxStatus,
    pub attempts: i64,
    pub max_attempts: i64,
    pub next_attempt_at: DateTime<FixedOffset>,
    pub last_error: Option<String>,
}

/// outbox 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboxStatus {
    Pending,
    Failed,
    Done,
}

impl OutboxStatus {
    fn as_str(self) -> &'static str {
        match self {
            OutboxStatus::Pending => "pending",
            OutboxStatus::Failed => "failed",
            OutboxStatus::Done => "done",
        }
    }

    fn from_str(s: &str) -> StorageResult<Self> {
        match s {
            "pending" => Ok(OutboxStatus::Pending),
            "failed" => Ok(OutboxStatus::Failed),
            "done" => Ok(OutboxStatus::Done),
            other => Err(StorageError::InvalidEnum {
                ty: "outbox-status",
                value: other.to_string(),
            }),
        }
    }
}

/// 작업을 큐에 넣는다(같은 id 재큐는 PK 충돌 — application이 id로 멱등 제어).
pub fn enqueue<T: Serialize>(
    store: &Store,
    id: &str,
    op: &str,
    payload: &T,
) -> StorageResult<()> {
    enqueue_at(store, id, op, payload, Utc::now().fixed_offset())
}

/// 시각 주입 enqueue — 테스트·재현용.
pub fn enqueue_at<T: Serialize>(
    store: &Store,
    id: &str,
    op: &str,
    payload: &T,
    now: DateTime<FixedOffset>,
) -> StorageResult<()> {
    store.write(|conn| {
        conn.execute(
            "INSERT INTO outbox (id, op, payload_json, status, attempts, max_attempts, \
                next_attempt_at, created_at, updated_at) \
             VALUES (?1,?2,?3,'pending',0,?4,?5,?5,?5)",
            params![id, op, serde_json::to_string(payload)?, DEFAULT_MAX_ATTEMPTS, utc_key(&now)],
        )?;
        Ok(())
    })
}

/// 지금 시도 가능한 항목 — `status='pending' AND next_attempt_at <= now`.
pub fn due<T: DeserializeOwned>(
    store: &Store,
    now: DateTime<FixedOffset>,
    limit: i64,
) -> StorageResult<Vec<OutboxEntry<T>>> {
    let conn = store.reader()?;
    let sql = format!(
        "SELECT id, op, payload_json, status, attempts, max_attempts, next_attempt_at, \
         last_error FROM outbox WHERE status = 'pending' AND next_attempt_at <= ?1 \
         ORDER BY next_attempt_at LIMIT {limit}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![utc_key(&now)], |r| {
        Ok(RawEntry {
            id: r.get(0)?,
            op: r.get(1)?,
            payload_json: r.get(2)?,
            status: r.get(3)?,
            attempts: r.get(4)?,
            max_attempts: r.get(5)?,
            next_attempt_at: r.get(6)?,
            last_error: r.get(7)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        // poison 행은 스킵(decode_entry 문서 — 경로 봉쇄 방지).
        if let Some(entry) = decode_entry(row?) {
            out.push(entry);
        }
    }
    Ok(out)
}

/// 한도 도달(`failed`) 항목의 영속 조회 — 최근 갱신순. 재시작 후에도
/// 사용자 노출 상태(§10.4)가 사라지지 않는 정본 경로다(Phase 4까지
/// application 메모리 카운터가 대신했던 갭의 해소).
pub fn list_failed<T: DeserializeOwned>(
    store: &Store,
    limit: usize,
) -> StorageResult<Vec<OutboxEntry<T>>> {
    let conn = store.reader()?;
    let sql = format!(
        "SELECT id, op, payload_json, status, attempts, max_attempts, next_attempt_at, \
         last_error FROM outbox WHERE status = 'failed' \
         ORDER BY updated_at DESC LIMIT ?1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![limit as i64], |r| {
        Ok(RawEntry {
            id: r.get(0)?,
            op: r.get(1)?,
            payload_json: r.get(2)?,
            status: r.get(3)?,
            attempts: r.get(4)?,
            max_attempts: r.get(5)?,
            next_attempt_at: r.get(6)?,
            last_error: r.get(7)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        // poison 행은 스킵(decode_entry 문서 — 경로 봉쇄 방지).
        if let Some(entry) = decode_entry(row?) {
            out.push(entry);
        }
    }
    Ok(out)
}

/// `failed` 항목의 삭제 — status 가드로 pending·done은 절대 지우지 않는다
/// (§10.4 폐기 경로). 실삭제 수를 반환한다. 자리표는 명시 번호(`?1..?N`)만
/// 쓴다 — 익명 `?`와 ?N 혼용은 SQLite 바인드 오류를 낸다
/// (notification_repository cancel_missing 실패 원장).
pub fn discard_failed(store: &Store, ids: &[&str]) -> StorageResult<usize> {
    if ids.is_empty() {
        return Ok(0);
    }
    store.write(|conn| {
        let placeholders: Vec<String> = (1..=ids.len()).map(|i| format!("?{i}")).collect();
        let sql = format!(
            "DELETE FROM outbox WHERE id IN ({}) AND status='failed'",
            placeholders.join(",")
        );
        let n = conn.execute(&sql, rusqlite::params_from_iter(ids.iter().copied()))?;
        Ok(n)
    })
}

/// 성공 — 상태를 `done`으로.
pub fn mark_done(store: &Store, id: &str) -> StorageResult<()> {
    store.write(|conn| {
        conn.execute(
            "UPDATE outbox SET status='done', updated_at=?2 WHERE id=?1",
            params![id, now_iso()],
        )?;
        Ok(())
    })
}

/// 실패 기록 — 지수 backoff로 재스케줄하거나(`Pending`), 한도 도달 시
/// `Failed`로 확정한다.
pub fn record_failure(store: &Store, id: &str, error: &str) -> StorageResult<OutboxStatus> {
    record_failure_at(store, id, error, Utc::now().fixed_offset())
}

/// 시각 주입 실패 기록 — 결정적 테스트용.
pub fn record_failure_at(
    store: &Store,
    id: &str,
    error: &str,
    now: DateTime<FixedOffset>,
) -> StorageResult<OutboxStatus> {
    store.write(|conn| {
        let attempts: Option<i64> = conn
            .query_row(
                "SELECT attempts + 1 FROM outbox WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(attempts) = attempts else {
            return Err(StorageError::NotFound { table: "outbox", id: id.to_string() });
        };
        let max_attempts: i64 = conn.query_row(
            "SELECT max_attempts FROM outbox WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )?;
        if attempts >= max_attempts {
            conn.execute(
                "UPDATE outbox SET status=?2, attempts=?3, last_error=?4, updated_at=?5 \
                 WHERE id=?1",
                params![id, OutboxStatus::Failed.as_str(), attempts, error, now_iso()],
            )?;
            return Ok(OutboxStatus::Failed);
        }
        // N회 실패 후 지연 = base × 2^(N-1) — 첫 재시도(1회 실패)는 30s 후.
        let delay_secs = backoff_delay_secs(attempts - 1);
        conn.execute(
            "UPDATE outbox SET attempts=?2, next_attempt_at=?3, last_error=?4, updated_at=?5 \
             WHERE id=?1",
            params![
                id,
                attempts,
                utc_key(&(now + Duration::seconds(delay_secs))),
                error,
                now_iso()
            ],
        )?;
        Ok(OutboxStatus::Pending)
    })
}

/// 지수 backoff 지연(초) — `min(base × 2^attempts, cap)`.
pub fn backoff_delay_secs(attempts: i64) -> i64 {
    let factor = 1i64.checked_shl(attempts.clamp(0, 62) as u32).unwrap_or(i64::MAX);
    BACKOFF_BASE_SECS.saturating_mul(factor).min(BACKOFF_CAP_SECS)
}

/// 상태별 카운트 — (pending, failed). 스냅샷·사용자 노출 상태(§10.4)의
/// 정본이다. Phase 4까지 application이 프로세스 메모리 카운터로 대신했는데,
/// 재시작 후 failed가 0으로 시작하는 위장이 생겼다(ports/event_repository
/// 판정 기록의 "failed 목록 조회는 storage 확장 과제"). outbox 테이블이
/// 영속 정본이므로 카운트도 여기서 읽는다.
pub fn counts(store: &Store) -> StorageResult<(i64, i64)> {
    let conn = store.reader()?;
    let pending: i64 = conn.query_row(
        "SELECT COUNT(*) FROM outbox WHERE status='pending'",
        [],
        |r| r.get(0),
    )?;
    let failed: i64 = conn.query_row(
        "SELECT COUNT(*) FROM outbox WHERE status='failed'",
        [],
        |r| r.get(0),
    )?;
    Ok((pending, failed))
}

/// 한도 도달 항목 전체를 재개한다 — 사용자의 명시 재시도 경로(§10.4).
/// 재개한 행 수를 반환한다.
pub fn reset_all_failed(store: &Store) -> StorageResult<usize> {
    store.write(|conn| {
        let n = conn.execute(
            "UPDATE outbox SET status='pending', attempts=0, last_error=NULL, \
             next_attempt_at=?1, updated_at=?1 WHERE status='failed'",
            params![now_iso()],
        )?;
        Ok(n)
    })
}

/// 한도 도달 항목의 재개 — application 명시 경로(§10.4 사용자 노출 상태).
pub fn reset(store: &Store, id: &str) -> StorageResult<()> {
    store.write(|conn| {
        conn.execute(
            "UPDATE outbox SET status='pending', attempts=0, last_error=NULL, \
             next_attempt_at=?2, updated_at=?2 WHERE id=?1",
            params![id, now_iso()],
        )?;
        Ok(())
    })
}

/// raw 행 → 엔트리 디코드. 해석 실패(poison — OutboxOp 스키마 진화로
/// 구버전 행을 디코드 못하는 경우 등)는 `None`을 돌려 **스킵**한다:
/// 실패를 전파하던 기존 산출은 한 poison 행이 drain·§10.4 failed 리포트
/// 경로 전체를 영구 봉쇄했다(A-2 후속 — review-pr-high MEDIUM). 스킵된
/// 행은 저장소에 남아 list_failed 노출 대상도 되지 않으므로, raw SQL로
/// 확인·discard하는 정리 경로가 후속 과제다.
fn decode_entry<T: DeserializeOwned>(raw: RawEntry) -> Option<OutboxEntry<T>> {
    Some(OutboxEntry {
        id: raw.id,
        op: raw.op,
        payload: serde_json::from_str(&raw.payload_json).ok()?,
        status: OutboxStatus::from_str(&raw.status).ok()?,
        attempts: raw.attempts,
        max_attempts: raw.max_attempts,
        next_attempt_at: parse_rfc3339(&raw.next_attempt_at).ok()?,
        last_error: raw.last_error,
    })
}

/// query_map 클로저가 StorageResult를 못 반환하는 우회용 raw 행.
struct RawEntry {
    id: String,
    op: String,
    payload_json: String,
    status: String,
    attempts: i64,
    max_attempts: i64,
    next_attempt_at: String,
    last_error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff는_지수로_증가하고_상한이_있다() {
        assert_eq!(backoff_delay_secs(0), 30);
        assert_eq!(backoff_delay_secs(1), 60);
        assert_eq!(backoff_delay_secs(2), 120);
        assert_eq!(backoff_delay_secs(3), 240);
        assert_eq!(backoff_delay_secs(10), 1800, "cap 도달");
        assert_eq!(backoff_delay_secs(100), 1800);
    }
}
