//! Event repository — canonical event의 영속화 (PRD §10.3 `events`,
//! `event_exceptions`, `event_remote_refs`, `event_tombstones`).
//!
//! 계약:
//! - upsert는 **행 전체 스냅샷 교체**다. events 1행 + event_remote_refs +
//!   event_exceptions를 하나의 트랜잭션으로 덮어쓴다(§10.2 Transactional
//!   Upsert). 멱등 — 같은 이벤트를 여러 번 upsert해도 상태가 같다.
//! - RECURRENCE-ID 회차(`Recurrence::overrides`)는 **event_exceptions 행이
//!   정본**이다. events.recurrence_json에는 overrides를 넣지 않는다(§29
//!   "JSON blob 정본 금지" — 회차 매핑은 행으로 조회 가능해야 한다).
//! - 삭제는 tombstone 표식과 동시에 일어난다(§10.3 — 재동기화 시 삭제
//!   이벤트 부활 방지). 부활은 [`restore`] 명시 경로뿐이다.
//!
//! 실행 컨텍스트: `_in(conn)` 변형은 호출자 트랜잭션 안에서 동작하고
//! (`Transaction`은 `Connection`으로 deref), `(&Store)` 변형은 자체
//! 트랜잭션·연결을 연다. application이 여러 repository 호출을 한
//! 트랜잭션으로 묶을 수 있게 하는 경로다.

use domain::chrono::{DateTime, Duration, FixedOffset, Utc};
use domain::{
    Attendee, Event, EventColor, EventId, EventTime, Location, ProviderKind, Recurrence,
    RecurrenceOverride, Reminder, Revision, SourceRef, TimeRange, TzName,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::db::Store;
use crate::encoding::{
    date_key, id_from_string, id_to_string, parse_date, parse_rfc3339, provider_from_str,
    rfc3339, revision_from_columns, revision_to_columns, utc_key,
};
use crate::error::{StorageError, StorageResult};

// ---------------------------------------------------------------------------
// 반복 규칙 저장 표현 — overrides 제외 (event_exceptions가 정본)
// ---------------------------------------------------------------------------

/// `Recurrence`의 저장 표현. `overrides`만 빠진다 — 행 테이블로 간다.
#[derive(Serialize, Deserialize)]
struct StoredRecurrence {
    freq: domain::Frequency,
    interval: u32,
    #[serde(default)]
    by_day: Vec<domain::chrono::Weekday>,
    #[serde(default)]
    by_month_day: Vec<u32>,
    count: Option<u32>,
    until: Option<domain::Until>,
    #[serde(default)]
    exdates: Vec<domain::chrono::NaiveDate>,
    #[serde(default)]
    lunar: bool,
}

impl StoredRecurrence {
    fn from_rule(rule: &Recurrence) -> Self {
        Self {
            freq: rule.freq,
            interval: rule.interval,
            by_day: rule.by_day.clone(),
            by_month_day: rule.by_month_day.clone(),
            count: rule.count,
            until: rule.until,
            exdates: rule.exdates.clone(),
            lunar: rule.lunar,
        }
    }

    fn into_rule(self, overrides: Vec<RecurrenceOverride>) -> Recurrence {
        Recurrence {
            freq: self.freq,
            interval: self.interval,
            by_day: self.by_day,
            by_month_day: self.by_month_day,
            count: self.count,
            until: self.until,
            exdates: self.exdates,
            overrides,
            lunar: self.lunar,
        }
    }
}

/// UNTIL 종료 날짜 키(조회창 필터 분해 컬럼). `Until::DateTime`은 UTC 날짜로
/// 내린다 — "규칙이 창 시작 전에 끝났는가"의 상한 판정이면 충분하다(회차별
/// 정밀 판정은 도메인 전개 몫).
fn until_key(rule: &Recurrence) -> Option<String> {
    rule.until.map(|u| match u {
        domain::Until::Date(d) => date_key(d),
        domain::Until::DateTime(dt) => date_key(dt.with_timezone(&Utc).date_naive()),
    })
}

// ---------------------------------------------------------------------------
// 행 ↔ Event 매핑
// ---------------------------------------------------------------------------

const EVENT_COLUMNS: &str = "id, calendar_id, account_id, provider, remote_id, title, \
    is_all_day, start_rfc3339, end_rfc3339, start_utc, end_utc, start_date, \
    end_date_exclusive, tz, is_recurring, recurrence_json, recurrence_until_key, \
    location, attendees_json, reminders_json, color_json, revision_kind, revision_value, \
    description, category_id";

/// 매핑 오류의 rusqlite 변환 — row mapper 시그니처가 rusqlite::Error를
/// 요구하므로 도메인 해석 실패를 여기로 감싼다.
fn map_err_row(e: impl std::fmt::Display) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::other(e.to_string())),
    )
}

/// SELECT 열 순서에 따라 행을 Event로 매핑한다.
///
/// overrides는 여기서 채우지 않는다(빈 Vec) — 행 테이블(event_exceptions)에서
/// 오는 값이라 로더가 [`load_exceptions`]로 재조립한 뒤 함께 검증한다.
fn row_to_event(row: &rusqlite::Row<'_>) -> rusqlite::Result<Event> {
    let id: EventId = id_from_string(&row.get::<_, String>(0)?).map_err(map_err_row)?;
    let calendar_id: domain::CalendarId =
        id_from_string(&row.get::<_, String>(1)?).map_err(map_err_row)?;
    let source = SourceRef {
        provider: provider_from_str(&row.get::<_, String>(3)?).map_err(map_err_row)?,
        account_id: id_from_string(&row.get::<_, String>(2)?).map_err(map_err_row)?,
        remote_id: row.get(4)?,
    };
    let title: String = row.get(5)?;
    let is_all_day: bool = row.get::<_, i64>(6)? != 0;

    let when = if is_all_day {
        let start = parse_date(&row.get::<_, String>(11)?).map_err(map_err_row)?;
        let end = parse_date(&row.get::<_, String>(12)?).map_err(map_err_row)?;
        EventTime::all_day(start, end).map_err(map_err_row)?
    } else {
        let start = parse_rfc3339(&row.get::<_, String>(7)?).map_err(map_err_row)?;
        let end = parse_rfc3339(&row.get::<_, String>(8)?).map_err(map_err_row)?;
        let tz = TzName::new(&row.get::<_, String>(13)?).map_err(map_err_row)?;
        EventTime::timed(start, end, tz).map_err(map_err_row)?
    };

    let is_recurring: bool = row.get::<_, i64>(14)? != 0;
    let recurrence = if is_recurring {
        let stored: String = row.get(15)?;
        let stored: StoredRecurrence = serde_json::from_str(&stored).map_err(map_err_row)?;
        Some(stored.into_rule(Vec::new()))
    } else {
        None
    };

    let location: Option<String> = row.get(17)?;
    let attendees: Vec<Attendee> =
        serde_json::from_str(&row.get::<_, String>(18)?).map_err(map_err_row)?;
    let reminders: Vec<Reminder> =
        serde_json::from_str(&row.get::<_, String>(19)?).map_err(map_err_row)?;
    let color: Option<EventColor> = match row.get::<_, Option<String>>(20)? {
        None => None,
        Some(json) => Some(serde_json::from_str(&json).map_err(map_err_row)?),
    };
    let revision_kind: String = row.get(21)?;
    let revision_value: Option<String> = row.get(22)?;
    let revision = revision_from_columns(&revision_kind, revision_value).map_err(map_err_row)?;
    let description: Option<String> = row.get(23)?;
    // v9 마지막 컬럼 — 컬럼 추가는 반드시 EVENT_COLUMNS 끝에(마이그레이션 v9 주석).
    let category_id: Option<domain::CategoryId> = match row.get::<_, Option<String>>(24)? {
        None => None,
        Some(s) => Some(id_from_string(&s).map_err(map_err_row)?),
    };

    Ok(Event {
        id,
        source,
        calendar_id,
        title,
        when,
        recurrence,
        location: location.map(Location::new),
        description,
        attendees,
        reminders,
        color,
        category_id,
        revision,
    })
}

/// 예외 회차 로드 — event_exceptions 행이 정본이다.
fn load_exceptions(
    conn: &Connection,
    event_id: &str,
) -> StorageResult<Vec<RecurrenceOverride>> {
    let mut stmt = conn.prepare(
        "SELECT original_date, cancelled, when_json FROM event_exceptions WHERE event_id = ?1",
    )?;
    let rows = stmt.query_map(params![event_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (date_s, cancelled, when_json) = row?;
        out.push(RecurrenceOverride {
            original_date: parse_date(&date_s)?,
            cancelled: cancelled != 0,
            when: match when_json {
                None => None,
                Some(json) => Some(serde_json::from_str::<EventTime>(&json)?),
            },
        });
    }
    Ok(out)
}

/// 이벤트 1건의 완전한 재조립(overrides 포함 + 규칙 검증).
fn load_event(conn: &Connection, id_s: &str) -> StorageResult<Option<Event>> {
    let sql = format!("SELECT {EVENT_COLUMNS} FROM events WHERE id = ?1");
    let mut stmt = conn.prepare(&sql)?;
    let Some(mut event) = stmt
        .query_row(params![id_s], row_to_event)
        .optional()
        .map_err(StorageError::from)?
    else {
        return Ok(None);
    };
    if let Some(rule) = &mut event.recurrence {
        rule.overrides = load_exceptions(conn, id_s)?;
        rule.validate().map_err(|e| StorageError::Domain(e.to_string()))?;
    }
    Ok(Some(event))
}

// ---------------------------------------------------------------------------
// 쓰기
// ---------------------------------------------------------------------------

/// 단일 이벤트 스냅샷 upsert(자체 트랜잭션).
pub fn upsert(store: &Store, event: &Event) -> StorageResult<()> {
    store.write_tx(|tx| upsert_in(tx, event))
}

/// 호출자 트랜잭션 안의 upsert. 원본 규칙을 검증한 뒤 events 1행 + refs +
/// exceptions를 교체한다.
pub fn upsert_in(conn: &Connection, event: &Event) -> StorageResult<()> {
    if let Some(rule) = &event.recurrence {
        rule.validate().map_err(|e| StorageError::Domain(e.to_string()))?;
    }

    // 부활 방지(§10.3): 삭제 확정 이벤트는 같은 로컬 ID와, 같은 원격 항목의
    // 다른 로컬 ID(재매핑 시도) 양쪽 모두 거부한다. 원격 항목이 살아있는
    // 데이터로 돌아오려면 application이 tombstone GC 또는 명시 복원을 먼저
    // 해야 한다.
    let id_s = id_to_string(&event.id)?;
    let tombstoned: i64 = conn.query_row(
        "SELECT (EXISTS(SELECT 1 FROM event_tombstones WHERE event_id = ?1)) \
         + (EXISTS(SELECT 1 FROM event_tombstones WHERE \
             remote_id IS NOT NULL AND account_id = ?2 AND provider = ?3 AND remote_id = ?4))",
        params![
            id_s,
            id_to_string(&event.source.account_id)?,
            event.source.provider.as_str(),
            event.source.remote_id
        ],
        |r| r.get(0),
    )?;
    if tombstoned > 0 {
        return Err(StorageError::Tombstoned { event_id: event.id.to_string() });
    }

    let (is_all_day, start_rfc, end_rfc, start_utc, end_utc, start_date, end_date_excl, tz) =
        match &event.when {
            EventTime::AllDay { start, end_exclusive } => (
                1,
                None,
                None,
                None,
                None,
                Some(date_key(*start)),
                Some(date_key(*end_exclusive)),
                None,
            ),
            EventTime::Timed { start, end, tz } => (
                0,
                Some(rfc3339(start)),
                Some(rfc3339(end)),
                Some(utc_key(start)),
                Some(utc_key(end)),
                None,
                None,
                Some(tz.as_str().to_string()),
            ),
        };

    let (rev_kind, rev_value) = revision_to_columns(&event.revision);
    let (is_recurring, recurrence_json, until) = match &event.recurrence {
        None => (0, None, None),
        Some(rule) => {
            let stored = StoredRecurrence::from_rule(rule);
            let json = serde_json::to_string(&stored)?;
            (1, Some(json), until_key(rule))
        }
    };

    let now = now_iso();

    conn.execute(
        "INSERT INTO events (id, calendar_id, account_id, provider, remote_id, title, \
            is_all_day, start_rfc3339, end_rfc3339, start_utc, end_utc, start_date, \
            end_date_exclusive, tz, is_recurring, recurrence_json, recurrence_until_key, \
            location, attendees_json, reminders_json, color_json, revision_kind, \
            revision_value, created_at, updated_at, description, category_id) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27) \
         ON CONFLICT(id) DO UPDATE SET \
            calendar_id=excluded.calendar_id, account_id=excluded.account_id, \
            provider=excluded.provider, remote_id=excluded.remote_id, title=excluded.title, \
            is_all_day=excluded.is_all_day, start_rfc3339=excluded.start_rfc3339, \
            end_rfc3339=excluded.end_rfc3339, start_utc=excluded.start_utc, \
            end_utc=excluded.end_utc, start_date=excluded.start_date, \
            end_date_exclusive=excluded.end_date_exclusive, tz=excluded.tz, \
            is_recurring=excluded.is_recurring, recurrence_json=excluded.recurrence_json, \
            recurrence_until_key=excluded.recurrence_until_key, location=excluded.location, \
            attendees_json=excluded.attendees_json, reminders_json=excluded.reminders_json, \
            color_json=excluded.color_json, revision_kind=excluded.revision_kind, \
            revision_value=excluded.revision_value, updated_at=excluded.updated_at, \
            description=excluded.description",
        params![
            id_s,
            id_to_string(&event.calendar_id)?,
            id_to_string(&event.source.account_id)?,
            event.source.provider.as_str(),
            event.source.remote_id,
            event.title,
            is_all_day,
            start_rfc,
            end_rfc,
            start_utc,
            end_utc,
            start_date,
            end_date_excl,
            tz,
            is_recurring,
            recurrence_json,
            until,
            event.location.as_ref().map(|l| l.display_name.clone()),
            serde_json::to_string(&event.attendees)?,
            serde_json::to_string(&event.reminders)?,
            event.color.as_ref().map(serde_json::to_string).transpose()?,
            rev_kind,
            rev_value,
            now,
            now,
            event.description,
            // category_id: INSERT만 — DO UPDATE SET에 없다(동기화 보존 계약,
            // 계획 2026-10-04). 배정 변경은 category_repository::assign 전용.
            event.category_id.map(|c| id_to_string(&c)).transpose()?,
        ],
    )?;

    // 원격 참조 — 로컬 전용(원격 없음)이면 기존 매핑을 건드리지 않는다.
    if let Some(remote_id) = &event.source.remote_id {
        conn.execute(
            "INSERT INTO event_remote_refs (event_id, account_id, provider, remote_id, \
                revision_kind, revision_value, synced_at) VALUES (?1,?2,?3,?4,?5,?6,?7) \
             ON CONFLICT(provider, account_id, remote_id) DO UPDATE SET \
                event_id=excluded.event_id, revision_kind=excluded.revision_kind, \
                revision_value=excluded.revision_value, synced_at=excluded.synced_at",
            params![
                id_s,
                id_to_string(&event.source.account_id)?,
                event.source.provider.as_str(),
                remote_id,
                rev_kind,
                rev_value,
                now
            ],
        )?;
    }

    // 예외 회차 — 스냅샷 교체(전체 삭제 후 삽입. 멱등).
    conn.execute("DELETE FROM event_exceptions WHERE event_id = ?1", params![id_s])?;
    if let Some(rule) = &event.recurrence {
        for o in &rule.overrides {
            conn.execute(
                "INSERT INTO event_exceptions (event_id, original_date, cancelled, when_json, \
                    created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?5) \
                 ON CONFLICT(event_id, original_date) DO UPDATE SET \
                    cancelled=excluded.cancelled, when_json=excluded.when_json, \
                    updated_at=excluded.updated_at",
                params![
                    id_s,
                    date_key(o.original_date),
                    o.cancelled as i64,
                    o.when.as_ref().map(serde_json::to_string).transpose()?,
                    now
                ],
            )?;
        }
    }

    Ok(())
}

fn now_iso() -> String {
    utc_key(&Utc::now().fixed_offset())
}

// ---------------------------------------------------------------------------
// 읽기
// ---------------------------------------------------------------------------

/// 단일 이벤트 조회.
pub fn get(store: &Store, id: EventId) -> StorageResult<Option<Event>> {
    let conn = store.reader()?;
    get_in(&conn, id)
}

pub fn get_in(conn: &Connection, id: EventId) -> StorageResult<Option<Event>> {
    let id_s = id_to_string(&id)?;
    load_event(conn, &id_s)
}

/// 조회창 후보 질의 (§10.4 범위 동기화).
///
/// SQL 필터는 **후보 스크리닝**이고 정밀 판정은 도메인 전개(`Event::occurrences`)
/// 가 한다 — §10.4가 "시간 창 필터링은 원본 규칙의 expansion 결과에 적용"이라고
/// 규정하기 때문이다. 스크리닝의 정밀도 계약:
/// - timed 비반복: 정확한 overlap(경계 접촉 제외, EC-LG-06). 절대 UTC 키 비교.
/// - 비반복 종일: 날짜 컬럼 비교에 존 해석 여백 ±1일을 둔다 — 종일은
///   floating(EC-AD-05)이라 해석 존에 따라 절대 위치가 ±1일 이동 가능하므로
///   과잉 제외가 없어야 한다. (과잉 포함은 application이 전개 판정으로 걸러낸다.)
/// - 반복(종일·timed): UNTIL이 창 시작 이전이면 제외, 그 외 전부 후보.
///   (COUNT 종료·회차별 판정은 전개 몫.)
pub fn query_range(store: &Store, window: &TimeRange) -> StorageResult<Vec<Event>> {
    let conn = store.reader()?;
    query_range_in(&conn, window)
}

pub fn query_range_in(conn: &Connection, window: &TimeRange) -> StorageResult<Vec<Event>> {
    // 종일 스크리닝용 날짜 키 — UTC 기준 ±1일 여백(위 doc).
    let start_day = (window.start.with_timezone(&Utc) - Duration::days(1)).date_naive();
    let end_day = (window.end.with_timezone(&Utc) + Duration::days(1)).date_naive();

    let sql = format!(
        "SELECT {EVENT_COLUMNS} FROM events WHERE (\
            (is_all_day = 0 AND (\
                (is_recurring = 0 AND start_utc < ?1 AND end_utc > ?2)\
             OR (is_recurring = 1 AND start_utc < ?1 AND \
                 (recurrence_until_key IS NULL OR recurrence_until_key >= ?3))\
            ))\
         OR (is_all_day = 1 AND (\
                (is_recurring = 0 AND start_date < ?4 AND end_date_exclusive > ?5)\
             OR (is_recurring = 1 AND start_date < ?4 AND \
                 (recurrence_until_key IS NULL OR recurrence_until_key >= ?5))\
            ))\
         ) ORDER BY COALESCE(start_utc, start_date || 'T00:00:00.000000Z'), id"
    );

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        params![
            utc_key(&window.end),
            utc_key(&window.start),
            date_key(start_day),
            date_key(end_day),
            date_key(start_day)
        ],
        row_to_event,
    )?;

    let mut out = Vec::new();
    for row in rows {
        let mut event = row.map_err(StorageError::from)?;
        if let Some(rule) = &mut event.recurrence {
            let id_s = id_to_string(&event.id)?;
            rule.overrides = load_exceptions(conn, &id_s)?;
            rule.validate().map_err(|e| StorageError::Domain(e.to_string()))?;
        }
        out.push(event);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 삭제 → tombstone, 복원, GC
// ---------------------------------------------------------------------------

/// 로컬 삭제 — 행 제거 + tombstone 표식을 하나의 트랜잭션으로(§10.3).
/// 행이 없으면 `Ok(false)`.
pub fn delete(store: &Store, id: EventId) -> StorageResult<bool> {
    store.write_tx(|tx| {
        let id_s = id_to_string(&id)?;
        let Some(src) = tx
            .query_row(
                "SELECT calendar_id, account_id, provider, remote_id FROM events WHERE id = ?1",
                params![id_s],
                |r| {
                    Ok(SourceRow {
                        calendar_id: r.get(0)?,
                        account_id: r.get(1)?,
                        provider: r.get(2)?,
                        remote_id: r.get(3)?,
                    })
                },
            )
            .optional()?
        else {
            return Ok(false);
        };
        tx.execute("DELETE FROM events WHERE id = ?1", params![id_s])?;
        tx.execute(
            "INSERT INTO event_tombstones (event_id, calendar_id, account_id, provider, \
                remote_id, deleted_at) VALUES (?1,?2,?3,?4,?5,?6) \
             ON CONFLICT(event_id) DO UPDATE SET deleted_at=excluded.deleted_at",
            params![id_s, src.calendar_id, src.account_id, src.provider, src.remote_id, now_iso()],
        )?;
        Ok(true)
    })
}

/// delete가 tombstone을 채울 때 쓰는 행 표현.
struct SourceRow {
    calendar_id: Option<String>,
    account_id: String,
    provider: String,
    remote_id: Option<String>,
}

/// 명시적 부활 경로 — tombstone을 제거하고 이벤트를 쓴다(§10.3 부활 방지의
/// 예외 통로). application 사용자 액션만 이 함수를 호출해야 한다.
pub fn restore(store: &Store, event: &Event) -> StorageResult<()> {
    store.write_tx(|tx| {
        tx.execute(
            "DELETE FROM event_tombstones WHERE event_id = ?1",
            params![id_to_string(&event.id)?],
        )?;
        // 원격 스코프의 tombstone도 함께 제거한다 — 원격 식별이 같으면 같은
        // 항목이므로, 로컬 ID가 바뀌었어도 방지 규칙이 남으면 안 된다.
        if let Some(remote_id) = &event.source.remote_id {
            tx.execute(
                "DELETE FROM event_tombstones WHERE account_id = ?1 AND provider = ?2 \
                 AND remote_id = ?3",
                params![
                    id_to_string(&event.source.account_id)?,
                    event.source.provider.as_str(),
                    remote_id
                ],
            )?;
        }
        upsert_in(tx, event)
    })
}

/// 삭제 표식 원격 키 — GC 대상 식별 (provider 영구삭제 확인은 application 몫).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TombstoneKey {
    pub account_id: domain::AccountId,
    pub provider: ProviderKind,
    pub remote_id: String,
}

/// GC — provider가 영구 삭제를 확인한 tombstone만 제거한다(§10.3).
/// 제거된 행 수를 반환한다.
pub fn purge_tombstones_confirmed(store: &Store, keys: &[TombstoneKey]) -> StorageResult<usize> {
    store.write_tx(|tx| {
        let mut n = 0;
        for k in keys {
            n += tx.execute(
                "DELETE FROM event_tombstones WHERE account_id = ?1 AND provider = ?2 \
                 AND remote_id = ?3",
                params![id_to_string(&k.account_id)?, k.provider.as_str(), k.remote_id],
            )?;
        }
        Ok(n)
    })
}

/// tombstone 행의 관측 표현.
#[derive(Debug, Clone, PartialEq)]
pub struct TombstoneRecord {
    pub event_id: EventId,
    pub calendar_id: Option<domain::CalendarId>,
    pub account_id: domain::AccountId,
    pub provider: ProviderKind,
    pub remote_id: Option<String>,
    pub deleted_at: DateTime<FixedOffset>,
}

/// 모든 tombstone 조회(GC 스캔 원본).
/// 전체 제목·메모·장소 검색(계획 2026-09-10-search-events + rust-calendar 전문 검색) — LIKE 와일드카드
/// (%, _, \)는 이스케이프해 사용자 입력을 문자 그대로 취급한다. 정렬은
/// query_range와 같은 키(절대 시작 → id)로 유지한다. 빈 쿼리는 빈 결과.
pub fn search_events(store: &Store, query: &str, limit: usize) -> StorageResult<Vec<Event>> {
    let q = query.trim();
    if q.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let escaped = q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    let pattern = format!("%{escaped}%");
    let conn = store.reader()?;
    let sql = format!(
        "SELECT {EVENT_COLUMNS} FROM events WHERE (title LIKE ?1 ESCAPE '\\' \
            OR description LIKE ?1 ESCAPE '\\' OR location LIKE ?1 ESCAPE '\\') \
         ORDER BY COALESCE(start_utc, start_date || 'T00:00:00.000000Z'), id \
         LIMIT {limit}"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![pattern], row_to_event)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(StorageError::from)?);
    }
    Ok(out)
}

pub fn tombstones(store: &Store) -> StorageResult<Vec<TombstoneRecord>> {
    let conn = store.reader()?;
    let mut stmt = conn.prepare(
        "SELECT event_id, calendar_id, account_id, provider, remote_id, deleted_at \
         FROM event_tombstones ORDER BY deleted_at",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (event_id, calendar_id, account_id, provider, remote_id, deleted_at) = row?;
        out.push(TombstoneRecord {
            event_id: id_from_string(&event_id)?,
            calendar_id: match calendar_id {
                None => None,
                Some(c) => Some(id_from_string(&c)?),
            },
            account_id: id_from_string(&account_id)?,
            provider: provider_from_str(&provider)?,
            remote_id,
            deleted_at: parse_rfc3339(&deleted_at)?,
        });
    }
    Ok(out)
}

/// 저장된 revision을 그대로 꺼내는 헬퍼 — 동기화 충돌 판정용(§8.2).
pub fn revision_of(event: &Event) -> &Revision {
    &event.revision
}
