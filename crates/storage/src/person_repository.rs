//! 인간관계 리포지토리 — people/checkins 영속화 (v10).
//! 삭제는 archived 소프트삭제(되돌리기 경로). 체크인은 append-only 로그 —
//! 되돌리기는 마지막 1건 삭제뿐이다(domain person.rs 모듈 문서와 동일 계약).

use domain::chrono::NaiveDate;
use domain::{Checkin, Person, PersonDate, PersonDateId, PersonId};
use rusqlite::{params, OptionalExtension};

use crate::db::Store;
use crate::encoding::{date_key, id_from_string, id_to_string, parse_date, row_err};
use crate::error::{StorageError, StorageResult};

const PERSON_COLUMNS: &str = "id, name, relation, cycle_days, memo, archived, birthday, favorite";
const CHECKIN_COLUMNS: &str = "id, person_id, checked_on, memo";
const PERSON_DATE_COLUMNS: &str = "id, person_id, kind, date";

fn row_to_person(row: &rusqlite::Row<'_>) -> rusqlite::Result<Person> {
    Ok(Person {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        name: row.get(1)?,
        relation: row.get(2)?,
        cycle_days: row.get::<_, i64>(3)? as u32,
        memo: row.get(4)?,
        archived: row.get::<_, i64>(5)? != 0,
        // NULL = 생일 미입력(v14 이전 행과 같은 상태).
        birthday: row
            .get::<_, Option<String>>(6)?
            .map(|s| parse_date(&s))
            .transpose()
            .map_err(row_err)?,
        favorite: row.get::<_, i64>(7)? != 0,
    })
}

fn row_to_checkin(row: &rusqlite::Row<'_>) -> rusqlite::Result<Checkin> {
    Ok(Checkin {
        id: row.get(0)?,
        person_id: id_from_string(&row.get::<_, String>(1)?).map_err(row_err)?,
        checked_on: parse_date(&row.get::<_, String>(2)?).map_err(row_err)?,
        memo: row.get(3)?,
    })
}

pub fn upsert_person(store: &Store, person: &Person) -> StorageResult<()> {
    store.write_tx(|tx| {
        tx.execute(
            "INSERT INTO people (id, name, relation, cycle_days, memo, archived, birthday, favorite) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8) \
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, relation=excluded.relation, \
                cycle_days=excluded.cycle_days, memo=excluded.memo, archived=excluded.archived, \
                birthday=excluded.birthday, favorite=excluded.favorite",
            params![id_to_string(&person.id)?, person.name, person.relation,
                person.cycle_days as i64, person.memo, person.archived as i64,
                person.birthday.map(date_key), person.favorite as i64],
        )?;
        Ok(())
    })
}

/// 활성(미보관) 인물 목록 — 이름순.
pub fn list_people(store: &Store) -> StorageResult<Vec<Person>> {
    let conn = store.reader()?;
    let sql = format!("SELECT {PERSON_COLUMNS} FROM people WHERE archived = 0 ORDER BY name");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], row_to_person)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

pub fn set_person_archived(store: &Store, id: PersonId, archived: bool) -> StorageResult<()> {
    store.write(|conn| {
        conn.execute("UPDATE people SET archived = ?2 WHERE id = ?1",
            params![id_to_string(&id)?, archived as i64])?;
        Ok(())
    })
}

/// 체크인 추가 — append-only. (person, checked_on) 중복은 막지 않는다.
/// 같은 날 두 번 기록하는 것도 실제 발생하는 기록이므로(스펙 §3 로그 성격).
pub fn add_checkin(store: &Store, person_id: PersonId, on: NaiveDate, memo: Option<String>) -> StorageResult<()> {
    store.write_tx(|tx| {
        tx.execute(
            "INSERT INTO checkins (id, person_id, checked_on, memo) VALUES (?1,?2,?3,?4)",
            params![domain::Ulid::new().to_string(), id_to_string(&person_id)?,
                date_key(on), memo],
        )?;
        Ok(())
    })
}

/// 마지막 체크인 취소 — (checked_on DESC, id DESC) 최신 1건 삭제.
/// 삭제했으면 `true`, 체크인이 없으면 `false`. 유일한 되돌리기 경로다.
pub fn undo_last_checkin(store: &Store, person_id: PersonId) -> StorageResult<bool> {
    store.write(|conn| {
        let last: Option<String> = conn.query_row(
            "SELECT id FROM checkins WHERE person_id = ?1 ORDER BY checked_on DESC, id DESC LIMIT 1",
            params![id_to_string(&person_id)?], |r| r.get(0)).optional()?;
        match last {
            Some(id) => { conn.execute("DELETE FROM checkins WHERE id = ?1", params![id])?; Ok(true) }
            None => Ok(false),
        }
    })
}

/// 전체 체크인 기록(카드 파생용) — 인물별, 날짜 오래된순.
pub fn checkins(store: &Store) -> StorageResult<Vec<Checkin>> {
    let conn = store.reader()?;
    let sql = format!("SELECT {CHECKIN_COLUMNS} FROM checkins ORDER BY person_id, checked_on");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], row_to_checkin)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

// ── 인물 추가 기념일(v16 person_dates) — 생일 외 연 반복 기념일 ──

fn row_to_person_date(row: &rusqlite::Row<'_>) -> rusqlite::Result<PersonDate> {
    Ok(PersonDate {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        person_id: id_from_string(&row.get::<_, String>(1)?).map_err(row_err)?,
        kind: row.get(2)?,
        date: parse_date(&row.get::<_, String>(3)?).map_err(row_err)?,
    })
}

/// 인물 추가 기념일 추가 — 존재하지 않는 인물은 FK 위반으로 실패한다.
pub fn insert_person_date(store: &Store, pd: &PersonDate) -> StorageResult<()> {
    store.write_tx(|tx| {
        tx.execute(
            "INSERT INTO person_dates (id, person_id, kind, date) VALUES (?1,?2,?3,?4)",
            params![id_to_string(&pd.id)?, id_to_string(&pd.person_id)?, pd.kind, date_key(pd.date)],
        )?;
        Ok(())
    })
}

/// 인물 추가 기념일 삭제 — 행 없어도 조용히 성공한다(되돌리기 아님 — 폼
/// 재입력 경로, 경조사 삭제와 같은 규약).
pub fn delete_person_date(store: &Store, id: PersonDateId) -> StorageResult<()> {
    store.write(|conn| {
        conn.execute("DELETE FROM person_dates WHERE id = ?1", params![id_to_string(&id)?])?;
        Ok(())
    })
}

/// 전체 인물 추가 기념일(카드 파생용) — 인물별, 날짜 오래된순.
pub fn list_person_dates(store: &Store) -> StorageResult<Vec<PersonDate>> {
    let conn = store.reader()?;
    let sql =
        format!("SELECT {PERSON_DATE_COLUMNS} FROM person_dates ORDER BY person_id, date, id");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], row_to_person_date)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// 보관 행 포함 존재 확인 — 가져오기의 체크인 로그 FK 대상 검증용.
/// [`list_people`]은 활성만 돌려주므로 보관된 인물의 로그 복원에도 쓴다.
pub fn person_exists(store: &Store, id: PersonId) -> StorageResult<bool> {
    let conn = store.reader()?;
    let hit: i64 = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM people WHERE id = ?1)",
        params![id_to_string(&id)?],
        |r| r.get(0),
    )?;
    Ok(hit > 0)
}

/// 체크인 로그 복원(가져오기 전용) — **삽입 전용**. id가 이미 있으면 아무
/// 것도 바꾸지 않고 `false`. FK 위반(대상 인물 부재)은 Err — 호출자가
/// `person_exists`로 미리 걸러낸다.
pub fn restore_checkin(store: &Store, checkin: &Checkin) -> StorageResult<bool> {
    store.write_tx(|tx| {
        let n = tx.execute(
            "INSERT INTO checkins (id, person_id, checked_on, memo) \
             VALUES (?1,?2,?3,?4) ON CONFLICT DO NOTHING",
            params![checkin.id, id_to_string(&checkin.person_id)?,
                date_key(checkin.checked_on), checkin.memo],
        )?;
        Ok(n > 0)
    })
}

/// 추가 기념일 복원(가져오기 전용) — [`restore_checkin`]과 같은 삽입 전용
/// 계약. id가 이미 있으면 아무 것도 바꾸지 않고 `false`. FK 위반(대상 인물
/// 부재)은 Err — 호출자가 `person_exists`로 미리 걸러낸다.
pub fn restore_person_date(store: &Store, pd: &PersonDate) -> StorageResult<bool> {
    store.write_tx(|tx| {
        let n = tx.execute(
            "INSERT INTO person_dates (id, person_id, kind, date) \
             VALUES (?1,?2,?3,?4) ON CONFLICT DO NOTHING",
            params![id_to_string(&pd.id)?, id_to_string(&pd.person_id)?,
                pd.kind, date_key(pd.date)],
        )?;
        Ok(n > 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use domain::chrono::NaiveDate;
    use domain::{Gift, GiftDirection, GiftId, PersonId};

    /// db.rs 테스트의 temp_store 패턴 — TempDir를 Store와 함께 반환해
    /// DB 파일이 Store 생존 중 삭제되지 않게 한다.
    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Store::open(dir.path().join("t.db")).expect("open");
        (dir, store)
    }
    fn person(name: &str, cycle: u32) -> Person {
        Person { id: PersonId::generate(), name: name.into(), relation: "가족".into(),
            cycle_days: cycle, memo: None, archived: false, birthday: None, favorite: false }
    }

    #[test]
    fn 체크인_로그_복원은_삽입_전용이다() {
        // 가져오기 복원(v15 fix) — 같은 id는 건드리지 않는다.
        let (_dir, s) = store();
        let p = person("엄마", 7);
        upsert_person(&s, &p).unwrap();
        assert!(person_exists(&s, p.id).unwrap());
        assert!(!person_exists(&s, PersonId::generate()).unwrap());

        let c = Checkin {
            id: "ck-1".into(),
            person_id: p.id,
            checked_on: NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
            memo: Some("통화".into()),
        };
        assert!(restore_checkin(&s, &c).unwrap(), "첫 복원은 삽입");
        // 같은 id 재복원 — 무영향 false.
        let mut changed = c.clone();
        changed.memo = Some("다른 메모".into());
        assert!(!restore_checkin(&s, &changed).unwrap());
        assert_eq!(checkins(&s).unwrap()[0].memo.as_deref(), Some("통화"), "원본 보존");

        // 보관된 인물도 FK 대상이다 — 활성 목록에 없어도 존재 확인은 true.
        set_person_archived(&s, p.id, true).unwrap();
        assert!(person_exists(&s, p.id).unwrap(), "보관 행 포함");
        // 고아 로그 — 대상 인물 부재는 Err(호출자가 사전 검증).
        // 새 id로 시도해야 한다(같은 id면 충돌 무시가 먼저 먹는다).
        let orphan = Checkin { id: "ck-orphan".into(),
            person_id: PersonId::generate(), ..c };
        assert!(restore_checkin(&s, &orphan).is_err(), "FK 위반은 Err");
    }

    #[test]
    fn 기념일과_선물_복원은_삽입_전용이다() {
        // 가져오기 복원(v16) — restore_checkin과 같은 계약: 같은 id 무영향,
        // 고아 FK는 Err.
        let (_dir, s) = store();
        let p = person("엄마", 7);
        upsert_person(&s, &p).unwrap();

        let pd = PersonDate {
            id: PersonDateId::generate(),
            person_id: p.id,
            kind: "결혼기념일".into(),
            date: NaiveDate::from_ymd_opt(2015, 10, 17).unwrap(),
        };
        assert!(restore_person_date(&s, &pd).unwrap(), "첫 복원은 삽입");
        // 같은 id 재복원 — 무영향 false(종류를 바꿔도 기존 행 유지).
        let mut changed = pd.clone();
        changed.kind = "입사일".into();
        assert!(!restore_person_date(&s, &changed).unwrap());
        assert_eq!(list_person_dates(&s).unwrap()[0].kind, "결혼기념일", "원본 보존");

        let g = Gift {
            id: GiftId::generate(),
            person_id: p.id,
            direction: GiftDirection::Received,
            item: "근조화환".into(),
            amount: None,
            on_date: NaiveDate::from_ymd_opt(2026, 9, 20).unwrap(),
            is_idea: false,
        };
        assert!(crate::gift_repository::restore_gift(&s, &g).unwrap(), "첫 복원은 삽입");
        let mut changed_gift = g.clone();
        changed_gift.amount = Some(1);
        assert!(!crate::gift_repository::restore_gift(&s, &changed_gift).unwrap());
        assert_eq!(
            crate::gift_repository::list_gifts(&s).unwrap()[0].amount,
            None,
            "원본 보존"
        );

        // 고아 행 — 대상 인물 부재는 Err(호출자가 사전 검증).
        let orphan_pd = PersonDate { id: PersonDateId::generate(),
            person_id: PersonId::generate(), ..pd };
        assert!(restore_person_date(&s, &orphan_pd).is_err(), "기념일 FK 위반은 Err");
        let orphan_gift = Gift { id: GiftId::generate(),
            person_id: PersonId::generate(), ..g };
        assert!(
            crate::gift_repository::restore_gift(&s, &orphan_gift).is_err(),
            "선물 FK 위반은 Err"
        );
    }

    #[test]
    fn 생일은_null과_날짜를_왕복한다() {
        let (_dir, s) = store();
        // Some — v14 birthday.
        let mut mom = person("엄마", 7);
        mom.birthday = Some(NaiveDate::from_ymd_opt(1960, 5, 5).unwrap());
        upsert_person(&s, &mom).unwrap();
        // None — 미입력(v14 이전 행과 같은 상태).
        let friend = person("친구", 30);
        upsert_person(&s, &friend).unwrap();
        let listed = list_people(&s).unwrap();
        assert_eq!(listed.len(), 2);
        let got_mom = listed.iter().find(|p| p.id == mom.id).unwrap();
        assert_eq!(
            got_mom.birthday,
            Some(NaiveDate::from_ymd_opt(1960, 5, 5).unwrap()),
            "생일은 정본 행과 함께 왕복"
        );
        let got_friend = listed.iter().find(|p| p.id == friend.id).unwrap();
        assert_eq!(got_friend.birthday, None, "NULL은 None — 미입력");

        // 갱신 — 스냅샷 upsert 전체 교체(생일을 지우면 NULL로 돌아간다).
        let mut cleared = mom.clone();
        cleared.birthday = None;
        upsert_person(&s, &cleared).unwrap();
        let got = list_people(&s).unwrap().into_iter().find(|p| p.id == mom.id).unwrap();
        assert_eq!(got.birthday, None, "생일 제거도 왕복된다");
    }

    #[test]
    fn 체크인은_쌓이고_마지막_1건만_취소된다() {
        let (_dir, s) = store();
        let p = person("어머니", 7);
        upsert_person(&s, &p).unwrap();
        let d1 = NaiveDate::from_ymd_opt(2026, 9, 20).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        add_checkin(&s, p.id, d1, Some("통화".into())).unwrap();
        add_checkin(&s, p.id, d2, None).unwrap();
        assert_eq!(checkins(&s).unwrap().len(), 2);
        assert!(undo_last_checkin(&s, p.id).unwrap());
        let left = checkins(&s).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].checked_on, d1, "가장 최근만 삭제");
        assert!(!undo_last_checkin(&s, PersonId::generate()).unwrap(), "대상 없음");
    }

    #[test]
    fn 즐겨찾기는_기본값과_함께_왕복한다() {
        // v16 favorite — column default 0(즐겨찾기 아님), upsert 전체 교체 대상.
        let (_dir, s) = store();
        // 기본 — v16 이전 행과 같은 상태.
        let plain = person("엄마", 7);
        upsert_person(&s, &plain).unwrap();
        // 즐겨찾기 지정.
        let mut starred = person("아빠", 30);
        starred.favorite = true;
        upsert_person(&s, &starred).unwrap();

        let listed = list_people(&s).unwrap();
        let got_plain = listed.iter().find(|p| p.id == plain.id).unwrap();
        let got_starred = listed.iter().find(|p| p.id == starred.id).unwrap();
        assert!(!got_plain.favorite, "기본은 즐겨찾기 아님");
        assert!(got_starred.favorite, "즐겨찾기 왕복");

        // 갱신 — upsert 전체 교체 대상(즐겨찾기 해제도 왕복된다).
        starred.favorite = false;
        upsert_person(&s, &starred).unwrap();
        let got = list_people(&s).unwrap().into_iter().find(|p| p.id == starred.id).unwrap();
        assert!(!got.favorite, "즐겨찾기 해제도 왕복");
    }

    #[test]
    fn 기념일은_쌓이고_삭제되며_인물과_함께_사라진다() {
        // v16 person_dates — insert→list→delete와 FK CASCADE.
        let (_dir, s) = store();
        let p = person("엄마", 7);
        upsert_person(&s, &p).unwrap();

        let wedding = PersonDate {
            id: PersonDateId::generate(),
            person_id: p.id,
            kind: "결혼기념일".into(),
            date: NaiveDate::from_ymd_opt(2015, 10, 17).unwrap(),
        };
        let older = PersonDate {
            id: PersonDateId::generate(),
            person_id: p.id,
            kind: "입사일".into(),
            date: NaiveDate::from_ymd_opt(2005, 3, 2).unwrap(),
        };
        insert_person_date(&s, &wedding).unwrap();
        insert_person_date(&s, &older).unwrap();

        // 목록 — 인물별, 날짜 오래된순(입력 순서와 무관).
        let listed = list_person_dates(&s).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].kind, "입사일", "날짜 오래된순");
        assert_eq!(listed[1].id, wedding.id);
        assert_eq!(listed[1].kind, "결혼기념일");
        assert_eq!(listed[1].date, NaiveDate::from_ymd_opt(2015, 10, 17).unwrap());

        // 삭제 — 대상 1건만 지운다.
        delete_person_date(&s, wedding.id).unwrap();
        let listed = list_person_dates(&s).unwrap();
        assert_eq!(listed.len(), 1, "삭제 후 1건");
        assert_eq!(listed[0].kind, "입사일");
        // 재삭제도 조용히 성공한다(멱등).
        delete_person_date(&s, wedding.id).unwrap();

        // CASCADE — 사람 행을 하드 삭제하면 남은 기념일도 사라진다.
        s.write(|conn| {
            conn.execute(
                "DELETE FROM people WHERE id = ?1",
                params![id_to_string(&p.id)?],
            )?;
            Ok(())
        })
        .unwrap();
        assert!(
            list_person_dates(&s).unwrap().is_empty(),
            "사람 삭제 시 기념일이 CASCADE 삭제된다(foreign_keys=ON)"
        );

        // 유령 인물의 기념일 — FK 위반 거부.
        let orphan = PersonDate {
            id: PersonDateId::generate(),
            person_id: PersonId::generate(),
            kind: "생일 아님".into(),
            date: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
        };
        assert!(insert_person_date(&s, &orphan).is_err(), "FK 위반은 Err");
    }

    #[test]
    fn 인물_목록은_활성만_이름순이고_필드는_왕복한다() {
        let (_dir, s) = store();
        let a = person("김가족", 7);
        let mut b = person("박친구", 30);
        b.relation = "친구".into();
        b.memo = Some("대학 동기".into());
        upsert_person(&s, &b).unwrap();
        upsert_person(&s, &a).unwrap();
        let listed = list_people(&s).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name, "김가족", "이름순");
        let got_b = listed.iter().find(|p| p.id == b.id).unwrap();
        assert_eq!(got_b.relation, "친구");
        assert_eq!(got_b.cycle_days, 30);
        assert_eq!(got_b.memo.as_deref(), Some("대학 동기"));
        // 소프트삭제는 보존된다.
        set_person_archived(&s, b.id, true).unwrap();
        assert_eq!(list_people(&s).unwrap().len(), 1);
        set_person_archived(&s, b.id, false).unwrap();
        assert_eq!(list_people(&s).unwrap().len(), 2);
    }
}
