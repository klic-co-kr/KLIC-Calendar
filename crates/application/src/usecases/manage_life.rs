//! ManageLife 유스케이스 — 생활 정본(v10)의 조회·변경 (스펙 2026-10-04 §5,
//! §24 usecases/). 납기·구독·인간관계·경조사(v13)·구독 결제 이력·저축 목표
//! (v14)의 영속화는 [`Usecases`]의 생활 port 5종(`bills`·`subs`·`people`·
//! `occasions`·`savings`)을 통해서만 이뤄진다 — storage 함수를 직접 알지
//! 못한다.
//!
//! ## "당월만" 규약 (스펙 §5)
//!
//! 완납·완납 해제는 **당월 기간**만 허용한다 — 과거 기간의 소급 기입과
//! 미래 기간의 선납 기록을 모두 막아 대시보드 파생(누적 미납)이 사용자
//! 입력으로 어긋나지 않게 한다. 기간 비교의 기준일은 `view_tz` 기준
//! 오늘이다(표시 존 = 데이터 존). 구독 결제 기록(v14)은 같은 규약이
//! **아니다** — next_due가 앵커 파생이라 이력 기입이 파생을 어긋나지
//! 않으므로, 과거 회차 소급 기입(이력 보정)도 허용한다.
//!
//! ## 삭제 규약 (v10 삭제 규약과 동일)
//!
//! - 납기·인물·저축 목표(v14): `archived` 소프트삭제 — 되돌리기 경로가 있다.
//! - 구독: `archived` 개념이 없고 status가 상태 관리 자체라 삭제는
//!   Cancelled 전환(해지일 = 오늘)으로 간다.
//! - 체크인: append-only 로그 — 유일한 되돌리기는 마지막 1건 취소다.
//! - 경조사(v13): 하드 삭제 — 장부 한 줄이라 소프트삭제로 남을 집계 오염이
//!   없고, 되돌리기는 폼 재입력 경로다.

use domain::chrono::NaiveDate;
use domain::{
    Bill, BillId, BillPayment, Checkin, Gift, GiftId, Occasion, OccasionId, Person, PersonDate,
    PersonDateId, PersonId, SavingContribution, SavingGoal, SavingGoalId, SubPayment, SubStatus,
    Subscription, SubscriptionId,
};

use crate::error::{AppError, AppResult};
use crate::usecases::Usecases;

/// 생활 대시보드 1회 로드 스냅샷 — 카드 파생(월 합계·D-day·누적 미납)은
/// viewmodel 몫이고 여기는 정본 행만 옮긴다.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadLifeResult {
    pub bills: Vec<Bill>,
    pub payments: Vec<BillPayment>,
    pub subs: Vec<Subscription>,
    pub people: Vec<Person>,
    pub checkins: Vec<Checkin>,
    /// 경조사(v13) — 축의금·부의금 장부, 최신순.
    pub occasions: Vec<Occasion>,
    /// 구독 결제 이력(v14) — append-only 로그, 구독별 날짜 오래된순.
    pub sub_payments: Vec<SubPayment>,
    /// 저축 목표(v14) — 미니 피기뱅크, 활성(미보관) 목록.
    pub savings: Vec<SavingGoal>,
    /// 인물 추가 기념일(v16) — 생일 외 연 반복, 인물별 날짜 오래된순.
    pub person_dates: Vec<PersonDate>,
    /// 선물 기록(v16) — 준/받은 선물·아이디어, 인물별 날짜 오래된순.
    pub gifts: Vec<Gift>,
    /// 저축 기여 로그(v16) — append-only, 목표별 날짜 오래된순.
    pub saving_contributions: Vec<SavingContribution>,
}

/// `view_tz` 기준 오늘 — 당월 판정·기록일의 단일 출처(service.rs
/// GetInsights의 `now.with_timezone(&view_tz.tz()).date_naive()`와 같은
/// 경로).
fn local_today(uc: &Usecases<'_>) -> NaiveDate {
    uc.now.with_timezone(&uc.view_tz.tz()).date_naive()
}

/// 생활 전체 조회 — 목록들을 한 번에. 부분 실패는 그대로 오류다
/// (빈 목록으로 위장하지 않는다).
pub fn load_life(uc: &Usecases<'_>) -> AppResult<LoadLifeResult> {
    Ok(LoadLifeResult {
        bills: uc.bills.list()?,
        payments: uc.bills.payments()?,
        subs: uc.subs.list()?,
        people: uc.people.list()?,
        checkins: uc.people.checkins()?,
        occasions: uc.occasions.list()?,
        sub_payments: uc.subs.payments()?,
        savings: uc.savings.list()?,
        person_dates: uc.people.list_person_dates()?,
        gifts: uc.people.list_gifts()?,
        saving_contributions: uc.savings.list_saving_contributions()?,
    })
}

/// 납기 생성·수정 — 이름·납기일(1~31) 검증. 클램프 자체는 domain
/// [`domain::bill::clamp_due`] 몫이다.
///
/// 신규 생성(활성 목록에 없는 id)이고 `tracked_on`이 비어 있으면 생성일로
/// 스탬프한다 — 누적 미납은 추적 시작일 이후 기간부터만 세므로, 납기 존재
/// 이전 달이 클리어 불가능한 유령 누적으로 쌓이지 않게 하는 것(스펙 §6).
/// 기존 행 수정은 `tracked_on`을 그대로 둔다(스냅샷 upsert).
pub fn upsert_bill(uc: &Usecases<'_>, mut bill: Bill) -> AppResult<()> {
    if bill.name.trim().is_empty() {
        return Err(AppError::InvalidInput("납기 이름이 비어 있다".into()));
    }
    if domain::bill::clamp_due(2026, 1, bill.due_day).is_none() {
        return Err(AppError::InvalidInput("납기일은 1~31이어야 한다".into()));
    }
    let is_new = !uc.bills.list()?.iter().any(|b| b.id == bill.id);
    if is_new && bill.tracked_on.is_none() {
        bill.tracked_on = Some(local_today(uc));
    }
    uc.bills.upsert(&bill)
}

/// 납기 소프트삭제 — 되돌리기 경로는 `upsert_bill`에 `archived: false`로
/// 다시 올리는 것이다.
pub fn delete_bill(uc: &Usecases<'_>, id: BillId) -> AppResult<()> {
    uc.bills.set_archived(id, true)
}

/// 완납 — 당월 기간만(그 외 InvalidInput). 기록일은 `view_tz` 기준 오늘.
pub fn pay_bill(
    uc: &Usecases<'_>,
    bill_id: BillId,
    period: String,
    amount: Option<i64>,
) -> AppResult<()> {
    let today = local_today(uc);
    if period != domain::bill::period_key(today) {
        return Err(AppError::InvalidInput("완납은 당월 기간만 가능하다".into()));
    }
    uc.bills.pay(bill_id, &period, today, amount)
}

/// 완납 해제 — pay와 같은 당월 규약. 행이 없어도 조용히 성공한다.
pub fn unpay_bill(uc: &Usecases<'_>, bill_id: BillId, period: String) -> AppResult<()> {
    let today = local_today(uc);
    if period != domain::bill::period_key(today) {
        return Err(AppError::InvalidInput("완납 해제도 당월 기간만 가능하다".into()));
    }
    uc.bills.unpay(bill_id, &period)
}

/// 구독 생성·수정 — 이름·카테고리(v15) 검증. next_due 파생은 앵커
/// (`anchor_on`) 기반이라 여기서 검증할 날짜 필드가 없다. 카테고리는
/// [`domain::valid_category`] 단일 출처로 검사한다(Some이면 공백 아님·
/// 20자 이하; 프리셋 목록은 app이 소유).
pub fn upsert_subscription(uc: &Usecases<'_>, sub: Subscription) -> AppResult<()> {
    if sub.name.trim().is_empty() {
        return Err(AppError::InvalidInput("구독 이름이 비어 있다".into()));
    }
    if !domain::valid_category(sub.category.as_deref()) {
        return Err(AppError::InvalidInput(
            "구독 카테고리는 공백만 있거나 20자를 넘을 수 없다".into(),
        ));
    }
    uc.subs.upsert(&sub)
}

/// 구독 삭제 = 해지 전환 — 구독엔 archived 개념이 없고 status가 상태
/// 관리 자체다(port 모듈 문서 규약). 되돌리기는 set_status(Active).
pub fn delete_subscription(uc: &Usecases<'_>, id: SubscriptionId) -> AppResult<()> {
    set_subscription_status(uc, id, SubStatus::Cancelled)
}

/// 상태 전환 — Cancelled 전환만 해지일(오늘)을 남긴다. 다른 상태로의
/// 전환은 해지일을 지운다(storage가 `cancelled_on`을 통째로 교체).
pub fn set_subscription_status(
    uc: &Usecases<'_>,
    id: SubscriptionId,
    status: SubStatus,
) -> AppResult<()> {
    let at = if status == SubStatus::Cancelled { Some(local_today(uc)) } else { None };
    uc.subs.set_status(id, status, at)
}

/// 인물 생성·수정 — 이름·연락 주기(≥1일) 검증.
pub fn upsert_person(uc: &Usecases<'_>, person: Person) -> AppResult<()> {
    if person.name.trim().is_empty() {
        return Err(AppError::InvalidInput("인물 이름이 비어 있다".into()));
    }
    if person.cycle_days < 1 {
        return Err(AppError::InvalidInput("연락 주기는 1일 이상이어야 한다".into()));
    }
    uc.people.upsert(&person)
}

/// 인물 소프트삭제 — 되돌리기는 `upsert_person`에 `archived: false`.
pub fn delete_person(uc: &Usecases<'_>, id: PersonId) -> AppResult<()> {
    uc.people.set_archived(id, true)
}

/// 체크인 기록 추가 — 오늘(`view_tz` 기준) 날짜로 적립하며 당일 중복도
/// 막지 않는다(append-only 규약).
pub fn checkin(
    uc: &Usecases<'_>,
    person_id: PersonId,
    memo: Option<String>,
) -> AppResult<()> {
    uc.people.add_checkin(person_id, local_today(uc), memo)
}

/// 마지막 체크인 1건 취소 — 기록이 없어도 조용히 성공한다(되돌리기는
/// 멱등이어야 한다).
pub fn undo_checkin(uc: &Usecases<'_>, person_id: PersonId) -> AppResult<()> {
    uc.people.undo_last_checkin(person_id).map(|_| ())
}

/// 경조사 생성·수정 — 이름 검증만 한다(윤년 등 날짜 유효성은 `NaiveDate`
/// 타입이, 종류 유효성은 `OccasionKind` 열거형이 이미 보장한다). 상대는
/// people과 연결하지 않는 자유 텍스트라 인물 검증 경로가 없다.
pub fn upsert_occasion(uc: &Usecases<'_>, occasion: Occasion) -> AppResult<()> {
    if occasion.name.trim().is_empty() {
        return Err(AppError::InvalidInput("경조사 상대 이름이 비어 있다".into()));
    }
    uc.occasions.upsert(&occasion)
}

/// 경조사 삭제 — 하드 삭제(장부 한 줄, 소프트삭제 규약 없음). 행이 없어도
/// 조용히 성공한다(되돌리기 아님 — 폼 재입력 경로).
pub fn delete_occasion(uc: &Usecases<'_>, id: OccasionId) -> AppResult<()> {
    uc.occasions.delete(id).map(|_| ())
}

/// 구독 결제 기록(v14) — append-only 로그 한 줄 추가. [`Subscription::
/// next_due`]는 앵커(`anchor_on`) 파생 그대로라 이 기록이 무엇을 전진시키지
/// 않는다(스펙 §3 파생 유지 — "당월만" 규약 미적용, 모듈 문서 참조).
/// 결제일·금액은 호출자가 준다 — 실납부액은 정기금액과 달라도 그대로 기록.
/// 단 0원·음수는 결제가 아니므로(기록이 아니라 "안 함") InvalidInput으로
/// 거부한다.
pub fn pay_subscription(
    uc: &Usecases<'_>,
    sub_id: SubscriptionId,
    paid_on: NaiveDate,
    amount: i64,
) -> AppResult<()> {
    if amount < 1 {
        return Err(AppError::InvalidInput("결제 금액은 1원 이상이어야 한다".into()));
    }
    uc.subs.add_payment(sub_id, paid_on, amount)
}

/// 저축 목표 생성·수정(v14) — 이름·음수 금액 검증. 달성률 파생은 viewmodel
/// 몫이라 여기엔 없다.
pub fn upsert_saving(uc: &Usecases<'_>, goal: SavingGoal) -> AppResult<()> {
    if goal.name.trim().is_empty() {
        return Err(AppError::InvalidInput("저축 목표 이름이 비어 있다".into()));
    }
    if goal.target_amount < 0 {
        return Err(AppError::InvalidInput("목표 금액은 0 이상이어야 한다".into()));
    }
    if goal.current_amount < 0 {
        return Err(AppError::InvalidInput("현재 금액은 0 이상이어야 한다".into()));
    }
    uc.savings.upsert(&goal)
}

/// 저축 목표 소프트삭제(v14) — 되돌리기는 `upsert_saving`에
/// `archived: false`로 다시 올리는 것이다.
pub fn delete_saving(uc: &Usecases<'_>, id: SavingGoalId) -> AppResult<()> {
    uc.savings.set_archived(id, true)
}

/// 저축 금액 가산(v14) — 0 미만으로 내려가지 않게 클램프한다(domain
/// [`domain::saving::add_amount`]). 목표 금액(`target_amount`)은 건드리지
/// 않는다. 보관(archived)된 목표는 활성 목록에 없어 NotFound다.
pub fn add_saving_amount(uc: &Usecases<'_>, id: SavingGoalId, delta: i64) -> AppResult<()> {
    let mut goal = uc
        .savings
        .list()?
        .into_iter()
        .find(|g| g.id == id)
        .ok_or_else(|| AppError::NotFound(format!("savings:{id}")))?;
    goal.current_amount = domain::saving::add_amount(goal.current_amount, delta);
    uc.savings.upsert(&goal)
}

// ── 생활 3차 확장(v16) — 기념일·선물·즐겨찾기·일시중지·기여 로그·재정렬 ──

/// 인물 추가 기념일(v16) — 생일 외 연 반복 기념일 한 줄을 ULID 발급해
/// append한다. 종류(`kind`)는 자유 텍스트라 빈 값만 막는다(인물 이름 검증과
/// 같은 규약). 존재하지 않는 인물은 storage FK 위반으로 실패한다.
pub fn add_person_date(
    uc: &Usecases<'_>,
    person_id: PersonId,
    kind: String,
    date: NaiveDate,
) -> AppResult<()> {
    if kind.trim().is_empty() {
        return Err(AppError::InvalidInput("기념일 종류가 비어 있다".into()));
    }
    uc.people.insert_person_date(&PersonDate {
        id: PersonDateId::generate(),
        person_id,
        kind,
        date,
    })
}

/// 인물 추가 기념일 삭제(v16) — 하드 삭제. 행이 없어도 조용히 성공한다
/// (되돌리기 아님 — 폼 재입력 경로, 경조사 삭제와 같은 규약).
pub fn delete_person_date(uc: &Usecases<'_>, id: PersonDateId) -> AppResult<()> {
    uc.people.delete_person_date(id)
}

/// 선물 기록 추가(v16) — 준/받은 선물·선물 아이디어 한 줄. id는 dispatch
/// (커맨드) 경계에서 발급한다. 품목(`item`)은 자유 텍스트라 빈 값만 막는다.
/// 존재하지 않는 인물은 storage FK 위반으로 실패한다.
pub fn add_gift(uc: &Usecases<'_>, gift: Gift) -> AppResult<()> {
    if gift.item.trim().is_empty() {
        return Err(AppError::InvalidInput("선물 품목이 비어 있다".into()));
    }
    uc.people.insert_gift(&gift)
}

/// 선물 기록 삭제(v16) — 하드 삭제(장부 한 줄). 행이 없어도 조용히 성공한다.
pub fn delete_gift(uc: &Usecases<'_>, id: GiftId) -> AppResult<()> {
    uc.people.delete_gift(id)
}

/// 인물 즐겨찾기 반전(v16) — favorite 0↔1. 보관(archived)된 인물은 활성
/// 목록에 없어 NotFound다(저축 가산과 같은 규약).
pub fn toggle_person_favorite(uc: &Usecases<'_>, id: PersonId) -> AppResult<()> {
    let mut person = uc
        .people
        .list()?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| AppError::NotFound(format!("people:{id}")))?;
    person.favorite = !person.favorite;
    uc.people.upsert(&person)
}

/// 구독 일시중지 진입·복귀(v16) — 재개 예정일이 있으면 Paused로 진입해
/// `paused_until`을 남기고, None이면 Active로 복귀하며 재개 예정일을 함께
/// 지운다. 상태 전환은 기존 [`set_subscription_status`] 계약을 건드리지 않는
/// 별도 경로다(해지일은 만지지 않는다). Cancelled 행(및 없는 id)은 저장소
/// 가드에서 무변화 false — 저축 기여와 같은 기존 NotFound 경로로 승격해
/// 돌려준다(해지는 해지일을 동반한 정식 종료라 이 경로가 뒤집지 않는다).
pub fn set_sub_paused(
    uc: &Usecases<'_>,
    id: SubscriptionId,
    paused_until: Option<NaiveDate>,
) -> AppResult<()> {
    let changed = uc.subs.set_sub_paused(id, paused_until.is_some(), paused_until)?;
    if !changed {
        return Err(AppError::NotFound(format!("subscriptions:{id}")));
    }
    Ok(())
}

/// 저축 기여 로그(v16) — append-only 로그 한 줄 + 현재액 반영. 현재액은 기존
/// 클램프 규약([`add_saving_amount`]·domain [`domain::saving::add_amount`])을
/// 그대로 쓴다 — 과출금은 0에서 멈추고, 로그는 요청 금액 그대로 남는다(이력의
/// 정본은 로그, 현재액은 파생 상태). 보관된 목표는 NotFound고 이때는 로그도
/// 쌓지 않는다(적용될 목표가 먼저다).
pub fn add_saving_contribution(
    uc: &Usecases<'_>,
    saving_id: SavingGoalId,
    amount: i64,
    on_date: NaiveDate,
) -> AppResult<()> {
    let mut goal = uc
        .savings
        .list()?
        .into_iter()
        .find(|g| g.id == saving_id)
        .ok_or_else(|| AppError::NotFound(format!("savings:{saving_id}")))?;
    uc.savings.insert_saving_contribution(&SavingContribution {
        id: domain::SavingContributionId::generate(),
        saving_id,
        amount,
        on_date,
    })?;
    goal.current_amount = domain::saving::add_amount(goal.current_amount, amount);
    uc.savings.upsert(&goal)
}

/// 구독 수동 재정렬(v16) — `ordered_ids` 순서대로 0부터 sort_order를 일괄
/// 기록한다. 목록에 없는 구독은 기존 sort_order를 보존한다(지정분만 다시
/// 매긴다 — 부분 재정렬도 가능).
pub fn reorder_subscriptions(
    uc: &Usecases<'_>,
    ordered_ids: Vec<SubscriptionId>,
) -> AppResult<()> {
    uc.subs.set_subscription_sort_orders(&ordered_ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppError;
    use crate::ports::notification::{
        InMemoryNotificationQueue, NotificationPayload, NotificationSink,
    };
    use crate::ports::life_repository::{
        BillRepository, OccasionRepository, PersonRepository, SavingGoalRepository,
        SubscriptionRepository,
    };
    use crate::ports::{
        InMemoryProviderRegistry, StoreBillRepository, StoreEventRepository,
        StoreOccasionRepository, StorePersonRepository, StoreSavingGoalRepository,
        StoreSettings, StoreSubscriptionRepository, StoreTaskRepository,
    };
    use crate::state::{OpKey, ServiceState};
    use crate::sync::OutboxQueue;
    use domain::chrono::NaiveDate;
    use domain::{BillId, PersonId, SubscriptionId, TzName};
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    /// 무발화 sink — 생활 유스케이스는 알림을 쓰지 않는다(번들 채움용).
    struct NoopSink;

    impl NotificationSink for NoopSink {
        fn fire(&self, _payload: &NotificationPayload) -> crate::error::AppResult<()> {
            Ok(())
        }
    }

    /// tempdir Store + 생활 리포지토리 3종을 `Usecases` 번들에 직접 조립
    /// (service 없는 함수 수준 테스트). `Usecases`는 참조 번들이라 소유
    /// 구조와 양립하지 않으므로 구성 요소를 `Box::leak`으로 `&'static`화해
    /// 빌려준다 — 누수는 테스트 프로세스 수명에 한정된다.
    fn uc(dir: &tempfile::TempDir) -> Usecases<'static> {
        let store =
            Arc::new(storage::Store::open(dir.path().join("life.db")).expect("store 열기"));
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
        // 결정적 시각 — 2026-10-05 12:00 KST. 당월 = "2026-10".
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

    fn bill(due_day: u8) -> Bill {
        Bill {
            id: BillId::generate(),
            name: "전기".into(),
            due_day,
            amount_hint: None,
            memo: None,
            archived: false,
            tracked_on: None,
        }
    }

    fn person() -> Person {
        Person {
            id: PersonId::generate(),
            name: "엄마".into(),
            relation: "가족".into(),
            cycle_days: 7,
            memo: None,
            archived: false,
            birthday: None,
            favorite: false,
        }
    }

    fn sub() -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: "넷플릭스".into(),
            amount: 17_000,
            cycle: domain::SubCycle::Monthly,
            anchor_on: NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
            status: domain::SubStatus::Active,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: None,
            paused_until: None,
            sort_order: 0,
        }
    }

    fn goal() -> domain::SavingGoal {
        domain::SavingGoal {
            id: domain::SavingGoalId::generate(),
            name: "비상금".into(),
            target_amount: 1_000_000,
            current_amount: 0,
            archived: false,
        }
    }

    #[test]
    fn 구독_카테고리는_공백과_길이만_검증되고_영속된다() {
        // v15 — category는 불투명 문자열. 프리셋 목록은 app 소유라 유스케이스는
        // domain::valid_category(공백·길이) 계약만 검사한다.
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        // Some — 프리셋 키가 그대로 왕복한다.
        let categorized = Subscription { category: Some("video".into()), ..sub() };
        upsert_subscription(&u, categorized.clone()).expect("카테고리 구독 생성");
        let got = load_life(&u).expect("조회").subs.into_iter().find(|x| x.id == categorized.id).unwrap();
        assert_eq!(got.category.as_deref(), Some("video"), "카테고리는 정본 행과 함께 영속");

        // None — 미분류(기존 동작).
        let plain = sub();
        let plain_id = plain.id;
        upsert_subscription(&u, plain).expect("미분류 구독 생성");
        let got = load_life(&u).expect("조회").subs;
        assert_eq!(got.iter().find(|x| x.id == plain_id).unwrap().category, None);

        // 공백만 있는 카테고리 — InvalidInput.
        let blank = Subscription { category: Some("   ".into()), ..sub() };
        assert!(matches!(
            upsert_subscription(&u, blank),
            Err(AppError::InvalidInput(_))
        ), "공백 카테고리 거부");

        // 20자 초과 — InvalidInput.
        let long = "가".repeat(domain::CATEGORY_MAX_CHARS + 1);
        let over = Subscription { category: Some(long), ..sub() };
        assert!(matches!(
            upsert_subscription(&u, over),
            Err(AppError::InvalidInput(_))
        ), "길이 초과 카테고리 거부");
        assert_eq!(
            load_life(&u).expect("조회").subs.len(),
            2,
            "거부된 행은 저장되지 않는다"
        );
    }

    #[test]
    fn 프리셋_아이콘은_구독_upsert를_통해_영속된다() {
        // v12 — 프리셋 기업 키("youtube")가 유스케이스 경로에서 그대로 왕복된다.
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let s = Subscription { icon: Some("youtube".into()), ..sub() };
        upsert_subscription(&u, s.clone()).expect("프리셋 구독 생성");
        let got = load_life(&u)
            .expect("조회")
            .subs
            .into_iter()
            .find(|x| x.id == s.id)
            .expect("구독 행");
        assert_eq!(got.icon.as_deref(), Some("youtube"), "아이콘은 정본 행과 함께 영속");

        // 직접 입력(None) — 기존 동작 그대로.
        let plain = sub();
        upsert_subscription(&u, plain.clone()).expect("직접 입력 구독 생성");
        let got = load_life(&u).expect("조회").subs;
        let plain_got = got.iter().find(|x| x.id == plain.id).unwrap();
        assert_eq!(plain_got.icon, None, "None은 그대로 None");
    }

    #[test]
    fn 납기_생성에서_완납까지() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        // 생성 → LoadLife 목록에 보인다.
        let b = bill(25);
        upsert_bill(&u, b.clone()).expect("납기 생성");
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.bills.len(), 1);
        assert_eq!(life.bills[0].name, "전기");

        // 당월 완납 → payments 1건, paid_on은 오늘(KST).
        pay_bill(&u, b.id, "2026-10".into(), Some(39_800)).expect("당월 완납");
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.payments.len(), 1, "당월 완납 1건");
        assert_eq!(life.payments[0].bill_id, b.id);
        assert_eq!(life.payments[0].period, "2026-10");
        assert_eq!(life.payments[0].amount, Some(39_800));
        assert_eq!(
            life.payments[0].paid_on,
            NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(),
            "view_tz 기준 오늘로 기록"
        );

        // 과거·미래 기간은 거부다(당월만).
        let past = pay_bill(&u, b.id, "2026-09".into(), None).expect_err("과거 기간 거부");
        assert!(matches!(past, AppError::InvalidInput(_)), "{past:?}");
        let future = pay_bill(&u, b.id, "2026-11".into(), None).expect_err("미래 기간 거부");
        assert!(matches!(future, AppError::InvalidInput(_)), "{future:?}");
        assert_eq!(
            load_life(&u).expect("조회").payments.len(),
            1,
            "거부된 완납은 기록되지 않는다"
        );

        // 완납 해제도 당월만 — 당월 해제는 행을 지운다.
        assert!(matches!(
            unpay_bill(&u, b.id, "2026-09".into()),
            Err(AppError::InvalidInput(_))
        ));
        unpay_bill(&u, b.id, "2026-10".into()).expect("당월 해제");
        assert!(
            load_life(&u).expect("조회").payments.is_empty(),
            "해제 후 payments 0건"
        );

        // 검증 — 빈 이름·범위 밖 납기일은 InvalidInput.
        assert!(matches!(
            upsert_bill(&u, Bill { name: "   ".into(), ..bill(25) }),
            Err(AppError::InvalidInput(_))
        ));
        assert!(matches!(upsert_bill(&u, bill(0)), Err(AppError::InvalidInput(_))));
        assert!(matches!(upsert_bill(&u, bill(32)), Err(AppError::InvalidInput(_))));

        // 삭제는 archived 소프트삭제 — 목록에서 사라진다.
        delete_bill(&u, b.id).expect("납기 삭제");
        assert!(
            u.bills.list().expect("목록").is_empty(),
            "archived는 활성 목록에서 제외"
        );
    }

    #[test]
    fn 신규_납기는_추적_시작일을_오늘로_스탬프한다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        // 생성 — tracked_on None이면 생성일(결정적 시각 2026-10-05)로 스탬프.
        let b = bill(25);
        upsert_bill(&u, b.clone()).expect("납기 생성");
        let got = u.bills.list().expect("목록").remove(0);
        assert_eq!(
            got.tracked_on,
            Some(NaiveDate::from_ymd_opt(2026, 10, 5).unwrap()),
            "신규 생성은 view_tz 기준 오늘로 추적 시작 — 유령 누적 미납 차단"
        );

        // 기존 행 수정 — 이름만 바꿔도 tracked_on은 기존값 보존.
        let mut renamed = got.clone();
        renamed.name = "전기료".into();
        upsert_bill(&u, renamed).expect("납기 수정");
        let got = u.bills.list().expect("목록").remove(0);
        assert_eq!(got.name, "전기료");
        assert_eq!(
            got.tracked_on,
            Some(NaiveDate::from_ymd_opt(2026, 10, 5).unwrap()),
            "기존 행의 추적 시작일은 유지된다"
        );

        // 호출부가 명시한 tracked_on은 존중한다(되돌리기·재임포트 경로).
        let explicit = Bill { tracked_on: Some(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()), ..bill(1) };
        upsert_bill(&u, explicit).expect("명시 추적 시작일 생성");
        let got = u
            .bills
            .list()
            .expect("목록")
            .into_iter()
            .find(|x| x.due_day == 1)
            .expect("두 번째 납기");
        assert_eq!(got.tracked_on, Some(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()));
    }

    #[test]
    fn 체크인과_마지막_취소() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let p = person();
        upsert_person(&u, p.clone()).expect("인물 생성");

        // 검증 — 빈 이름·0 주기는 InvalidInput.
        assert!(matches!(
            upsert_person(&u, Person { name: "".into(), ..person() }),
            Err(AppError::InvalidInput(_))
        ));
        assert!(matches!(
            upsert_person(&u, Person { cycle_days: 0, ..person() }),
            Err(AppError::InvalidInput(_))
        ));

        // 체크인 → 오늘 날짜로 1건.
        checkin(&u, p.id, Some("통화".into())).expect("체크인");
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.checkins.len(), 1, "체크인 1건");
        assert_eq!(life.checkins[0].person_id, p.id);
        assert_eq!(
            life.checkins[0].checked_on,
            NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(),
            "view_tz 기준 오늘로 기록"
        );
        assert_eq!(life.checkins[0].memo.as_deref(), Some("통화"));

        // 취소 → 0건. 빈 로그 재취소도 조용히 성공(Ok).
        undo_checkin(&u, p.id).expect("마지막 체크인 취소");
        assert!(
            load_life(&u).expect("조회").checkins.is_empty(),
            "취소 후 체크인 0건"
        );
        undo_checkin(&u, p.id).expect("기록이 없어도 취소는 Ok");

        // 인물 삭제는 archived 소프트삭제 — 활성 목록에서 사라진다.
        delete_person(&u, p.id).expect("인물 삭제");
        assert!(u.people.list().expect("목록").is_empty());
    }

    #[test]
    fn 구독_상태_전환은_시각을_남긴다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let s = sub();
        upsert_subscription(&u, s.clone()).expect("구독 생성");
        assert!(
            matches!(
                upsert_subscription(&u, Subscription { name: " ".into(), ..sub() }),
                Err(AppError::InvalidInput(_))
            ),
            "빈 이름 거부"
        );

        // Active → Paused: 해지일은 없다.
        set_subscription_status(&u, s.id, domain::SubStatus::Paused).expect("일시정지");
        let got = u
            .subs
            .list()
            .expect("목록")
            .into_iter()
            .find(|x| x.id == s.id)
            .expect("구독 행");
        assert_eq!(got.status, domain::SubStatus::Paused);
        assert_eq!(got.cancelled_on, None, "일시정지는 해지일을 남기지 않는다");

        // Paused → Cancelled: 해지일 = 오늘(KST).
        set_subscription_status(&u, s.id, domain::SubStatus::Cancelled).expect("해지");
        let got = load_life(&u)
            .expect("조회")
            .subs
            .into_iter()
            .find(|x| x.id == s.id)
            .expect("구독 행");
        assert_eq!(got.status, domain::SubStatus::Cancelled);
        assert_eq!(
            got.cancelled_on,
            Some(NaiveDate::from_ymd_opt(2026, 10, 5).unwrap()),
            "해지 시각을 남긴다"
        );

        // 구독 삭제는 Cancelled 전환이다 — archived 개념이 없다.
        let s2 = Subscription { id: SubscriptionId::generate(), ..sub() };
        upsert_subscription(&u, s2.clone()).expect("두 번째 구독");
        delete_subscription(&u, s2.id).expect("구독 삭제");
        let got = u
            .subs
            .list()
            .expect("목록")
            .into_iter()
            .find(|x| x.id == s2.id)
            .expect("삭제된 구독도 행은 남는다");
        assert_eq!(got.status, domain::SubStatus::Cancelled, "삭제 = 해지 전환");
    }

    #[test]
    fn 경조사는_장부에_쌓이고_하드삭제된다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        // 검증 — 빈 상대 이름은 InvalidInput. 날짜·종류·수수는 도메인 타입이 보장.
        let o = Occasion {
            id: OccasionId::generate(),
            kind: domain::OccasionKind::Wedding,
            name: "김철수".into(),
            date: NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
            amount: Some(50_000),
            memo: Some("회사 동기".into()),
            direction: domain::OccasionDirection::Sent,
            remind_days: None,
            relation: None,
        };
        assert!(matches!(
            upsert_occasion(&u, Occasion { name: "  ".into(), ..o.clone() }),
            Err(AppError::InvalidInput(_))
        ), "빈 이름 거부");

        // 생성 → LoadLife 스냅샷의 occasions에 최신순으로 보인다.
        upsert_occasion(&u, o.clone()).expect("경조사 생성");
        let older = Occasion {
            id: OccasionId::generate(),
            kind: domain::OccasionKind::Funeral,
            name: "박할머니".into(),
            date: NaiveDate::from_ymd_opt(2026, 9, 20).unwrap(),
            amount: Some(30_000),
            memo: None,
            direction: domain::OccasionDirection::Sent,
            remind_days: None,
            relation: None,
        };
        upsert_occasion(&u, older).expect("경조사 생성 2");
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.occasions.len(), 2);
        assert_eq!(life.occasions[0].id, o.id, "최신순 — 10/3이 먼저");
        assert_eq!(life.occasions[0].amount, Some(50_000));

        // 수정 — 금액 갱신이 스냅샷에 반영된다.
        let mut updated = o.clone();
        updated.amount = Some(100_000);
        upsert_occasion(&u, updated).expect("경조사 수정");
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.occasions.len(), 2, "id 기준 갱신 — 중복 없음");
        assert_eq!(life.occasions[0].amount, Some(100_000));

        // 삭제 — 하드 삭제다(인물·납기의 archived와 다른 규약).
        delete_occasion(&u, o.id).expect("경조사 삭제");
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.occasions.len(), 1);
        assert_eq!(life.occasions[0].name, "박할머니");
        // 대상 없는 재삭제도 조용히 성공.
        delete_occasion(&u, o.id).expect("재삭제도 Ok");
    }

    #[test]
    fn 구독_결제는_로그로_쌓이고_앵커를_건드리지_않는다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let s = sub();
        upsert_subscription(&u, s.clone()).expect("구독 생성");
        let due_before = s.next_due(NaiveDate::from_ymd_opt(2026, 10, 5).unwrap());

        // 결제 기록 2건 — 정기금액과 다른 실납부액, 과거 회차 소급 기입도 허용
        // (next_due가 앵커 파생이라 이력 기입이 파생을 어긋나지 않는다).
        pay_subscription(
            &u,
            s.id,
            NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
            15_500,
        )
        .expect("9월 결제 기록(소급)");
        pay_subscription(
            &u,
            s.id,
            NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
            17_000,
        )
        .expect("10월 결제 기록");

        // LoadLife 스냅샷에 로그가 보인다 — 날짜 오래된순.
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.sub_payments.len(), 2, "결제 기록 2건");
        assert_eq!(life.sub_payments[0].sub_id, s.id);
        assert_eq!(
            life.sub_payments[0].paid_on,
            NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
            "날짜 오래된순"
        );
        assert_eq!(life.sub_payments[0].amount, 15_500, "실납부액 그대로");

        // append-only — next_due는 앵커 파생 그대로다(기록이 전진시키지 않는다).
        let got = life.subs.into_iter().find(|x| x.id == s.id).unwrap();
        assert_eq!(got.anchor_on, s.anchor_on, "앵커 불변");
        assert_eq!(got.next_due(NaiveDate::from_ymd_opt(2026, 10, 5).unwrap()), due_before);
        assert_eq!(got.amount, 17_000, "정기금액 불변 — 실납부액은 로그의 몫");
    }

    #[test]
    fn 구독_결제_금액은_1원_이상이다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let s = sub();
        upsert_subscription(&u, s.clone()).expect("구독 생성");

        // 0원·음수는 InvalidInput — 실납부액 0원은 "결제 안 함"이므로 기록 아니다.
        for bad in [0, -1, -15_500] {
            let err = pay_subscription(
                &u,
                s.id,
                NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(),
                bad,
            )
            .expect_err("0원·음수 거부");
            assert!(matches!(err, AppError::InvalidInput(_)), "{err:?}");
        }
        assert!(
            load_life(&u).expect("조회").sub_payments.is_empty(),
            "거부된 결제는 로그에 남지 않는다"
        );

        // 1원부터 유효하다.
        pay_subscription(&u, s.id, NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(), 1)
            .expect("1원은 유효");
        assert_eq!(load_life(&u).expect("조회").sub_payments.len(), 1);
    }

    #[test]
    fn 저축은_피기뱅크처럼_0에서_클램프하고_삭제는_소프트다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let g = domain::SavingGoal {
            id: domain::SavingGoalId::generate(),
            name: "비상금".into(),
            target_amount: 1_000_000,
            current_amount: 0,
            archived: false,
        };

        // 검증 — 빈 이름·음수 금액은 InvalidInput.
        assert!(matches!(
            upsert_saving(&u, domain::SavingGoal { name: "  ".into(), ..g.clone() }),
            Err(AppError::InvalidInput(_))
        ), "빈 이름 거부");
        assert!(matches!(
            upsert_saving(&u, domain::SavingGoal { target_amount: -1, ..g.clone() }),
            Err(AppError::InvalidInput(_))
        ), "음수 목표 거부");
        assert!(matches!(
            upsert_saving(&u, domain::SavingGoal { current_amount: -1, ..g.clone() }),
            Err(AppError::InvalidInput(_))
        ), "음수 현재액 거부");

        // 생성 → LoadLife 스냅샷의 savings에 보인다.
        upsert_saving(&u, g.clone()).expect("저축 목표 생성");

        // 입금 — 현재액만 오르고 목표 금액은 불변.
        add_saving_amount(&u, g.id, 350_000).expect("입금");
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.savings.len(), 1);
        assert_eq!(life.savings[0].current_amount, 350_000);
        assert_eq!(life.savings[0].target_amount, 1_000_000, "목표 금액 불변");

        // 과출금 — 0 미만 금지, 0에서 클램프(음수 잔고 없음).
        add_saving_amount(&u, g.id, -500_000).expect("과출금은 클램프");
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.savings[0].current_amount, 0, "0에서 클램프");

        // 정확히 0까지 출금 — 0 미만이 아니면 그대로 성립.
        add_saving_amount(&u, g.id, 300_000).expect("재입금");
        add_saving_amount(&u, g.id, -300_000).expect("전액 인출");
        assert_eq!(load_life(&u).expect("조회").savings[0].current_amount, 0);

        // 삭제 — 소프트삭제, 활성 목록에서 사라진다.
        delete_saving(&u, g.id).expect("저축 목표 삭제");
        assert!(
            load_life(&u).expect("조회").savings.is_empty(),
            "보관된 목표는 스냅샷 savings 제외"
        );

        // 보관된 목표에 대한 가산은 NotFound — 활성 목록에 없기 때문.
        let missing = add_saving_amount(&u, g.id, 1_000).expect_err("보관 목표 가산 거부");
        assert!(matches!(missing, AppError::NotFound(_)), "{missing:?}");
    }

    #[test]
    fn 인물_생일은_정본을_왕복한다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        // Some — v14 birthday는 정본 행과 함께 영속된다.
        let mom = Person {
            birthday: Some(NaiveDate::from_ymd_opt(1960, 5, 5).unwrap()),
            ..person()
        };
        upsert_person(&u, mom).expect("인물 생성");
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.people.len(), 1);
        assert_eq!(
            life.people[0].birthday,
            Some(NaiveDate::from_ymd_opt(1960, 5, 5).unwrap()),
            "생일 왕복"
        );

        // 미입력 — upsert 경로가 그대로 None을 지나간다(UI가 나중에 채운다).
        let bare = person();
        let bare_id = bare.id;
        upsert_person(&u, bare).expect("인물 생성 2");
        let got = load_life(&u)
            .expect("조회")
            .people
            .into_iter()
            .find(|x| x.id == bare_id)
            .unwrap();
        assert_eq!(got.birthday, None, "None은 그대로 None");
    }

    #[test]
    fn 기념일과_선물은_스냅샷에_쌓이고_삭제된다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let mom = person();
        upsert_person(&u, mom.clone()).expect("인물 생성");

        // 기념일 — 유스케이스가 ULID를 발급하고 insert한다.
        add_person_date(&u, mom.id, "결혼기념일".into(), NaiveDate::from_ymd_opt(2015, 10, 17).unwrap())
            .expect("기념일 추가");
        add_person_date(&u, mom.id, "입사일".into(), NaiveDate::from_ymd_opt(2005, 3, 2).unwrap())
            .expect("기념일 추가 2");
        // 빈 종류 — InvalidInput.
        assert!(matches!(
            add_person_date(&u, mom.id, "   ".into(), NaiveDate::from_ymd_opt(2020, 1, 1).unwrap()),
            Err(AppError::InvalidInput(_))
        ), "빈 종류 거부");
        // 유령 인물 — FK 위반(NotFound 승격은 storage 오류 경로).
        assert!(add_person_date(
            &u,
            PersonId::generate(),
            "결혼기념일".into(),
            NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
        )
        .is_err());

        // 스냅샷 — person_dates에 인물별 날짜 오래된순으로 보인다.
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.person_dates.len(), 2);
        assert_eq!(life.person_dates[0].kind, "입사일", "날짜 오래된순");
        assert_eq!(life.person_dates[0].person_id, mom.id);

        // 삭제 — 스냅샷에서 사라진다.
        let pd_id = life.person_dates[0].id;
        delete_person_date(&u, pd_id).expect("기념일 삭제");
        assert_eq!(load_life(&u).expect("조회").person_dates.len(), 1, "삭제 후 1건");
        delete_person_date(&u, pd_id).expect("재삭제도 Ok");

        // 선물 — 커맨드가 id를 생성해 온다(여기서는 준비된 Gift를 그대로 insert).
        let coffee = domain::Gift {
            id: domain::GiftId::generate(),
            person_id: mom.id,
            direction: domain::GiftDirection::Given,
            item: "커피 원두".into(),
            amount: Some(35_000),
            on_date: NaiveDate::from_ymd_opt(2026, 9, 15).unwrap(),
            is_idea: false,
        };
        add_gift(&u, coffee.clone()).expect("선물 추가");
        let idea = domain::Gift {
            id: domain::GiftId::generate(),
            person_id: mom.id,
            direction: domain::GiftDirection::Received,
            item: "근조화환".into(),
            amount: None,
            on_date: NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
            is_idea: false,
        };
        add_gift(&u, idea).expect("선물 추가 2");
        // 빈 품목 — InvalidInput.
        assert!(matches!(
            add_gift(&u, domain::Gift { item: "  ".into(), ..coffee.clone() }),
            Err(AppError::InvalidInput(_))
        ), "빈 품목 거부");

        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.gifts.len(), 2);
        assert_eq!(life.gifts[0].item, "커피 원두", "날짜 오래된순");
        assert_eq!(life.gifts[0].amount, Some(35_000));
        assert_eq!(life.gifts[1].direction, domain::GiftDirection::Received);

        delete_gift(&u, coffee.id).expect("선물 삭제");
        let life = load_life(&u).expect("조회");
        assert_eq!(life.gifts.len(), 1, "삭제 후 1건");
        delete_gift(&u, coffee.id).expect("재삭제도 Ok");
    }

    #[test]
    fn 즐겨찾기는_반전되고_보관_인물은_거부된다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let mom = person();
        upsert_person(&u, mom.clone()).expect("인물 생성");

        // 반전 — false → true → false.
        toggle_person_favorite(&u, mom.id).expect("즐겨찾기 토글");
        assert!(
            load_life(&u).expect("조회").people[0].favorite,
            "첫 토글 후 즐겨찾기"
        );
        toggle_person_favorite(&u, mom.id).expect("즐겨찾기 토글 2");
        assert!(
            !load_life(&u).expect("조회").people[0].favorite,
            "두 번째 토글로 해제"
        );

        // 보관된 인물은 활성 목록에 없어 NotFound다(저축 가산과 같은 규약).
        delete_person(&u, mom.id).expect("인물 보관");
        let err = toggle_person_favorite(&u, mom.id).expect_err("보관 인물 토글 거부");
        assert!(matches!(err, AppError::NotFound(_)), "{err:?}");
    }

    #[test]
    fn 구독_일시중지는_상태와_재개일을_함께_바꾼다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let s = sub();
        upsert_subscription(&u, s.clone()).expect("구독 생성");

        // 진입 — Some(재개 예정일)은 Paused + until.
        let until = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        set_sub_paused(&u, s.id, Some(until)).expect("일시중지 진입");
        let got = load_life(&u).expect("조회").subs.into_iter().find(|x| x.id == s.id).unwrap();
        assert_eq!(got.status, domain::SubStatus::Paused, "진입은 paused");
        assert_eq!(got.paused_until, Some(until), "재개 예정일 동반");

        // 복귀 — None은 Active + until 제거. UI의 토글 재개·재개 버튼이 모두
        // 이 경유다(상태만 바꾸는 set_subscription_status로 재개하면 재개일이
        // 남아, 다음 정지 때 사용자가 고르지 않은 옛 날짜가 배지에 붙는다).
        set_sub_paused(&u, s.id, None).expect("일시중지 복귀");
        let got = load_life(&u).expect("조회").subs.into_iter().find(|x| x.id == s.id).unwrap();
        assert_eq!(got.status, domain::SubStatus::Active, "복귀는 active");
        assert_eq!(got.paused_until, None, "재개 예정일 제거 — 잔존 없음");

        // 재진입·복귀 반복 — 두 번째 사이클(토글 재개 회귀 시나리오)에서도
        // 재개일이 남지 않는다.
        set_sub_paused(&u, s.id, Some(until)).expect("재진입");
        set_sub_paused(&u, s.id, None).expect("재복귀(토글 재개 경유)");
        let got = load_life(&u).expect("조회").subs.into_iter().find(|x| x.id == s.id).unwrap();
        assert_eq!(got.status, domain::SubStatus::Active);
        assert_eq!(got.paused_until, None, "두 번째 재개에도 잔존 없음");
    }

    #[test]
    fn 취소된_구독의_일시중지는_not_found다() {
        // set_sub_paused Cancelled 가드(W1 리뷰 Minor#2 이행) — 해지 행 정지
        // 시도는 무변화 NotFound다(저축 기여의 보관 목표와 같은 규약).
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let s = sub();
        upsert_subscription(&u, s.clone()).expect("구독 생성");
        set_subscription_status(&u, s.id, domain::SubStatus::Cancelled).expect("해지 전환");
        let cancelled_on =
            load_life(&u).expect("조회").subs[0].cancelled_on.expect("해지일 기록됨");

        let err = set_sub_paused(&u, s.id, Some(NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()))
            .expect_err("해지 행 정지 거부");
        assert!(matches!(err, AppError::NotFound(_)), "{err:?}");
        // 복귀 시도도 같은 가드다.
        let err = set_sub_paused(&u, s.id, None).expect_err("해지 행 복귀 거부");
        assert!(matches!(err, AppError::NotFound(_)), "{err:?}");

        // 스냅샷은 해지 그대로 — 상태·해지일·재개일 무변화.
        let got = load_life(&u).expect("조회").subs.into_iter().find(|x| x.id == s.id).unwrap();
        assert_eq!(got.status, domain::SubStatus::Cancelled, "상태는 해지 그대로");
        assert_eq!(got.paused_until, None, "재개 예정일이 새겨지지 않는다");
        assert_eq!(got.cancelled_on, Some(cancelled_on), "해지일 보존");
    }

    #[test]
    fn 구독_재정렬은_목록_순서를_바꾼다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let a = Subscription { name: "넷플릭스".into(), ..sub() };
        let b = Subscription { name: "아이클라우드".into(), ..sub() };
        let c = Subscription { name: "헬스장".into(), ..sub() };
        upsert_subscription(&u, b.clone()).expect("구독 생성");
        upsert_subscription(&u, c.clone()).expect("구독 생성");
        upsert_subscription(&u, a.clone()).expect("구독 생성");

        // 미정렬 — 이름순.
        let names: Vec<_> = load_life(&u).expect("조회").subs.into_iter().map(|x| x.name).collect();
        assert_eq!(names, vec!["넷플릭스", "아이클라우드", "헬스장"]);

        // 재정렬 — 목록 순서대로 sort_order 기록, 스냅샷에 반영.
        reorder_subscriptions(&u, vec![c.id, a.id, b.id]).expect("재정렬");
        let life = load_life(&u).expect("조회");
        let names: Vec<_> = life.subs.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, vec!["헬스장", "넷플릭스", "아이클라우드"], "sort_order 오름차순");
        let orders: Vec<_> = life.subs.iter().map(|x| x.sort_order).collect();
        assert_eq!(orders, vec![0, 1, 2], "인덱스 그대로 기록");
    }

    #[test]
    fn 저축_기여는_로그를_쌓고_현재액은_클램프한다() {
        let dir = tempfile::tempdir().expect("tempdir");
        let u = uc(&dir);

        let g = goal();
        upsert_saving(&u, g.clone()).expect("저축 목표 생성");

        // 양수 기여 — 현재액 증가 + 로그 1건.
        add_saving_contribution(&u, g.id, 350_000, NaiveDate::from_ymd_opt(2026, 10, 1).unwrap())
            .expect("입금 기여");
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.savings[0].current_amount, 350_000, "현재액 반영");
        assert_eq!(life.saving_contributions.len(), 1, "로그 append");
        assert_eq!(life.saving_contributions[0].amount, 350_000);
        assert_eq!(
            life.saving_contributions[0].on_date,
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
            "기여일 왕복"
        );

        // 과출금 — 현재액은 0에서 클램프, 로그는 요청 금액 그대로(이력의 정본).
        add_saving_contribution(&u, g.id, -500_000, NaiveDate::from_ymd_opt(2026, 10, 3).unwrap())
            .expect("과출금은 클램프");
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.savings[0].current_amount, 0, "0 미만 금지 — 0 클램프");
        assert_eq!(life.saving_contributions.len(), 2, "클램프에도 로그는 append");
        assert_eq!(life.saving_contributions[1].amount, -500_000, "로그는 요청 금액 그대로");

        // 정상 인출 — 현재액 범위 내면 그대로 뺀다.
        add_saving_contribution(&u, g.id, 300_000, NaiveDate::from_ymd_opt(2026, 10, 5).unwrap())
            .expect("재입금");
        add_saving_contribution(&u, g.id, -300_000, NaiveDate::from_ymd_opt(2026, 10, 5).unwrap())
            .expect("전액 인출");
        let life = load_life(&u).expect("생활 조회");
        assert_eq!(life.savings[0].current_amount, 0);
        assert_eq!(life.saving_contributions.len(), 4, "로그 4건");
        assert_eq!(
            life.saving_contributions[0].on_date,
            NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
            "목표별 날짜 오래된순"
        );

        // 보관된 목표 — NotFound, 로그도 쌓지 않는다.
        delete_saving(&u, g.id).expect("저축 목표 보관");
        let err = add_saving_contribution(&u, g.id, 1_000, NaiveDate::from_ymd_opt(2026, 10, 6).unwrap())
            .expect_err("보관 목표 기여 거부");
        assert!(matches!(err, AppError::NotFound(_)), "{err:?}");
        assert_eq!(
            load_life(&u).expect("조회").saving_contributions.len(),
            4,
            "거부된 기여는 로그에 남지 않는다"
        );
    }
}
