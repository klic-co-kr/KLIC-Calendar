//! 저축 목표(미니 피기뱅크) 리포지토리 — savings 영속화 (v14, 생활 대시보드
//! 증분). 삭제는 archived 소프트삭제(되돌리기 경로)로 납기·인물과 같은 규약이다.
//! 금액 클램프(0 미만 금지) 규칙은 domain [`domain::saving`]·유스케이스 몫이다.

use domain::{SavingContribution, SavingGoal, SavingGoalId};
use rusqlite::params;

use crate::db::Store;
use crate::encoding::{date_key, id_from_string, id_to_string, parse_date, row_err};
use crate::error::{StorageError, StorageResult};

const SAVING_COLUMNS: &str = "id, name, target_amount, current_amount, archived";
const CONTRIBUTION_COLUMNS: &str = "id, saving_id, amount, on_date";

fn row_to_saving(row: &rusqlite::Row<'_>) -> rusqlite::Result<SavingGoal> {
    Ok(SavingGoal {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        name: row.get(1)?,
        target_amount: row.get(2)?,
        current_amount: row.get(3)?,
        archived: row.get::<_, i64>(4)? != 0,
    })
}

/// 스냅샷 upsert(멱등) — 편집·금액 가산은 같은 id로 다시 올린다.
pub fn upsert(store: &Store, goal: &SavingGoal) -> StorageResult<()> {
    store.write_tx(|tx| {
        tx.execute(
            "INSERT INTO savings (id, name, target_amount, current_amount, archived) \
             VALUES (?1,?2,?3,?4,?5) \
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, \
                target_amount=excluded.target_amount, current_amount=excluded.current_amount, \
                archived=excluded.archived",
            params![id_to_string(&goal.id)?, goal.name, goal.target_amount,
                goal.current_amount, goal.archived as i64],
        )?;
        Ok(())
    })
}

/// 활성(미보관) 목록 — 이름순.
pub fn list(store: &Store) -> StorageResult<Vec<SavingGoal>> {
    let conn = store.reader()?;
    let sql = format!("SELECT {SAVING_COLUMNS} FROM savings WHERE archived = 0 ORDER BY name");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], row_to_saving)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// archived 소프트삭제 토글(되돌리기 경로).
pub fn set_archived(store: &Store, id: SavingGoalId, archived: bool) -> StorageResult<()> {
    store.write(|conn| {
        conn.execute("UPDATE savings SET archived = ?2 WHERE id = ?1",
            params![id_to_string(&id)?, archived as i64])?;
        Ok(())
    })
}

// ── 저축 기여 로그(v16 saving_contributions) — append-only ──

fn row_to_contribution(row: &rusqlite::Row<'_>) -> rusqlite::Result<SavingContribution> {
    Ok(SavingContribution {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        saving_id: id_from_string(&row.get::<_, String>(1)?).map_err(row_err)?,
        amount: row.get(2)?,
        on_date: parse_date(&row.get::<_, String>(3)?).map_err(row_err)?,
    })
}

/// 저축 기여 로그 추가 — append-only. 존재하지 않는 목표는 FK 위반으로
/// 실패한다. 음수(인출)도 그대로 기록한다(현재액 클램프는 유스케이스 몫).
pub fn insert_saving_contribution(store: &Store, c: &SavingContribution) -> StorageResult<()> {
    store.write_tx(|tx| {
        tx.execute(
            "INSERT INTO saving_contributions (id, saving_id, amount, on_date) \
             VALUES (?1,?2,?3,?4)",
            params![id_to_string(&c.id)?, id_to_string(&c.saving_id)?,
                c.amount, date_key(c.on_date)],
        )?;
        Ok(())
    })
}

/// 전체 기여 로그(카드 파생용) — 목표별, 날짜 오래된순.
pub fn list_saving_contributions(store: &Store) -> StorageResult<Vec<SavingContribution>> {
    let conn = store.reader()?;
    let sql = format!(
        "SELECT {CONTRIBUTION_COLUMNS} FROM saving_contributions ORDER BY saving_id, on_date, id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], row_to_contribution)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// 보관 행 포함 존재 확인 — 가져오기의 기여 로그 FK 대상 검증용.
/// [`list`]는 활성만 돌려주므로 보관된 목표의 로그 복원에도 쓴다
/// (`person_exists`와 같은 계약).
pub fn saving_exists(store: &Store, id: SavingGoalId) -> StorageResult<bool> {
    let conn = store.reader()?;
    let hit: i64 = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM savings WHERE id = ?1)",
        params![id_to_string(&id)?],
        |r| r.get(0),
    )?;
    Ok(hit > 0)
}

/// 기여 로그 복원(가져오기 전용) — `restore_checkin`과 같은 삽입 전용 계약.
/// id가 이미 있으면 아무 것도 바꾸지 않고 `false`. FK 위반(대상 목표 부재)은
/// Err — 호출자가 `saving_exists`로 미리 걸러낸다.
pub fn restore_saving_contribution(store: &Store, c: &SavingContribution) -> StorageResult<bool> {
    store.write_tx(|tx| {
        let n = tx.execute(
            "INSERT INTO saving_contributions (id, saving_id, amount, on_date) \
             VALUES (?1,?2,?3,?4) ON CONFLICT DO NOTHING",
            params![id_to_string(&c.id)?, id_to_string(&c.saving_id)?,
                c.amount, date_key(c.on_date)],
        )?;
        Ok(n > 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use domain::chrono::NaiveDate;
    use domain::{SavingContributionId, SavingGoalId};

    /// db.rs 테스트의 temp_store 패턴 — TempDir를 Store와 함께 반환해
    /// DB 파일이 Store 생존 중 삭제되지 않게 한다.
    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Store::open(dir.path().join("t.db")).expect("open");
        (dir, store)
    }

    fn goal(name: &str, target: i64) -> SavingGoal {
        SavingGoal {
            id: SavingGoalId::generate(),
            name: name.into(),
            target_amount: target,
            current_amount: 0,
            archived: false,
        }
    }

    #[test]
    fn 저축_목표는_이름순으로_조회되고_필드는_왕복한다() {
        let (_dir, s) = store();
        let a = goal("비상금", 1_000_000);
        let mut b = goal("여행", 2_000_000);
        b.current_amount = 350_000;
        upsert(&s, &b).unwrap();
        upsert(&s, &a).unwrap();
        let listed = list(&s).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name, "비상금", "이름순");
        let got_a = listed.iter().find(|g| g.id == a.id).unwrap();
        assert_eq!(got_a.target_amount, 1_000_000);
        assert_eq!(got_a.current_amount, 0, "기본 0(v14 column default 경유)");
        let got_b = listed.iter().find(|g| g.id == b.id).unwrap();
        assert_eq!(got_b.current_amount, 350_000, "현재 금액 왕복");
        assert!(!got_b.archived);
    }

    #[test]
    fn 갱신은_덮어쓰고_삭제는_소프트다() {
        let (_dir, s) = store();
        let mut g = goal("비상금", 1_000_000);
        upsert(&s, &g).unwrap();
        // 금액 가산 — 같은 id로 다시 올린다(스냅샷 upsert).
        g.current_amount = 120_000;
        upsert(&s, &g).unwrap();
        let listed = list(&s).unwrap();
        assert_eq!(listed.len(), 1, "id 기준 갱신 — 중복 행 없음");
        assert_eq!(listed[0].current_amount, 120_000);
        assert_eq!(listed[0].target_amount, 1_000_000, "목표 금액 보존");

        // 소프트삭제 — 활성 목록에서 사라지고 토글로 되돌린다.
        set_archived(&s, g.id, true).unwrap();
        assert!(list(&s).unwrap().is_empty(), "보관된 목표는 활성 목록 제외");
        set_archived(&s, g.id, false).unwrap();
        assert_eq!(list(&s).unwrap().len(), 1, "되돌리기 경로");
    }

    #[test]
    fn 기여_로그는_쌓이고_목표와_함께_사라진다() {
        // v16 saving_contributions — append-only insert→list와 FK CASCADE.
        let (_dir, s) = store();
        let g = goal("비상금", 1_000_000);
        upsert(&s, &g).unwrap();

        let deposit = SavingContribution {
            id: SavingContributionId::generate(),
            saving_id: g.id,
            amount: 350_000,
            on_date: NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
        };
        let later_withdrawal = SavingContribution {
            id: SavingContributionId::generate(),
            saving_id: g.id,
            amount: -50_000,
            on_date: NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
        };
        insert_saving_contribution(&s, &later_withdrawal).unwrap();
        insert_saving_contribution(&s, &deposit).unwrap();

        // 목록 — 목표별, 날짜 오래된순(입력 순서와 무관). 인출(음수)도 그대로.
        let listed = list_saving_contributions(&s).unwrap();
        assert_eq!(listed.len(), 2, "append-only — 두 기여 모두");
        assert_eq!(listed[0].amount, 350_000, "날짜 오래된순");
        assert_eq!(listed[0].on_date, NaiveDate::from_ymd_opt(2026, 10, 1).unwrap());
        assert_eq!(listed[1].amount, -50_000, "인출(음수)도 로그에는 그대로");
        assert!(listed.iter().all(|c| c.saving_id == g.id));

        // 로그는 목표의 소프트삭제(archived)와 무관하게 남는다 — 이력의 정본.
        set_archived(&s, g.id, true).unwrap();
        assert_eq!(list_saving_contributions(&s).unwrap().len(), 2, "보관 후에도 로그 유지");

        // CASCADE — 목표 행을 하드 삭제하면 로그도 사라진다.
        s.write(|conn| {
            conn.execute(
                "DELETE FROM savings WHERE id = ?1",
                params![id_to_string(&g.id)?],
            )?;
            Ok(())
        })
        .unwrap();
        assert!(
            list_saving_contributions(&s).unwrap().is_empty(),
            "목표 삭제 시 기여 로그가 CASCADE 삭제된다(foreign_keys=ON)"
        );

        // 유령 목표의 기여 — FK 위반 거부.
        let orphan = SavingContribution {
            id: SavingContributionId::generate(),
            saving_id: SavingGoalId::generate(),
            amount: 1,
            on_date: NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(),
        };
        assert!(insert_saving_contribution(&s, &orphan).is_err(), "FK 위반은 Err");
    }

    #[test]
    fn 기여_로그_복원은_삽입_전용이다() {
        // 가져오기 복원(v16) — restore_checkin과 같은 계약: 같은 id 무영향,
        // 고아 FK는 Err. saving_exists는 보관 목표도 FK 대상으로 센다.
        let (_dir, s) = store();
        let g = goal("비상금", 1_000_000);
        upsert(&s, &g).unwrap();
        assert!(saving_exists(&s, g.id).unwrap());
        assert!(!saving_exists(&s, SavingGoalId::generate()).unwrap());

        let c = SavingContribution {
            id: SavingContributionId::generate(),
            saving_id: g.id,
            amount: 50_000,
            on_date: NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
        };
        assert!(restore_saving_contribution(&s, &c).unwrap(), "첫 복원은 삽입");
        // 같은 id 재복원 — 무영향 false(금액이 바뀌어도 기존 기록 유지).
        let mut changed = c.clone();
        changed.amount = 1;
        assert!(!restore_saving_contribution(&s, &changed).unwrap());
        assert_eq!(list_saving_contributions(&s).unwrap()[0].amount, 50_000, "원본 보존");

        // 보관된 목표도 FK 대상이다 — 활성 목록에 없어도 존재 확인은 true.
        set_archived(&s, g.id, true).unwrap();
        assert!(saving_exists(&s, g.id).unwrap(), "보관 행 포함");

        // 고아 로그 — 대상 목표 부재는 Err(호출자가 사전 검증).
        let orphan = SavingContribution {
            id: SavingContributionId::generate(),
            saving_id: SavingGoalId::generate(),
            ..c
        };
        assert!(restore_saving_contribution(&s, &orphan).is_err(), "FK 위반은 Err");
    }
}
