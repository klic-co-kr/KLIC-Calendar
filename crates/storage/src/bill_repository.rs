//! 납기 리포지토리 — bills/bill_payments 영속화 (v10).
//! 삭제는 archived 소프트삭제(되돌리기 경로). 날짜 TEXT ISO, ID ULID 문자열.

use domain::chrono::NaiveDate;
use domain::{Bill, BillId, BillPayment};
use rusqlite::params;

use crate::db::Store;
use crate::encoding::{date_key, id_from_string, id_to_string, parse_date, row_err};
use crate::error::{StorageError, StorageResult};

const BILL_COLUMNS: &str = "id, name, due_day, amount_hint, memo, archived, tracked_on";
const PAYMENT_COLUMNS: &str = "id, bill_id, period, paid_on, amount";

fn row_to_bill(row: &rusqlite::Row<'_>) -> rusqlite::Result<Bill> {
    Ok(Bill {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        name: row.get(1)?,
        due_day: row.get::<_, i64>(2)? as u8,
        amount_hint: row.get(3)?,
        memo: row.get(4)?,
        archived: row.get::<_, i64>(5)? != 0,
        // NULL = 추적 시작일 제한 없음(무제한 룩백 — v11 규약).
        tracked_on: row
            .get::<_, Option<String>>(6)?
            .map(|s| parse_date(&s))
            .transpose()
            .map_err(row_err)?,
    })
}

fn row_to_payment(row: &rusqlite::Row<'_>) -> rusqlite::Result<BillPayment> {
    Ok(BillPayment {
        id: row.get(0)?,
        bill_id: id_from_string(&row.get::<_, String>(1)?).map_err(row_err)?,
        period: row.get(2)?,
        paid_on: parse_date(&row.get::<_, String>(3)?).map_err(row_err)?,
        amount: row.get(4)?,
    })
}

pub fn upsert(store: &Store, bill: &Bill) -> StorageResult<()> {
    store.write_tx(|tx| {
        tx.execute(
            "INSERT INTO bills (id, name, due_day, amount_hint, memo, archived, tracked_on) \
             VALUES (?1,?2,?3,?4,?5,?6,?7) \
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, due_day=excluded.due_day, \
                amount_hint=excluded.amount_hint, memo=excluded.memo, archived=excluded.archived, \
                tracked_on=excluded.tracked_on",
            params![id_to_string(&bill.id)?, bill.name, bill.due_day as i64,
                bill.amount_hint, bill.memo, bill.archived as i64,
                bill.tracked_on.map(date_key)],
        )?;
        Ok(())
    })
}

/// 활성(미보관) 납기 목록 — 이름순.
pub fn list(store: &Store) -> StorageResult<Vec<Bill>> {
    let conn = store.reader()?;
    let sql = format!("SELECT {BILL_COLUMNS} FROM bills WHERE archived = 0 ORDER BY name");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], row_to_bill)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

pub fn set_archived(store: &Store, id: BillId, archived: bool) -> StorageResult<()> {
    store.write(|conn| {
        conn.execute("UPDATE bills SET archived = ?2 WHERE id = ?1",
            params![id_to_string(&id)?, archived as i64])?;
        Ok(())
    })
}

/// 완납 기록 — (bill_id, period) UNIQUE 위반은 에러로 승격(중복 완납 차단).
pub fn pay(store: &Store, bill_id: BillId, period: &str, paid_on: NaiveDate, amount: Option<i64>) -> StorageResult<()> {
    store.write_tx(|tx| {
        tx.execute(
            "INSERT INTO bill_payments (id, bill_id, period, paid_on, amount) VALUES (?1,?2,?3,?4,?5)",
            params![domain::Ulid::new().to_string(), id_to_string(&bill_id)?, period,
                date_key(paid_on), amount],
        )?;
        Ok(())
    })
}

/// 완납 해제 — 해당 기간 행 삭제. 행 없어도 조용히 성공.
pub fn unpay(store: &Store, bill_id: BillId, period: &str) -> StorageResult<()> {
    store.write(|conn| {
        conn.execute("DELETE FROM bill_payments WHERE bill_id = ?1 AND period = ?2",
            params![id_to_string(&bill_id)?, period])?;
        Ok(())
    })
}

/// 전체 완납 기록(과거 포함 — 누적 미납 카운트·카드 파생용). 기간순.
pub fn payments(store: &Store) -> StorageResult<Vec<BillPayment>> {
    let conn = store.reader()?;
    let sql = format!("SELECT {PAYMENT_COLUMNS} FROM bill_payments ORDER BY period");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], row_to_payment)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// 특정 납기의 완납 기록(전체 기간 — 카드 상세용). 기간순.
pub fn payment_for(store: &Store, bill_id: BillId) -> StorageResult<Vec<BillPayment>> {
    let conn = store.reader()?;
    let sql = format!("SELECT {PAYMENT_COLUMNS} FROM bill_payments WHERE bill_id = ?1 ORDER BY period");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![id_to_string(&bill_id)?], row_to_payment)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// 보관 행 포함 존재 확인 — 가져오기의 완납 로그 FK 대상 검증용. [`list`]는
/// 활성(미보관)만 돌려주므로 보관된 납기의 로그 복원에도 쓴다.
pub fn bill_exists(store: &Store, id: BillId) -> StorageResult<bool> {
    let conn = store.reader()?;
    let hit: i64 = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM bills WHERE id = ?1)",
        params![id_to_string(&id)?],
        |r| r.get(0),
    )?;
    Ok(hit > 0)
}

/// 완납 로그 복원(가져오기 전용) — **삽입 전용**. id가 이미 있으면(같은
/// (bill_id, period) 유니크 충돌도 같다) 아무 것도 바꾸지 않고 `false` —
/// 기존 기록은 덮어쓰지 않는다는 것이 복원의 전부다. FK 위반(대상 납기
/// 부재)은 Err — 호출자(가져오기)가 `bill_exists`로 미리 걸러낸다.
pub fn restore_payment(store: &Store, payment: &BillPayment) -> StorageResult<bool> {
    store.write_tx(|tx| {
        let n = tx.execute(
            "INSERT INTO bill_payments (id, bill_id, period, paid_on, amount) \
             VALUES (?1,?2,?3,?4,?5) ON CONFLICT DO NOTHING",
            params![payment.id, id_to_string(&payment.bill_id)?, payment.period,
                date_key(payment.paid_on), payment.amount],
        )?;
        Ok(n > 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use domain::chrono::NaiveDate;
    use domain::{Bill, BillId};

    /// db.rs 테스트의 temp_store 패턴 — TempDir를 Store와 함께 반환해
    /// DB 파일이 Store 생존 중 삭제되지 않게 한다.
    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Store::open(dir.path().join("t.db")).expect("open");
        (dir, store)
    }
    fn bill(name: &str, due_day: u8) -> Bill {
        Bill { id: BillId::generate(), name: name.into(), due_day,
            amount_hint: Some(50_000), memo: None, archived: false, tracked_on: None }
    }

    #[test]
    fn 로그_복원은_삽입_전용이다() {
        // 가져오기 복원(v15 fix) — 같은 id는 건드리지 않는다.
        let (_dir, s) = store();
        let b = bill("전기", 25);
        upsert(&s, &b).unwrap();
        assert!(bill_exists(&s, b.id).unwrap(), "존재 확인 — 활성 행");
        assert!(!bill_exists(&s, BillId::generate()).unwrap(), "없는 행은 false");

        let p = BillPayment {
            id: "pay-1".into(),
            bill_id: b.id,
            period: "2026-10".into(),
            paid_on: NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(),
            amount: Some(48_700),
        };
        // 삽입 — 처음엔 true.
        assert!(restore_payment(&s, &p).unwrap());
        // 같은 id 재복원 — 무영향 false(금액이 바뀌어도 기존 기록 유지).
        let mut changed = p.clone();
        changed.amount = Some(1);
        assert!(!restore_payment(&s, &changed).unwrap(), "기존 id는 덮어쓰지 않는다");
        assert_eq!(payments(&s).unwrap()[0].amount, Some(48_700), "원본 보존");

        // 다른 id·같은 (bill_id, period) — 유니크 충돌도 무영향 false.
        let dup = BillPayment { id: "pay-2".into(), ..p.clone() };
        assert!(!restore_payment(&s, &dup).unwrap(), "기간 유니크 충돌은 삽입 없음");
        assert_eq!(payments(&s).unwrap().len(), 1);

        // 보관 행도 FK 대상이다 — 활성 목록에는 안 보여도 존재 확인은 true.
        set_archived(&s, b.id, true).unwrap();
        assert!(bill_exists(&s, b.id).unwrap(), "보관 행 포함");
        // 고아 로그 — 대상 납기 부재는 Err(호출자가 사전 검증으로 걸러낸다).
        // 새 id로 시도해야 한다(같은 id면 충돌 무시가 먼저 먹는다).
        let orphan = BillPayment { id: "orphan-pay".into(),
            bill_id: BillId::generate(), ..p };
        assert!(restore_payment(&s, &orphan).is_err(), "FK 위반은 Err");
    }

    #[test]
    fn v10은_생활_테이블_5종을_만든다() {
        let (_dir, s) = store();
        let names: Vec<String> = {
            let conn = s.reader().expect("r");
            let mut stmt = conn.prepare(
                "SELECT name FROM sqlite_master WHERE type='table' ORDER BY name").unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).unwrap();
            rows.collect::<Result<Vec<_>, _>>().unwrap()
        };
        for t in ["people", "checkins", "bills", "bill_payments", "subscriptions"] {
            assert!(names.iter().any(|n| n == t), "테이블 누락: {t}");
        }
    }

    #[test]
    fn 완납은_기간_유니크다_중복_거부() {
        let (_dir, s) = store();
        let b = bill("전기", 25);
        upsert(&s, &b).unwrap();
        pay(&s, b.id, "2026-10", NaiveDate::from_ymd_opt(2026, 10, 20).unwrap(), Some(48_700)).unwrap();
        // 같은 기간 재완납 → UNIQUE 위반 에러
        assert!(pay(&s, b.id, "2026-10", NaiveDate::from_ymd_opt(2026, 10, 21).unwrap(), None).is_err());
        unpay(&s, b.id, "2026-10").unwrap();
        // 해제 후 재완납은 성립
        pay(&s, b.id, "2026-10", NaiveDate::from_ymd_opt(2026, 10, 22).unwrap(), None).unwrap();
        assert_eq!(payments(&s).unwrap().len(), 1);
    }

    #[test]
    fn 목록은_활성만_소프트삭제는_보존() {
        let (_dir, s) = store();
        upsert(&s, &bill("가스", 15)).unwrap();
        let b2 = bill("관리비", 1);
        upsert(&s, &b2).unwrap();
        set_archived(&s, b2.id, true).unwrap();
        let listed = list(&s).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "가스");
        // 원복
        set_archived(&s, b2.id, false).unwrap();
        assert_eq!(list(&s).unwrap().len(), 2);
    }

    #[test]
    fn 완납_기록의_id와_날짜는_왕복한다() {
        let (_dir, s) = store();
        let b = bill("인터넷", 5);
        upsert(&s, &b).unwrap();
        let paid = NaiveDate::from_ymd_opt(2026, 10, 3).unwrap();
        pay(&s, b.id, "2026-10", paid, Some(20_500)).unwrap();
        let got = payment_for(&s, b.id).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].bill_id, b.id);
        assert_eq!(got[0].period, "2026-10");
        assert_eq!(got[0].paid_on, paid);
        assert_eq!(got[0].amount, Some(20_500));
        assert!(payments(&s).iter().all(|r| r.iter().any(|p| p.id == got[0].id)));
    }

    #[test]
    fn 추적_시작일은_왕복하고_null은_none으로_돌아온다() {
        let (_dir, s) = store();
        // Some — 날짜 왕복(v11 tracked_on).
        let mut b = bill("전기", 25);
        b.tracked_on = Some(NaiveDate::from_ymd_opt(2026, 10, 4).unwrap());
        upsert(&s, &b).unwrap();
        let got = list(&s).unwrap();
        assert_eq!(got[0].tracked_on, Some(NaiveDate::from_ymd_opt(2026, 10, 4).unwrap()));

        // None — NULL 저장, None으로 돌아온다(무제한 룩백 규약).
        let c = bill("가스", 15);
        upsert(&s, &c).unwrap();
        let got = list(&s).unwrap();
        assert_eq!(got.iter().find(|x| x.id == c.id).unwrap().tracked_on, None);

        // 수정 upsert — 기존 tracked_on을 덮어쓴다(스냅샷 upsert 계약).
        let mut b2 = b.clone();
        b2.tracked_on = Some(NaiveDate::from_ymd_opt(2026, 9, 1).unwrap());
        upsert(&s, &b2).unwrap();
        let got = list(&s).unwrap();
        assert_eq!(got.iter().find(|x| x.id == b.id).unwrap().tracked_on, Some(NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()));
    }
}
