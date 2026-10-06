//! 구독(Subscription) canonical 모델 (스펙 2026-10-04 §3).
//!
//! 다음 결제일은 저장하지 않는다 — anchor_on + 주기에서 파생한다(어긋남
//! 원천 차단, 스펙 §3). Paused/Cancelled는 D-day·월 합계에서 제외.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use crate::id::{SubPaymentId, SubscriptionId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubCycle { Monthly, Yearly }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubStatus { Active, Paused, Cancelled }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Subscription {
    pub id: SubscriptionId,
    pub name: String,
    pub amount: i64,
    pub cycle: SubCycle,
    /// 결제 기준일 — next_due 파생의 씨앗.
    pub anchor_on: NaiveDate,
    pub status: SubStatus,
    pub started_on: Option<NaiveDate>,
    pub cancelled_on: Option<NaiveDate>,
    pub memo: Option<String>,
    /// 프리셋 기업 키("youtube" 등, v12) — 브랜드 아이콘 표시용. None은
    /// 직접 입력(첫글자 제네릭 타일). 아이콘은 표기 메타일 뿐 정본 의미는 없다.
    #[serde(default)]
    pub icon: Option<String>,
    /// 무료 체험 종료일(v15) — None은 체험 없음. 상태 판정은
    /// [`Subscription::trial_state`]가 오늘과의 비교로 파생한다(저장하지 않는다).
    #[serde(default)]
    pub trial_end: Option<NaiveDate>,
    /// 구독 카테고리(v15) — 프리셋 키(app이 목록을 소유)를 담는 불투명
    /// 문자열. domain은 길이·공백 계약만 본다([`valid_category`]).
    #[serde(default)]
    pub category: Option<String>,
    /// 일시중지 재개 예정일(v16) — None은 재개 예정 없음, 날짜는 재개 예정일
    /// (당일 재개). [`SubStatus::Paused`] 진입과 함께 쓰는 보조 표기다 —
    /// D-day·합계 제외 해석은 기존 status 파생이 그대로 쓴다.
    #[serde(default)]
    pub paused_until: Option<NaiveDate>,
    /// 수동 정렬 키(v16) — 목록 재정렬 커맨드가 인덱스를 기록한다. 0이
    /// 기본(미정렬)이고 표시 순서 해석은 viewmodel 몫이라 여기엔 없다.
    #[serde(default)]
    pub sort_order: i32,
}

/// 구독 카테고리 최대 길이(v15) — 프리셋 키 검증 상한. storage는 불투명
/// 문자열로 취급하고 검증은 이 상수를 쓰는 유스케이스 몫이다.
pub const CATEGORY_MAX_CHARS: usize = 20;

/// 구독 카테고리 검증(v15) — `None`은 항상 유효(미분류), `Some`은 trim 후
/// 비어 있지 않고 [`CATEGORY_MAX_CHARS`]자 이하. 프리셋 목록 자체는 app이
/// 소유하므로 domain은 문자열 계약만 검사한다(단일 출처 — 수동 입력·가져오기
/// 경로가 같은 판정을 쓴다).
pub fn valid_category(category: Option<&str>) -> bool {
    match category {
        None => true,
        Some(s) => {
            let t = s.trim();
            !t.is_empty() && t.chars().count() <= CATEGORY_MAX_CHARS
        }
    }
}

/// 무료 체험 상태(v15) — [`Subscription::trial_state`]의 판정 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrialState {
    /// 체험 중 — 만료까지 4일 이상(`days_left` = trial_end − today).
    Active {
        /// 만료까지 남은 일수.
        days_left: i64,
    },
    /// 만료 임박 — 만료까지 1~3일(아직 만료 전). 임박 배지·알림 구간.
    ExpiringSoon {
        /// 만료까지 남은 일수(3…1).
        days_left: i64,
    },
    /// 만료 — today ≥ trial_end.
    Expired,
}

/// 구독 결제 기록(v14 `sub_payments`) — append-only 로그. next_due는 앵커
/// (`anchor_on`) 파생 그대로라 이 기록이 무엇을 전진시키지 않는다 — 실납부액과
/// 이력의 정본일 뿐이다(스펙 2026-10-04 §3 파생 유지).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubPayment {
    pub id: SubPaymentId,
    pub sub_id: SubscriptionId,
    /// 실제 결제한 날짜 — 기록(입력)일과 다를 수 있다(소급 기입 허용).
    pub paid_on: NaiveDate,
    /// 실납부액 — 정기금액(`Subscription::amount`)과 다를 수 있다(할인·프로모션).
    pub amount: i64,
}

/// 월 가산(월말 클램프) — 1/31 + 1개월 = 2/28.
pub fn add_months(d0: NaiveDate, n: u32) -> NaiveDate {
    let total = d0.year() * 12 + d0.month0() as i32 + n as i32;
    let (y, m0) = (total.div_euclid(12), total.rem_euclid(12));
    let m = m0 as u32 + 1;
    let last_day = NaiveDate::from_ymd_opt(y, m, 1).expect("월 초").num_days_in_month() as u32;
    NaiveDate::from_ymd_opt(y, m, d0.day().min(last_day)).expect("클램프 후 유효")
}

impl Subscription {
    /// 다음 결제일 — Active만. 앵커-상대 파생: `anchor_on + k·주기 > today`를
    /// 만족하는 최초 회차(스펙 §3). 앵커에서 직접 가산하므로 월말 클램프를
    /// 거쳐도 앵커 일자가 보존된다(1/31 → 2/28 → 3/31).
    pub fn next_due(&self, today: NaiveDate) -> Option<NaiveDate> {
        if self.status != SubStatus::Active { return None; }
        let step = match self.cycle { SubCycle::Monthly => 1, SubCycle::Yearly => 12 };
        // 월 좌표 근사로 k 후보를 잡고 +1 보정 — 반복 가산 없이 상수 회차에 도달.
        let months_diff = (today.year() as i64 - self.anchor_on.year() as i64) * 12
            + today.month() as i64 - self.anchor_on.month() as i64;
        let mut k = (months_diff / step as i64).max(0) as u32;
        while add_months(self.anchor_on, k * step) <= today {
            k += 1;
        }
        Some(add_months(self.anchor_on, k * step))
    }

    /// 무료 체험 판정(v15) — `trial_end`가 없으면 `None`(체험 아님). 규약:
    /// 체험 중 = today < trial_end, 만료 임박 = trial_end − 3일 ≤ today <
    /// trial_end, 만료 = today ≥ trial_end. 순수 날짜 비교라 status
    /// (Paused·Cancelled)와 무관하다 — 체험 배지는 정지·해지 구독에도
    /// 사실 그대로다. `days_left`는 만료까지 남은 일수.
    pub fn trial_state(&self, today: NaiveDate) -> Option<TrialState> {
        let end = self.trial_end?;
        if today >= end {
            return Some(TrialState::Expired);
        }
        let days_left = (end - today).num_days();
        if days_left <= 3 {
            Some(TrialState::ExpiringSoon { days_left })
        } else {
            Some(TrialState::Active { days_left })
        }
    }

    /// 체험 중(만료 전) 여부 — [`trial_state`]가 `Active`·`ExpiringSoon`인
    /// 경우. `trial_end`가 없거나 이미 만료면 false.
    pub fn on_trial(&self, today: NaiveDate) -> bool {
        matches!(
            self.trial_state(today),
            Some(TrialState::Active { .. } | TrialState::ExpiringSoon { .. })
        )
    }
}

/// 한 구독의 월 환산액 — Monthly는 그대로, Yearly는 `(amount + 6) / 12`
/// 반올림. [`monthly_total`]과 해지 절약 파생(app viewmodel `saved_monthly`)
/// 이 함께 쓰는 라운딩의 단일 출처다.
pub fn monthly_equivalent(s: &Subscription) -> i64 {
    match s.cycle {
        SubCycle::Monthly => s.amount,
        SubCycle::Yearly => (s.amount + 6) / 12,
    }
}

/// 월 환산 합계 — Σ [`monthly_equivalent`] (Active만).
pub fn monthly_total(subs: &[Subscription]) -> i64 {
    subs.iter().filter(|s| s.status == SubStatus::Active).map(monthly_equivalent).sum()
}

/// [`SubStatus`] 문자열 표기 — storage `subscriptions.status` 컬럼의 단일
/// 출처(스펙 2026-10-04 §4). 표기 변경은 마이그레이션을 수반한다.
pub fn status_str(s: SubStatus) -> &'static str {
    match s {
        SubStatus::Active => "active",
        SubStatus::Paused => "paused",
        SubStatus::Cancelled => "cancelled",
    }
}

/// [`status_str`] 역변환 — 알 수 없는 값은 `None`(호출자가 오류로 승격).
pub fn status_from_str(s: &str) -> Option<SubStatus> {
    match s {
        "active" => Some(SubStatus::Active),
        "paused" => Some(SubStatus::Paused),
        "cancelled" => Some(SubStatus::Cancelled),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sub(cycle: SubCycle, anchor: NaiveDate, status: SubStatus) -> Subscription {
        Subscription { id: SubscriptionId::generate(), name: "넷플릭스".into(),
            amount: 115_000, cycle, anchor_on: anchor, status,
            started_on: None, cancelled_on: None, memo: None, icon: None,
            trial_end: None, category: None, paused_until: None, sort_order: 0 }
    }
    fn d(y: i32, m: u32, day: u32) -> NaiveDate { NaiveDate::from_ymd_opt(y, m, day).unwrap() }

    #[test]
    fn 월_가산은_월말을_클램프한다() {
        assert_eq!(add_months(d(2026, 1, 31), 1), d(2026, 2, 28));
        assert_eq!(add_months(d(2028, 1, 31), 1), d(2028, 2, 29), "윤년");
        assert_eq!(add_months(d(2026, 1, 31), 12), d(2027, 1, 31));
        assert_eq!(add_months(d(2024, 2, 29), 12), d(2025, 2, 28), "2/29 연간");
        assert_eq!(add_months(d(2026, 11, 15), 3), d(2027, 2, 15), "연 경계");
    }

    #[test]
    fn 다음_결제일은_active만_있고_오늘_이후_최초다() {
        let today = d(2026, 10, 4);
        let m = sub(SubCycle::Monthly, d(2026, 9, 17), SubStatus::Active);
        assert_eq!(m.next_due(today), Some(d(2026, 10, 17)));
        let y = sub(SubCycle::Yearly, d(2026, 1, 31), SubStatus::Active);
        assert_eq!(y.next_due(today), Some(d(2027, 1, 31)));
        let same_day = sub(SubCycle::Monthly, d(2026, 10, 4), SubStatus::Active);
        assert_eq!(same_day.next_due(today), Some(d(2026, 11, 4)), "당일 결제는 다음 회차가 표시된다(스펙 §3 초과 공식)");
        assert_eq!(sub(SubCycle::Monthly, today, SubStatus::Paused).next_due(today), None, "일시정지");
        assert_eq!(sub(SubCycle::Monthly, today, SubStatus::Cancelled).next_due(today), None, "해지");
    }

    #[test]
    fn 다음_결제일은_앵커_일자를_보존한다() {
        // 스펙 §3 — next_due = anchor + k·cycle > today (연쇄 가산이 아닌
        // 앵커-상대 파생). 월말 anchor가 클램프 회차를 거쳐도 앵커 일자로
        // 복귀해야 한다.
        let monthly_eom = sub(SubCycle::Monthly, d(2026, 1, 31), SubStatus::Active);
        assert_eq!(monthly_eom.next_due(d(2026, 2, 28)), Some(d(2026, 3, 31)),
            "클램프 회차(2/28)를 거쳐도 3월은 앵커 일자 31일");
        assert_eq!(monthly_eom.next_due(d(2026, 1, 31)), Some(d(2026, 2, 28)),
            "당일 anchor는 k=1 클램프 회차");
        let leap_yearly = sub(SubCycle::Yearly, d(2024, 2, 29), SubStatus::Active);
        assert_eq!(leap_yearly.next_due(d(2026, 10, 4)), Some(d(2027, 2, 28)),
            "2/29 연간 anchor — 2027년은 2/28로 클램프");
    }

    #[test]
    fn 월_합계는_연간_반올림_합산_active_만() {
        let subs = vec![
            sub(SubCycle::Monthly, d(2026, 1, 1), SubStatus::Active),   // 115000
            sub(SubCycle::Monthly, d(2026, 1, 1), SubStatus::Paused),   // 제외
            sub(SubCycle::Yearly, d(2026, 1, 1), SubStatus::Active),    // (115000+6)/12 = 9583
        ];
        assert_eq!(monthly_total(&subs), 115_000 + 9_583);
    }

    #[test]
    fn 상태_문자열은_왕복한다() {
        // storage `subscriptions.status` 컬럼의 단일 출처 — 문자열 표기 고정.
        assert_eq!(status_str(SubStatus::Active), "active");
        assert_eq!(status_str(SubStatus::Paused), "paused");
        assert_eq!(status_str(SubStatus::Cancelled), "cancelled");
        for s in [SubStatus::Active, SubStatus::Paused, SubStatus::Cancelled] {
            assert_eq!(status_from_str(status_str(s)), Some(s));
        }
        assert_eq!(status_from_str("archived"), None, "알 수 없는 값 거부");
    }

    #[test]
    fn 아이콘은_없어도_직렬화를_통과한다() {
        // v12 icon 필드 — 구버전 스냅샷(필드 없는 JSON)도 None으로 읽는다(serde default).
        let s = sub(SubCycle::Monthly, d(2026, 9, 17), SubStatus::Active);
        let mut json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["icon"], serde_json::Value::Null, "기본은 None");
        json.as_object_mut().unwrap().remove("icon");
        let back: Subscription = serde_json::from_value(json).unwrap();
        assert_eq!(back, s, "icon 누락 JSON은 None 기본 — 기존 데이터 호환");
    }

    #[test]
    fn 결제_기록은_직렬화를_왕복한다() {
        // v14 sub_payments — 실납부액·결제일의 정본 행.
        let p = SubPayment {
            id: SubPaymentId::generate(),
            sub_id: SubscriptionId::generate(),
            paid_on: d(2026, 10, 17),
            amount: 15_500,
        };
        let back: SubPayment = serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
        assert_eq!(back, p, "id·sub_id는 ULID 문자열, 날짜는 ISO로 왕복");
    }

    #[test]
    fn 체험_상태는_3구간으로_파생된다() {
        // v15 trial_state — 체험 중 / 만료 임박(3일 이내, 만료 전) / 만료.
        let mut s = sub(SubCycle::Monthly, d(2026, 9, 17), SubStatus::Active);
        s.trial_end = Some(d(2026, 10, 20));

        // 체험 중 — 만료까지 4일 이상.
        assert_eq!(s.trial_state(d(2026, 10, 10)), Some(TrialState::Active { days_left: 10 }));
        assert!(s.on_trial(d(2026, 10, 10)));

        // 경계 — 4일 남은 날은 아직 Active, 3일 남은 날부터 임박.
        assert_eq!(s.trial_state(d(2026, 10, 16)), Some(TrialState::Active { days_left: 4 }));
        assert_eq!(
            s.trial_state(d(2026, 10, 17)),
            Some(TrialState::ExpiringSoon { days_left: 3 }),
            "trial_end − 3일 ≤ today < trial_end — 임박 구간 진입"
        );
        assert_eq!(s.trial_state(d(2026, 10, 19)), Some(TrialState::ExpiringSoon { days_left: 1 }));
        assert!(s.on_trial(d(2026, 10, 19)), "임박도 아직 체험 중이다");

        // 만료 — today ≥ trial_end. 당일부터 만료다.
        assert_eq!(s.trial_state(d(2026, 10, 20)), Some(TrialState::Expired));
        assert!(!s.on_trial(d(2026, 10, 20)), "만료 당일은 체험 중이 아니다");
        assert_eq!(s.trial_state(d(2026, 10, 25)), Some(TrialState::Expired), "만료 이후");

        // 체험 없음 — trial_end None은 항상 None·false.
        let plain = sub(SubCycle::Monthly, d(2026, 9, 17), SubStatus::Active);
        assert_eq!(plain.trial_state(d(2026, 10, 5)), None);
        assert!(!plain.on_trial(d(2026, 10, 5)));
    }

    #[test]
    fn 체험과_카테고리는_없어도_직렬화를_통과한다() {
        // v15 — 구버전 스냅샷(trial_end·category 필드 없는 JSON)도 기본값으로
        // 읽는다(serde default). icon(v12) 선례와 같다.
        let s = sub(SubCycle::Monthly, d(2026, 9, 17), SubStatus::Active);
        let mut json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["trial_end"], serde_json::Value::Null, "기본은 None");
        assert_eq!(json["category"], serde_json::Value::Null, "기본은 None");
        json.as_object_mut().unwrap().remove("trial_end");
        json.as_object_mut().unwrap().remove("category");
        let back: Subscription = serde_json::from_value(json).unwrap();
        assert_eq!(back, s, "필드 누락 JSON은 기본값 — 기존 데이터 호환");

        // 값이 있으면 ISO 날짜·문자열 그대로 왕복한다.
        let mut trialing = sub(SubCycle::Monthly, d(2026, 9, 17), SubStatus::Active);
        trialing.trial_end = Some(d(2026, 10, 20));
        trialing.category = Some("video".into());
        let back: Subscription =
            serde_json::from_value(serde_json::to_value(&trialing).unwrap()).unwrap();
        assert_eq!(back, trialing, "trial_end는 ISO 날짜, category는 불투명 문자열");
    }

    #[test]
    fn 일시중지_예정일과_정렬_키는_없어도_직렬화를_통과한다() {
        // v16 paused_until·sort_order — 구버전 스냅샷(필드 없는 JSON)도 기본값
        // (재개 예정 없음·미정렬 0)으로 읽는다(serde default).
        let s = sub(SubCycle::Monthly, d(2026, 9, 17), SubStatus::Active);
        let mut json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["paused_until"], serde_json::Value::Null, "기본은 None");
        assert_eq!(json["sort_order"], 0, "기본은 미정렬 0");
        json.as_object_mut().unwrap().remove("paused_until");
        json.as_object_mut().unwrap().remove("sort_order");
        let back: Subscription = serde_json::from_value(json).unwrap();
        assert_eq!(back, s, "필드 누락 JSON은 기본값 — 기존 데이터 호환");

        // 값이 있으면 그대로 왕복한다.
        let mut pausing = sub(SubCycle::Monthly, d(2026, 9, 17), SubStatus::Active);
        pausing.paused_until = Some(d(2026, 11, 1));
        pausing.sort_order = 3;
        let json = serde_json::to_value(&pausing).unwrap();
        assert_eq!(json["paused_until"], "2026-11-01");
        assert_eq!(json["sort_order"], 3);
        let back: Subscription = serde_json::from_value(json).unwrap();
        assert_eq!(back, pausing);
        assert_eq!(back.status, SubStatus::Active, "재개 예정일은 status 파생과 별개 표기다");
    }

    #[test]
    fn 카테고리는_공백과_길이만_검증한다() {
        // v15 — 프리셋 목록은 app 소유라 domain은 문자열 계약만 본다.
        assert!(valid_category(None), "미분류는 항상 유효");
        assert!(valid_category(Some("video")));
        assert!(valid_category(Some("  음악  ")), "앞뒤 공백은 유효(trim 판정)");
        assert!(!valid_category(Some("   ")), "공백만 있는 카테고리는 거부");
        assert!(!valid_category(Some("")), "빈 카테고리는 거부");
        let long = "가".repeat(CATEGORY_MAX_CHARS + 1);
        assert!(!valid_category(Some(&long)), "{CATEGORY_MAX_CHARS}자 초과 거부");
        assert!(valid_category(Some(&"가".repeat(CATEGORY_MAX_CHARS))), "경계 — 정확히 20자");
    }
}
