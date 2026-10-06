//! Notification repository — 발화 예정 알림 큐 (PRD §10.3 `notifications`,
//! §32.1 schedule → fire, §19.8 재시작 복원).
//!
//! Phase 4까지 큐는 application의 메모리 구현(`InMemoryNotificationQueue`)이
//! 담당했다. §19.8 "재시작 후 복원"과 §10.3 "장치 재부팅·앱 재시작 후 복원
//! 원본" 요구를 충족하려면 큐가 SQLite에 살아야 한다 — Phase 5 확장으로 이
//! repository를 추가하고 application port(`NotificationQueue`)의 기본 구현을
//! 여기에 붙인다(ports/notification.rs 판정 기록의 "storage 확장" 택일).
//!
//! 계약 (application port 문서 준거):
//! - `upsert_many`는 **이미 존재하는 id는 건드리지 않는다**(INSERT OR
//!   IGNORE) — fired/cancelled로 끝난 항목이 재스케줄로 부활하지 않는다.
//!   항목 id는 application이 정한 결정적 규약
//!   `"{event_id}|{original_date}|{kind}|{minutes}"`이므로 같은 회차·같은
//!   reminder의 재계산은 같은 id를 만들고, 여기서 조용히 흡수된다(§19.8
//!   더블 스케줄 방지).
//! - `kind`·`minutes_before` 컬럼은 스키마 CHECK(§10.3)를 만족해야 하므로
//!   위 규약 id에서 파싱해 채운다. id가 규약을 벗어나면 `absolute`로
//!   기록한다 — CHECK 위반으로 쓰기 전체가 깨지는 것보다 열을 관대히
//!   채우는 쪽이 발화 경로( `fire_at_utc`만 근거)를 지킨다(판정 기록).
//! - 시간 컬럼은 outbox와 같은 UTC 고정 포맷 키(`utc_key`)를 쓴다 —
//!   사전식 비교 == 시간 비교로 `due` 조회가 인덱스 스캔이다.

use domain::chrono::{DateTime, FixedOffset, NaiveDate};
use domain::EventId;
use rusqlite::{params, OptionalExtension};

use crate::calendar_repository::now_iso;
use crate::db::Store;
use crate::encoding::{id_from_string, id_to_string, parse_rfc3339, row_err, utc_key};
use crate::error::{StorageError, StorageResult};

/// 큐에 적립할 발화 예정 항목 — application `ScheduledNotification`과 1:1.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledEntry {
    pub id: String,
    pub event_id: EventId,
    /// 반복 회차 식별(RECURRENCE-ID 상당).
    pub original_date: NaiveDate,
    pub fire_at: DateTime<FixedOffset>,
}

/// `due` 조회 결과 — application `QueueEntry` 재료.
#[derive(Debug, Clone, PartialEq)]
pub struct DueEntry {
    pub id: String,
    pub event_id: EventId,
    pub original_date: NaiveDate,
    pub fire_at: DateTime<FixedOffset>,
}

/// 규약 id에서 kind·minutes 컬럼값을 파싱한다(모듈 문서 판정).
fn parse_kind_minutes(id: &str) -> (&'static str, Option<i64>) {
    let mut parts = id.split('|');
    let kind = parts.nth(2).unwrap_or("absolute");
    let minutes = parts.next().and_then(|m| m.parse::<i64>().ok());
    match kind {
        "before-start" => ("before-start", Some(minutes.unwrap_or(0))),
        _ => ("absolute", None),
    }
}

fn date_key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn date_value(s: &str) -> rusqlite::Result<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(row_err)
}

/// 항목을 적립한다. 존재하는 id는 상태와 무관하게 건드리지 않고, 실제로
/// 새로 넣은 수를 반환한다(port 계약 — 중복 스케줄 억제).
pub fn upsert_many(store: &Store, entries: &[ScheduledEntry]) -> StorageResult<usize> {
    let mut added = 0;
    store.write(|conn| {
        for entry in entries {
            let (kind, minutes) = parse_kind_minutes(&entry.id);
            let event_key = id_to_string(&entry.event_id)?;
            let inserted = conn.execute(
                "INSERT OR IGNORE INTO notifications \
                 (id, event_id, original_date, kind, minutes_before, fire_at_utc, status, \
                  created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'scheduled', ?7, ?7)",
                params![
                    entry.id,
                    event_key,
                    date_key(entry.original_date),
                    kind,
                    minutes,
                    utc_key(&entry.fire_at),
                    now_iso(),
                ],
            )?;
            added += inserted;
        }
        Ok(())
    })?;
    Ok(added)
}

/// 이벤트의 scheduled 항목 중 `keep`에 없는 id를 취소한다 — 재계산 경로.
pub fn cancel_missing(
    store: &Store,
    event_id: &EventId,
    keep: &[String],
) -> StorageResult<usize> {
    let event_key = id_to_string(event_id)?;
    store.write(|conn| {
        if keep.is_empty() {
            let n = conn.execute(
                "UPDATE notifications SET status='cancelled', updated_at=?2 \
                 WHERE event_id=?1 AND status='scheduled'",
                params![event_key, now_iso()],
            )?;
            return Ok(n);
        }
        // keep 목록이 짧다(v1 — 이벤트 회차×reminder 수준) so IN 절 인라인이
        // 안전하다. 파라미터 바인딩으로 값 주입을 차단한다. updated_at은 마지막
        // 바인드(?keep+2)다. 자리표는 익명 `?` 없이 전부 명시 번호로 쓴다 —
        // ?N과 `?` 혼용 시 SQLite가 `?`를 최대 번호+1로 배정해 바인드 수가
        // 어긋난다(InvalidParameterCount).
        let placeholders = (2..=keep.len() + 1)
            .map(|i| format!("?{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "UPDATE notifications SET status='cancelled', updated_at=?{ph} \
             WHERE event_id=?1 AND status='scheduled' AND id NOT IN ({placeholders})",
            ph = keep.len() + 2,
        );
        let mut binds: Vec<Box<dyn rusqlite::types::ToSql>> = vec![Box::new(event_key)];
        for k in keep {
            binds.push(Box::new(k.clone()));
        }
        binds.push(Box::new(now_iso()));
        let refs: Vec<&dyn rusqlite::types::ToSql> = binds.iter().map(|b| b.as_ref()).collect();
        let n = conn.execute(&sql, refs.as_slice())?;
        Ok(n)
    })
}

/// 이벤트의 scheduled 항목을 전부 취소한다 — 삭제 경로.
pub fn cancel_for_event(store: &Store, event_id: &EventId) -> StorageResult<usize> {
    cancel_missing(store, event_id, &[])
}

/// 발화 시각이 만료된 scheduled/snoozed 항목 (§32.1 fire_due 입력).
pub fn due(store: &Store, now: DateTime<FixedOffset>) -> StorageResult<Vec<DueEntry>> {
    let conn = store.reader()?;
    let mut stmt = conn.prepare(
        "SELECT id, event_id, original_date, fire_at_utc FROM notifications \
         WHERE status IN ('scheduled', 'snoozed') AND fire_at_utc <= ?1 \
         ORDER BY fire_at_utc",
    )?;
    let now_key = utc_key(&now);
    let rows = stmt.query_map(params![now_key], |r| {
        let id: String = r.get(0)?;
        let event_key: String = r.get(1)?;
        let original_date: String = r.get(2)?;
        let fire_at: String = r.get(3)?;
        Ok((id, event_key, original_date, fire_at))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, event_key, original_date, fire_at) = row?;
        out.push(DueEntry {
            id,
            event_id: id_from_string(&event_key)?,
            original_date: date_value(&original_date)?,
            fire_at: parse_rfc3339(&fire_at)?,
        });
    }
    Ok(out)
}

/// 발화 완료 표시 — scheduled/snoozed → fired(§19.8 더블 발화 방지).
pub fn mark_fired(store: &Store, id: &str, at: DateTime<FixedOffset>) -> StorageResult<()> {
    store.write(|conn| {
        let n = conn.execute(
            "UPDATE notifications SET status='fired', fired_at_utc=?2, updated_at=?3 WHERE id=?1",
            params![id, utc_key(&at), now_iso()],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound { table: "notifications", id: id.to_string() });
        }
        Ok(())
    })
}

/// 대상 소실 항목의 정리 표시.
pub fn mark_cancelled(store: &Store, id: &str) -> StorageResult<()> {
    store.write(|conn| {
        conn.execute(
            "UPDATE notifications SET status='cancelled', updated_at=?2 WHERE id=?1",
            params![id, now_iso()],
        )?;
        Ok(())
    })
}

/// 스누즈 — 상태를 snoozed로 바꾸고 발화 시각을 `until`로 민다(§10.3
/// snoozed_until_utc). due는 snoozed 행을 `fire_at_utc` 기준으로 다시
/// 집어 올린다 — 토스트 스누즈 버튼의 재발화 경로다.
pub fn snooze(
    store: &Store,
    id: &str,
    until: DateTime<FixedOffset>,
) -> StorageResult<()> {
    store.write(|conn| {
        let n = conn.execute(
            "UPDATE notifications SET status='snoozed', snoozed_until_utc=?2, \
             fire_at_utc=?2, updated_at=?3 WHERE id=?1 AND status IN ('scheduled','snoozed')",
            params![id, utc_key(&until), now_iso()],
        )?;
        if n == 0 {
            return Err(StorageError::NotFound { table: "notifications", id: id.to_string() });
        }
        Ok(())
    })
}

/// 단일 항목 조회 — 토스트 스누즈 버튼의 대상 검증용(app이 상태를 확인할
/// 때까지 필요 없으면 미사용이지만 관측 경로로 남긴다).
pub fn get(store: &Store, id: &str) -> StorageResult<Option<DueEntry>> {
    let conn = store.reader()?;
    let row = conn
        .query_row(
            "SELECT id, event_id, original_date, fire_at_utc FROM notifications WHERE id=?1",
            params![id],
            |r| {
                let id: String = r.get(0)?;
                let event_key: String = r.get(1)?;
                let original_date: String = r.get(2)?;
                let fire_at: String = r.get(3)?;
                Ok((id, event_key, original_date, fire_at))
            },
        )
        .optional()?;
    match row {
        None => Ok(None),
        Some((id, event_key, original_date, fire_at)) => Ok(Some(DueEntry {
            id,
            event_id: id_from_string(&event_key)?,
            original_date: date_value(&original_date)?,
            fire_at: parse_rfc3339(&fire_at)?,
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::chrono::Duration;

    fn store() -> Store {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("n.db");
        // TempDir은 테스트 끝까지 살아 있어야 하므로 leak한다(테스트 수명).
        std::mem::forget(dir);
        Store::open(&path).expect("open")
    }

    fn entry(id: &str, fire_at: DateTime<FixedOffset>) -> ScheduledEntry {
        ScheduledEntry {
            id: id.to_string(),
            event_id: EventId::generate(),
            original_date: NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(),
            fire_at,
        }
    }

    #[test]
    fn upsert는_존재하는_id를_건드리지_않는다() {
        let s = store();
        let t = domain::chrono::Utc::now().fixed_offset();
        let e = entry("e1|2026-10-02|before-start|30", t);
        assert_eq!(upsert_many(&s, &[e.clone()]).unwrap(), 1, "첫 적립");
        assert_eq!(upsert_many(&s, &[e.clone()]).unwrap(), 0, "재적립 흡수");
        // fired로 끝난 항목도 재적립으로 부활하지 않는다.
        mark_fired(&s, &e.id, t).unwrap();
        assert_eq!(upsert_many(&s, &[e]).unwrap(), 0);
        assert_eq!(due(&s, t + Duration::hours(1)).unwrap().len(), 0);
    }

    #[test]
    fn due는_scheduled과_snoozed만_만료순으로_돌려준다() {
        let s = store();
        let now = domain::chrono::Utc::now().fixed_offset();
        let early = entry("e1|2026-10-02|before-start|30", now - Duration::minutes(10));
        let late = entry("e2|2026-10-03|absolute", now + Duration::hours(1));
        upsert_many(&s, &[late.clone(), early.clone()]).unwrap();

        let rows = due(&s, now).unwrap();
        assert_eq!(rows.len(), 1, "미래 항목 제외");
        assert_eq!(rows[0].id, early.id);

        // snooze로 late를 early(now-10분)보다 이른 만료로 민다 — 만료순 검증.
        snooze(&s, &late.id, now - Duration::minutes(20)).unwrap();
        let rows = due(&s, now).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, late.id, "더 이른 만료가 먼저");
    }

    #[test]
    fn cancel_missing은_keep을_남긴다() {
        let s = store();
        let now = domain::chrono::Utc::now().fixed_offset();
        let a = entry("e1|2026-10-02|before-start|10", now);
        // 같은 이벤트 회차 2건 — keep(b)가 NOT IN 필터로 살아남는지 검증한다.
        let mut b = entry("e1|2026-10-02|before-start|30", now);
        b.event_id = a.event_id;
        upsert_many(&s, &[a.clone(), b.clone()]).unwrap();
        let cancelled = cancel_missing(&s, &a.event_id, &[b.id.clone()]).unwrap();
        assert_eq!(cancelled, 1);
        assert!(get(&s, &a.id).unwrap().is_some(), "행은 이력으로 남는다");
        let rows = due(&s, now).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, b.id);
    }

    #[test]
    fn snooze는_없는_id에_notfound다() {
        let s = store();
        let now = domain::chrono::Utc::now().fixed_offset();
        assert!(snooze(&s, "없음", now).is_err());
        assert!(mark_fired(&s, "없음", now).is_err());
    }
}
