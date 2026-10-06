//! 생활납기(Bill) canonical 모델 (스펙 2026-10-04 §3).
//!
//! 정본은 SQLite `bills`/`bill_payments`(v10). 매월 반복 납기 — due_day를
//! 달에 클램프해 전개하고, 완납은 (bill_id, period) UNIQUE로 기록된다.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use crate::id::BillId;

/// 월 반복 납기 항목.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bill {
    pub id: BillId,
    pub name: String,
    /// 1..=31 — 29/30/31일은 짧은 달의 월말로 클램프.
    pub due_day: u8,
    pub amount_hint: Option<i64>,
    pub memo: Option<String>,
    /// 소프트삭제 — 되돌리기 경로(프로젝트 규칙).
    pub archived: bool,
    /// 누적 미납 추적 시작일 — 이 날짜가 속한 기간(월)부터 미납을 센다.
    /// None은 제한 없음(전체 룩백; v11 이전 행은 1970-01-01 시드로 사실상
    /// 동일). 신규 생성은 유스케이스가 생성일로 스탬프해 납기 존재 이전
    /// 달이 유령 누적 미납으로 세지지 않게 한다(스펙 2026-10-04 §6).
    #[serde(default)]
    pub tracked_on: Option<NaiveDate>,
}

/// 한 기간(YYYY-MM)의 완납 기록. UNIQUE(bill_id, period).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BillPayment {
    pub id: String,
    pub bill_id: BillId,
    /// "YYYY-MM" — [`period_key`].
    pub period: String,
    pub paid_on: NaiveDate,
    pub amount: Option<i64>,
}

/// (연, 월, due_day) → 실제 날짜. due_day가 그 달 길이를 넘으면 월말로
/// 클램프. 0 또는 32 이상이면 None(무효).
pub fn clamp_due(y: i32, m: u32, due_day: u8) -> Option<NaiveDate> {
    if due_day == 0 || due_day > 31 { return None; }
    let last_day = NaiveDate::from_ymd_opt(y, m, 1)?.num_days_in_month() as u32;
    let day = (due_day as u32).min(last_day);
    NaiveDate::from_ymd_opt(y, m, day)
}

/// 날짜 → 기간 키 "YYYY-MM".
pub fn period_key(d: NaiveDate) -> String { d.format("%Y-%m").to_string() }

impl Bill {
    /// 특정 달의 납기일(클램프 적용).
    pub fn due_in(&self, y: i32, m: u32) -> Option<NaiveDate> { clamp_due(y, m, self.due_day) }

    /// 오늘 이후(당일 포함) 최초 납기일. 미납 추적과 무관한 순수 달력 전개 —
    /// 완납 상태 조합은 viewmodel 몫이다.
    pub fn next_due(&self, today: NaiveDate) -> NaiveDate {
        let (y, m) = (today.year(), today.month());
        if let Some(d) = self.due_in(y, m) { if d >= today { return d; } }
        let mut ny = y; let mut nm = m + 1;
        if nm > 12 { nm = 1; ny += 1; }
        self.due_in(ny, nm).expect("다음 달 날짜는 항상 성립")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bill(due_day: u8) -> Bill {
        Bill { id: BillId::generate(), name: "전기".into(), due_day,
            amount_hint: None, memo: None, archived: false, tracked_on: None }
    }

    #[test]
    fn 월말_클램프_31일은_2월과_30일_달에_붙는다() {
        assert_eq!(clamp_due(2026, 2, 31), NaiveDate::from_ymd_opt(2026, 2, 28));
        assert_eq!(clamp_due(2028, 2, 31), NaiveDate::from_ymd_opt(2028, 2, 29), "윤년");
        assert_eq!(clamp_due(2026, 4, 31), NaiveDate::from_ymd_opt(2026, 4, 30));
        assert_eq!(clamp_due(2026, 3, 31), NaiveDate::from_ymd_opt(2026, 3, 31));
        assert_eq!(clamp_due(2026, 2, 0), None, "0일 거부");
        assert_eq!(clamp_due(2026, 2, 32), None, "32일 거부");
    }

    #[test]
    fn 다음_납기일은_오늘_이후_최초_due다() {
        let b = bill(25);
        let today = NaiveDate::from_ymd_opt(2026, 10, 4).unwrap();
        assert_eq!(b.next_due(today), NaiveDate::from_ymd_opt(2026, 10, 25).unwrap());
        assert_eq!(b.next_due(NaiveDate::from_ymd_opt(2026, 10, 25).unwrap()),
            NaiveDate::from_ymd_opt(2026, 10, 25).unwrap(), "당일 포함");
        assert_eq!(b.next_due(NaiveDate::from_ymd_opt(2026, 10, 26).unwrap()),
            NaiveDate::from_ymd_opt(2026, 11, 25).unwrap(), "지났으면 다음 달");
        // 월말 클램프 경유: due_day 31, 다음 달이 2월
        let b31 = bill(31);
        assert_eq!(b31.next_due(NaiveDate::from_ymd_opt(2026, 2, 1).unwrap()),
            NaiveDate::from_ymd_opt(2026, 2, 28).unwrap());
    }

    #[test]
    fn 기간_키는_연월_문자열이다() {
        assert_eq!(period_key(NaiveDate::from_ymd_opt(2026, 10, 4).unwrap()), "2026-10");
    }
}
