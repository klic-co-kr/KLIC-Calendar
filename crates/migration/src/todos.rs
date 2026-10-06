//! app-data.json todos → SQLite tasks 이관(계획 2026-09-10-migration-todos).
//!
//! 매핑 판정(계획·data-inventory #6 준거):
//! - 신규 `TaskId::generate()` 재채번 — 레거시 id는 임의 문자열이라 ULIDI
//!   도메인에 못 들어간다. 원본 id 목록은 마커에 보관(추적성).
//! - `done` → `TaskStatus::Completed` + `completed_at = 이관 시각`(원본에
//!   완료 시각 없음 — 계약 문서).
//! - 소유 = 로컬 계정(`TaskOrigin::Local`, ProviderKind::Local).

use domain::chrono::{DateTime, FixedOffset, NaiveDate};
use domain::{AccountId, Task, TaskId, TaskOrigin, TaskStatus};
use serde::{Deserialize, Serialize};
use storage::Store;

use crate::legacy::{files_named, LegacyInventory};

/// RFC3339 UTC 현재 시각 — 저장소 now_iso가 crate 비공개라 동일 산출을
/// 로컬로 둔다(형식 계약: chrono to_rfc3339 — settings updated_at 열).
fn iso_now() -> String {
    domain::chrono::Utc::now().to_rfc3339()
}

/// 이관 마커 settings 키(§28 규칙 2·3·7 — 존재하면 재이관 스킵).
pub const TODOS_MARKER_KEY: &str = "migration.legacyTodos";

/// todos 이관 오류 — 저장소 오류 외에 후보 파일 전부 파손인 경우가 있다
/// (마커 없이 Err로 돌려 §28 규칙 5·7의 침묵 영구잠금을 막는다).
#[derive(Debug)]
pub enum MigrationError {
    Storage(storage::StorageError),
    /// app-data.json 후보 전부 외곽 파손 — 원본은 있으나 읽을 수 없다.
    AppDataCorrupt { candidates: usize },
}

impl From<storage::StorageError> for MigrationError {
    fn from(e: storage::StorageError) -> Self {
        MigrationError::Storage(e)
    }
}

impl std::fmt::Display for MigrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MigrationError::Storage(e) => write!(f, "저장소 오류: {e}"),
            MigrationError::AppDataCorrupt { candidates } => write!(
                f,
                "app-data.json 후보 {candidates}개 전부 파손 — 마커 없이 종료(재시도 가능)"
            ),
        }
    }
}

impl std::error::Error for MigrationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            MigrationError::Storage(e) => Some(e),
            MigrationError::AppDataCorrupt { .. } => None,
        }
    }
}

/// 마커 본문 — 세대·개수·원본 id(§28 규칙 3·7 근거).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TodosMarker {
    pub generation: u32,
    pub legacy_total: usize,
    pub migrated: usize,
    pub skipped_mirror: usize,
    pub legacy_ids: Vec<String>,
}

/// 이관 결과 리포트(§28.2 개수 검증).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodosMigrationReport {
    pub legacy_total: usize,
    pub migrated: usize,
    pub skipped_mirror: usize,
    /// 마커 선재로 스킵(멱등 성공 — §28 규칙 2·7).
    pub already_migrated: bool,
}

/// 레거시 todo 1건 → domain Task(순수). due는 이미 파서가 유효값만 통과.
pub fn convert_todo(
    legacy: &crate::legacy::LegacyTodo,
    account: AccountId,
    now: DateTime<FixedOffset>,
) -> Task {
    let status = if legacy.done { TaskStatus::Completed } else { TaskStatus::NeedsAction };
    let completed_at = if legacy.done { Some(now) } else { None };
    Task {
        id: TaskId::generate(),
        title: legacy.text.clone(),
        notes: None,
        status,
        due: legacy
            .due
            .as_deref()
            .and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()),
        completed_at,
        origin: TaskOrigin::Local(account),
        tasklist: None,
        position: None,
        revision: domain::Revision::Unversioned,
        in_progress: false,
        parent: None,
    }
}

/// todos 이관(멱등): 마커 확인 → app-data.json 전부 파싱 → tasks upsert
/// (전체 1트랜잭션은 아니고 행별 upsert 트랜잭션 — §28 규칙 5의 재실행
/// 가능성은 upsert 멱등 + 마커 최종 기록으로 충족: 중간 실패 시 마커
/// 미기록 상태로 재실행하면 아직 없던 행만 들어간다... 단 재채번 id라
/// 재실행 시 중복 가능 — 그래서 **전체를 1 write_tx로** 묶는다).
pub fn migrate_todos(
    store: &Store,
    inv: &LegacyInventory,
    account: AccountId,
    now: DateTime<FixedOffset>,
) -> Result<TodosMigrationReport, MigrationError> {
    // 규칙 2·7 — 마커 선재 시 스킵(개수는 마커에서 재구성해 검증 리포트로).
    if let Some(entry) = storage::settings_repository::get::<TodosMarker>(store, TODOS_MARKER_KEY)? {
        return Ok(TodosMigrationReport {
            legacy_total: entry.value.legacy_total,
            migrated: entry.value.migrated,
            skipped_mirror: entry.value.skipped_mirror,
            already_migrated: true,
        });
    }

    // 2루트 정본 판정 — ref/src/main.js:18-19 실측: 레거시 복사 규칙은
    // "대상(새 로밍 경로)에 이미 있으면 건너뛴다 — 새 경로가 항상 정본".
    // 따라서 스캔 루트 인자는 **새(로밍) 루트 우선**이 계약(첫 내용 있는
    // 파일 = 정본). 외곽 파손 파일(file_corrupt)은 후보 제외이며, 후보가
    // 있는데 전부 파손이면 Err — legacy_total 0 마커 기록은 규칙 7이
    // 재이관을 영구 금지하므로(침묵 데이터 실종), 마커 없이 재시도 유도.
    let mut parsed_all: Option<crate::legacy::ParsedTodos> = None;
    let mut corrupt_candidates = 0usize;
    for f in files_named(inv, "app-data.json") {
        let p = crate::legacy::parse_app_data(&f.content);
        if p.file_corrupt {
            corrupt_candidates += 1;
            continue;
        }
        if parsed_all.is_none() {
            let empty = p.local.is_empty()
                && p.mirror_count == 0
                && p.skipped_invalid == 0
                && p.corrupt_rows == 0
                && p.duplicates == 0;
            parsed_all = Some(p);
            if !empty {
                break; // 정본 확정 — 이하(구 루트 복사본) 무시.
            }
        }
    }
    let parsed_all = match parsed_all {
        Some(p) => p,
        None if corrupt_candidates > 0 => {
            return Err(MigrationError::AppDataCorrupt { candidates: corrupt_candidates })
        }
        // app-data.json 자체가 없음 — 이관할 원본 없음: 0 마커로 멱등 완결.
        None => crate::legacy::ParsedTodos::default(),
    };

    let legacy_total = parsed_all.local.len();
    let marker = TodosMarker {
        generation: 1,
        legacy_total,
        migrated: legacy_total,
        skipped_mirror: parsed_all.mirror_count,
        legacy_ids: parsed_all.local.iter().map(|t| t.id.clone()).collect(),
    };

    // 규칙 5 — 전체 1트랜잭션(tasks 일괄 + 마커).
    store.write_tx(|tx| {
        for legacy in &parsed_all.local {
            let task = convert_todo(legacy, account, now);
            storage::task_repository::upsert_in(tx, &task)?;
        }
        // 마커도 같은 트랜잭션에 — 중간 실패 시 마커도 롤백(재실행 안전).
        let json = serde_json::to_string(&marker)?;
        use rusqlite::params;
        use rusqlite::OptionalExtension;
        let existing: Option<i64> = tx
            .query_row("SELECT version FROM settings WHERE key = ?1", params![TODOS_MARKER_KEY], |r| r.get(0))
            .optional()?;
        match existing {
            Some(_) => {
                tx.execute(
                    "UPDATE settings SET value_json = ?2, version = version + 1, updated_at = ?3 \
                     WHERE key = ?1",
                    params![TODOS_MARKER_KEY, json, iso_now()],
                )?;
            }
            None => {
                tx.execute(
                    "INSERT INTO settings (key, value_json, version, updated_at) VALUES (?1, ?2, 1, ?3)",
                    params![TODOS_MARKER_KEY, json, iso_now()],
                )?;
            }
        }
        Ok(())
    })?;

    // §28.2 규칙 6 — migrated는 커밋 후 DB 실측(upsert 성공 간주가 아니라
    // 이관 계정 원본 행 수를 다시 읽는다 — 외부·타계정 선존행 제외).
    let migrated = storage::task_repository::list(store)?
        .into_iter()
        .filter(|t| matches!(&t.origin, domain::TaskOrigin::Local(a) if *a == account))
        .count();

    Ok(TodosMigrationReport {
        legacy_total,
        migrated,
        skipped_mirror: parsed_all.mirror_count,
        already_migrated: false,
    })
}
