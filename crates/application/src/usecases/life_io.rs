//! 생활 I/O — 내보내기 규격([`LifeExport`])과 가져오기([`import_life`],
//! v15·v16). 정본 5종의 영속화는 [`Usecases`]의 생활 port를 통해서만 이뤄진다
//! ([`manage_life`]와 같은 경계).
//!
//! ## 내보내기 규격
//!
//! [`LifeExport`]는 생활 정본 5종(납기·구독·인물·경조사·저축 목표)과
//! 복원 대상 부속 행 6종(완납·구독 결제·체크인 로그 + v16 추가 기념일·
//! 선물·기여 로그)을 한 문서로 옮기는 serde 직렬화 규격이다. 필드 표기는
//! domain serde와 같은 기본(snake_case)을 따른다 — JSON·CSV 내보내기
//! (app 계층)도 이 구조체를 재사용해야 같은 문서가 나온다. app은 이 crate의
//! 유스케이스를 직접 호출하지 않으므로 `LoadLife` 스냅샷(`LoadLifeResult`)
//! 의 11개 목록을 여기 필드로 옮겨 채운다(`exported_at`은 표시 존 기준
//! 현재 시각).
//!
//! ## 가져오기 의미론 — 병합 업서트(전체 교체가 아니다)
//!
//! [`import_life`]는 payload의 행을 **id 기준으로 병합 업서트**한다.
//!
//! - 같은 id의 기존 행이 있으면 payload 행으로 **덮어쓴다**(스냅샷 upsert).
//! - 없는 id는 **추가**한다.
//! - payload에 없는 기존 행은 **그대로 둔다** — DB에 납기 2행이 있을 때
//!   1행짜리 payload를 가져오면 2행이 모두 남고, id가 겹치는 1행만 payload
//!   내용으로 바뀐다. 가져오기는 지우지 않는다.
//! - 검증 실패 행(빈 이름·범위 밖 값 — 수동 입력과 같은 계약)과 해석 실패
//!   행(id가 ULID가 아닌 행 등)은 **조용히 건너뛴다** — 오류 메시지에 행
//!   내용을 수집하지 않는다(민감 데이터가 오류 경로로 새지 않는다).
//! - **로그 3종(완납·구독 결제·체크인)과 v16 3테이블(추가 기념일·선물·기여
//!   로그)은 삽입 전용으로 복원한다** — id가 이미 있으면 아무 것도 바꾸지
//!   않고 `false`(덮어쓰기 없음 — 당월 규약·유니크 충돌과 애초에 만날 일이
//!   없는 의미론). FK 대상(납기·구독·인물·저축 목표)이 DB와 payload 양쪽에
//!   모두 없는 고아 행도 건너뛴다. 복원 순서는 정본 5종 뒤다 — payload로
//!   새로 들어온 FK 대상이 로그보다 먼저 존재해야 한다. 같은 id가 payload
//!   안에 두 번 나오면 첫 행만 적용되고 두 번째 행은 이미 존재해 건너뛴다
//!   (이중 계산 없음).
//! - 종별로 독립 적용이다 — 중간에 저장소 오류가 나면 앞서 적용된 종은
//!   남는다(단일 트랜잭션이 아니다).
//! - payload는 10MB 상한이다 — 비정상 입력의 무한 파싱을 막는 가드다.

use domain::chrono::{DateTime, FixedOffset};
use domain::{
    Bill, BillPayment, Checkin, Gift, Occasion, Person, PersonDate, SavingContribution,
    SavingGoal, SubPayment, Subscription,
};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::usecases::Usecases;

/// 생활 데이터 내보내기 문서(v16) — JSON 내보내기·가져오기가 함께 쓰는
/// 직렬화 규격. 필드 순서·이름은 저장 규격이므로 바꾸지 않는다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LifeExport {
    /// 납기 정본 — 보관(archived) 행 포함 전체.
    pub bills: Vec<Bill>,
    /// 완납 로그 — 참조용(가져오기 대상 아님).
    pub payments: Vec<BillPayment>,
    /// 구독 정본 — Cancelled 포함 전체.
    pub subscriptions: Vec<Subscription>,
    /// 구독 결제 로그 — 참조용(가져오기 대상 아님).
    pub sub_payments: Vec<SubPayment>,
    /// 인물 정본 — 보관 행 포함 전체.
    pub people: Vec<Person>,
    /// 체크인 로그 — 참조용(가져오기 대상 아님).
    pub checkins: Vec<Checkin>,
    /// 경조사 장부 — 수수(v15) 포함.
    pub occasions: Vec<Occasion>,
    /// 저축 목표 — 보관 행 포함 전체.
    pub savings: Vec<SavingGoal>,
    /// 인물 추가 기념일(v16) — 복원(삽입 전용) 대상.
    pub person_dates: Vec<PersonDate>,
    /// 선물 기록(v16) — 복원(삽입 전용) 대상.
    pub gifts: Vec<Gift>,
    /// 저축 기여 로그(v16) — 복원(삽입 전용) 대상.
    pub saving_contributions: Vec<SavingContribution>,
    /// 내보낸 시각 — 표기 전용(가져오기가 읽지 않는다).
    pub exported_at: DateTime<FixedOffset>,
}

/// 가져오기 결과 — 종별 적용(저장) 건수와 건너뜀 합계. UI 요약("N건 적용,
/// M건 건너뜀")이 이 필드에서 계산된다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImportReport {
    pub bills: usize,
    /// 완납 로그 복원(삽입 전용) 건수.
    pub payments: usize,
    pub subs: usize,
    /// 구독 결제 로그 복원(삽입 전용) 건수.
    pub sub_payments: usize,
    pub people: usize,
    /// 체크인 로그 복원(삽입 전용) 건수.
    pub checkins: usize,
    pub occasions: usize,
    pub savings: usize,
    /// 추가 기념일 복원(삽입 전용, v16) 건수.
    pub person_dates: usize,
    /// 선물 기록 복원(삽입 전용, v16) 건수.
    pub gifts: usize,
    /// 저축 기여 로그 복원(삽입 전용, v16) 건수.
    pub saving_contributions: usize,
    /// 적용되지 않은 행 수 — 해석 실패·계약 위반·id 중복(기존·payload 내
    /// 모두)·고아(FK 대상 부재)의 전체 합산. 오류가 아니라 계약이므로
    /// 보고서가 세어 알린다.
    pub skipped: usize,
}

/// payload 바이트 상한 — 10MB. 정상 export 문서(수천 행)보다 훨씬 큰
/// 비정상 입력의 무한 파싱을 막는 가드다.
const MAX_PAYLOAD_BYTES: usize = 10_000_000;

/// 생활 데이터 가져오기(v15·v16) — export 규격 JSON을 종별 병합 업서트한다.
/// 의미론은 모듈 문서(병합 업서트 — 전체 교체 아님, 무효 행 건너뜀, 로그
/// 3종 + v16 3테이블 삽입 전용 복원). 문서 전체가 JSON이 아니거나
/// [`MAX_PAYLOAD_BYTES`]를 넘으면 `InvalidInput`으로 실패한다(부분 적용
/// 없음).
pub fn import_life(uc: &Usecases<'_>, payload: &str) -> AppResult<ImportReport> {
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(AppError::InvalidInput(format!(
            "가져오기 payload가 상한({MAX_PAYLOAD_BYTES}바이트)를 넘는다"
        )));
    }
    let doc: serde_json::Value = serde_json::from_str(payload)
        .map_err(|_| AppError::InvalidInput("생활 가져오기 JSON을 해석할 수 없다".into()))?;
    let mut report = ImportReport::default();

    // 납기 — 이름·납기일(1~31) 계약. 신규 행의 tracked_on 스탬프는
    // upsert_bill 기존 규약(재임포트 경로)을 그대로 따른다.
    for row in rows(&doc, "bills") {
        let Ok(bill) = serde_json::from_value::<Bill>(row) else {
            report.skipped += 1;
            continue;
        };
        if bill.name.trim().is_empty()
            || domain::bill::clamp_due(2026, 1, bill.due_day).is_none()
        {
            report.skipped += 1;
            continue;
        }
        crate::usecases::manage_life::upsert_bill(uc, bill)?;
        report.bills += 1;
    }

    // 구독 — 이름·카테고리 계약(v15, `domain::valid_category` 단일 출처).
    for row in rows(&doc, "subscriptions") {
        let Ok(sub) = serde_json::from_value::<Subscription>(row) else {
            report.skipped += 1;
            continue;
        };
        if sub.name.trim().is_empty() || !domain::valid_category(sub.category.as_deref()) {
            report.skipped += 1;
            continue;
        }
        crate::usecases::manage_life::upsert_subscription(uc, sub)?;
        report.subs += 1;
    }

    // 인물 — 이름·연락 주기(≥1일) 계약.
    for row in rows(&doc, "people") {
        let Ok(person) = serde_json::from_value::<Person>(row) else {
            report.skipped += 1;
            continue;
        };
        if person.name.trim().is_empty() || person.cycle_days < 1 {
            report.skipped += 1;
            continue;
        }
        crate::usecases::manage_life::upsert_person(uc, person)?;
        report.people += 1;
    }

    // 경조사 — 상대 이름 계약(날짜·종류·수수는 도메인 타입이 보장).
    for row in rows(&doc, "occasions") {
        let Ok(occasion) = serde_json::from_value::<Occasion>(row) else {
            report.skipped += 1;
            continue;
        };
        if occasion.name.trim().is_empty() {
            report.skipped += 1;
            continue;
        }
        crate::usecases::manage_life::upsert_occasion(uc, occasion)?;
        report.occasions += 1;
    }

    // 저축 목표 — 이름·음수 금액 계약.
    for row in rows(&doc, "savings") {
        let Ok(goal) = serde_json::from_value::<SavingGoal>(row) else {
            report.skipped += 1;
            continue;
        };
        if goal.name.trim().is_empty() || goal.target_amount < 0 || goal.current_amount < 0 {
            report.skipped += 1;
            continue;
        }
        crate::usecases::manage_life::upsert_saving(uc, goal)?;
        report.savings += 1;
    }

    // ── 로그 3종 복원(삽입 전용) — 정본 5종 뒤에서(FK 대상 선보장) ──
    // 완납 로그 — FK 대상이 DB·payload 양쪽에 없으면 고아라 건너뛴다.
    for row in rows(&doc, "payments") {
        let Ok(p) = serde_json::from_value::<BillPayment>(row) else {
            report.skipped += 1;
            continue;
        };
        if !uc.bills.bill_exists(p.bill_id)? {
            report.skipped += 1;
            continue;
        }
        if uc.bills.restore_payment(&p)? {
            report.payments += 1;
        } else {
            report.skipped += 1;
        }
    }

    // 구독 결제 로그 — 같은 고아 규약.
    for row in rows(&doc, "sub_payments") {
        let Ok(p) = serde_json::from_value::<SubPayment>(row) else {
            report.skipped += 1;
            continue;
        };
        if !uc.subs.sub_exists(p.sub_id)? {
            report.skipped += 1;
            continue;
        }
        if uc.subs.restore_sub_payment(&p)? {
            report.sub_payments += 1;
        } else {
            report.skipped += 1;
        }
    }

    // 체크인 로그 — 같은 고아 규약.
    for row in rows(&doc, "checkins") {
        let Ok(c) = serde_json::from_value::<Checkin>(row) else {
            report.skipped += 1;
            continue;
        };
        if !uc.people.person_exists(c.person_id)? {
            report.skipped += 1;
            continue;
        }
        if uc.people.restore_checkin(&c)? {
            report.checkins += 1;
        } else {
            report.skipped += 1;
        }
    }

    // ── v16 3테이블 복원(삽입 전용) — FK 대상(인물·저축 목표)이 위에서
    // 모두 자리 잡은 뒤다. 고아 규약은 로그 3종과 같다. ──
    // 추가 기념일 — 대상 인물이 DB·payload 양쪽에 없으면 고아라 건너뛴다.
    for row in rows(&doc, "person_dates") {
        let Ok(pd) = serde_json::from_value::<PersonDate>(row) else {
            report.skipped += 1;
            continue;
        };
        if !uc.people.person_exists(pd.person_id)? {
            report.skipped += 1;
            continue;
        }
        if uc.people.restore_person_date(&pd)? {
            report.person_dates += 1;
        } else {
            report.skipped += 1;
        }
    }

    // 선물 기록 — 같은 고아 규약.
    for row in rows(&doc, "gifts") {
        let Ok(g) = serde_json::from_value::<Gift>(row) else {
            report.skipped += 1;
            continue;
        };
        if !uc.people.person_exists(g.person_id)? {
            report.skipped += 1;
            continue;
        }
        if uc.people.restore_gift(&g)? {
            report.gifts += 1;
        } else {
            report.skipped += 1;
        }
    }

    // 저축 기여 로그 — 대상 목표 기준의 같은 고아 규약.
    for row in rows(&doc, "saving_contributions") {
        let Ok(c) = serde_json::from_value::<SavingContribution>(row) else {
            report.skipped += 1;
            continue;
        };
        if !uc.savings.saving_exists(c.saving_id)? {
            report.skipped += 1;
            continue;
        }
        if uc.savings.restore_saving_contribution(&c)? {
            report.saving_contributions += 1;
        } else {
            report.skipped += 1;
        }
    }

    Ok(report)
}

/// 문서에서 종 배열을 꺼낸다 — 필드가 없거나 배열이 아니면 빈 목록
/// (해당 종 0행으로 취급). 부분 문서(일부 종만 있는 payload)도 받는다.
fn rows(doc: &serde_json::Value, key: &str) -> Vec<serde_json::Value> {
    doc.get(key).and_then(|v| v.as_array()).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppError;
    use crate::ports::notification::{InMemoryNotificationQueue, NotificationPayload, NotificationSink};
    use crate::ports::life_repository::{
        BillRepository, OccasionRepository, PersonRepository, SavingGoalRepository,
        SubscriptionRepository,
    };
    use crate::ports::{
        InMemoryProviderRegistry, StoreBillRepository, StoreEventRepository,
        StoreOccasionRepository, StorePersonRepository, StoreSavingGoalRepository, StoreSettings,
        StoreSubscriptionRepository, StoreTaskRepository,
    };
    use crate::state::{OpKey, ServiceState};
    use crate::sync::OutboxQueue;
    use domain::chrono::{NaiveDate, TimeZone};
    use domain::{BillId, OccasionId, PersonId, SavingGoalId, SubscriptionId, TzName};
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    struct NoopSink;

    impl NotificationSink for NoopSink {
        fn fire(&self, _payload: &NotificationPayload) -> crate::error::AppResult<()> {
            Ok(())
        }
    }

    /// manage_life 테스트의 조립 패턴 — tempdir Store + 생활 리포지토리를
    /// `Usecases` 번들에 직접 꽂는 함수 수준 테스트(결정적 시각 2026-10-05).
    fn uc(dir: &tempfile::TempDir) -> Usecases<'static> {
        let store =
            Arc::new(storage::Store::open(dir.path().join("life_io.db")).expect("store 열기"));
        let events: &'static dyn crate::ports::EventRepository =
            Box::leak(Box::new(StoreEventRepository::new(store.clone())));
        let tasks: &'static dyn crate::ports::TaskRepository =
            Box::leak(Box::new(StoreTaskRepository::new(store.clone())));
        let categories: &'static dyn crate::ports::CategoryRepository =
            Box::leak(Box::new(crate::ports::StoreCategoryRepository::new(store.clone())));
        let bills: &'static dyn BillRepository =
            Box::leak(Box::new(StoreBillRepository::new(store.clone())));
        let subs: &'static dyn SubscriptionRepository =
            Box::leak(Box::new(StoreSubscriptionRepository::new(store.clone())));
        let people: &'static dyn PersonRepository =
            Box::leak(Box::new(StorePersonRepository::new(store.clone())));
        let occasions: &'static dyn OccasionRepository =
            Box::leak(Box::new(StoreOccasionRepository::new(store.clone())));
        let savings: &'static dyn SavingGoalRepository =
            Box::leak(Box::new(StoreSavingGoalRepository::new(store.clone())));
        let providers: &'static dyn crate::ports::ProviderRegistry =
            Box::leak(Box::new(InMemoryProviderRegistry::new(Vec::new())));
        let settings: &'static dyn crate::ports::SettingsStore =
            Box::leak(Box::new(StoreSettings::new(store.clone())));
        let queue: &'static dyn crate::ports::NotificationQueue =
            Box::leak(Box::new(InMemoryNotificationQueue::new()));
        let sink: &'static dyn NotificationSink = Box::leak(Box::new(NoopSink));
        let outbox: &'static OutboxQueue = Box::leak(Box::new(OutboxQueue::new(store)));
        let pending_ops: &'static Mutex<HashSet<OpKey>> =
            Box::leak(Box::new(Mutex::new(HashSet::new())));
        let state: &'static Mutex<ServiceState> =
            Box::leak(Box::new(Mutex::new(ServiceState::default())));
        let view_tz: &'static TzName = Box::leak(Box::new(TzName::new("Asia/Seoul").expect("tz")));
        let now = view_tz.resolve_wall_clock(
            NaiveDate::from_ymd_opt(2026, 10, 5)
                .unwrap()
                .and_hms_opt(12, 0, 0)
                .unwrap(),
        );
        Usecases {
            events,
            categories,
            tasks,
            bills,
            subs,
            people,
            occasions,
            savings,
            providers,
            settings,
            queue,
            sink,
            outbox,
            pending_ops,
            state,
            view_tz,
            now,
        }
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn bill_json(id: &str, name: &str, due_day: u8) -> serde_json::Value {
        serde_json::json!({
            "id": id, "name": name, "due_day": due_day, "amount_hint": null,
            "memo": null, "archived": false
        })
    }

    #[test]
    fn 규격_문서는_직렬화를_왕복한다() {
        // LifeExport — export·import가 같은 문서 모양을 쓰는지의 근거.
        let doc = LifeExport {
            bills: Vec::new(),
            payments: Vec::new(),
            subscriptions: vec![Subscription {
                id: SubscriptionId::generate(),
                name: "넷플릭스".into(),
                amount: 17_000,
                cycle: domain::SubCycle::Monthly,
                anchor_on: d(2026, 9, 17),
                status: domain::SubStatus::Active,
                started_on: None,
                cancelled_on: None,
                memo: None,
                icon: None,
                trial_end: Some(d(2026, 10, 20)),
                category: Some("video".into()),
                paused_until: None,
                sort_order: 0,
            }],
            sub_payments: Vec::new(),
            people: Vec::new(),
            checkins: Vec::new(),
            occasions: vec![Occasion {
                id: OccasionId::generate(),
                kind: domain::OccasionKind::Wedding,
                name: "김철수".into(),
                date: d(2026, 10, 3),
                amount: Some(50_000),
                memo: None,
                direction: domain::OccasionDirection::Received,
                remind_days: None,
                relation: None,
            }],
            savings: Vec::new(),
            person_dates: vec![domain::PersonDate {
                id: domain::PersonDateId::generate(),
                person_id: PersonId::generate(),
                kind: "결혼기념일".into(),
                date: d(2015, 10, 17),
            }],
            gifts: vec![domain::Gift {
                id: domain::GiftId::generate(),
                person_id: PersonId::generate(),
                direction: domain::GiftDirection::Given,
                item: "커피 원두".into(),
                amount: Some(35_000),
                on_date: d(2026, 9, 15),
                is_idea: false,
            }],
            saving_contributions: vec![domain::SavingContribution {
                id: domain::SavingContributionId::generate(),
                saving_id: SavingGoalId::generate(),
                amount: -20_000,
                on_date: d(2026, 10, 1),
            }],
            exported_at: FixedOffset::east_opt(9 * 3600)
                .unwrap()
                .with_ymd_and_hms(2026, 10, 5, 12, 0, 0)
                .unwrap(),
        };
        let json = serde_json::to_value(&doc).unwrap();
        // 표기는 snake_case 기본(domain serde와 같다) — 문서 규격 고정.
        assert!(json.get("sub_payments").is_some(), "snake_case 필드명 고정");
        assert!(json.get("exported_at").is_some());
        assert!(json.get("person_dates").is_some(), "v16 필드명 고정");
        assert!(json.get("saving_contributions").is_some());
        // v16 3테이블 — 문서 안에서 값 그대로 왕복한다(방향·음수 인출 포함).
        assert_eq!(json["gifts"][0]["direction"], "given");
        assert_eq!(json["saving_contributions"][0]["amount"], -20_000);
        let back: LifeExport = serde_json::from_value(json).unwrap();
        assert_eq!(back, doc);
    }

    #[test]
    fn 가져오기는_병합_업서트다_기존_행을_지우지_않는다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        // DB에 납기 2행 — b1(가져올 행), b2(payload에 없는 행).
        let b1 = domain::Bill {
            id: BillId::generate(),
            name: "전기".into(),
            due_day: 25,
            amount_hint: None,
            memo: None,
            archived: false,
            tracked_on: None,
        };
        let b2 = domain::Bill { id: BillId::generate(), name: "가스".into(), due_day: 15, ..b1.clone() };
        crate::usecases::manage_life::upsert_bill(&u, b1.clone()).expect("납기 1");
        crate::usecases::manage_life::upsert_bill(&u, b2).expect("납기 2");

        // payload — b1만(이름·납기일 변경), b2 없음.
        let payload = serde_json::json!({
            "bills": [bill_json(&b1.id.to_string(), "전기료", 5)]
        })
        .to_string();

        let report = import_life(&u, &payload).expect("가져오기");
        assert_eq!(
            report,
            ImportReport { bills: 1, skipped: 0, ..ImportReport::default() },
            "무효 행 없는 payload — 건너뜀 0"
        );

        // 병합 — b1은 payload 내용으로 덮어쓰고, b2는 그대로 남는다(2행 유지).
        let life = crate::usecases::manage_life::load_life(&u).expect("조회");
        assert_eq!(life.bills.len(), 2, "payload에 없는 행은 지우지 않는다");
        let got = life.bills.iter().find(|b| b.id == b1.id).unwrap();
        assert_eq!(got.name, "전기료", "겹치는 id는 payload로 덮어쓴다");
        assert_eq!(got.due_day, 5);
        assert!(life.bills.iter().any(|b| b.name == "가스"), "없는 행 무영향");
    }

    #[test]
    fn 가져오기는_무효_행을_건너뛰고_유효_행만_적용한다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let valid_bill = bill_json(&BillId::generate().to_string(), "전기", 25);
        let payload = serde_json::json!({
            "bills": [
                valid_bill,
                bill_json(&BillId::generate().to_string(), "   ", 25),   // 빈 이름
                bill_json(&BillId::generate().to_string(), "통신", 0),   // 납기일 0
                bill_json(&BillId::generate().to_string(), "물", 32),    // 납기일 32
                serde_json::json!({ "id": "ulid-아님", "name": "파손 행" }), // 해석 실패
            ],
            "subscriptions": [
                { "id": SubscriptionId::generate().to_string(), "name": "넷플릭스",
                  "amount": 17000, "cycle": "Monthly", "anchor_on": "2026-09-17",
                  "status": "Active", "started_on": null, "cancelled_on": null,
                  "memo": null, "category": "video" },
                { "id": SubscriptionId::generate().to_string(), "name": " ",
                  "amount": 1000, "cycle": "Monthly", "anchor_on": "2026-09-17",
                  "status": "Active", "started_on": null, "cancelled_on": null,
                  "memo": null, "category": null },
                { "id": SubscriptionId::generate().to_string(), "name": "유튜브",
                  "amount": 1000, "cycle": "Monthly", "anchor_on": "2026-09-17",
                  "status": "Active", "started_on": null, "cancelled_on": null,
                  "memo": null, "category": "ABCDEFGHIJKLMNOPQRSTU" },
            ],
            "people": [
                { "id": PersonId::generate().to_string(), "name": "엄마",
                  "relation": "가족", "cycle_days": 7, "memo": null, "archived": false },
                { "id": PersonId::generate().to_string(), "name": "빈 이름",
                  "relation": "가족", "cycle_days": 0, "memo": null, "archived": false },
            ],
            "occasions": [
                { "id": OccasionId::generate().to_string(), "kind": "Wedding",
                  "name": "김철수", "date": "2026-10-03", "amount": 50000,
                  "memo": null, "direction": "Received" },
                { "id": OccasionId::generate().to_string(), "kind": "Wedding",
                  "name": "", "date": "2026-10-03", "amount": null,
                  "memo": null, "direction": "Sent" },
            ],
            "savings": [
                { "id": SavingGoalId::generate().to_string(), "name": "비상금",
                  "target_amount": 1_000_000, "current_amount": 0, "archived": false },
                { "id": SavingGoalId::generate().to_string(), "name": "음수",
                  "target_amount": -1, "current_amount": 0, "archived": false },
            ],
        })
        .to_string();

        let report = import_life(&u, &payload).expect("무효 행은 건너뛰고 성공");
        assert_eq!(
            report,
            ImportReport {
                bills: 1,
                subs: 1,
                people: 1,
                occasions: 1,
                savings: 1,
                skipped: 9,
                ..ImportReport::default()
            },
            "유효 행만 적용 — 나머지(해석 실패 4·계약 위반 5)는 건너뜀 합산"
        );

        // 적용된 행 — 수수(v15)Received도 그대로 왕복된다.
        let life = crate::usecases::manage_life::load_life(&u).expect("조회");
        assert_eq!(life.bills.len(), 1);
        assert_eq!(life.subs.len(), 1);
        assert_eq!(life.subs[0].category.as_deref(), Some("video"));
        assert_eq!(life.people.len(), 1);
        assert_eq!(life.occasions.len(), 1);
        assert_eq!(life.occasions[0].direction, domain::OccasionDirection::Received);
        assert_eq!(life.savings.len(), 1);

        // 건너뛴 카테고리 초과 행(21자)이 저장소에 없는지 — subs 1행으로 확인.
        // (위 payload의 세 번째 구독 — 21자 카테고리 — 는 valid_category 거부)
    }

    #[test]
    fn json이_아니면_부분_적용_없이_실패한다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let err = import_life(&u, "완전히 JSON이 아닌 payload")
            .expect_err("해석 실패는 InvalidInput");
        assert!(matches!(err, AppError::InvalidInput(_)), "{err:?}");
        let life = crate::usecases::manage_life::load_life(&u).expect("조회");
        assert!(
            life.bills.is_empty() && life.subs.is_empty() && life.people.is_empty(),
            "문서 해석 실패는 부분 적용 없이 전체 실패"
        );

        // 종 배열 누락(부분 문서) — 있는 종만 적용한다.
        let payload = serde_json::json!({ "bills": [bill_json(&BillId::generate().to_string(), "전기", 25)] })
            .to_string();
        let report = import_life(&u, &payload).expect("부분 문서도 받는다");
        assert_eq!(report.bills, 1);
        assert_eq!(report.subs, 0, "없는 종은 0행");
        assert_eq!(report.skipped, 0);
    }

    #[test]
    fn 로그는_삽입_전용으로_복원된다() {
        // 백업 완전성 — export 문서의 완납·구독 결제·체크인·기념일·선물·기여
        // 로그가 새 DB에 그대로 돌아온다(정본 5종 뒤 복원이라 payload 신규
        // FK 대상도 성립).
        let src = tempfile::tempdir().expect("tempdir");
        let dst = tempfile::tempdir().expect("tempdir");
        let from = uc(&src);
        let to = uc(&dst);

        // 원본 DB — 정본 + 로그 각 1건.
        let bill = domain::Bill {
            id: BillId::generate(),
            name: "전기".into(),
            due_day: 25,
            amount_hint: None,
            memo: None,
            archived: false,
            tracked_on: None,
        };
        crate::usecases::manage_life::upsert_bill(&from, bill.clone()).expect("납기");
        crate::usecases::manage_life::pay_bill(
            &from,
            bill.id,
            "2026-10".into(),
            Some(48_700),
        )
        .expect("완납");
        let sub = Subscription {
            id: SubscriptionId::generate(),
            name: "넷플릭스".into(),
            amount: 17_000,
            cycle: domain::SubCycle::Monthly,
            anchor_on: d(2026, 9, 17),
            status: domain::SubStatus::Active,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: None,
            paused_until: None,
            sort_order: 0,
        };
        crate::usecases::manage_life::upsert_subscription(&from, sub.clone()).expect("구독");
        crate::usecases::manage_life::pay_subscription(&from, sub.id, d(2026, 9, 17), 15_500)
            .expect("구독 결제");
        let person = domain::Person {
            id: PersonId::generate(),
            name: "엄마".into(),
            relation: "가족".into(),
            cycle_days: 7,
            memo: None,
            archived: false,
            birthday: None,
            favorite: false,
        };
        crate::usecases::manage_life::upsert_person(&from, person.clone()).expect("인물");
        crate::usecases::manage_life::checkin(&from, person.id, Some("통화".into()))
            .expect("체크인");
        // v16 3테이블 — 추가 기념일·선물·기여 로그도 왕복 완전성 대상이다.
        // id는 유스케이스(또는 생성 시점)가 발급하므로 기대값은 원본 스냅샷에서
        // 가져온다(payment·sub_payment와 같은 방식).
        crate::usecases::manage_life::add_person_date(
            &from,
            person.id,
            "결혼기념일".into(),
            d(2015, 10, 17),
        )
        .expect("기념일");
        crate::usecases::manage_life::add_gift(
            &from,
            domain::Gift {
                id: domain::GiftId::generate(),
                person_id: person.id,
                direction: domain::GiftDirection::Given,
                item: "커피 원두".into(),
                amount: Some(35_000),
                on_date: d(2026, 9, 15),
                is_idea: false,
            },
        )
        .expect("선물");
        let goal = domain::SavingGoal {
            id: SavingGoalId::generate(),
            name: "비상금".into(),
            target_amount: 1_000_000,
            current_amount: 50_000,
            archived: false,
        };
        crate::usecases::manage_life::upsert_saving(&from, goal.clone()).expect("저축");
        crate::usecases::manage_life::add_saving_contribution(&from, goal.id, 50_000, d(2026, 10, 1))
            .expect("기여");

        // export 문서 조립(app이 LoadLifeResult에서 만드는 것과 같은 모양) —
        // 빈 DB로 가져온다.
        let life = crate::usecases::manage_life::load_life(&from).expect("원본 조회");
        let payment = life.payments[0].clone();
        let sub_payment = life.sub_payments[0].clone();
        let checkin = life.checkins[0].clone();
        let person_date = life.person_dates[0].clone();
        let gift = life.gifts[0].clone();
        let contribution = life.saving_contributions[0].clone();
        assert_eq!(person_date.kind, "결혼기념일", "id 발급 경유 기념일 1건");
        assert_eq!(gift.item, "커피 원두", "id 발급 경유 선물 1건");
        assert_eq!(contribution.amount, 50_000, "기여 로그 1건");
        let doc = LifeExport {
            bills: life.bills,
            payments: life.payments,
            subscriptions: life.subs,
            sub_payments: life.sub_payments,
            people: life.people,
            checkins: life.checkins,
            occasions: life.occasions,
            savings: life.savings,
            person_dates: life.person_dates,
            gifts: life.gifts,
            saving_contributions: life.saving_contributions,
            exported_at: from.now,
        };
        let report = import_life(&to, &serde_json::to_string(&doc).unwrap()).expect("복원");
        assert_eq!(
            report,
            ImportReport {
                bills: 1,
                payments: 1,
                subs: 1,
                sub_payments: 1,
                people: 1,
                checkins: 1,
                occasions: 0,
                savings: 1,
                person_dates: 1,
                gifts: 1,
                saving_contributions: 1,
                skipped: 0,
            },
            "정본 5종 + 로그(v16 3테이블 포함) 전부 적용"
        );

        // 복원된 로그 — 실납부액·기간·메모까지 그대로(파생 재계산의 근거).
        let restored = crate::usecases::manage_life::load_life(&to).expect("복원 조회");
        assert_eq!(restored.payments, vec![payment.clone()], "완납 로그 왕복");
        assert_eq!(restored.sub_payments[0].id, sub_payment.id, "구독 결제 로그 왕복");
        assert_eq!(restored.sub_payments[0].amount, 15_500);
        assert_eq!(restored.checkins, vec![checkin], "체크인 로그 왕복");
        assert_eq!(restored.bills.len(), 1);
        assert_eq!(restored.person_dates, vec![person_date], "추가 기념일 왕복");
        assert_eq!(restored.gifts, vec![gift], "선물 왕복");
        assert_eq!(
            restored.saving_contributions,
            vec![contribution.clone()],
            "기여 로그 왕복"
        );

        // 같은 문서 재가져오기 — 모든 로그 id가 이미 있어 전부 건너뜀(무이중).
        let again = import_life(&to, &serde_json::to_string(&doc).unwrap()).expect("재복원");
        assert_eq!(again.payments, 0, "기존 완납 id는 덮어쓰지 않는다");
        assert_eq!(again.sub_payments, 0);
        assert_eq!(again.checkins, 0);
        assert_eq!(again.person_dates, 0, "기존 기념일 id는 덮어쓰지 않는다");
        assert_eq!(again.gifts, 0, "기존 선물 id는 덮어쓰지 않는다");
        assert_eq!(again.saving_contributions, 0, "기존 기여 id는 덮어쓰지 않는다");
        assert_eq!(again.bills, 1, "정본 병합 업서트는 id 겹침에도 적용");
        assert_eq!(again.skipped, 6, "로그(완납·구독결제·체크인·기념일·선물·기여)는 건너뜀 합산");
        let after = crate::usecases::manage_life::load_life(&to).expect("재조회");
        assert_eq!(after.payments, vec![payment], "로그 원본 보존 — 이중 행 없음");
        assert_eq!(after.sub_payments.len(), 1);
        assert_eq!(after.checkins.len(), 1);
        assert_eq!(after.person_dates.len(), 1);
        assert_eq!(after.gifts.len(), 1);
        assert_eq!(after.saving_contributions, vec![contribution], "재복원 후에도 1건");
    }

    #[test]
    fn v16_고아_행은_건너뛰고_센다() {
        // FK 대상(인물·저축 목표)이 DB·payload 양쪽에 모두 없는 v16 행 —
        // 체크인 고아와 같은 계약으로 조용히 건너뛴다.
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let payload = serde_json::json!({
            "person_dates": [{
                "id": domain::PersonDateId::generate().to_string(),
                "person_id": PersonId::generate().to_string(),
                "kind": "결혼기념일", "date": "2015-10-17"
            }],
            "gifts": [{
                "id": domain::GiftId::generate().to_string(),
                "person_id": PersonId::generate().to_string(),
                "direction": "given", "item": "커피 원두",
                "amount": 35_000, "on_date": "2026-09-15", "is_idea": false
            }],
            "saving_contributions": [{
                "id": domain::SavingContributionId::generate().to_string(),
                "saving_id": SavingGoalId::generate().to_string(),
                "amount": 50_000, "on_date": "2026-10-01"
            }],
        })
        .to_string();
        let report = import_life(&u, &payload).expect("고아는 오류가 아니라 스킵");
        assert_eq!(
            report,
            ImportReport { person_dates: 0, gifts: 0, saving_contributions: 0, skipped: 3, ..ImportReport::default() },
            "v16 고아 3건 — 전부 건너뜀 합산, 적용 0"
        );
        let life = crate::usecases::manage_life::load_life(&u).expect("조회");
        assert!(life.person_dates.is_empty());
        assert!(life.gifts.is_empty());
        assert!(life.saving_contributions.is_empty());
    }

    #[test]
    fn 고아_로그는_건너뛰고_센다() {
        // FK 대상이 DB·payload 양쪽에 모두 없는 로그 — 삽입 시도조차 하지 않는다.
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let payload = serde_json::json!({
            "payments": [{
                "id": "orphan-pay", "bill_id": BillId::generate().to_string(),
                "period": "2026-10", "paid_on": "2026-10-05", "amount": null
            }],
            "sub_payments": [{
                "id": domain::SubPaymentId::generate().to_string(),
                "sub_id": SubscriptionId::generate().to_string(),
                "paid_on": "2026-09-17", "amount": 15_500
            }],
            "checkins": [{
                "id": "ck-orphan", "person_id": PersonId::generate().to_string(),
                "checked_on": "2026-10-01", "memo": null
            }],
        })
        .to_string();
        let report = import_life(&u, &payload).expect("고아는 오류가 아니라 스킵");
        assert_eq!(
            report,
            ImportReport { skipped: 3, ..ImportReport::default() },
            "고아 로그 3건 — 전부 건너뜀 합산, 적용 0"
        );
        let life = crate::usecases::manage_life::load_life(&u).expect("조회");
        assert!(life.payments.is_empty());
        assert!(life.sub_payments.is_empty());
        assert!(life.checkins.is_empty());
    }

    #[test]
    fn payload는_10mb_상한이다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let big = format!("\"{}\"", "x".repeat(10_000_001));
        let err = import_life(&u, &big).expect_err("상한 초과는 InvalidInput");
        assert!(matches!(err, AppError::InvalidInput(_)), "{err:?}");

        // 경계 — 상한 이하의 비정상 입력은 크기 가드를 통과해 "JSON 해석
        // 실패"로 간다(가드가 먼저라는 순서 검증).
        let under = "[".repeat(5_000_000);
        let err = import_life(&u, &under).expect_err("JSON은 아니므로 해석 실패");
        assert!(matches!(err, AppError::InvalidInput(_)), "{err:?}");
    }

    #[test]
    fn 가져온_신규_납기는_추적_시작일을_오늘로_스탬프한다() {
        // upsert_bill 기존 규약 — 재임포트 경로도 같은 스탬프를 쓴다.
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let payload =
            serde_json::json!({ "bills": [bill_json(&BillId::generate().to_string(), "전기", 25)] })
                .to_string();
        import_life(&u, &payload).expect("가져오기");
        let got = u.bills.list().expect("목록").remove(0);
        assert_eq!(
            got.tracked_on,
            Some(d(2026, 10, 5)),
            "신규 행은 view_tz 기준 오늘로 추적 시작 — 유령 누적 미납 차단"
        );
    }
}
