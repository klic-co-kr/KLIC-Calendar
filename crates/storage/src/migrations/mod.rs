//! versioned migration 프레임워크 (PRD §10.3, §28).
//!
//! 규칙 이행:
//! - §28-3 "migration version을 기록한다" — `migrations` 테이블에 버전·이름·
//!   적용 시각을 기록한다.
//! - §28-5 "중간 실패 시 transaction rollback" — 각 버전의 DDL은 자체
//!   트랜잭션 안에서 실행된다. 버전 일부만 적용된 상태는 존재하지 않는다.
//! - §28 idempotent — 재실행은 이미 기록된 버전을 건너뛴다. `run_migrations`
//!   를 몇 번을 호출해도 결과가 같다.
//! - §7.1 — 이 함수는 단일 writer 연결에서만 호출된다 ([`crate::Store::open`]).
//!
//! 스키마 진화 규칙: 새 버전은 반드시 목록 맨 뒤에 추가하고 기존 DDL 문자열은
//! 절대 수정하지 않는다(이미 적용된 버전은 해시 검증 없이 이름으로만 식별되므로
//! 수정 시 히스토리가 거짓이 된다).
//!
//! **FTS 불변식(v7, 스펙 R13)**: `notes_fts`는 `notes`의 암시 rowid에 매달린 external-content
//! 색인이다. `notes`를 재작성하는 마이그레이션(CREATE→INSERT→DROP→RENAME, v5·v6 방식)은
//! 트리거 3종(`notes_fts_ai/ad/au`)을 함께 지우고 rowid를 재번호하므로, 그 버전 끝에서 반드시
//! 트리거를 다시 만들고 `INSERT INTO notes_fts(notes_fts) VALUES('rebuild')`를 실행해야 한다.

use rusqlite::Connection;

use crate::error::{StorageError, StorageResult};

/// 단일 migration: (버전, 이름, DDL·DML 본문).
type Migration = (i64, &'static str, &'static str);

/// 적용 순서대로 정렬된 전체 migration 목록. v1 = 초기 스키마 13종(§10.3).
const MIGRATIONS: &[Migration] = &[
    (1, "v1_initial_schema", include_str!("v1_initial_schema.sql")),
    (2, "v2_event_description", include_str!("v2_event_description.sql")),
    (3, "v3_task_board", include_str!("v3_task_board.sql")),
    (4, "v4_notes", include_str!("v4_notes.sql")),
    (5, "v5_notes_weekly", include_str!("v5_notes_weekly.sql")),
    (6, "v6_notes_memo", include_str!("v6_notes_memo.sql")),
    (7, "v7_folders_tags_fts", include_str!("v7_folders_tags_fts.sql")),
    (8, "v8_notes_trash", include_str!("v8_notes_trash.sql")),
    (9, "v9_categories", include_str!("v9_categories.sql")),
    // 생활 대시보드(v10)·납기 추적 시작일(v11)·구독 아이콘(v12)·경조사(v13)·
    // 생활 확장(v14: 구독 결제 이력·생일·저축 목표)·생활 2차 확장(v15: 구독
    // 체험·카테고리, 경조사 수수 구분)·생활 3차 확장(v16: 즐겨찾기·추가
    // 기념일·선물·일시중지·정렬·기여 로그·알림일)·경조사 조사 관계(v17) —
    // 스펙 2026-10-04 + 증분.
    (10, "v10_life", include_str!("v10_life.sql")),
    (11, "v11_bill_tracked", include_str!("v11_bill_tracked.sql")),
    (12, "v12_sub_icon", include_str!("v12_sub_icon.sql")),
    (13, "v13_occasions", include_str!("v13_occasions.sql")),
    (14, "v14_life_more", include_str!("v14_life_more.sql")),
    (15, "v15_life_round2", include_str!("v15_life_round2.sql")),
    (16, "v16_life_round3", include_str!("v16_life_round3.sql")),
    (17, "v17_occasion_relation", include_str!("v17_occasion_relation.sql")),
];

/// 스키마 버전 기록 테이블 자체의 DDL — migrations 목록 바깥에서 멱등 생성.
const MIGRATIONS_TABLE: &str = "
CREATE TABLE IF NOT EXISTS migrations (
    version   INTEGER PRIMARY KEY NOT NULL,
    name      TEXT NOT NULL,
    applied_at TEXT NOT NULL
);
";

/// 미적용 버전을 순차 적용한다. 멱등 — 이미 적용된 버전은 건너뛴다.
pub fn run_migrations(conn: &Connection) -> StorageResult<()> {
    run_migrations_to(conn, i64::MAX)
}

/// `max_version` 이하만 적용 — 구버전 파일을 만들어 상향 마이그레이션을 검증하는 테스트용.
#[doc(hidden)]
pub fn run_migrations_to(conn: &Connection, max_version: i64) -> StorageResult<()> {
    conn.execute_batch(MIGRATIONS_TABLE)?;
    let applied: std::collections::HashSet<i64> = {
        let mut stmt = conn.prepare("SELECT version FROM migrations")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        rows.collect::<Result<Vec<i64>, _>>()?.into_iter().collect()
    };
    for &(version, name, body) in MIGRATIONS {
        if version > max_version || applied.contains(&version) {
            continue;
        }
        // 각 버전은 독립 트랜잭션(§28-5) — 중간 실패 시 그 버전 전체가
        // 취소되고 이전 버전 상태를 유지한다.
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let result = conn.execute_batch(body).and_then(|_| {
            conn.execute(
                "INSERT INTO migrations(version, name, applied_at) VALUES (?1, ?2, ?3)",
                rusqlite::params![version, name, now_iso()],
            )
            .map(|_| ())
        });
        match result {
            Ok(()) => conn.execute_batch("COMMIT")?,
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                return Err(StorageError::from(e));
            }
        }
    }
    Ok(())
}

/// 현재 적용된 최대 스키마 버전. 기록이 없으면 0.
pub fn current_version(conn: &Connection) -> StorageResult<i64> {
    let exists: i64 = conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='migrations'",
        [],
        |r| r.get(0),
    )?;
    if exists == 0 {
        return Ok(0);
    }
    let v: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM migrations",
        [],
        |r| r.get(0),
    )?;
    Ok(v)
}

fn now_iso() -> String {
    // UTC 고정 포맷 — stored timestamp의 단일 표기.
    domain::chrono::Utc::now().to_rfc3339_opts(domain::chrono::SecondsFormat::Micros, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::BUSY_TIMEOUT_MS;

    fn temp_conn() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().expect("tempdir");
        let conn = Connection::open(dir.path().join("m.db")).expect("open");
        conn.busy_timeout(std::time::Duration::from_millis(BUSY_TIMEOUT_MS))
            .expect("busy");
        (dir, conn)
    }

    #[test]
    fn 순차_적용과_버전_기록() {
        let (_dir, conn) = temp_conn();
        assert_eq!(current_version(&conn).unwrap(), 0);
        run_migrations(&conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), 17);
        let name: String = conn
            .query_row("SELECT name FROM migrations WHERE version=1", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "v1_initial_schema");
    }

    #[test]
    fn 재실행은_멱등이다() {
        let (_dir, conn) = temp_conn();
        run_migrations(&conn).unwrap();
        run_migrations(&conn).unwrap();
        run_migrations(&conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), 17);
        // 기록 행이 중복되지 않는다. (v1–v17 전부 사용)
        let n: i64 = conn.query_row("SELECT count(*) FROM migrations", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 17);
    }

    #[test]
    fn v12은_subscriptions에_icon을_더하고_기존_행은_null로_둔다() {
        let (_dir, conn) = temp_conn();
        // v11까지만 — icon 컬럼 없는 subscriptions에 행을 넣는다(기존 사용자 파일 상태).
        run_migrations_to(&conn, 11).unwrap();
        conn.execute(
            "INSERT INTO subscriptions (id, name, amount, cycle, anchor_on, status, \
                started_on, cancelled_on, memo) \
             VALUES ('s1', '넷플릭스', 17000, 'monthly', '2026-09-17', 'active', \
                NULL, NULL, NULL)",
            [],
        )
        .unwrap();
        // v12 적용 — 컬럼 추가, 기존 행은 NULL(직접 입력 = 제네릭 타일).
        run_migrations_to(&conn, 12).unwrap();
        assert_eq!(current_version(&conn).unwrap(), 12);
        let (icon, n): (Option<String>, i64) = conn
            .query_row("SELECT icon, count(*) FROM subscriptions", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(n, 1);
        assert_eq!(icon.as_deref(), None, "기존 행은 NULL — 프리셋 아이콘 없음");
    }

    #[test]
    fn v11은_bills에_tracked_on을_더하고_기존_행을_시드한다() {
        let (_dir, conn) = temp_conn();
        // v10까지만 — tracked_on 없는 bills에 행을 넣는다(기존 사용자 파일 상태).
        run_migrations_to(&conn, 10).unwrap();
        conn.execute(
            "INSERT INTO bills (id, name, due_day, amount_hint, memo, archived) \
             VALUES ('b1', '전기', 25, NULL, NULL, 0)",
            [],
        )
        .unwrap();
        // v11 적용 — 컬럼 추가 + NULL 시드.
        run_migrations_to(&conn, 11).unwrap();
        assert_eq!(current_version(&conn).unwrap(), 11);
        let (tracked, n): (Option<String>, i64) = conn
            .query_row("SELECT tracked_on, count(*) FROM bills", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(n, 1);
        assert_eq!(
            tracked.as_deref(),
            Some("1970-01-01"),
            "기존 행은 1970-01-01 시드 — 룩백 전체(기존 동작) 유지"
        );
    }

    #[test]
    fn v1은_테이블_13종을_만든다() {
        let (_dir, conn) = temp_conn();
        run_migrations(&conn).unwrap();
        let names: Vec<String> = {
            let mut stmt = conn
                .prepare("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
                .unwrap();
            let rows = stmt.query_map([], |r| r.get(0)).unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap()
        };
        for expected in [
            "accounts",
            "calendars",
            "categories",
            "event_exceptions",
            "event_remote_refs",
            "event_tombstones",
            "events",
            "folders",
            "migrations",
            "note_tags",
            "notes",
            "notes_fts",
            "notes_fts_config",
            "notes_fts_data",
            "notes_fts_docsize",
            "notes_fts_idx",
            "notifications",
            "outbox",
            "overlay_instances",
            "settings",
            "sync_cursors",
            "tags",
            "tasks",
            // v10 생활 대시보드 5종 (계획 2026-10-04).
            "bills",
            "bill_payments",
            "checkins",
            "people",
            "subscriptions",
            // v13 경조사 (생활 대시보드 증분).
            "occasions",
            // v14 생활 확장 — 구독 결제 이력·저축 목표(people은 컬럼 추가).
            "sub_payments",
            "savings",
            // v16 생활 3차 확장 — 추가 기념일·선물·저축 기여(컬럼만 추가한 v15와
            // 달리 테이블 3종).
            "person_dates",
            "gifts",
            "saving_contributions",
        ] {
            assert!(names.iter().any(|n| n == expected), "테이블 누락: {expected}");
        }
        assert_eq!(names.len(), 34, "§10.3 13종 + notes + v7 분류·FTS(섀도 4) + v10 생활 5종 + v13 경조사 + v14 생활 확장 2종 + v16 생활 3차 3종(v15·v17은 컬럼만 추가 — 신규 테이블 없음) 외 테이블 없음: {names:?}");
    }

    #[test]
    fn v14은_people에_birthday를_더하고_테이블_2종을_만든다() {
        let (_dir, conn) = temp_conn();
        // v13까지만 — birthday 없는 people에 행을 넣는다(기존 사용자 파일 상태).
        run_migrations_to(&conn, 13).unwrap();
        conn.execute(
            "INSERT INTO people (id, name, relation, cycle_days, memo, archived) \
             VALUES ('p1', '엄마', '가족', 7, NULL, 0)",
            [],
        )
        .unwrap();
        // v14 적용 — 컬럼 추가, 기존 행은 NULL(생일 미입력).
        run_migrations_to(&conn, 14).unwrap();
        assert_eq!(current_version(&conn).unwrap(), 14);
        let (birthday, n): (Option<String>, i64) = conn
            .query_row("SELECT birthday, count(*) FROM people", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(n, 1);
        assert_eq!(birthday, None, "기존 행은 NULL — 생일 미입력");

        // savings — 기본값(column default)이 성립한다.
        conn.execute(
            "INSERT INTO savings (id, name, target_amount) VALUES ('sv1', '비상금', 1000000)",
            [],
        )
        .unwrap();
        let (cur, arch): (i64, i64) = conn
            .query_row(
                "SELECT current_amount, archived FROM savings WHERE id = 'sv1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(cur, 0, "current_amount 기본 0");
        assert_eq!(arch, 0, "archived 기본 0");

        // sub_payments — 인덱스 포함 생성 확인(기록은 리포지토리 테스트 몫).
        let idx: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='index' \
                 AND name='idx_sub_payments_sub'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(idx, 1, "sub_payments(sub_id, paid_on) 인덱스");
    }

    #[test]
    fn v15은_subscriptions에_체험_카테고리를_occasions에_direction을_더한다() {
        let (_dir, conn) = temp_conn();
        // v14까지만 — v15 컬럼이 없는 상태에 기존 사용자 행을 넣는다.
        run_migrations_to(&conn, 14).unwrap();
        conn.execute(
            "INSERT INTO subscriptions (id, name, amount, cycle, anchor_on, status, \
                started_on, cancelled_on, memo) \
             VALUES ('s1', '넷플릭스', 17000, 'monthly', '2026-09-17', 'active', \
                NULL, NULL, NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO occasions (id, kind, name, date, amount, memo) \
             VALUES ('o1', 'wedding', '김철수', '2026-10-03', 50000, NULL)",
            [],
        )
        .unwrap();
        // v15 적용 — 컬럼 추가 + 기존 occasions 행은 'sent' 시드.
        run_migrations_to(&conn, 15).unwrap();
        assert_eq!(current_version(&conn).unwrap(), 15);

        // 기존 구독 행 — 체험·카테고리 NULL(미입력 = 체험 없음·미분류).
        let (trial, cat): (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT trial_end, category FROM subscriptions WHERE id = 's1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(trial, None, "기존 행은 체험 없음");
        assert_eq!(cat, None, "기존 행은 카테고리 없음");

        // 기존 경조사 행 — 'sent' 시드(수수 기록이 없던 장부는 보낸 금으로 본다).
        let (dir, n): (Option<String>, i64) = conn
            .query_row("SELECT direction, count(*) FROM occasions", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(n, 1);
        assert_eq!(dir.as_deref(), Some("sent"), "기존 행은 'sent' 시드");

        // 새 행 — direction 비워 두면 NULL이 된다(리포지토리가 항상 채워 넣는다).
        conn.execute(
            "INSERT INTO occasions (id, kind, name, date, amount, memo) \
             VALUES ('o2', 'funeral', '박할머니', '2026-09-20', 30000, NULL)",
            [],
        )
        .unwrap();
        let raw: Option<String> = conn
            .query_row("SELECT direction FROM occasions WHERE id = 'o2'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(raw, None, "마이그레이션은 기존 행만 시드 — NULL 허용은 리포지토리 규약");
    }

    #[test]
    fn v16은_즐겨찾기_컬럼과_테이블_3종을_더한다() {
        let (_dir, conn) = temp_conn();
        // v15까지만 — v16 컬럼이 없는 상태에 기존 사용자 행을 넣는다.
        run_migrations_to(&conn, 15).unwrap();
        conn.execute(
            "INSERT INTO people (id, name, relation, cycle_days, memo, archived) \
             VALUES ('p1', '엄마', '가족', 7, NULL, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO subscriptions (id, name, amount, cycle, anchor_on, status, \
                started_on, cancelled_on, memo) \
             VALUES ('s1', '넷플릭스', 17000, 'monthly', '2026-09-17', 'active', \
                NULL, NULL, NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO occasions (id, kind, name, date, amount, memo) \
             VALUES ('o1', 'wedding', '김철수', '2026-10-03', 50000, NULL)",
            [],
        )
        .unwrap();
        // v16 적용 — 컬럼 추가 + 테이블 3종.
        run_migrations_to(&conn, 16).unwrap();
        assert_eq!(current_version(&conn).unwrap(), 16);

        // 기존 사람 행 — 즐겨찾기 아님(column default 0).
        let favorite: i64 = conn
            .query_row("SELECT favorite FROM people WHERE id = 'p1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(favorite, 0, "기존 행은 즐겨찾기 아님");

        // 기존 구독·경조사 행 — 재개일 NULL(해당 없음)·정렬 0(미정렬)·알림일
        // NULL(알림 안 함).
        let (paused, sort, remind): (Option<String>, i64, Option<i64>) = conn
            .query_row(
                "SELECT paused_until, sort_order, \
                    (SELECT remind_days FROM occasions WHERE id = 'o1') \
                 FROM subscriptions WHERE id = 's1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(paused, None, "기존 행은 재개 예정 없음");
        assert_eq!(sort, 0, "기존 행은 미정렬 0");
        assert_eq!(remind, None, "기존 행은 알림 안 함");

        // 저축 기여 로그 — 음수(인출)도 CHECK 없이 허용(클램프는 유스케이스 몫).
        conn.execute(
            "INSERT INTO savings (id, name, target_amount) VALUES ('sv1', '비상금', 1000000)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO saving_contributions (id, saving_id, amount, on_date) \
             VALUES ('sc1', 'sv1', -30000, '2026-10-01')",
            [],
        )
        .unwrap();
        // 선물 — direction CHECK 위반은 거부된다.
        conn.execute(
            "INSERT INTO gifts (id, person_id, direction, item, amount, on_date, is_idea) \
             VALUES ('g1', 'p1', 'given', '커피 원두', NULL, '2026-09-15', 0)",
            [],
        )
        .unwrap();
        let bad = conn.execute(
            "INSERT INTO gifts (id, person_id, direction, item, amount, on_date, is_idea) \
             VALUES ('g2', 'p1', 'sent', '화환', NULL, '2026-09-15', 0)",
            [],
        );
        assert!(bad.is_err(), "direction CHECK('given'/'received') 위반 거부");

        // FK CASCADE — 사람 행을 지우면 기념일·선물이 함께 사라진다.
        conn.execute("DELETE FROM people WHERE id = 'p1'", []).unwrap();
        let left: i64 = conn
            .query_row("SELECT count(*) FROM gifts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0, "사람 삭제 시 선물이 CASCADE 삭제된다");
        conn.execute("DELETE FROM savings WHERE id = 'sv1'", []).unwrap();
        let left: i64 = conn
            .query_row("SELECT count(*) FROM saving_contributions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0, "저축 목표 삭제 시 기여 로그가 CASCADE 삭제된다");

        // 인덱스 3종 — 로그·기념일 조회(파생 몫)가 쓴다.
        for idx in ["idx_person_dates_person", "idx_gifts_person", "idx_saving_contributions_saving"] {
            let n: i64 = conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='index' AND name = ?1",
                    [idx],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "인덱스 존재: {idx}");
        }
    }

    #[test]
    fn v17은_occasions에_relation을_더하고_기존_행은_null로_둔다() {
        let (_dir, conn) = temp_conn();
        // v16까지만 — relation 컬럼 없는 occasions에 기존 사용자 행을 넣는다.
        run_migrations_to(&conn, 16).unwrap();
        conn.execute(
            "INSERT INTO occasions (id, kind, name, date, amount, memo) \
             VALUES ('o1', 'funeral', '박할머니', '2026-09-20', 30000, NULL)",
            [],
        )
        .unwrap();
        // v17 적용 — 컬럼 추가, 기존 행은 NULL(관계 미기입 = 기존 표기 유지).
        run_migrations_to(&conn, 17).unwrap();
        assert_eq!(current_version(&conn).unwrap(), 17);
        let (relation, n): (Option<String>, i64) = conn
            .query_row("SELECT relation, count(*) FROM occasions", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(n, 1);
        assert_eq!(relation, None, "기존 행은 관계 미기입 — 표기 결합 대상 아님");

        // 새 행 — 관계어만 저장한다("조부" — "조부상" 결합은 표시 함수 몫).
        conn.execute(
            "INSERT INTO occasions (id, kind, name, date, amount, memo, direction, remind_days, relation) \
             VALUES ('o2', 'funeral', '김영수', '2026-10-01', NULL, NULL, 'sent', NULL, '조부')",
            [],
        )
        .unwrap();
        let rel: Option<String> = conn
            .query_row("SELECT relation FROM occasions WHERE id = 'o2'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rel.as_deref(), Some("조부"), "관계어 그대로 저장");
    }

    #[test]
    fn v9는_categories_테이블과_events_컬럼을_만든다() {
        let (_dir, conn) = temp_conn();
        run_migrations(&conn).unwrap();
        let cats: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='categories'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cats, 1, "categories 테이블 필요");
        let cols: Vec<String> = {
            let mut stmt = conn.prepare("PRAGMA table_info(events)").unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(1)).unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap()
        };
        assert!(cols.iter().any(|c| c == "category_id"), "events.category_id 필요: {cols:?}");
        assert_eq!(cols.last().unwrap(), "category_id", "컬럼은 끝에 추가 — 위치 매핑 안전");
    }
}
