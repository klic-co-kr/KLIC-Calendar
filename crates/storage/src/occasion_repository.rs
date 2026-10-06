//! 경조사 리포지토리 — occasions 영속화 (v13, 생활 대시보드 증분).
//! 인간관계와 연동하지 않는다 — name은 자유 텍스트. 삭제는 **하드 삭제**다:
//! 경조사 행은 장부 한 줄이고 소프트삭제로 남을 이유(집계 오염)가 없어,
//! 되돌리기는 폼 재입력 경로를 쓴다(인물·납기의 archived와 다른 규약).

use domain::{
    Occasion, OccasionDirection, OccasionId, direction_from_str, direction_str, kind_from_str,
    kind_str,
};
use rusqlite::params;

use crate::db::Store;
use crate::encoding::{date_key, id_from_string, id_to_string, parse_date, row_err};
use crate::error::{StorageError, StorageResult};

const OCCASION_COLUMNS: &str = "id, kind, name, date, amount, memo, direction, remind_days, relation";

fn enum_row_err(ty: &'static str, value: String) -> rusqlite::Error {
    row_err(StorageError::InvalidEnum { ty, value })
}

fn row_to_occasion(row: &rusqlite::Row<'_>) -> rusqlite::Result<Occasion> {
    let kind_raw = row.get::<_, String>(1)?;
    let dir_raw = row.get::<_, Option<String>>(6)?;
    // direction NULL은 기본 해석(Sent)으로 읽는다 — v15 시드를 거치지 않은
    // 외부 기입 행에도 도메인 serde 기본값과 같은 해석을 유지한다.
    let direction = match dir_raw.as_deref() {
        None => OccasionDirection::Sent,
        Some(s) => direction_from_str(s)
            .ok_or_else(|| enum_row_err("occasion_direction", s.to_string()))?,
    };
    Ok(Occasion {
        id: id_from_string(&row.get::<_, String>(0)?).map_err(row_err)?,
        kind: kind_from_str(&kind_raw)
            .ok_or_else(|| enum_row_err("occasion_kind", kind_raw))?,
        name: row.get(2)?,
        date: parse_date(&row.get::<_, String>(3)?).map_err(row_err)?,
        amount: row.get(4)?,
        memo: row.get(5)?,
        direction,
        // NULL = 알림 안 함(v16 이전 행과 같은 상태).
        remind_days: row.get(7)?,
        // NULL = 관계 미기입(v17 이전 행과 같은 상태 — 표시가 기존 종류 라벨).
        relation: row.get(8)?,
    })
}

/// 스냅샷 upsert(멱등) — 편집은 같은 id로 다시 올린다.
pub fn upsert(store: &Store, o: &Occasion) -> StorageResult<()> {
    store.write_tx(|tx| {
        tx.execute(
            "INSERT INTO occasions (id, kind, name, date, amount, memo, direction, remind_days, relation) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9) \
             ON CONFLICT(id) DO UPDATE SET kind=excluded.kind, name=excluded.name, \
                date=excluded.date, amount=excluded.amount, memo=excluded.memo, \
                direction=excluded.direction, remind_days=excluded.remind_days, \
                relation=excluded.relation",
            params![id_to_string(&o.id)?, kind_str(o.kind), o.name,
                date_key(o.date), o.amount, o.memo, direction_str(o.direction),
                o.remind_days, o.relation],
        )?;
        Ok(())
    })
}

/// 전체 목록 — 날짜 내림차순, 같은 날짜는 id 내림차순(ULID = 발급 순서) —
/// 최신순이면서 결정적이다.
pub fn list(store: &Store) -> StorageResult<Vec<Occasion>> {
    let conn = store.reader()?;
    let sql = format!("SELECT {OCCASION_COLUMNS} FROM occasions ORDER BY date DESC, id DESC");
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], row_to_occasion)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(StorageError::from)
}

/// 하드 삭제 — 행을 지웠으면 `true`, 없으면 `false`.
pub fn delete(store: &Store, id: OccasionId) -> StorageResult<bool> {
    store.write(|conn| {
        let n = conn.execute("DELETE FROM occasions WHERE id = ?1",
            params![id_to_string(&id)?])?;
        Ok(n > 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;
    use domain::chrono::NaiveDate;
    use domain::OccasionKind;

    /// db.rs 테스트의 temp_store 패턴 — TempDir를 Store와 함께 반환해
    /// DB 파일이 Store 생존 중 삭제되지 않게 한다.
    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Store::open(dir.path().join("t.db")).expect("open");
        (dir, store)
    }
    fn o(kind: OccasionKind, name: &str, y: i32, m: u32, d: u32) -> Occasion {
        Occasion { id: OccasionId::generate(), kind, name: name.into(),
            date: NaiveDate::from_ymd_opt(y, m, d).unwrap(),
            amount: Some(50_000), memo: None, direction: OccasionDirection::Sent,
            remind_days: None, relation: None }
    }

    #[test]
    fn 경조사는_최신순으로_조회되고_필드는_왕복한다() {
        let (_dir, s) = store();
        let a = o(OccasionKind::Wedding, "김철수", 2026, 10, 3);
        let b = o(OccasionKind::Funeral, "박할머니", 2026, 9, 20);
        upsert(&s, &b).unwrap();
        upsert(&s, &a).unwrap();
        let listed = list(&s).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, a.id, "날짜 내림차순 — 최신이 먼저");
        assert_eq!(listed[0].kind, OccasionKind::Wedding);
        assert_eq!(listed[0].amount, Some(50_000));
        assert_eq!(listed[1].kind, OccasionKind::Funeral);

        // 전 종류 컬럼 표기 왕복 — kind 6종 전부.
        for k in [OccasionKind::Wedding, OccasionKind::Funeral, OccasionKind::FirstBirthday,
            OccasionKind::Business, OccasionKind::Promotion, OccasionKind::Other] {
            upsert(&s, &o(k, "x", 2026, 1, 1)).unwrap();
        }
        let kinds: std::collections::HashSet<OccasionKind> =
            list(&s).unwrap().into_iter().map(|x| x.kind).collect();
        assert_eq!(kinds.len(), 6, "6종 전부 왕복");

        // 금액·메모 None — 기록 선택 필드.
        let bare = Occasion { amount: None, memo: None, ..o(OccasionKind::Other, "미지정", 2026, 5, 5) };
        upsert(&s, &bare).unwrap();
        let got = list(&s).unwrap().into_iter().find(|x| x.id == bare.id).unwrap();
        assert_eq!(got.amount, None);
        assert_eq!(got.memo, None);
    }

    #[test]
    fn 수수_구분은_null과_두_값을_왕복한다() {
        // v15 — direction 컬럼. NULL은 기본 해석(Sent), 기록은 두 값 모두.
        let (_dir, s) = store();
        let sent = o(OccasionKind::Wedding, "김철수", 2026, 10, 3);
        let mut received = o(OccasionKind::FirstBirthday, "이아기", 2026, 10, 10);
        received.direction = OccasionDirection::Received;
        upsert(&s, &sent).unwrap();
        upsert(&s, &received).unwrap();

        let listed = list(&s).unwrap();
        let got_sent = listed.iter().find(|x| x.id == sent.id).unwrap();
        let got_recv = listed.iter().find(|x| x.id == received.id).unwrap();
        assert_eq!(got_sent.direction, OccasionDirection::Sent, "보냄 왕복");
        assert_eq!(got_recv.direction, OccasionDirection::Received, "받음 왕복");

        // 갱신 — direction도 upsert 전체 교체 대상(보냄→받음 정정).
        let mut corrected = sent.clone();
        corrected.direction = OccasionDirection::Received;
        upsert(&s, &corrected).unwrap();
        let listed = list(&s).unwrap();
        assert_eq!(listed.len(), 2, "id 기준 갱신 — 중복 없음");
        assert_eq!(
            listed.iter().find(|x| x.id == sent.id).unwrap().direction,
            OccasionDirection::Received,
            "수수 정정이 반영된다"
        );

        // NULL 행(마이그레이션 경유 외부 기입)은 Sent로 읽는다 — 도메인
        // serde 기본값과 같은 해석.
        s.write(|conn| {
            conn.execute("UPDATE occasions SET direction = NULL WHERE id = ?1",
                params![id_to_string(&received.id)?])?;
            Ok(())
        })
        .unwrap();
        let got = list(&s).unwrap().into_iter().find(|x| x.id == received.id).unwrap();
        assert_eq!(got.direction, OccasionDirection::Sent, "NULL은 기본 해석");
    }

    #[test]
    fn 경조사_갱신은_기존_행을_덮어쓰고_삭제는_하드다() {
        let (_dir, s) = store();
        let mut a = o(OccasionKind::Wedding, "김철수", 2026, 10, 3);
        upsert(&s, &a).unwrap();
        a.amount = Some(100_000);
        a.memo = Some("회사 동기".into());
        upsert(&s, &a).unwrap();
        let listed = list(&s).unwrap();
        assert_eq!(listed.len(), 1, "id 기준 갱신 — 중복 행 없음");
        assert_eq!(listed[0].amount, Some(100_000));
        assert_eq!(listed[0].memo.as_deref(), Some("회사 동기"));

        // 삭제 — 하드 삭제라 목록에서 사라지고 재삭제는 false.
        assert!(delete(&s, a.id).unwrap(), "삭제된 행 있음");
        assert!(list(&s).unwrap().is_empty());
        assert!(!delete(&s, a.id).unwrap(), "대상 없음 — false");
    }

    #[test]
    fn 사전_알림일은_null과_값을_왕복한다() {
        // v16 remind_days — NULL(알림 안 함)이 기본, Some(n)은 D-n 알림.
        // remind_days의 유일한 쓰기 경로는 upsert 전체 교체다(표적 UPDATE 경로는
        // 무생산 경로라 제거 — 알림 설정은 행 전체를 아는 UI가 upsert로 바꾼다).
        let (_dir, s) = store();
        let silent = o(OccasionKind::Wedding, "김철수", 2026, 10, 3);
        let mut remind = o(OccasionKind::FirstBirthday, "이아기", 2026, 10, 10);
        remind.remind_days = Some(7);
        upsert(&s, &silent).unwrap();
        upsert(&s, &remind).unwrap();

        let listed = list(&s).unwrap();
        let got_silent = listed.iter().find(|x| x.id == silent.id).unwrap();
        let got_remind = listed.iter().find(|x| x.id == remind.id).unwrap();
        assert_eq!(got_silent.remind_days, None, "NULL — 알림 안 함");
        assert_eq!(got_remind.remind_days, Some(7), "D-7 알림 왕복");

        // 갱신 — upsert 전체 교체다(remind_days를 끌고 와야 유지).
        let mut edited = remind.clone();
        edited.remind_days = None;
        upsert(&s, &edited).unwrap();
        let got = list(&s).unwrap().into_iter().find(|x| x.id == remind.id).unwrap();
        assert_eq!(got.remind_days, None, "upsert가 remind_days도 통째로 교체한다");
        // 다른 행 무영향.
        let got_silent = list(&s).unwrap().into_iter().find(|x| x.id == silent.id).unwrap();
        assert_eq!(got_silent.remind_days, None, "다른 행은 그대로");
    }

    #[test]
    fn 조사_관계는_null과_값을_왕복한다() {
        // v17 relation — NULL(미기입)이 기본, Some(관계어)은 표시 결합 대상.
        // remind_days와 같이 유일한 쓰기 경로는 upsert 전체 교체다.
        let (_dir, s) = store();
        let bare = o(OccasionKind::Wedding, "김철수", 2026, 10, 3);
        let mut parent = o(OccasionKind::Funeral, "박할머니", 2026, 9, 20);
        parent.relation = Some("부모".into());
        let mut grandparent = o(OccasionKind::Funeral, "김영수", 2026, 8, 15);
        grandparent.relation = Some("조부".into());
        upsert(&s, &bare).unwrap();
        upsert(&s, &parent).unwrap();
        upsert(&s, &grandparent).unwrap();

        let listed = list(&s).unwrap();
        let got_bare = listed.iter().find(|x| x.id == bare.id).unwrap();
        let got_parent = listed.iter().find(|x| x.id == parent.id).unwrap();
        let got_grand = listed.iter().find(|x| x.id == grandparent.id).unwrap();
        assert_eq!(got_bare.relation, None, "NULL — 관계 미기입");
        assert_eq!(got_parent.relation.as_deref(), Some("부모"), "관계어 왕복");
        assert_eq!(got_grand.relation.as_deref(), Some("조부"), "관계어 왕복");

        // 갱신 — relation도 upsert 전체 교체 대상(미기입 → 기입 정정, 기입 →
        // 미기입 해제 모두).
        let mut corrected = parent.clone();
        corrected.relation = Some("본인".into());
        upsert(&s, &corrected).unwrap();
        let cleared = Occasion { relation: None, ..grandparent.clone() };
        upsert(&s, &cleared).unwrap();
        let listed = list(&s).unwrap();
        assert_eq!(listed.len(), 3, "id 기준 갱신 — 중복 없음");
        assert_eq!(
            listed.iter().find(|x| x.id == parent.id).unwrap().relation.as_deref(),
            Some("본인"),
            "관계 정정이 반영된다"
        );
        assert_eq!(
            listed.iter().find(|x| x.id == grandparent.id).unwrap().relation,
            None,
            "관계 해제(None)도 통째로 교체된다"
        );
    }

    #[test]
    fn 같은_날짜는_id_내림차순으로_결정적이다() {
        let (_dir, s) = store();
        // 발급 순서 의존 없이(ULID 동일 밀리초 내 순서는 보장 없음 — id.rs
        // 참조) 고정 id로 결정성을 검증한다. 1 < 2 — 내림차순이면 2가 먼저.
        let first = Occasion { id: OccasionId(domain::Ulid::from(1u128)), ..o(OccasionKind::Business, "이사장", 2026, 10, 3) };
        let second = Occasion { id: OccasionId(domain::Ulid::from(2u128)), ..o(OccasionKind::Promotion, "최대리", 2026, 10, 3) };
        upsert(&s, &first).unwrap();
        upsert(&s, &second).unwrap();
        let listed = list(&s).unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].id, second.id, "같은 날짜 — id 큰 쪽이 먼저");
        assert_eq!(listed[1].id, first.id);
    }
}
