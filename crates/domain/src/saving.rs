//! 저축 목표(미니 피기뱅크) 모델 (생활 대시보드 증분, v14).
//!
//! 목표 금액(`target_amount`)과 현재 금액(`current_amount`)이 분리된 단순
//! 저금통이다 — 이자·계좌 연동 같은 파생은 없고, 달성률 계산은 viewmodel
//! 몫이라 여기엔 없다. 삭제는 archived 소프트삭제(되돌리기 경로, 프로젝트
//! 규약)다.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use crate::id::{SavingContributionId, SavingGoalId};

/// 한 개의 저축 목표 — "비상금 100만원 모으기" 한 줄.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavingGoal {
    pub id: SavingGoalId,
    pub name: String,
    /// 목표 금액 — 달성 판정의 기준. 금액 가산이 건드리지 않는다.
    pub target_amount: i64,
    /// 현재 모은 금액 — [`add_amount`]로만 바꾼다(0 미만 금지).
    pub current_amount: i64,
    /// 소프트삭제 — 되돌리기 경로(납기·인물과 같은 규약).
    pub archived: bool,
}

/// 저축 기여 로그(v16 `saving_contributions`) — append-only 한 줄. 입금(양수)·
/// 인출(음수)이 한 줄씩 쌓이고 현재액(`SavingGoal::current_amount`)은 클램프
/// 규칙([`add_amount`])을 거쳐 별도로 반영된다 — 과출금 지점에서 로그 합계와
/// 현재액이 어긋날 수 있으며, 정본 이력은 로그다(구독 결제 기록과 같은 분리).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavingContribution {
    pub id: SavingContributionId,
    pub saving_id: SavingGoalId,
    /// 기여 금액 — 음수는 인출이다. 클램프(0 미만 금지) 적용은 유스케이스 몫.
    pub amount: i64,
    /// 기여일 — 기록(입력)일과 다를 수 있다(소급 기입 허용, sub_payments와
    /// 같은 규약).
    pub on_date: NaiveDate,
}

/// 금액 가산 — 0 미만으로 내려가지 않게 클램프한다(출금은 현재액까지만).
/// 목표 초과 저축도 그대로 둔다(넘침 처리는 viewmodel 몫) — 인자가 분리돼
/// 있어 목표 금액(`target_amount`)은 애초에 이 함수가 볼 수 없다.
///
/// 산술은 포화다 — `i64::MAX` 입금은 상한에서, `i64::MIN` 출금(부호 반전만으로
/// 오버플로를 일으키는 값)은 0 클램프에서 멈춘다. 패닉 없이 항상
/// `0..=i64::MAX`를 돌려준다.
pub fn add_amount(current: i64, delta: i64) -> i64 {
    // 음수 델타도 같은 saturating_add로 더한다 — 부호 반전(-delta)이
    // i64::MIN에서 다시 오버플로하는 경로를 아예 만들지 않는다.
    current.saturating_add(delta).max(0)
}

/// 저축 목표 도달 예상일 — 최근 90일 기여 속도의 외삽. `contributions`는
/// 이 목표의 기여 로그만 담은 슬라이스여야 한다(호출자가 `saving_id`로
/// 걸러 넣는다 — 이 함수는 목표를 구분하지 않는다).
///
/// 속도는 최근 90일(당일 포함 — `on_date >= today − 90일`)의 기여 합
/// (인출은 음수로 가산)을 90.0으로 나눈 일평균이다. 규칙:
///
/// - 잔여(`target − current`)가 0 이하면 `None` — 이미 완료·초과라 도달일이
///   없다.
/// - 일평균이 0 이하(기여 없음·창 밖뿐·순인출)면 `None` — 진행 불가라
///   외삽이 성립하지 않는다.
/// - 그 외 `today + ceil(remaining ÷ 일평균)` — 올림은 정수 연산
///   (`remaining × 90`을 합으로 나눈 올림)으로 내어 부동소수 오차가 없다.
pub fn saving_eta(
    target: i64,
    current: i64,
    contributions: &[SavingContribution],
    today: NaiveDate,
) -> Option<NaiveDate> {
    let remaining = target - current;
    if remaining <= 0 {
        return None;
    }
    let window_start = today - chrono::Duration::days(90);
    let sum: i64 = contributions
        .iter()
        .filter(|c| c.on_date >= window_start)
        .map(|c| c.amount)
        .sum();
    if sum <= 0 {
        return None;
    }
    // ceil(remaining / (sum / 90)) = ceil(remaining × 90 / sum) — 정수 올림
    // 나눗셈. i128 중간값으로 `remaining × 90` 오버플로를 만들지 않는다.
    let days = ((remaining as i128 * 90 + sum as i128 - 1) / sum as i128) as i64;
    Some(today + chrono::Duration::days(days))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 금액_가산은_0_미만으로_내려가지_않는다() {
        assert_eq!(add_amount(120_000, 30_000), 150_000, "입금");
        assert_eq!(add_amount(120_000, -100_000), 20_000, "출금");
        assert_eq!(add_amount(120_000, -500_000), 0, "과출금은 0에서 클램프");
        assert_eq!(add_amount(0, -1), 0, "빈 저금통 출금도 0");
        assert_eq!(add_amount(0, 0), 0, "변화 없음");
        assert_eq!(add_amount(300_000, -300_000), 0, "전액 인출은 정확히 0");
    }

    #[test]
    fn 금액_가산은_포화해_패닉하지_않는다() {
        // 입금 상한 — i64 근처에서 포화(오버플로 패닉 대신).
        assert_eq!(add_amount(i64::MAX - 5, 100), i64::MAX, "상한 포화");
        assert_eq!(add_amount(i64::MAX, i64::MAX), i64::MAX);
        // 출금 하한 — i64::MIN 델타(부호 반전 시 오버플로를 일으키는 값)도 안전.
        assert_eq!(add_amount(120_000, i64::MIN), 0, "무한 출금도 0 클램프");
        assert_eq!(add_amount(0, i64::MIN), 0);
        // 상쇄 조합 — 결과는 항상 0..=i64::MAX.
        assert_eq!(add_amount(i64::MAX, i64::MIN), 0);
        assert_eq!(add_amount(0, i64::MAX), i64::MAX);
        assert_eq!(add_amount(i64::MAX, -1), i64::MAX - 1, "경계 근처 정상 출금");
    }

    #[test]
    fn 저축_도달일은_최근_90일_속도로_파생한다() {
        // saving_eta — 정상 경로. 최근 90일 합 300_000 → 일평균 3_333.3…,
        // 잔여 650_000 → ceil(650_000 × 90 / 300_000) = 195일.
        let today = NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
        let goal_id = SavingGoalId::generate();
        let c = |amount: i64, on: NaiveDate| SavingContribution {
            id: SavingContributionId::generate(),
            saving_id: goal_id,
            amount,
            on_date: on,
        };
        let d = |y: i32, m: u32, dd: u32| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let contributions = vec![
            c(150_000, d(2026, 9, 1)),
            c(150_000, d(2026, 10, 1)),
        ];
        let eta = saving_eta(1_000_000, 350_000, &contributions, today).unwrap();
        assert_eq!(eta, today + chrono::Duration::days(195), "잔여 650_000 ÷ 일평균(3_333.3…) 올림");
    }

    #[test]
    fn 저축_도달일은_이미_완료면_없다() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
        // 목표 달성(remaining = 0)과 초과(remaining < 0) 모두 None.
        assert_eq!(saving_eta(100_000, 100_000, &[], today), None, "잔여 0 — 완료");
        assert_eq!(saving_eta(100_000, 120_000, &[], today), None, "잔여 음수 — 초과");
    }

    #[test]
    fn 저축_도달일은_속도가_없으면_없다() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
        let goal_id = SavingGoalId::generate();
        let c = |amount: i64, on: NaiveDate| SavingContribution {
            id: SavingContributionId::generate(),
            saving_id: goal_id,
            amount,
            on_date: on,
        };
        let d = |y: i32, m: u32, dd: u32| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        // 기여 없음 — 속도 0.
        assert_eq!(saving_eta(1_000_000, 350_000, &[], today), None, "기여 없음");
        // 90일 창 밖의 기여 — 속도 0으로 같다.
        let old_only = vec![c(300_000, d(2026, 5, 1))];
        assert_eq!(saving_eta(1_000_000, 350_000, &old_only, today), None, "창 밖 기여만");
        // 인출이 입금을 상회 — 음수 속도도 진행 불가.
        let net_negative = vec![c(100_000, d(2026, 10, 1)), c(-150_000, d(2026, 10, 2))];
        assert_eq!(
            saving_eta(1_000_000, 350_000, &net_negative, today),
            None,
            "순인출 — 속도 음수"
        );
    }

    #[test]
    fn 저축_도달일의_90일_창은_당일부터_90일_전까지다() {
        // 경계 — today − 90일 기여는 포함, today − 91일 기여는 제외.
        let today = NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
        let goal_id = SavingGoalId::generate();
        let c = |amount: i64, on: NaiveDate| SavingContribution {
            id: SavingContributionId::generate(),
            saving_id: goal_id,
            amount,
            on_date: on,
        };
        let edge_in = vec![c(180_000, today - chrono::Duration::days(90))];
        // 합 180_000 / 90 = 일평균 2_000, 잔여 360_000 → 정확히 180일.
        assert_eq!(
            saving_eta(1_000_000, 640_000, &edge_in, today),
            Some(today + chrono::Duration::days(180)),
            "90일 전 기여는 창 안"
        );
        let edge_out = vec![c(180_000, today - chrono::Duration::days(91))];
        assert_eq!(
            saving_eta(1_000_000, 640_000, &edge_out, today),
            None,
            "91일 전 기여는 제외 — 창 안 속도 0"
        );
        // 당일 기여도 창 안이다.
        let on_today = vec![c(90_000, today)];
        assert_eq!(
            saving_eta(1_000_000, 910_000, &on_today, today),
            Some(today + chrono::Duration::days(90)),
            "당일 기여 포함 — 잔여 90_000 ÷ 1_000"
        );
    }

    #[test]
    fn 저축_도달일은_인출을_속도에서_뺀다() {
        // 인출 포함 속도 — 입금 200_000·인출 50_000 → 순 150_000 / 90.
        let today = NaiveDate::from_ymd_opt(2026, 10, 5).unwrap();
        let goal_id = SavingGoalId::generate();
        let c = |amount: i64, on: NaiveDate| SavingContribution {
            id: SavingContributionId::generate(),
            saving_id: goal_id,
            amount,
            on_date: on,
        };
        let d = |y: i32, m: u32, dd: u32| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let mixed = vec![
            c(200_000, d(2026, 9, 10)),
            c(-50_000, d(2026, 9, 20)),
        ];
        // 순 150_000 → 일평균 1_666.6…, 잔여 150_000 → ceil(150_000 × 90 / 150_000) = 90일.
        assert_eq!(
            saving_eta(1_000_000, 850_000, &mixed, today),
            Some(today + chrono::Duration::days(90)),
            "인출은 순 속도에서 뺀다"
        );
    }

    #[test]
    fn 저축_목표는_직렬화를_왕복한다() {
        let g = SavingGoal {
            id: SavingGoalId::generate(),
            name: "비상금".into(),
            target_amount: 1_000_000,
            current_amount: 350_000,
            archived: false,
        };
        let back: SavingGoal = serde_json::from_value(serde_json::to_value(&g).unwrap()).unwrap();
        assert_eq!(back, g, "id는 ULID 문자열로 왕복");
    }

    #[test]
    fn 기여_로그는_직렬화를_왕복한다() {
        // v16 saving_contributions — 입금·인출(음수) 모두 그대로 왕복한다.
        let deposit = SavingContribution {
            id: SavingContributionId::generate(),
            saving_id: SavingGoalId::generate(),
            amount: 50_000,
            on_date: NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(),
        };
        let back: SavingContribution =
            serde_json::from_value(serde_json::to_value(&deposit).unwrap()).unwrap();
        assert_eq!(back, deposit, "id는 ULID 문자열, 날짜는 ISO로 왕복");

        let withdrawal = SavingContribution { amount: -20_000, ..deposit };
        let back: SavingContribution =
            serde_json::from_value(serde_json::to_value(&withdrawal).unwrap()).unwrap();
        assert_eq!(back.amount, -20_000, "인출(음수)도 그대로 왕복");
    }
}
