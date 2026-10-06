//! 구독 리포지토리 — subscriptions 영속화 (v10).
//! archived 개념이 없다 — status("active"|"paused"|"cancelled")가 상태 관리
//! 자체다(domain::status_str 단일 출처). next_due는 저장하지 않는다 —
//! anchor_on에서 파생한다(domain Subscription::next_due).

use domain::chrono::NaiveDate;
use domain::{
    status_from_str, status_str, SubCycle, SubPayment, SubStatus, Subscription, SubscriptionId,
};
use rusqlite::params;

use crate::db::Store;
use crate::encoding::{date_key, id_from_string, id_to_string, parse_date, row_err};
use crate::error::{StorageError, StorageResult};

const SUB_COLUMNS: &str =
    "id, name, amount, cycle, anchor_on, status, started_on, cancelled_on, memo, icon, trial_end, category, paused_until, sort_order";

fn cycle_str(c: SubCycle) -> &'static str {
    match c {
        SubCycle::Monthly => "monthly",
        SubCycle::Yearly => "yearly",
    }
}

fn cycle_from_str(s: &str) -> Option<SubCycle> {
    match s {
        "monthly" => Some(SubCycle::Monthly),
        "yearly" => Some(SubCycle::Yearly),
        _ => None,
    }
}

fn enum_row_err(ty: &'static str, value: String) -> rusqlite::Error {
    row_err(StorageError::InvalidEnum { ty, value })
}

fn row_to_subscription(row: &rusqlite::Row<'_>) -> rusqlite::Result<Subscription> {
    let cycle_raw = row.get::<_, String>(3)?;
    let status_raw = row.get::<_, String>(5)?;
    Ok(Subscription {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        name: row.get(1)?,
        amount: row.get(2)?,
        cycle: cycle_from_str(&cycle_raw)
            .ok_or_else(|| enum_row_err("sub_cycle", cycle_raw))?,
        anchor_on: parse_date(&row.get::<_, String>(4)?).map_err(row_err)?,
        status: status_from_str(&status_raw)
            .ok_or_else(|| enum_row_err("sub_status", status_raw))?,
        started_on: row
            .get::<_, Option<String>>(6)?
            .map(|d| parse_date(&d))
            .transpose()
            .map_err(row_err)?,
        cancelled_on: row
            .get::<_, Option<String>>(7)?
            .map(|d| parse_date(&d))
            .transpose()
            .map_err(row_err)?,
        memo: row.get(8)?,
        icon: row.get(9)?,
        trial_end: row
            .get::<_, Option<String>>(10)?
            .map(|d| parse_date(&d))
            .transpose()
            .map_err(row_err)?,
        category: row.get(11)?,
        paused_until: row
            .get::<_, Option<String>>(12)?
            .map(|d| parse_date(&d))
            .transpose()
            .map_err(row_err)?,
        sort_order: row.get(13)?,
    })
}

pub fn upsert_subscription(store: &Store, sub: &Subscription) -> StorageResult<()> {
    store.write_tx(|tx| {
        tx.execute(
            "INSERT INTO subscriptions (id, name, amount, cycle, anchor_on, status, \
                started_on, cancelled_on, memo, icon, trial_end, category, \
                paused_until, sort_order) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14) \
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, amount=excluded.amount, \
                cycle=excluded.cycle, anchor_on=excluded.anchor_on, status=excluded.status, \
                started_on=excluded.started_on, cancelled_on=excluded.cancelled_on, \
                memo=excluded.memo, icon=excluded.icon, trial_end=excluded.trial_end, \
                category=excluded.category, paused_until=excluded.paused_until, \
                sort_order=excluded.sort_order",
            params![id_to_string(&sub.id)?, sub.name, sub.amount, cycle_str(sub.cycle),
                date_key(sub.anchor_on), status_str(sub.status),
                sub.started_on.map(date_key), sub.cancelled_on.map(date_key), sub.memo,
                sub.icon, sub.trial_end.map(date_key), sub.category,
                sub.paused_until.map(date_key), sub.sort_order],
        )?;
        Ok(())
    })
}

/// 구독 목록 — 수동 순서(sort_order) 우선, 같으면 이름순. Cancelled도 남는다
/// (status가 상태 관리 자체).
pub fn list_subscriptions(store: &Store) -> StorageResult<Vec<Subscription>> {
    let conn = store.reader()?;
    let sql = format!("SELECT {SUB_COLUMNS} FROM subscriptions ORDER BY sort_order, name");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], row_to_subscription)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// 상태 전환 — Cancelled 전환 시 `at`(해지일)을 함께 기록한다. **재개 예정일은
/// 항상 함께 비운다**(`paused_until = NULL`) — 이 경로는 재개일 의미가 없는
/// 상태 전환(해지·복귀·토글 정지)의 통로다. 해지→복귀 후 재개일이 남으면 다음
/// 정지 때 사용자가 고르지 않은 옛 날짜가 배지에 붙는다. 재개일을 기록·지우는
/// 경로는 [`set_sub_paused`] 하나뿐이다(단일 출처).
pub fn set_subscription_status(store: &Store, id: SubscriptionId, status: SubStatus,
    at: Option<NaiveDate>) -> StorageResult<()> {
    store.write(|conn| {
        conn.execute(
            "UPDATE subscriptions SET status = ?2, cancelled_on = ?3, paused_until = NULL \
             WHERE id = ?1",
            params![id_to_string(&id)?, status_str(status), at.map(date_key)],
        )?;
        Ok(())
    })
}

/// 일시중지 진입·복귀(v16) — paused=true면 상태를 paused로 바꾸고 재개 예정일
/// (`until`, None 허용 — 재개 미정)을 저장하고, false면 active로 돌리며 재개
/// 예정일을 함께 지운다. **Cancelled 행은 가드한다** — `status != 'cancelled'`
/// 조건으로 해지 구독은 상태를 덮어쓰지 않고 무변화 `false`를 돌려준다(해지는
/// 해지일을 동반하는 정식 종료라 일시중지 경로가 뒤집을 대상이 아니다). 행이
/// 없어도 false — 호출자(유스케이스)가 NotFound로 승격한다.
pub fn set_sub_paused(
    store: &Store,
    id: SubscriptionId,
    paused: bool,
    until: Option<NaiveDate>,
) -> StorageResult<bool> {
    let (status, until) = if paused {
        (SubStatus::Paused, until)
    } else {
        (SubStatus::Active, None)
    };
    store.write(|conn| {
        let n = conn.execute(
            "UPDATE subscriptions SET status = ?2, paused_until = ?3 \
             WHERE id = ?1 AND status != 'cancelled'",
            params![id_to_string(&id)?, status_str(status), until.map(date_key)],
        )?;
        Ok(n > 0)
    })
}

/// 수동 정렬 일괄 기록(v16) — `ordered` 순서대로 0부터 인덱스를 sort_order에
/// 기록한다. 목록에 없는 행은 기존값을 보존한다(지정분만 다시 매긴다).
pub fn set_subscription_sort_orders(store: &Store, ordered: &[SubscriptionId]) -> StorageResult<()> {
    store.write_tx(|tx| {
        for (i, id) in ordered.iter().enumerate() {
            tx.execute(
                "UPDATE subscriptions SET sort_order = ?2 WHERE id = ?1",
                params![id_to_string(&id)?, i as i32],
            )?;
        }
        Ok(())
    })
}

// ── 구독 결제 이력(v14 sub_payments) — append-only 로그 ──

const SUB_PAYMENT_COLUMNS: &str = "id, sub_id, paid_on, amount";

fn row_to_sub_payment(row: &rusqlite::Row<'_>) -> rusqlite::Result<SubPayment> {
    Ok(SubPayment {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        sub_id: id_from_string(&row.get::<_, String>(1)?).map_err(row_err)?,
        paid_on: parse_date(&row.get::<_, String>(2)?).map_err(row_err)?,
        amount: row.get(3)?,
    })
}

/// 구독 결제 기록 추가 — append-only. next_due 등 정본 상태는 건드리지
/// 않는다(앵커 파생 유지). 존재하지 않는 구독은 FK 위반으로 실패한다.
pub fn insert_sub_payment(
    store: &Store,
    sub_id: SubscriptionId,
    paid_on: NaiveDate,
    amount: i64,
) -> StorageResult<()> {
    store.write_tx(|tx| {
        tx.execute(
            "INSERT INTO sub_payments (id, sub_id, paid_on, amount) VALUES (?1,?2,?3,?4)",
            params![id_to_string(&domain::SubPaymentId::generate())?,
                id_to_string(&sub_id)?, date_key(paid_on), amount],
        )?;
        Ok(())
    })
}

/// 구독 1개의 결제 이력 — 날짜 오래된순, 같은 날짜는 id 순(ULID 발급 순서,
/// 결정적). (sub_id, paid_on) 인덱스가 그대로 쓰인다.
pub fn list_sub_payments_for(
    store: &Store,
    sub_id: SubscriptionId,
) -> StorageResult<Vec<SubPayment>> {
    let conn = store.reader()?;
    let sql = format!(
        "SELECT {SUB_PAYMENT_COLUMNS} FROM sub_payments WHERE sub_id = ?1 ORDER BY paid_on, id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![id_to_string(&sub_id)?], row_to_sub_payment)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// 전체 결제 기록(카드 파생용) — 구독별 묶음, 그 안에서 날짜 오래된순.
pub fn list_all_sub_payments(store: &Store) -> StorageResult<Vec<SubPayment>> {
    let conn = store.reader()?;
    let sql = format!(
        "SELECT {SUB_PAYMENT_COLUMNS} FROM sub_payments ORDER BY sub_id, paid_on, id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], row_to_sub_payment)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// 존재 확인 — 가져오기의 결제 로그 FK 대상 검증용(Cancelled 포함 — 목록과
/// 같은 범위, archived 개념은 없다).
pub fn subscription_exists(store: &Store, id: SubscriptionId) -> StorageResult<bool> {
    let conn = store.reader()?;
    let hit: i64 = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM subscriptions WHERE id = ?1)",
        params![id_to_string(&id)?],
        |r| r.get(0),
    )?;
    Ok(hit > 0)
}

/// 결제 로그 복원(가져오기 전용) — **삽입 전용**. id가 이미 있으면 아무 것도
/// 바꾸지 않고 `false`(append-only 로그의 복원은 새 id만 넣는다). FK 위반은
/// Err — 호출자가 `subscription_exists`로 미리 걸러낸다.
pub fn restore_sub_payment(store: &Store, payment: &SubPayment) -> StorageResult<bool> {
    store.write_tx(|tx| {
        let n = tx.execute(
            "INSERT INTO sub_payments (id, sub_id, paid_on, amount) \
             VALUES (?1,?2,?3,?4) ON CONFLICT DO NOTHING",
            params![id_to_string(&payment.id)?, id_to_string(&payment.sub_id)?,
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
    use domain::SubscriptionId;

    /// db.rs 테스트의 temp_store 패턴 — TempDir를 Store와 함께 반환해
    /// DB 파일이 Store 생존 중 삭제되지 않게 한다.
    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Store::open(dir.path().join("t.db")).expect("open");
        (dir, store)
    }
    fn sub(name: &str, cycle: SubCycle) -> Subscription {
        Subscription { id: SubscriptionId::generate(), name: name.into(), amount: 9_900,
            cycle, anchor_on: NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
            status: SubStatus::Active, started_on: None, cancelled_on: None, memo: None,
            icon: None, trial_end: None, category: None, paused_until: None, sort_order: 0 }
    }

    #[test]
    fn 구독은_이름순으로_조회되고_상태_전환이_보존된다() {
        let (_dir, s) = store();
        let a = sub("넷플릭스", SubCycle::Monthly);
        let b = sub("아이클라우드", SubCycle::Yearly);
        upsert_subscription(&s, &b).unwrap();
        upsert_subscription(&s, &a).unwrap();
        let listed = list_subscriptions(&s).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].name, "넷플릭스", "이름순");
        // 필드 왕복 — 월간·연간 주기와 앵커 포함.
        let got_a = listed.iter().find(|x| x.id == a.id).unwrap();
        assert_eq!(got_a.amount, 9_900);
        assert_eq!(got_a.cycle, SubCycle::Monthly);
        assert_eq!(got_a.anchor_on, a.anchor_on);
        assert_eq!(got_a.status, SubStatus::Active);
        assert_eq!(listed.iter().find(|x| x.id == b.id).unwrap().cycle, SubCycle::Yearly);
        // 상태 전환 — 해지일 기록. 목록에서 사라지지 않는다(archived 개념 없음).
        let at = NaiveDate::from_ymd_opt(2026, 10, 4).unwrap();
        set_subscription_status(&s, a.id, SubStatus::Cancelled, Some(at)).unwrap();
        let listed = list_subscriptions(&s).unwrap();
        assert_eq!(listed.len(), 2, "cancelled도 목록에 남는다");
        let got = listed.iter().find(|x| x.id == a.id).unwrap();
        assert_eq!(got.status, SubStatus::Cancelled);
        assert_eq!(got.cancelled_on, Some(at));
        assert_eq!(listed.iter().find(|x| x.id == b.id).unwrap().status, SubStatus::Active, "다른 행 무영향");
    }

    #[test]
    fn 구독_갱신은_기존_행을_덮어쓴다() {
        let (_dir, s) = store();
        let mut a = sub("넷플릭스", SubCycle::Monthly);
        upsert_subscription(&s, &a).unwrap();
        a.amount = 13_500;
        a.memo = Some("가족 요금제".into());
        upsert_subscription(&s, &a).unwrap();
        let listed = list_subscriptions(&s).unwrap();
        assert_eq!(listed.len(), 1, "id 기준 갱신 — 중복 행 없음");
        assert_eq!(listed[0].amount, 13_500);
        assert_eq!(listed[0].memo.as_deref(), Some("가족 요금제"));
    }

    #[test]
    fn 아이콘은_null과_프리셋_키를_왕복한다() {
        let (_dir, s) = store();
        // None — 직접 입력(v12 이전 행과 같은 상태).
        let plain = sub("헬스장", SubCycle::Monthly);
        upsert_subscription(&s, &plain).unwrap();
        // Some — 프리셋 기업 키.
        let mut preset = sub("유튜브 프리미엄 · 패밀리", SubCycle::Monthly);
        preset.icon = Some("youtube".into());
        upsert_subscription(&s, &preset).unwrap();

        let listed = list_subscriptions(&s).unwrap();
        let got_plain = listed.iter().find(|x| x.id == plain.id).unwrap();
        let got_preset = listed.iter().find(|x| x.id == preset.id).unwrap();
        assert_eq!(got_plain.icon, None, "NULL — 직접 입력은 아이콘 없음");
        assert_eq!(got_preset.icon.as_deref(), Some("youtube"), "프리셋 키 왕복");

        // 갱신 — 아이콘도 upsert 전체 교체 대상(지우면 NULL로 돌아간다).
        preset.icon = None;
        upsert_subscription(&s, &preset).unwrap();
        let listed = list_subscriptions(&s).unwrap();
        let got = listed.iter().find(|x| x.id == preset.id).unwrap();
        assert_eq!(got.icon, None, "아이콘 제거도 왕복된다");
    }

    #[test]
    fn 일시중지_진입과_복귀는_상태와_재개일을_함께_바꾼다() {
        // v16 set_sub_paused — 진입(status=paused + until 저장)/복귀
        // (status=active + until NULL) 왕복.
        let (_dir, s) = store();
        let a = sub("넷플릭스", SubCycle::Monthly);
        upsert_subscription(&s, &a).unwrap();

        // 진입 — Paused + 재개 예정일.
        let until = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        set_sub_paused(&s, a.id, true, Some(until)).unwrap();
        let got = list_subscriptions(&s).unwrap().into_iter().find(|x| x.id == a.id).unwrap();
        assert_eq!(got.status, SubStatus::Paused, "진입은 상태를 paused로");
        assert_eq!(got.paused_until, Some(until), "재개 예정일이 함께 저장된다");

        // 복귀 — Active + 재개 예정일 제거.
        set_sub_paused(&s, a.id, false, None).unwrap();
        let got = list_subscriptions(&s).unwrap().into_iter().find(|x| x.id == a.id).unwrap();
        assert_eq!(got.status, SubStatus::Active, "복귀는 상태를 active로");
        assert_eq!(got.paused_until, None, "재개 예정일은 함께 제거된다");

        // 무기한 일시중지 — until None으로 진입도 유효한 상태다(재개 미정).
        set_sub_paused(&s, a.id, true, None).unwrap();
        let got = list_subscriptions(&s).unwrap().into_iter().find(|x| x.id == a.id).unwrap();
        assert_eq!(got.status, SubStatus::Paused, "재개일 없는 일시중지도 유효");
        assert_eq!(got.paused_until, None);

        // 다른 행 무영향.
        let b = sub("아이클라우드", SubCycle::Yearly);
        upsert_subscription(&s, &b).unwrap();
        set_sub_paused(&s, a.id, false, None).unwrap();
        let got_b = list_subscriptions(&s).unwrap().into_iter().find(|x| x.id == b.id).unwrap();
        assert_eq!(got_b.status, SubStatus::Active, "다른 행은 그대로");
    }

    #[test]
    fn 상태_전환은_재개_예정일을_비운다() {
        // 상태 전환 경로(해지·복귀·토글 정지)는 재개일 의미가 없다 — 재개일이
        // 남으면 복귀 후 다음 정지 때 옛 날짜 배지가 붙는다(회귀). 재개일의
        // 기록·제거는 set_sub_paused 단일 출처다.
        let (_dir, s) = store();
        let a = sub("넷플릭스", SubCycle::Monthly);
        upsert_subscription(&s, &a).unwrap();

        // 재개일 있는 일시중지 → 해지 — 재개일 잔존 없음, 해지일 기록.
        let until = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let at = NaiveDate::from_ymd_opt(2026, 10, 4).unwrap();
        set_sub_paused(&s, a.id, true, Some(until)).unwrap();
        set_subscription_status(&s, a.id, SubStatus::Cancelled, Some(at)).unwrap();
        let got = list_subscriptions(&s).unwrap().into_iter().find(|x| x.id == a.id).unwrap();
        assert_eq!(got.status, SubStatus::Cancelled);
        assert_eq!(got.cancelled_on, Some(at), "해지일 기록은 유지");
        assert_eq!(got.paused_until, None, "해지 전환도 재개일을 비운다");

        // 복귀(해지→Active) — 재개일은 여전히 없다(새 시작).
        set_subscription_status(&s, a.id, SubStatus::Active, None).unwrap();
        let got = list_subscriptions(&s).unwrap().into_iter().find(|x| x.id == a.id).unwrap();
        assert_eq!(got.status, SubStatus::Active);
        assert_eq!(got.cancelled_on, None, "복귀는 해지일을 지운다");
        assert_eq!(got.paused_until, None, "복귀 후 재개일 잔존 없음");

        // 토글 정지 경로(Active→Paused)도 같은 규약 — 재개일 없는 일시중지.
        set_sub_paused(&s, a.id, true, Some(until)).unwrap();
        set_subscription_status(&s, a.id, SubStatus::Paused, None).unwrap();
        let got = list_subscriptions(&s).unwrap().into_iter().find(|x| x.id == a.id).unwrap();
        assert_eq!(got.status, SubStatus::Paused);
        assert_eq!(got.paused_until, None, "상태 전환으로 든 정지는 무기한이다");
    }

    #[test]
    fn 취소된_구독은_일시중지_시도에_무변화다() {
        // set_sub_paused Cancelled 가드 — 해지 행은 상태·재개일·해지일이 그대로
        // 남고 무변화 false다(해지는 일시중지 경로가 뒤집을 대상이 아니다).
        let (_dir, s) = store();
        let mut a = sub("넷플릭스", SubCycle::Monthly);
        upsert_subscription(&s, &a).unwrap();
        let at = NaiveDate::from_ymd_opt(2026, 10, 4).unwrap();
        set_subscription_status(&s, a.id, SubStatus::Cancelled, Some(at)).unwrap();

        // 정지 시도 — 무변화 false.
        let until = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        assert!(!set_sub_paused(&s, a.id, true, Some(until)).unwrap(), "해지 행 정지 거부");
        // 복귀 시도도 같은 가드다.
        assert!(!set_sub_paused(&s, a.id, false, None).unwrap(), "해지 행 복귀도 거부");

        let got = list_subscriptions(&s).unwrap().into_iter().find(|x| x.id == a.id).unwrap();
        assert_eq!(got.status, SubStatus::Cancelled, "상태는 해지 그대로");
        assert_eq!(got.paused_until, None, "재개 예정일이 새겨지지 않는다");
        assert_eq!(got.cancelled_on, Some(at), "해지일 보존");

        // 활성 행은 같은 호출로 여전히 정지된다(가드가 무해함 확인).
        let b = sub("아이클라우드", SubCycle::Yearly);
        upsert_subscription(&s, &b).unwrap();
        assert!(set_sub_paused(&s, b.id, true, Some(until)).unwrap(), "활성 행은 정지 성공");
        // 유령 id — 행이 없어도 false(Err 아님).
        assert!(!set_sub_paused(&s, SubscriptionId::generate(), true, Some(until)).unwrap());
    }

    #[test]
    fn 정렬_키는_일괄_기록되고_목록_순서를_바꾼다() {
        // v16 set_subscription_sort_orders — 인덱스를 sort_order로 일괄 기록하고
        // 목록은 sort_order 오름차순(같으면 이름순)으로 돌아온다.
        let (_dir, s) = store();
        let a = sub("넷플릭스", SubCycle::Monthly);
        let b = sub("아이클라우드", SubCycle::Yearly);
        let c = sub("헬스장", SubCycle::Monthly);
        // 이름순 정렬 확인용 — 기본 sort_order 0이면 이름순이다.
        upsert_subscription(&s, &b).unwrap();
        upsert_subscription(&s, &c).unwrap();
        upsert_subscription(&s, &a).unwrap();
        let listed = list_subscriptions(&s).unwrap();
        let names: Vec<_> = listed.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, vec!["넷플릭스", "아이클라우드", "헬스장"], "미정렬이면 이름순");

        // 재정렬 — 헬스장 → 넷플릭스 → 아이클라우드 순으로.
        set_subscription_sort_orders(&s, &[c.id, a.id, b.id]).unwrap();
        let listed = list_subscriptions(&s).unwrap();
        let names: Vec<_> = listed.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, vec!["헬스장", "넷플릭스", "아이클라우드"], "sort_order 오름차순");
        assert_eq!(listed[0].sort_order, 0, "인덱스 0부터 기록");
        assert_eq!(listed[1].sort_order, 1);
        assert_eq!(listed[2].sort_order, 2);

        // 부분 목록 — 목록에 없는 구독은 기존 sort_order를 보존한다(일괄 기록은
        // 지정된 행만 바꾼다). c는 첫 재정렬에서 받은 0을 그대로 둔다.
        set_subscription_sort_orders(&s, &[b.id, a.id]).unwrap();
        let listed = list_subscriptions(&s).unwrap();
        let got_c = listed.iter().find(|x| x.id == c.id).unwrap();
        assert_eq!(got_c.sort_order, 0, "목록에 없던 행은 기존값 보존");
        // 지정분 b=0·a=1 — c(0)와 b(0)는 동률이라 이름순이 앞선다.
        assert_eq!(listed[0].name, "아이클라우드", "동률(sort_order 0)은 이름순");
        assert_eq!(listed[1].name, "헬스장");
        assert_eq!(listed[2].name, "넷플릭스", "지정분(1)은 동률 뒤");
    }

    #[test]
    fn 체험_종료일과_카테고리는_null과_값을_왕복한다() {
        // v15 — trial_end(ISO 날짜)·category(불투명 문자열) 컬럼.
        let (_dir, s) = store();
        // 둘 다 None — 미입력(v15 이전 행과 같은 상태).
        let plain = sub("헬스장", SubCycle::Monthly);
        upsert_subscription(&s, &plain).unwrap();
        // 둘 다 Some — 체험 중·카테고리 지정.
        let mut trialing = sub("넷플릭스", SubCycle::Monthly);
        trialing.trial_end = Some(NaiveDate::from_ymd_opt(2026, 10, 20).unwrap());
        trialing.category = Some("video".into());
        upsert_subscription(&s, &trialing).unwrap();

        let listed = list_subscriptions(&s).unwrap();
        let got_plain = listed.iter().find(|x| x.id == plain.id).unwrap();
        let got_trial = listed.iter().find(|x| x.id == trialing.id).unwrap();
        assert_eq!(got_plain.trial_end, None, "NULL — 체험 없음");
        assert_eq!(got_plain.category, None, "NULL — 미분류");
        assert_eq!(
            got_trial.trial_end,
            Some(NaiveDate::from_ymd_opt(2026, 10, 20).unwrap()),
            "trial_end는 ISO 날짜로 왕복"
        );
        assert_eq!(got_trial.category.as_deref(), Some("video"), "카테고리 왕복");

        // 갱신 — upsert 전체 교체 대상(지우면 NULL로 돌아간다).
        trialing.trial_end = None;
        trialing.category = None;
        upsert_subscription(&s, &trialing).unwrap();
        let got = list_subscriptions(&s).unwrap().into_iter().find(|x| x.id == trialing.id).unwrap();
        assert_eq!(got.trial_end, None, "체험 제거도 왕복된다");
        assert_eq!(got.category, None, "카테고리 제거도 왕복된다");
    }

    #[test]
    fn 결제_이력은_구독별로_쌓이고_날짜순이다() {
        let (_dir, s) = store();
        let a = sub("넷플릭스", SubCycle::Monthly);
        let b = sub("아이클라우드", SubCycle::Yearly);
        upsert_subscription(&s, &a).unwrap();
        upsert_subscription(&s, &b).unwrap();

        let d1 = NaiveDate::from_ymd_opt(2026, 9, 17).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 10, 17).unwrap();
        insert_sub_payment(&s, a.id, d2, 17_000).unwrap();
        insert_sub_payment(&s, a.id, d1, 15_500).unwrap(); // 늦게 넣어도 날짜순
        insert_sub_payment(&s, b.id, d1, 115_000).unwrap();

        // 구독별 이력 — 날짜 오래된순, 다른 구독 행 미포함, 실납부액 왕복.
        let hist = list_sub_payments_for(&s, a.id).unwrap();
        assert_eq!(hist.len(), 2, "다른 구독 결제는 섞이지 않는다");
        assert_eq!(hist[0].paid_on, d1);
        assert_eq!(hist[0].amount, 15_500, "실납부액 — 정기금액과 달라도 그대로");
        assert_eq!(hist[1].paid_on, d2);
        assert_eq!(hist[1].amount, 17_000);
        assert!(hist.iter().all(|p| p.sub_id == a.id));

        // 전체 — 구독별 묶음(그 안에서 날짜 오래된순), 3건.
        let all = list_all_sub_payments(&s).unwrap();
        assert_eq!(all.len(), 3);
        let for_a: Vec<_> = all.iter().filter(|p| p.sub_id == a.id).map(|p| p.paid_on).collect();
        assert_eq!(for_a, vec![d1, d2], "전체 목록 안에서도 구독별 날짜순 유지");

        // append-only — 결제 기록은 앵커(정기금액·상태)를 건드리지 않는다.
        let got = list_subscriptions(&s).unwrap().into_iter().find(|x| x.id == a.id).unwrap();
        assert_eq!(got.anchor_on, a.anchor_on, "앵커 불변 — next_due 파생 유지");
        assert_eq!(got.amount, 9_900, "정기금액 불변 — 실납부액은 로그의 몫");
        assert_eq!(
            got.next_due(NaiveDate::from_ymd_opt(2026, 10, 5).unwrap()),
            Some(d2),
            "결제 기록과 무관하게 앵커에서 파생"
        );

        // 존재하지 않는 구독 — FK 위반(foreign_keys=ON 연결).
        assert!(
            insert_sub_payment(&s, SubscriptionId::generate(), d1, 1_000).is_err(),
            "유령 구독 결제는 거부"
        );
    }

    #[test]
    fn 결제_로그_복원은_삽입_전용이다() {
        // 가져오기 복원(v15 fix) — 같은 id는 건드리지 않는다.
        let (_dir, s) = store();
        let a = sub("넷플릭스", SubCycle::Monthly);
        upsert_subscription(&s, &a).unwrap();
        assert!(subscription_exists(&s, a.id).unwrap());
        assert!(!subscription_exists(&s, SubscriptionId::generate()).unwrap());

        let d1 = NaiveDate::from_ymd_opt(2026, 9, 17).unwrap();
        let p = SubPayment {
            id: domain::SubPaymentId::generate(),
            sub_id: a.id,
            paid_on: d1,
            amount: 15_500,
        };
        assert!(restore_sub_payment(&s, &p).unwrap(), "첫 복원은 삽입");
        // 같은 id 재복원 — 무영향 false.
        let mut changed = p.clone();
        changed.amount = 1;
        assert!(!restore_sub_payment(&s, &changed).unwrap());
        assert_eq!(list_sub_payments_for(&s, a.id).unwrap()[0].amount, 15_500, "원본 보존");

        // 고아 로그 — 대상 구독 부재는 Err(호출자가 사전 검증). 새 id로
        // 시도해야 한다(같은 id면 충돌 무시가 먼저 먹는다).
        let orphan = SubPayment { id: domain::SubPaymentId::generate(),
            sub_id: SubscriptionId::generate(), ..p };
        assert!(restore_sub_payment(&s, &orphan).is_err(), "FK 위반은 Err");
    }
}
