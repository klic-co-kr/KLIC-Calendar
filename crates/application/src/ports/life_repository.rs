//! 생활 리포지토리 port — 납기·구독·인간관계(v10_life 테이블)와 경조사(v13)·
//! 구독 결제 이력·저축 목표(v14)의 영속화 경계. 유스케이스는 이 trait만 알고
//! storage 함수·SQL을 모른다 ([`task_repository`] 모듈과 동일 패턴).
//!
//! 삭제 규약은 storage 쪽과 같다 — 납기·인물·저축 목표(v14)는 archived
//! 소프트삭제, 구독은 status가 상태 관리 자체(archived 개념 없음), 체크인은
//! append-only 로그에 마지막 1건 취소뿐이다. 구독 결제 기록(v14)·경조사(v13)는
//! append-only·하드 삭제다.

use std::sync::Arc;

use domain::chrono::NaiveDate;
use domain::{
    Bill, BillId, BillPayment, Checkin, Gift, GiftId, Occasion, OccasionId, Person, PersonDate,
    PersonDateId, PersonId, SavingContribution, SavingGoal, SavingGoalId, SubPayment, SubStatus,
    Subscription, SubscriptionId,
};
use storage::Store;

use crate::error::AppResult;

/// 납기(bills/bill_payments) 영속화 경계.
pub trait BillRepository: Send + Sync {
    /// 활성(미보관) 납기 목록 — 이름순.
    fn list(&self) -> AppResult<Vec<Bill>>;

    /// 스냅샷 upsert(멱등).
    fn upsert(&self, bill: &Bill) -> AppResult<()>;

    /// archived 소프트삭제 토글(되돌리기 경로).
    fn set_archived(&self, id: BillId, archived: bool) -> AppResult<()>;

    /// 완납 기록 — (bill_id, period) UNIQUE 위반은 에러(중복 완납 차단).
    fn pay(
        &self,
        bill_id: BillId,
        period: &str,
        paid_on: NaiveDate,
        amount: Option<i64>,
    ) -> AppResult<()>;

    /// 완납 해제 — 해당 기간 행 삭제. 행 없어도 조용히 성공.
    fn unpay(&self, bill_id: BillId, period: &str) -> AppResult<()>;

    /// 전체 완납 기록(과거 포함 — 누적 미납 카운트·카드 파생용). 기간순.
    fn payments(&self) -> AppResult<Vec<BillPayment>>;

    /// 완납 로그 복원(가져오기 전용) — **삽입 전용**. id가 이미 있으면
    /// 아무 것도 바꾸지 않고 `false`(기존 기록은 덮어쓰지 않는다 — 같은
    /// (bill_id, period) 유니크 충돌도 같다). [`BillRepository::list`]와
    /// 달리 이 경로는 당월 규약을 적용하지 않는다 — 복원은 과거 기록을
    /// 그대로 돌려놓는 일이므로.
    fn restore_payment(&self, payment: &BillPayment) -> AppResult<bool>;

    /// 보관 행 포함 존재 확인 — 로그 복원의 FK 대상 검증용. [`BillRepository::
    /// list`]는 활성(미보관)만 돌려주므로 보관된 납기의 로그 복원에도 이 경로를
    /// 쓴다. 없으면 `false`(고아 로그 — 복원에서 건너뛴다).
    fn bill_exists(&self, id: BillId) -> AppResult<bool>;
}

/// 구독(subscriptions/sub_payments) 영속화 경계.
pub trait SubscriptionRepository: Send + Sync {
    /// 구독 목록 — 이름순. Cancelled도 남는다.
    fn list(&self) -> AppResult<Vec<Subscription>>;

    /// 스냅샷 upsert(멱등).
    fn upsert(&self, sub: &Subscription) -> AppResult<()>;

    /// 상태 전환 — Cancelled 전환 시 `at`(해지일)을 함께 기록한다.
    fn set_status(
        &self,
        id: SubscriptionId,
        status: SubStatus,
        at: Option<NaiveDate>,
    ) -> AppResult<()>;

    /// 일시중지 진입·복귀(v16) — paused=true면 상태를 paused로 바꾸고 재개
    /// 예정일(`until`, None 허용 — 재개 미정)을 저장하고, false면 active로
    /// 돌리며 재개 예정일을 함께 지운다. Cancelled 행은 가드로 무변화다 —
    /// `false` 반환(호출자가 NotFound로 승격).
    fn set_sub_paused(
        &self,
        id: SubscriptionId,
        paused: bool,
        until: Option<NaiveDate>,
    ) -> AppResult<bool>;

    /// 수동 정렬 일괄 기록(v16) — `ordered` 순서대로 0부터 인덱스를 sort_order에
    /// 기록한다. 목록에 없는 행은 기존값을 보존한다.
    fn set_subscription_sort_orders(&self, ordered: &[SubscriptionId]) -> AppResult<()>;

    /// 구독 결제 기록 추가(v14) — append-only 로그. next_due 등 정본 상태는
    /// 건드리지 않는다(앵커 파생 유지). 존재하지 않는 구독은 실패한다.
    fn add_payment(
        &self,
        sub_id: SubscriptionId,
        paid_on: NaiveDate,
        amount: i64,
    ) -> AppResult<()>;

    /// 구독 1개의 결제 이력 — 날짜 오래된순(결정적).
    fn payments_for(&self, sub_id: SubscriptionId) -> AppResult<Vec<SubPayment>>;

    /// 전체 결제 기록(카드 파생용) — 구독별 묶음, 그 안에서 날짜 오래된순.
    fn payments(&self) -> AppResult<Vec<SubPayment>>;

    /// 결제 로그 복원(가져오기 전용) — **삽입 전용**. id가 이미 있으면 아무
    /// 것도 바꾸지 않고 `false`(append-only 로그의 복원은 새 id만 넣는다).
    fn restore_sub_payment(&self, payment: &SubPayment) -> AppResult<bool>;

    /// 존재 확인 — 결제 로그 복원의 FK 대상 검증용(Cancelled 포함).
    fn sub_exists(&self, id: SubscriptionId) -> AppResult<bool>;
}

/// 인간관계(people/checkins) 영속화 경계.
pub trait PersonRepository: Send + Sync {
    /// 활성(미보관) 인물 목록 — 이름순.
    fn list(&self) -> AppResult<Vec<Person>>;

    /// 스냅샷 upsert(멱등).
    fn upsert(&self, person: &Person) -> AppResult<()>;

    /// archived 소프트삭제 토글(되돌리기 경로).
    fn set_archived(&self, id: PersonId, archived: bool) -> AppResult<()>;

    /// 체크인 추가 — append-only. 같은 날 중복 기록도 막지 않는다.
    fn add_checkin(
        &self,
        person_id: PersonId,
        on: NaiveDate,
        memo: Option<String>,
    ) -> AppResult<()>;

    /// 마지막 체크인 취소 — 유일한 되돌리기 경로. 삭제했으면 `true`.
    fn undo_last_checkin(&self, person_id: PersonId) -> AppResult<bool>;

    /// 전체 체크인 기록(카드 파생용) — 인물별, 날짜 오래된순.
    fn checkins(&self) -> AppResult<Vec<Checkin>>;

    /// 인물 추가 기념일 추가(v16) — 생일 외 연 반복 기념일. 존재하지 않는
    /// 인물은 FK 위반으로 실패한다.
    fn insert_person_date(&self, pd: &PersonDate) -> AppResult<()>;

    /// 인물 추가 기념일 삭제(v16) — 행 없어도 조용히 성공한다.
    fn delete_person_date(&self, id: PersonDateId) -> AppResult<()>;

    /// 전체 인물 추가 기념일(카드 파생용) — 인물별, 날짜 오래된순.
    fn list_person_dates(&self) -> AppResult<Vec<PersonDate>>;

    /// 선물 기록 추가(v16) — 준/받은 선물·아이디어. 존재하지 않는 인물은 FK
    /// 위반으로 실패한다.
    fn insert_gift(&self, gift: &Gift) -> AppResult<()>;

    /// 선물 기록 삭제(v16) — 행 없어도 조용히 성공한다.
    fn delete_gift(&self, id: GiftId) -> AppResult<()>;

    /// 전체 선물 기록(카드 파생용) — 인물별, 날짜 오래된순.
    fn list_gifts(&self) -> AppResult<Vec<Gift>>;

    /// 체크인 로그 복원(가져오기 전용) — **삽입 전용**. id가 이미 있으면
    /// 아무 것도 바꾸지 않고 `false`.
    fn restore_checkin(&self, checkin: &Checkin) -> AppResult<bool>;

    /// 추가 기념일 복원(가져오기 전용, v16) — **삽입 전용**. id가 이미 있으면
    /// 아무 것도 바꾸지 않고 `false`.
    fn restore_person_date(&self, pd: &PersonDate) -> AppResult<bool>;

    /// 선물 기록 복원(가져오기 전용, v16) — **삽입 전용**. id가 이미 있으면
    /// 아무 것도 바꾸지 않고 `false`.
    fn restore_gift(&self, gift: &Gift) -> AppResult<bool>;

    /// 보관 행 포함 존재 확인 — 체크인·기념일·선물 복원의 FK 대상 검증용.
    /// 없으면 `false`(고아 행 — 복원에서 건너뛴다).
    fn person_exists(&self, id: PersonId) -> AppResult<bool>;
}

/// 경조사(occasions, v13) 영속화 경계 — 축의금·부의금 장부. 인간관계와는
/// 연동하지 않는다(상대는 자유 텍스트 이름). 삭제는 하드 삭제(장부 한 줄 —
/// 소프트삭제로 남을 집계 오염이 없다)로, 되돌리기는 폼 재입력 경로다.
pub trait OccasionRepository: Send + Sync {
    /// 전체 목록 — 날짜 내림차순, 같은 날짜는 id 내림차순(결정적).
    fn list(&self) -> AppResult<Vec<Occasion>>;

    /// 스냅샷 upsert(멱등).
    fn upsert(&self, occasion: &Occasion) -> AppResult<()>;

    /// 하드 삭제 — 행을 지웠으면 `true`, 없으면 `false`.
    fn delete(&self, id: OccasionId) -> AppResult<bool>;
}

/// 저축 목표(savings, v14) 영속화 경계 — 미니 피기뱅크. 삭제는 archived
/// 소프트삭제(되돌리기 경로)로 납기·인물과 같은 규약이다.
pub trait SavingGoalRepository: Send + Sync {
    /// 활성(미보관) 목록 — 이름순.
    fn list(&self) -> AppResult<Vec<SavingGoal>>;

    /// 스냅샷 upsert(멱등).
    fn upsert(&self, goal: &SavingGoal) -> AppResult<()>;

    /// archived 소프트삭제 토글(되돌리기 경로).
    fn set_archived(&self, id: SavingGoalId, archived: bool) -> AppResult<()>;

    /// 저축 기여 로그 추가(v16) — append-only. 존재하지 않는 목표는 FK 위반으로
    /// 실패한다. 음수(인출)도 그대로 기록한다(현재액 클램프는 유스케이스 몫).
    fn insert_saving_contribution(&self, contribution: &SavingContribution) -> AppResult<()>;

    /// 전체 기여 로그(카드 파생용) — 목표별, 날짜 오래된순.
    fn list_saving_contributions(&self) -> AppResult<Vec<SavingContribution>>;

    /// 기여 로그 복원(가져오기 전용, v16) — **삽입 전용**. id가 이미 있으면
    /// 아무 것도 바꾸지 않고 `false`.
    fn restore_saving_contribution(&self, contribution: &SavingContribution) -> AppResult<bool>;

    /// 보관 행 포함 존재 확인 — 기여 로그 복원의 FK 대상 검증용. 없으면
    /// `false`(고아 행 — 복원에서 건너뛴다).
    fn saving_exists(&self, id: SavingGoalId) -> AppResult<bool>;
}

/// storage `Store` 기반 납기 구현.
pub struct StoreBillRepository {
    store: Arc<Store>,
}

impl StoreBillRepository {
    /// `Store`를 주입받아 만든다.
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl BillRepository for StoreBillRepository {
    fn list(&self) -> AppResult<Vec<Bill>> {
        Ok(storage::bill_repository::list(&self.store)?)
    }

    fn upsert(&self, bill: &Bill) -> AppResult<()> {
        Ok(storage::bill_repository::upsert(&self.store, bill)?)
    }

    fn set_archived(&self, id: BillId, archived: bool) -> AppResult<()> {
        Ok(storage::bill_repository::set_archived(
            &self.store,
            id,
            archived,
        )?)
    }

    fn pay(
        &self,
        bill_id: BillId,
        period: &str,
        paid_on: NaiveDate,
        amount: Option<i64>,
    ) -> AppResult<()> {
        Ok(storage::bill_repository::pay(
            &self.store,
            bill_id,
            period,
            paid_on,
            amount,
        )?)
    }

    fn unpay(&self, bill_id: BillId, period: &str) -> AppResult<()> {
        Ok(storage::bill_repository::unpay(
            &self.store,
            bill_id,
            period,
        )?)
    }

    fn payments(&self) -> AppResult<Vec<BillPayment>> {
        Ok(storage::bill_repository::payments(&self.store)?)
    }

    fn restore_payment(&self, payment: &BillPayment) -> AppResult<bool> {
        Ok(storage::bill_repository::restore_payment(&self.store, payment)?)
    }

    fn bill_exists(&self, id: BillId) -> AppResult<bool> {
        Ok(storage::bill_repository::bill_exists(&self.store, id)?)
    }
}

/// storage `Store` 기반 구독 구현.
pub struct StoreSubscriptionRepository {
    store: Arc<Store>,
}

impl StoreSubscriptionRepository {
    /// `Store`를 주입받아 만든다.
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl SubscriptionRepository for StoreSubscriptionRepository {
    fn list(&self) -> AppResult<Vec<Subscription>> {
        Ok(storage::subscription_repository::list_subscriptions(
            &self.store,
        )?)
    }

    fn upsert(&self, sub: &Subscription) -> AppResult<()> {
        Ok(storage::subscription_repository::upsert_subscription(
            &self.store,
            sub,
        )?)
    }

    fn set_status(
        &self,
        id: SubscriptionId,
        status: SubStatus,
        at: Option<NaiveDate>,
    ) -> AppResult<()> {
        Ok(storage::subscription_repository::set_subscription_status(
            &self.store,
            id,
            status,
            at,
        )?)
    }

    fn set_sub_paused(
        &self,
        id: SubscriptionId,
        paused: bool,
        until: Option<NaiveDate>,
    ) -> AppResult<bool> {
        Ok(storage::subscription_repository::set_sub_paused(
            &self.store,
            id,
            paused,
            until,
        )?)
    }

    fn set_subscription_sort_orders(&self, ordered: &[SubscriptionId]) -> AppResult<()> {
        Ok(storage::subscription_repository::set_subscription_sort_orders(
            &self.store,
            ordered,
        )?)
    }

    fn add_payment(
        &self,
        sub_id: SubscriptionId,
        paid_on: NaiveDate,
        amount: i64,
    ) -> AppResult<()> {
        Ok(storage::subscription_repository::insert_sub_payment(
            &self.store,
            sub_id,
            paid_on,
            amount,
        )?)
    }

    fn payments_for(&self, sub_id: SubscriptionId) -> AppResult<Vec<SubPayment>> {
        Ok(storage::subscription_repository::list_sub_payments_for(
            &self.store,
            sub_id,
        )?)
    }

    fn payments(&self) -> AppResult<Vec<SubPayment>> {
        Ok(storage::subscription_repository::list_all_sub_payments(
            &self.store,
        )?)
    }

    fn restore_sub_payment(&self, payment: &SubPayment) -> AppResult<bool> {
        Ok(storage::subscription_repository::restore_sub_payment(
            &self.store,
            payment,
        )?)
    }

    fn sub_exists(&self, id: SubscriptionId) -> AppResult<bool> {
        Ok(storage::subscription_repository::subscription_exists(
            &self.store,
            id,
        )?)
    }
}

/// storage `Store` 기반 인간관계 구현.
pub struct StorePersonRepository {
    store: Arc<Store>,
}

impl StorePersonRepository {
    /// `Store`를 주입받아 만든다.
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl PersonRepository for StorePersonRepository {
    fn list(&self) -> AppResult<Vec<Person>> {
        Ok(storage::person_repository::list_people(&self.store)?)
    }

    fn upsert(&self, person: &Person) -> AppResult<()> {
        Ok(storage::person_repository::upsert_person(
            &self.store,
            person,
        )?)
    }

    fn set_archived(&self, id: PersonId, archived: bool) -> AppResult<()> {
        Ok(storage::person_repository::set_person_archived(
            &self.store,
            id,
            archived,
        )?)
    }

    fn add_checkin(
        &self,
        person_id: PersonId,
        on: NaiveDate,
        memo: Option<String>,
    ) -> AppResult<()> {
        Ok(storage::person_repository::add_checkin(
            &self.store,
            person_id,
            on,
            memo,
        )?)
    }

    fn undo_last_checkin(&self, person_id: PersonId) -> AppResult<bool> {
        Ok(storage::person_repository::undo_last_checkin(
            &self.store,
            person_id,
        )?)
    }

    fn checkins(&self) -> AppResult<Vec<Checkin>> {
        Ok(storage::person_repository::checkins(&self.store)?)
    }

    fn insert_person_date(&self, pd: &PersonDate) -> AppResult<()> {
        Ok(storage::person_repository::insert_person_date(&self.store, pd)?)
    }

    fn delete_person_date(&self, id: PersonDateId) -> AppResult<()> {
        Ok(storage::person_repository::delete_person_date(&self.store, id)?)
    }

    fn list_person_dates(&self) -> AppResult<Vec<PersonDate>> {
        Ok(storage::person_repository::list_person_dates(&self.store)?)
    }

    fn insert_gift(&self, gift: &Gift) -> AppResult<()> {
        Ok(storage::gift_repository::insert_gift(&self.store, gift)?)
    }

    fn delete_gift(&self, id: GiftId) -> AppResult<()> {
        Ok(storage::gift_repository::delete_gift(&self.store, id)?)
    }

    fn list_gifts(&self) -> AppResult<Vec<Gift>> {
        Ok(storage::gift_repository::list_gifts(&self.store)?)
    }

    fn restore_checkin(&self, checkin: &Checkin) -> AppResult<bool> {
        Ok(storage::person_repository::restore_checkin(
            &self.store,
            checkin,
        )?)
    }

    fn restore_person_date(&self, pd: &PersonDate) -> AppResult<bool> {
        Ok(storage::person_repository::restore_person_date(
            &self.store,
            pd,
        )?)
    }

    fn restore_gift(&self, gift: &Gift) -> AppResult<bool> {
        Ok(storage::gift_repository::restore_gift(&self.store, gift)?)
    }

    fn person_exists(&self, id: PersonId) -> AppResult<bool> {
        Ok(storage::person_repository::person_exists(&self.store, id)?)
    }
}

/// storage `Store` 기반 경조사 구현(v13).
pub struct StoreOccasionRepository {
    store: Arc<Store>,
}

impl StoreOccasionRepository {
    /// `Store`를 주입받아 만든다.
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl OccasionRepository for StoreOccasionRepository {
    fn list(&self) -> AppResult<Vec<Occasion>> {
        Ok(storage::occasion_repository::list(&self.store)?)
    }

    fn upsert(&self, occasion: &Occasion) -> AppResult<()> {
        Ok(storage::occasion_repository::upsert(&self.store, occasion)?)
    }

    fn delete(&self, id: OccasionId) -> AppResult<bool> {
        Ok(storage::occasion_repository::delete(&self.store, id)?)
    }
}

/// storage `Store` 기반 저축 목표 구현(v14).
pub struct StoreSavingGoalRepository {
    store: Arc<Store>,
}

impl StoreSavingGoalRepository {
    /// `Store`를 주입받아 만든다.
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }
}

impl SavingGoalRepository for StoreSavingGoalRepository {
    fn list(&self) -> AppResult<Vec<SavingGoal>> {
        Ok(storage::saving_repository::list(&self.store)?)
    }

    fn upsert(&self, goal: &SavingGoal) -> AppResult<()> {
        Ok(storage::saving_repository::upsert(&self.store, goal)?)
    }

    fn set_archived(&self, id: SavingGoalId, archived: bool) -> AppResult<()> {
        Ok(storage::saving_repository::set_archived(
            &self.store,
            id,
            archived,
        )?)
    }

    fn insert_saving_contribution(&self, contribution: &SavingContribution) -> AppResult<()> {
        Ok(storage::saving_repository::insert_saving_contribution(
            &self.store,
            contribution,
        )?)
    }

    fn list_saving_contributions(&self) -> AppResult<Vec<SavingContribution>> {
        Ok(storage::saving_repository::list_saving_contributions(
            &self.store,
        )?)
    }

    fn restore_saving_contribution(&self, contribution: &SavingContribution) -> AppResult<bool> {
        Ok(storage::saving_repository::restore_saving_contribution(
            &self.store,
            contribution,
        )?)
    }

    fn saving_exists(&self, id: SavingGoalId) -> AppResult<bool> {
        Ok(storage::saving_repository::saving_exists(&self.store, id)?)
    }
}
