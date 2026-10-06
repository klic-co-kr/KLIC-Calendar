//! 구독 프리셋 카탈로그 — "서비스 추천" 탭의 기업→요금제 2단 데이터.
//!
//! 금액은 **2026년 10월 기준 예상치 기본값**이며 통화(KRW·USD)를 함께 나른다 —
//! 프리필일 뿐 제약이 아니고, 사용자가 저장 전 언제든 고친다. USD 플랜은
//! [`usd_rate`]의 근사 환율(원/USD)로 곱아 **KRW로 표기·저장**한다(정본
//! `Subscription.amount`는 KRW i64 — 통화 컬럼 없음, 스펙 §3). 환율은 정확한
//! 고시환율이 아니라 대략치다 — UI에서 편집하면 세션 내내 유지된다.
//!
//! 모든 플랜은 Monthly로 적는다(연간 결제 플랜도 월 환산 금액 — 카탈로그 전체가
//! 도메인 [`domain::SubCycle`] Monthly라 한 단계 단순하게 둔다).
//!
//! `const`가 아니라 [`LazyLock`]인 것은 `String` 필드를 상수 문맥에서 만들 수
//! 없기 때문이다 — 초기화는 프로세스당 1회라 순회 비용은 없다.

use std::sync::{LazyLock, RwLock};

use domain::SubCycle;

/// 플랜 표기 통화 — 카탈로그 목록 가격의 통화일 뿐, 저장은 항상 KRW다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cur {
    Krw,
    Usd,
}

/// 기업의 요금제 1개 — `amount`는 `cur` 통화의 월액(USD는 달러 정수).
#[derive(Debug, Clone, PartialEq)]
pub struct SubPlan {
    pub name: String,
    pub amount: i64,
    pub cycle: SubCycle,
    pub cur: Cur,
}

/// 기업 프리셋 — `key`는 브랜드 아이콘 키이며 구독 행까지 영속된다(v12 icon).
#[derive(Debug, Clone, PartialEq)]
pub struct SubPreset {
    pub key: String,
    /// 그리드 타일 라벨이자 생성 이름의 접두("유튜브 프리미엄 · 패밀리").
    pub label: String,
    pub plans: Vec<SubPlan>,
}

/// 카탈로그 — 한국 사용자 우선순(스펙 순서 그대로)의 정적 표.
pub static PRESETS: LazyLock<Vec<SubPreset>> = LazyLock::new(|| {
    vec![
        preset("youtube", "유튜브 프리미엄", Cur::Krw,
            &[("개인", 14_900), ("패밀리", 22_900), ("뮤직", 10_990)]),
        preset("netflix", "넷플릭스", Cur::Krw,
            &[("광고형", 5_500), ("스탠다드", 13_500), ("프리미엄", 17_000)]),
        preset("openai", "ChatGPT", Cur::Usd, &[("Plus", 20), ("Pro", 200)]),
        preset("claude", "Claude", Cur::Usd, &[("Pro", 20), ("Max", 100)]),
        preset("gemini", "Gemini", Cur::Usd, &[("AI Pro", 20), ("AI Ultra", 250)]),
        preset("disneyplus", "디즈니+", Cur::Krw,
            &[("스탠다드", 9_900), ("프리미엄", 13_900)]),
        preset("coupang", "쿠팡 와우", Cur::Krw, &[("와우", 5_990)]),
        preset("tving", "티빙", Cur::Krw, &[("스탠다드", 7_000), ("프리미엄", 13_500)]),
        preset("naver", "네이버 플러스", Cur::Krw, &[("멤버십", 6_900)]),
        preset("melon", "멜론", Cur::Krw, &[("스트리밍", 10_900), ("VIP", 15_900)]),
        preset("spotify", "Spotify", Cur::Usd, &[("개인", 12), ("패밀리", 20)]),
        preset("icloud", "iCloud+", Cur::Krw,
            &[("50GB", 1_300), ("200GB", 3_900), ("2TB", 13_900)]),
        preset("google", "구글 원", Cur::Krw,
            &[("100GB", 2_900), ("200GB", 4_900), ("2TB", 15_900)]),
        preset("notion", "Notion", Cur::Usd, &[("플러스", 10)]),
        preset("perplexity", "Perplexity", Cur::Usd, &[("Pro", 20)]),
        preset("github", "GitHub", Cur::Usd, &[("프로", 10)]),
        // 추가 기업(사용자 요청) — 금액은 2026-10 예상치 기본값(편집 전제).
        preset("kakao", "카카오", Cur::Krw, &[("이모티콘 플러스", 3_300)]),
        preset("adobe", "Adobe", Cur::Usd, &[("올 앱", 70), ("포토그래피", 20)]),
        preset("microsoft", "Microsoft", Cur::Usd, &[("개인", 10), ("패밀리", 13)]),
        preset("wavve", "웨이브", Cur::Krw,
            &[("라이트", 7_900), ("스탠다드", 10_900), ("프리미엄", 13_900)]),
        preset("duolingo", "Duolingo", Cur::Usd, &[("슈퍼", 13), ("슈퍼 패밀리", 20)]),
        preset("watcha", "왓챠", Cur::Krw, &[("베이직", 7_900), ("프리미엄", 12_900)]),
        preset("canva", "Canva", Cur::Usd, &[("프로", 15)]),
        preset("grok", "Grok", Cur::Usd, &[("슈퍼그록", 30)]),
        preset("x", "X", Cur::Usd, &[("베이직", 3), ("프리미엄", 8), ("프리미엄+", 40)]),
        preset("meta", "Meta", Cur::Usd, &[("베리파이드", 15)]),
        preset("suno", "Suno", Cur::Usd, &[("프로", 10), ("프리미어", 30)]),
        preset("glm", "GLM(Z.ai)", Cur::Usd, &[("코딩 라이트", 3), ("코딩 프로", 15)]),
        preset("cursor", "Cursor", Cur::Usd, &[("프로", 20), ("울트라", 200)]),
        preset("steam", "Steam", Cur::Krw, &[("월 예상 지출", 30_000)]),
        preset("playstation", "PlayStation", Cur::Krw,
            &[("에센셜", 9_900), ("익스트라", 15_900), ("디럭스", 17_900)]),
        preset("speak", "Speak", Cur::Usd, &[("플러스", 16)]),
        preset("telegram", "Telegram", Cur::Usd, &[("프리미엄", 5)]),
        preset("discord", "Discord", Cur::Usd, &[("니트로", 10), ("니트로 베이직", 3)]),
        preset("nintendo", "Nintendo", Cur::Krw, &[("개인 30일", 4_200), ("패밀리 30일", 8_100)]),
    ]
});

/// 근사 환율(원/USD, 정수 원) 기본값 — 대략치가 목적이다(고시환율 아님).
const USD_RATE_DEFAULT: u32 = 1_450;

/// 근사 환율 세션 상태 — UI에서 편집하면 프로세스 동안 유지된다(저장 없음).
static USD_RATE: RwLock<u32> = RwLock::new(USD_RATE_DEFAULT);

/// 현재 근사 환율(원/USD).
pub fn usd_rate() -> u32 {
    *USD_RATE.read().expect("환율 락")
}

/// 근사 환율 변경 — 0·비정상값은 무시한다(기본값 유지).
pub fn set_usd_rate(v: u32) {
    if (100..=100_000).contains(&v) {
        *USD_RATE.write().expect("환율 락") = v;
    }
}

/// KRW 환산 — KRW 플랜은 그대로, USD 플랜은 근사 환율을 곱해 원으로 올림
/// (백 원 자리 — 표기·입력 모두 정수 원).
pub fn krw(plan_amount: i64, cur: Cur, rate: u32) -> i64 {
    match cur {
        Cur::Krw => plan_amount,
        Cur::Usd => (plan_amount * i64::from(rate) + 99) / 100 * 100,
    }
}

/// 카탈로그 순회 — UI의 기업 그리드가 순서대로 쓴다.
pub fn presets() -> &'static [SubPreset] {
    &PRESETS
}

/// 기업 프리셋 생성 이름 — "기업 · 플랜" 한 덩어리(구독 행 이름, 스펙 예시).
pub fn sub_name(p: &SubPreset, plan: &SubPlan) -> String {
    format!("{} · {}", p.label, plan.name)
}

fn preset(key: &str, label: &str, cur: Cur, plans: &[(&str, i64)]) -> SubPreset {
    SubPreset {
        key: key.into(),
        label: label.into(),
        plans: plans
            .iter()
            .map(|(name, amount)| SubPlan {
                name: (*name).into(),
                amount: *amount,
                cycle: SubCycle::Monthly,
                cur,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::life_icons;

    #[test]
    fn 카탈로그는_유일한_키와_플랜_이상을_가진다() {
        let mut keys: Vec<&str> = Vec::new();
        for p in presets() {
            keys.push(&p.key);
            assert!(!p.label.trim().is_empty(), "{} 라벨 있음", p.key);
            assert!(!p.plans.is_empty(), "{} 기업은 요금제 1개 이상", p.key);
            for plan in &p.plans {
                assert!(plan.amount > 0, "{} · {} 금액은 양수", p.key, plan.name);
                assert!(!plan.name.trim().is_empty(), "{} 플랜 이름 있음", p.key);
                assert_eq!(plan.cycle, SubCycle::Monthly, "카탈로그는 월간만(모듈 주석)");
                if plan.cur == Cur::Usd {
                    assert!(plan.amount <= 1_000, "USD 플랜은 달러액이어야 한다: {}", plan.name);
                }
            }
        }
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), presets().len(), "기업 키 유일");
    }

    #[test]
    fn 모든_기업은_브랜드_아이콘을_가진다() {
        for p in presets() {
            assert!(life_icons::has_icon(&p.key), "{} 아이콘 누락(life_icons)", p.key);
        }
    }

    #[test]
    fn 생성_이름은_기업과_플랜을_접는다() {
        let yt = presets().iter().find(|p| p.key == "youtube").expect("유튜브 프리셋");
        let family = yt.plans.iter().find(|x| x.name == "패밀리").expect("패밀리 플랜");
        assert_eq!(sub_name(yt, family), "유튜브 프리미엄 · 패밀리");
    }

    #[test]
    fn usd는_근사_환율로_krw가_된다() {
        // KRW 플랜은 무변환.
        let krw_plan = presets().iter().find(|p| p.key == "youtube").unwrap();
        assert_eq!(krw(krw_plan.plans[0].amount, Cur::Krw, 1_450), 14_900);
        // USD — 곱한 뒤 백 원 단위 반올림(올림): 20 × 1,450 = 29,000.
        assert_eq!(krw(20, Cur::Usd, 1_450), 29_000);
        // 센 단위 잔여는 백 원 자리로 올린다: 10 × 1,335 = 13,350 → 13,400.
        assert_eq!(krw(10, Cur::Usd, 1_335), 13_400);
    }

    #[test]
    fn 환율_변경은_세션에_유지되고_비정상값은_거절한다() {
        let origin = usd_rate();
        set_usd_rate(1_500);
        assert_eq!(usd_rate(), 1_500);
        set_usd_rate(0);
        assert_eq!(usd_rate(), 1_500, "0은 무시 — 기본값 유지");
        set_usd_rate(200_000);
        assert_eq!(usd_rate(), 1_500, "상식 밖 값 무시");
        set_usd_rate(origin);
    }
}
