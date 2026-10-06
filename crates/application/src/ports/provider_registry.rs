//! Provider registry port — 등록된 provider 인스턴스의 조회 경계
//! (PRD §24 ports/provider_registry.rs).
//!
//! 계약 (PRD §29 Application 체크리스트):
//! - registry는 concrete SDK를 노출하지 않는다 — [`provider_api`] port
//!   trait 객체만 나간다.
//! - UI는 provider 이름이 아니라 capability로 행동한다(ADR-008) — 쓰기
//!   가능 판정은 reader의 `capabilities()`와 writer 보유 여부로 한다.
//!
//! 인스턴스 단위 등록인 이유: ICS provider는 구독 하나당 인스턴스다
//! (provider-ics "단일 구독 provider"), 반면 Google/MS 인스턴스는 여러
//! 계정을 `accounts()`로 노출한다. 그래서 key를 provider 종류가 아니라
//! **인스턴스**로 두고 계정→인스턴스 탐색은 [`ProviderRegistry::
//! instance_for_account`]가 담당한다.

use std::sync::Arc;

use domain::AccountId;
pub use provider_api::ProviderCapabilities;
use provider_api::{
    Account, EventReader, EventWriter, ProviderDescriptor, TaskProvider,
};

use crate::error::{AppError, AppResult};
use crate::executor::block_on;

/// 등록된 provider 인스턴스 슬롯.
#[derive(Clone)]
pub struct ProviderInstance {
    /// provider 자기 서명 (§9).
    pub descriptor: ProviderDescriptor,
    /// 읽기 계약 — 전 provider가 보유한다 (PRD §9 읽기/쓰기 분리).
    pub reader: Arc<dyn EventReader>,
    /// 쓰기 계약 — 쓰기 가능 provider만 `Some` (ICS는 `None`).
    pub writer: Option<Arc<dyn EventWriter>>,
    /// 할 일 provider — Google Tasks 등만 `Some` (PRD §9.0.2).
    pub task_provider: Option<Arc<dyn TaskProvider>>,
}

impl ProviderInstance {
    /// 계정이 이 인스턴스의 것인지 — `accounts()` 조회로 판정한다.
    pub fn serves_account(&self, account: AccountId) -> bool {
        block_on(self.reader.accounts())
            .unwrap_or_default()
            .iter()
            .any(|a: &Account| a.account_id == account)
    }
}

/// provider 인스턴스 등록·조회 경계.
pub trait ProviderRegistry: Send + Sync {
    /// 등록된 인스턴스 전체.
    fn instances(&self) -> Vec<ProviderInstance>;

    /// 계정을 소유한 인스턴스 탐색. 기본 구현은 인스턴스를 순회하며
    /// `accounts()`로 판정한다 — 등록 수가 적어(v1 컷오프 5종) 비용이
    /// 유의미하지 않다.
    fn instance_for_account(&self, account: AccountId) -> AppResult<Option<ProviderInstance>> {
        for instance in self.instances() {
            if instance.serves_account(account) {
                return Ok(Some(instance));
            }
        }
        Ok(None)
    }
}

/// 메모리 기반 registry — app composition root가 조립 시 채운다.
#[derive(Default)]
pub struct InMemoryProviderRegistry {
    instances: Vec<ProviderInstance>,
}

impl InMemoryProviderRegistry {
    /// 인스턴스 목록으로 만든다.
    pub fn new(instances: Vec<ProviderInstance>) -> Self {
        Self { instances }
    }
}

impl ProviderRegistry for InMemoryProviderRegistry {
    fn instances(&self) -> Vec<ProviderInstance> {
        self.instances.clone()
    }
}

/// 런타임에 계정을 연결·해제할 수 있는 registry — 설정 "계정" 탭이
/// OAuth·CalDAV·ICS 구독을 붙였다 뗐다 한다. 키는 계정 id(인스턴스 1개 =
/// 계정 1개 — 다중 캘린더는 provider 쪽 합성 인스턴스가 흡수).
#[derive(Default)]
pub struct DynamicProviderRegistry {
    instances: std::sync::RwLock<Vec<(AccountId, ProviderInstance)>>,
}

impl DynamicProviderRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// 같은 계정이 있으면 교체(재연결·토큰 갱신 후 재조립).
    pub fn upsert(&self, account: AccountId, instance: ProviderInstance) {
        let mut g = self.instances.write().expect("registry 잠금");
        g.retain(|(a, _)| *a != account);
        g.push((account, instance));
    }

    /// 해제 — 있었으면 true.
    pub fn remove(&self, account: AccountId) -> bool {
        let mut g = self.instances.write().expect("registry 잠금");
        let before = g.len();
        g.retain(|(a, _)| *a != account);
        g.len() != before
    }

    pub fn accounts(&self) -> Vec<AccountId> {
        self.instances.read().expect("registry 잠금").iter().map(|(a, _)| *a).collect()
    }
}

impl ProviderRegistry for DynamicProviderRegistry {
    fn instances(&self) -> Vec<ProviderInstance> {
        self.instances.read().expect("registry 잠금").iter().map(|(_, i)| i.clone()).collect()
    }

    /// 계정 키 직접 조회 — `accounts()` 원격 호출 없이 O(n).
    fn instance_for_account(&self, account: AccountId) -> AppResult<Option<ProviderInstance>> {
        Ok(self
            .instances
            .read()
            .expect("registry 잠금")
            .iter()
            .find(|(a, _)| *a == account)
            .map(|(_, i)| i.clone()))
    }
}

// ---------------------------------------------------------------------------
// capability 게이트 (ADR-008 — UI·유스케이스는 capability로 행동한다)
// ---------------------------------------------------------------------------

/// 이벤트 쓰기 계약을 해석한다 — 계정 소속 인스턴스 탐색 + capability
/// 확인 + writer 보유 확인을 한 번에. 하나라도 어기면
/// [`AppError::UnsupportedOperation`]이다(읽기 전용 provider 쓰기 거부의
/// 단일 통로).
pub fn resolve_event_writer(
    registry: &dyn ProviderRegistry,
    account: AccountId,
    allowed: impl Fn(&ProviderCapabilities) -> bool,
) -> AppResult<Arc<dyn EventWriter>> {
    let instance = registry
        .instance_for_account(account)?
        .ok_or(AppError::ProviderUnavailable)?;
    if !allowed(&instance.reader.capabilities()) {
        return Err(AppError::UnsupportedOperation);
    }
    instance.writer.ok_or(AppError::UnsupportedOperation)
}

/// 할 일 provider 계약을 해석한다 — TaskProvider port는 capability
/// 선언이 없어 보유 여부가 곧 capability다(PRD §9.0.2).
///
/// 판정 기록: 한 계정에 캘린더 인스턴스와 tasks 인스턴스가 따로 등록될
/// 수 있어(Google Calendar와 Google Tasks가 별도 crate), 첫 인스턴스가
/// 아니라 **task provider를 보유한 인스턴스**를 찾는다. 계정이 어느
/// 인스턴스에도 없으면 [`AppError::ProviderUnavailable`], 있지만 tasks
/// 미연결이면 [`AppError::UnsupportedOperation`]이다.
pub fn resolve_task_provider(
    registry: &dyn ProviderRegistry,
    account: AccountId,
) -> AppResult<Arc<dyn TaskProvider>> {
    for instance in registry.instances() {
        if instance.task_provider.is_some() && instance.serves_account(account) {
            return Ok(instance.task_provider.expect("방금 검사"));
        }
    }
    if registry.instance_for_account(account)?.is_some() {
        return Err(AppError::UnsupportedOperation);
    }
    Err(AppError::ProviderUnavailable)
}
