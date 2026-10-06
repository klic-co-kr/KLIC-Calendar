//! Use cases (PRD §6.1, §24 usecases/). 각 모듈은 하나의 유스케이스고,
//! 외부 경계는 전부 [`Usecases`] 번들 주입이다 — UI 타입·storage 함수·
//! provider 구현체를 직접 알지 못한다 (§29 Application 체크리스트).
//!
//! | 유스케이스 | 모듈 | PRD 근거 |
//! |---|---|---|
//! | 뷰포트 로드(±120일·근접창) | [`load_range`] | §10.1, §10.4 |
//! | 계정 동기화 | [`sync_account_uc`] | §10.2, §10.4 |
//! | 전체 동기화(부분 실패 격리) | [`sync_account_uc::sync_all`] | §10.4 |
//! | 일정 생성/수정/삭제 | [`create_event`]·[`update_event`]·[`delete_event`] | §10.3 outbox |
//! | 기본 캘린더 시딩 | [`ensure_local_calendar`] | §9.2:691 |
//! | 초대 응답 | [`respond_invite`] | §9.1 respond_invite |
//! | overlay 복원·전이 | [`restore_overlay`] | §26 |
//! | 설정 갱신 | [`update_settings`] | §10.3 settings |
//! | 알림 스케줄·발화 | [`notifications`] | §32.1 |
//! | 생활 마감 알림 판정(순수) | [`life_alerts`] | 스펙 2026-10-04 §8 |
//! | 생활 내보내기 규격·가져오기(v15) | [`life_io`] | 스펙 2026-10-05 증분 |
//! | 할 일 CRUD·동기화 | [`manage_tasks`] | §9.0.2 |
//! | 카테고리 CRUD·배정(v9) | [`manage_categories`] | 계획 2026-10-04 |

pub mod create_event;
pub mod delete_event;
pub mod ensure_local_calendar;
pub mod insights;
pub mod life_alerts;
pub mod life_io;
pub mod load_range;
pub mod manage_calendars;
pub mod manage_categories;
pub mod manage_life;
pub mod manage_tasks;
pub mod notifications;
pub mod respond_invite;
pub mod restore_overlay;
pub mod sync_account_uc;
pub mod update_event;
pub mod update_settings;

use std::collections::HashSet;
use std::sync::Mutex;

use domain::chrono::{DateTime, FixedOffset};
use domain::TzName;

use crate::error::AppResult;
use crate::ports::category_repository::CategoryRepository;
use crate::ports::event_repository::EventRepository;
use crate::ports::life_repository::{
    BillRepository, OccasionRepository, PersonRepository, SavingGoalRepository,
    SubscriptionRepository,
};
use crate::ports::notification::{NotificationQueue, NotificationSink};
use crate::ports::provider_registry::ProviderRegistry;
use crate::ports::settings::SettingsStore;
use crate::ports::task_repository::TaskRepository;
use crate::state::{OpKey, ServiceState};
use crate::sync::{OutboxOp, OutboxQueue};

/// 유스케이스 주입 번들 — service가 호출 시점에 빌려준다.
///
/// `now`를 주입하는 이유: 발화 시각·스냅샷 시각의 결정적 테스트(§19.8
/// 발화 타이밍) — 시계는 호출자 소유다.
pub struct Usecases<'a> {
    pub events: &'a dyn EventRepository,
    /// 카테고리(v9, 로컬 전용 주석) — 원격 전파·outbox 경로가 없다.
    pub categories: &'a dyn CategoryRepository,
    pub tasks: &'a dyn TaskRepository,
    /// 생활 정본(v10) — 납기·구독·인간관계 유스케이스의 영속화 경계.
    pub bills: &'a dyn BillRepository,
    pub subs: &'a dyn SubscriptionRepository,
    pub people: &'a dyn PersonRepository,
    /// 경조사 장부(v13) — 납기·구독·인간관계와 같은 생활 정본의 증분 경계.
    pub occasions: &'a dyn OccasionRepository,
    /// 저축 목표 장부(v14) — 미니 피기뱅크. 같은 생활 정본의 증분 경계.
    pub savings: &'a dyn SavingGoalRepository,
    pub providers: &'a dyn ProviderRegistry,
    pub settings: &'a dyn SettingsStore,
    pub queue: &'a dyn NotificationQueue,
    pub sink: &'a dyn NotificationSink,
    pub outbox: &'a OutboxQueue,
    /// 실행 대기 outbox op — 충돌 판정·중복 억제의 근거.
    pub pending_ops: &'a Mutex<HashSet<OpKey>>,
    pub state: &'a Mutex<ServiceState>,
    pub view_tz: &'a TzName,
    pub now: DateTime<FixedOffset>,
}

/// outbox op 적립의 공용 헬퍼 — 참조 적재·중복 억제 규약을 모든 쓰기
/// 유스케이스가 같은 경로로 쓰게 한다(`sync::outbox` 모듈 문서 판정).
pub(crate) fn enqueue_op(uc: &Usecases<'_>, op: OutboxOp) -> AppResult<()> {
    uc.outbox.enqueue_op(uc.pending_ops, &op, uc.now)?;
    Ok(())
}
