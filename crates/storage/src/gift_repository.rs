//! 선물 기록 리포지토리 — gifts 영속화 (v16, 생활 3차 확장). 준 선물/받은 선물과
//! 선물 아이디어를 한 장부에 쌓는다. 삭제는 하드 삭제다 — 장부 한 줄이라
//! 소프트삭제로 남을 집계 오염이 없고(경조사와 같은 규약), 되돌리기는 폼
//! 재입력 경로다. 사람 행과의 연결은 FK CASCADE(person_dates와 같은 방식)다.

use domain::{Gift, GiftId};
use rusqlite::params;

use crate::db::Store;
use crate::encoding::{date_key, id_from_string, id_to_string, parse_date, row_err};
use crate::error::{StorageError, StorageResult};

const GIFT_COLUMNS: &str = "id, person_id, direction, item, amount, on_date, is_idea";

fn enum_row_err(ty: &'static str, value: String) -> rusqlite::Error {
    row_err(StorageError::InvalidEnum { ty, value })
}

fn row_to_gift(row: &rusqlite::Row<'_>) -> rusqlite::Result<Gift> {
    let dir_raw = row.get::<_, String>(2)?;
    Ok(Gift {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        person_id: id_from_string(&row.get::<_, String>(1)?).map_err(row_err)?,
        direction: domain::gift::direction_from_str(&dir_raw)
            .ok_or_else(|| enum_row_err("gift_direction", dir_raw))?,
        item: row.get(3)?,
        amount: row.get(4)?,
        on_date: parse_date(&row.get::<_, String>(5)?).map_err(row_err)?,
        is_idea: row.get::<_, i64>(6)? != 0,
    })
}

/// 선물 기록 추가 — 존재하지 않는 인물은 FK 위반으로 실패한다.
pub fn insert_gift(store: &Store, gift: &Gift) -> StorageResult<()> {
    store.write_tx(|tx| {
        tx.execute(
            "INSERT INTO gifts (id, person_id, direction, item, amount, on_date, is_idea) \
             VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![id_to_string(&gift.id)?, id_to_string(&gift.person_id)?,
                domain::gift::direction_str(gift.direction), gift.item, gift.amount,
                date_key(gift.on_date), gift.is_idea as i64],
        )?;
        Ok(())
    })
}

/// 선물 기록 삭제 — 행 없어도 조용히 성공한다(되돌리기 아님 — 폼 재입력 경로,
/// 경조사 삭제와 같은 규약).
pub fn delete_gift(store: &Store, id: GiftId) -> StorageResult<()> {
    store.write(|conn| {
        conn.execute("DELETE FROM gifts WHERE id = ?1", params![id_to_string(&id)?])?;
        Ok(())
    })
}

/// 선물 기록 복원(가져오기 전용) — `restore_checkin`과 같은 삽입 전용 계약.
/// id가 이미 있으면 아무 것도 바꾸지 않고 `false`. FK 위반(대상 인물 부재)은
/// Err — 호출자가 `person_exists`로 미리 걸러낸다.
pub fn restore_gift(store: &Store, gift: &Gift) -> StorageResult<bool> {
    store.write_tx(|tx| {
        let n = tx.execute(
            "INSERT INTO gifts (id, person_id, direction, item, amount, on_date, is_idea) \
             VALUES (?1,?2,?3,?4,?5,?6,?7) ON CONFLICT DO NOTHING",
            params![id_to_string(&gift.id)?, id_to_string(&gift.person_id)?,
                domain::gift::direction_str(gift.direction), gift.item, gift.amount,
                date_key(gift.on_date), gift.is_idea as i64],
        )?;
        Ok(n > 0)
    })
}

/// 전체 선물 기록(카드 파생용) — 인물별, 날짜 오래된순.
pub fn list_gifts(store: &Store) -> StorageResult<Vec<Gift>> {
    let conn = store.reader()?;
    let sql = format!("SELECT {GIFT_COLUMNS} FROM gifts ORDER BY person_id, on_date, id");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], row_to_gift)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use domain::chrono::NaiveDate;
    use domain::{GiftDirection, Person, PersonId};

    /// db.rs 테스트의 temp_store 패턴 — TempDir를 Store와 함께 반환해
    /// DB 파일이 Store 생존 중 삭제되지 않게 한다.
    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Store::open(dir.path().join("t.db")).expect("open");
        (dir, store)
    }

    fn gift(direction: GiftDirection, item: &str, amount: Option<i64>, idea: bool) -> Gift {
        Gift {
            id: GiftId::generate(),
            person_id: PersonId::generate(),
            direction,
            item: item.into(),
            amount,
            on_date: NaiveDate::from_ymd_opt(2026, 9, 15).unwrap(),
            is_idea: idea,
        }
    }

    #[test]
    fn 선물은_쌓이고_삭제되며_인물과_함께_사라진다() {
        // v16 gifts — insert→list→delete와 FK CASCADE.
        let (_dir, s) = store();
        // 인물 시딩 — gifts는 people FK에 의존한다.
        let mom = Person {
            id: PersonId::generate(),
            name: "엄마".into(),
            relation: "가족".into(),
            cycle_days: 7,
            memo: None,
            archived: false,
            birthday: None,
            favorite: false,
        };
        crate::person_repository::upsert_person(&s, &mom).unwrap();

        let coffee = Gift { person_id: mom.id, ..gift(GiftDirection::Given, "커피 원두", Some(35_000), false) };
        let older = Gift { person_id: mom.id, ..gift(GiftDirection::Received, "근조화환", None, false) };
        let idea = Gift { person_id: mom.id, ..gift(GiftDirection::Given, "럭키 세트", None, true) };
        for g in [&coffee, &older, &idea] {
            insert_gift(&s, g).unwrap();
        }

        // 목록 — 인물별, 날짜 오래된순(같은 날짜라 id 발급순).
        let listed = list_gifts(&s).unwrap();
        assert_eq!(listed.len(), 3);
        assert!(listed.iter().any(|g| g.id == coffee.id && g.amount == Some(35_000)));
        assert!(listed.iter().any(|g| g.id == idea.id && g.is_idea), "아이디어 표기 왕복");
        assert!(listed.iter().all(|g| g.person_id == mom.id));

        // 방향·금액 미정 왕복 — 두 방향 모두, None 금액도.
        let got_given = listed.iter().find(|g| g.id == coffee.id).unwrap();
        let got_received = listed.iter().find(|g| g.id == older.id).unwrap();
        assert_eq!(got_given.direction, GiftDirection::Given);
        assert_eq!(got_received.direction, GiftDirection::Received);
        assert_eq!(got_received.amount, None, "금액 미정은 None");

        // 삭제 — 대상 1건만, 재삭제도 조용히 성공.
        delete_gift(&s, coffee.id).unwrap();
        assert_eq!(list_gifts(&s).unwrap().len(), 2, "삭제 후 2건");
        delete_gift(&s, coffee.id).unwrap();
        assert_eq!(list_gifts(&s).unwrap().len(), 2, "재삭제도 Ok");

        // CASCADE — 사람 행을 하드 삭제하면 선물도 사라진다.
        s.write(|conn| {
            conn.execute(
                "DELETE FROM people WHERE id = ?1",
                params![id_to_string(&mom.id)?],
            )?;
            Ok(())
        })
        .unwrap();
        assert!(
            list_gifts(&s).unwrap().is_empty(),
            "사람 삭제 시 선물이 CASCADE 삭제된다(foreign_keys=ON)"
        );

        // 유령 인물의 선물 — FK 위반 거부.
        let orphan = gift(GiftDirection::Given, "고아", None, false);
        assert!(insert_gift(&s, &orphan).is_err(), "FK 위반은 Err");
    }
}
