//! ApplicationService — port 주입과 command dispatch의 진입점 (PRD §25,
//! §5 composition root 규칙).
//!
//! app(Dioxus)은 이 service를 조립해 command를 발행하고 상태를 구독한다.
//! service는 구현 crate을 모른다 — 보유하는 것은 port trait 객체다
//! (§5 "application은 provider trait과 자체 ports만 알고 구현 crate을
//! 몰라야 한다").
//!
//! ## 스레드 모델 (§7.1, §10.4)
//!
//! 전 API는 동기다. `SyncAll`은 coordinator가 계정별 std::thread를
//! 띄우고 join까지 기다린다 — UI 스레드를 막지 않으려면 app이 dispatch를
//! 백그라운드 스레드에서 호출해야 한다(app 책임, §10.2 Scheduler).
//! storage는 동기 rusqlite이고 application이 직접 감싸는 것으로 §7.1의
//! "spawn_blocking" 상당을 충족한다.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use domain::TzName;

use crate::command::{AppCommand, CommandEffect, OverlayEffect};
use crate::error::{AppError, AppResult};
use crate::ports::category_repository::CategoryRepository;
use crate::ports::event_repository::EventRepository;
use crate::ports::folder_store::{FolderStore, FolderWrite};
use crate::ports::life_repository::{
    BillRepository, OccasionRepository, PersonRepository, SavingGoalRepository,
    SubscriptionRepository,
};
use crate::ports::note_repository::NoteRepository;
use crate::ports::notification::{NotificationQueue, NotificationSink};
use crate::ports::provider_registry::ProviderRegistry;
use crate::ports::settings::SettingsStore;
use crate::ports::tag_store::TagStore;
use crate::ports::task_repository::TaskRepository;
use crate::state::{OpKey, OutboxState, ServiceState};
use crate::sync::coordinator::SyncContext;
use crate::sync::{DrainContext, OutboxQueue, DRAIN_BATCH_LIMIT};
use crate::usecases::load_range;
use crate::usecases::restore_overlay;
use crate::usecases::sync_account_uc::{self, default_sync_window};
use crate::usecases::Usecases;

/// 폴더 이름 중복 문구(스펙 §4).
pub const FOLDER_NAME_TAKEN: &str = "같은 위치에 같은 이름의 폴더가 있습니다";
/// 폴더 순환 문구(스펙 §4).
pub const FOLDER_CYCLE: &str = "자손을 부모로 삼을 수 없습니다";

/// 폴더 쓰기 판정 → 적용 여부/오류(R11). 대상 없음은 false(조용히, 스펙 §4).
fn folder_write(w: FolderWrite) -> AppResult<bool> {
    match w {
        FolderWrite::Done => Ok(true),
        FolderWrite::NameTaken => Err(AppError::InvalidInput(FOLDER_NAME_TAKEN.into())),
        FolderWrite::Cycle => Err(AppError::InvalidInput(FOLDER_CYCLE.into())),
        FolderWrite::NotFound => Ok(false),
    }
}

/// port 묶음 — 조립은 app composition root가 한다(§5).
pub struct ApplicationPorts {
    pub events: Arc<dyn EventRepository>,
    /// 카테고리(v9) — 로컬 전용 주석 경계.
    pub categories: Arc<dyn CategoryRepository>,
    pub tasks: Arc<dyn TaskRepository>,
    /// 생활 정본(v10) — 납기·구독·인간관계 경계.
    pub bills: Arc<dyn BillRepository>,
    pub subs: Arc<dyn SubscriptionRepository>,
    pub people: Arc<dyn PersonRepository>,
    /// 경조사 장부(v13) — 같은 생활 정본의 증분 경계.
    pub occasions: Arc<dyn OccasionRepository>,
    /// 저축 목표 장부(v14) — 미니 피기뱅크. 같은 생활 정본의 증분 경계.
    pub savings: Arc<dyn SavingGoalRepository>,
    /// 로컬 구조화 노트(v4 `notes`).
    pub notes: Arc<dyn NoteRepository>,
    /// 노트 폴더(v7).
    pub folders: Arc<dyn FolderStore>,
    /// 노트 태그(v7).
    pub tags: Arc<dyn TagStore>,
    pub providers: Arc<dyn ProviderRegistry>,
    pub settings: Arc<dyn SettingsStore>,
    pub queue: Arc<dyn NotificationQueue>,
    pub sink: Arc<dyn NotificationSink>,
    /// outbox 테이블 접근 — task port 목록 밖이라 좁은 래퍼로만
    /// 노출한다(`sync::outbox` 판정 기록).
    pub outbox: Arc<OutboxQueue>,
    /// 표시 해석 존 — 기기 존을 app이 주입한다(§8.3; settings 로밍은
    /// 후순).
    pub view_tz: TzName,
}

/// application service — 유스케이스와 sync orchestration의 단일 진입점.
pub struct ApplicationService {
    events: Arc<dyn EventRepository>,
    categories: Arc<dyn CategoryRepository>,
    tasks: Arc<dyn TaskRepository>,
    bills: Arc<dyn BillRepository>,
    subs: Arc<dyn SubscriptionRepository>,
    people: Arc<dyn PersonRepository>,
    occasions: Arc<dyn OccasionRepository>,
    savings: Arc<dyn SavingGoalRepository>,
    notes: Arc<dyn NoteRepository>,
    folders: Arc<dyn FolderStore>,
    tags: Arc<dyn TagStore>,
    providers: Arc<dyn ProviderRegistry>,
    settings: Arc<dyn SettingsStore>,
    queue: Arc<dyn NotificationQueue>,
    sink: Arc<dyn NotificationSink>,
    outbox: Arc<OutboxQueue>,
    view_tz: TzName,
    /// 서비스 상태 — 동기 상태·충돌·overlay 모드의 정본(§11.1).
    state: Arc<Mutex<ServiceState>>,
    /// 실행 대기 outbox op — drain이 잠금 분리로 갱신한다(state 판정).
    pending_ops: Arc<Mutex<HashSet<OpKey>>>,
    /// 최대 시도 초과 op — retry 경로가 읽는다.
    failed_ops: Arc<Mutex<Vec<String>>>,
}

use crate::OccurrenceItem;

impl ApplicationService {
    /// port를 주입받아 service를 만든다.
    pub fn new(ports: ApplicationPorts) -> Self {
        let ApplicationPorts {
            events,
            categories,
            tasks,
            bills,
            subs,
            people,
            occasions,
            savings,
            notes,
            folders,
            tags,
            providers,
            settings,
            queue,
            sink,
            outbox,
            view_tz,
        } = ports;
        Self {
            events,
            categories,
            tasks,
            bills,
            subs,
            people,
            occasions,
            savings,
            notes,
            folders,
            tags,
            providers,
            settings,
            queue,
            sink,
            outbox,
            view_tz,
            state: Arc::new(Mutex::new(ServiceState::default())),
            pending_ops: Arc::new(Mutex::new(HashSet::new())),
            failed_ops: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// 현재 상태 스냅샷(읽기 전용 뷰) — UI 구독 대상 (§25).
    pub fn snapshot(&self) -> crate::state::AppState {
        let outbox = OutboxState {
            pending: self.pending_ops.lock().expect("pending 잠금").len(),
            failed: self.failed_ops.lock().expect("failed 잠금").len(),
        };
        self.state.lock().expect("state 잠금").snapshot(outbox)
    }

    /// outbox 소비 — 시각 주입형 (§10.4). app의 백그라운드 루프(네트워크
    /// 복귀·주기 트리거)와 테스트의 결정적 시간 제어가 같은 경로를 쓴다.
    /// `AppCommand::DrainOutbox`는 이 메서드의 현재 시각 호출이다.
    pub fn drain_outbox_at(
        &self,
        now: domain::chrono::DateTime<domain::chrono::FixedOffset>,
    ) -> AppResult<crate::sync::DrainReport> {
        let ctx = self.drain_context();
        self.outbox.drain(&ctx, now, DRAIN_BATCH_LIMIT)
    }

    /// 최대 시도 초과 op 재개 — `AppCommand::RetryFailedOutbox`의 실체.
    pub fn retry_failed_outbox(&self) -> AppResult<usize> {
        self.outbox.retry_failed(&self.failed_ops)
    }

    /// `failed` outbox 항목의 영속 조회 — storage 정본을 UI 미러형으로
    /// 돌려준다(§10.4 사용자 노출 상태, 재시작 후에도 유지).
    pub fn list_failed_outbox(&self) -> AppResult<Vec<crate::command::OutboxFailedEntry>> {
        let entries = self.outbox.list_failed(DRAIN_BATCH_LIMIT)?;
        Ok(entries.into_iter().map(Into::into).collect())
    }

    /// `failed` outbox 항목 폐기 — storage 삭제(status='failed' 가드) 후
    /// 요청 ids 전체를 failed_ops에서 제거해 in-memory 카운트와 정합을
    /// 유지한다(불변: snapshot().outbox.failed는 카운트 기준).
    pub fn discard_failed_outbox(&self, ids: &[String]) -> AppResult<usize> {
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let discarded = self.outbox.discard_failed(&refs)?;
        self.failed_ops.lock().expect("failed 잠금").retain(|id| !ids.contains(id));
        Ok(discarded)
    }

    /// 만료 알림 발화 — 시각 주입형 (§32.1). 15초 폴링 루프는 app이
    /// 이 메서드를 주기로 호출하는 것이다.
    pub fn fire_due_at(
        &self,
        now: domain::chrono::DateTime<domain::chrono::FixedOffset>,
    ) -> AppResult<crate::usecases::notifications::FireDueReport> {
        let gate = self.notification_gate(now);
        crate::usecases::notifications::fire_due(
            self.events.as_ref(),
            self.queue.as_ref(),
            self.sink.as_ref(),
            now,
            &gate,
        )
    }

    /// 알림 게이트 조립 — 설정(alertsEnabled·dnd*)을 표시 존 현재 시각으로
    /// 판정한다. 키 부재·불량은 열린 쪽(알림 통과) 폴백 — 억제가 놓침보다
    /// 나쁘다. 판정 로직 자체는 [`dnd_active`] 순수 함수(단위 테스트 대상).
    ///
    /// pub — app 15초 루프의 생활 알림 pass(life_alerts)가 fire_due와 같은
    /// 게이트를 쓰게 노출했다(판정 기록: 게이트 조립의 단일 원본 유지 —
    /// app에 기본값·minute 계산을 재구현하지 않는다).
    pub fn notification_gate(
        &self,
        now: domain::chrono::DateTime<domain::chrono::FixedOffset>,
    ) -> crate::usecases::notifications::NotificationGate {
        use domain::chrono::Timelike;
        let get_str = |k: &str, d: &str| -> String {
            self.settings
                .get(k)
                .ok()
                .flatten()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_else(|| d.to_string())
        };
        let alerts_enabled = self
            .settings
            .get("alertsEnabled")
            .ok()
            .flatten()
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let dnd_enabled = self
            .settings
            .get("dndEnabled")
            .ok()
            .flatten()
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let local = now.with_timezone(&self.view_tz.tz());
        let minute = local.hour() * 60 + local.minute();
        let dnd = crate::usecases::notifications::dnd_active(
            minute,
            dnd_enabled,
            &get_str("dndStart", "22:00"),
            &get_str("dndEnd", "08:00"),
        );
        crate::usecases::notifications::NotificationGate { alerts_enabled, dnd_active: dnd }
    }

    /// 스누즈 — 토스트 "다시 알림" 경로 (§7). app은 스누즈를 이 메서드로만
    /// 수행한다(queue port 직접 호출 금지). 발화 시각을 `until`로 미뤄 다음
    /// 폴링의 [`Self::fire_due_at`]이 다시 집어 올리게 한다. 토스트 버튼
    /// 배선은 app 측 후속 과제다.
    pub fn snooze_notification(
        &self,
        id: &str,
        until: domain::chrono::DateTime<domain::chrono::FixedOffset>,
    ) -> AppResult<()> {
        self.queue.snooze(id, until)
    }

    /// 지정 계정의 할 일 동기화 (§9.0.2 — 지정 계정 1개만). 실패는
    /// 승격된다 — 빈 목록 위장 금지(NEED_RECONSENT 규약).
    pub fn sync_tasks(
        &self,
        account: domain::AccountId,
    ) -> AppResult<crate::usecases::manage_tasks::TaskSyncReport> {
        let uc = self.usecases(domain::chrono::Utc::now().fixed_offset());
        crate::usecases::manage_tasks::sync_tasks(&uc, account)
    }

    /// 같은 슬롯(업무일지·주간보고 날짜 / 회의 회차)이나 같은 id(memo)의 기존 노트.
    fn existing_note_for(&self, note: &domain::Note) -> AppResult<Option<domain::Note>> {
        Ok(match note.kind {
            domain::NoteKind::Daily | domain::NoteKind::Weekly => self.notes.find_dated(note.kind, note.date)?,
            domain::NoteKind::Meeting => match note.event_id {
                Some(ev) => self.notes.find_meeting(ev, note.date)?,
                None => return Err(AppError::InvalidInput("회의 노트에는 일정이 필요하다".into())),
            },
            domain::NoteKind::Memo => self.notes.get(note.id)?,
        })
    }

    /// command를 수행한다 (§25 dispatcher).
    pub fn dispatch(&self, command: AppCommand) -> AppResult<CommandEffect> {
        let now = domain::chrono::Utc::now().fixed_offset();
        match command {
            AppCommand::SearchEvents { query, limit } => {
                // 원본 1회 회차(반복 미전개 — 계획 판정). original_date는
                // wall_start 날짜(검색 결과 라벨 근거).
                let events = self.events.search(&query, limit)?;
                let items = events
                    .into_iter()
                    .map(|event| {
                        let original_date = event.when.wall_start().date();
                        let occurrence = domain::Occurrence {
                            when: event.when.clone(),
                            original_date,
                        };
                        OccurrenceItem { event, occurrence }
                    })
                    .collect();
                Ok(CommandEffect::SearchResults(items))
            }
            AppCommand::GetInsights { days } => {
                // 창: 뷰 존 now - days일 자정 .. now(집계 모듈과 같은 규칙).
                let now = domain::chrono::Utc::now().fixed_offset();
                let start = self
                    .view_tz
                    .resolve_wall_clock(
                        (now.with_timezone(&self.view_tz.tz()).date_naive()
                            - domain::chrono::Duration::days(days as i64))
                        .and_hms_opt(0, 0, 0)
                        .expect("자정은 유효"),
                    );
                let events = self.events.query_range(&domain::TimeRange { start, end: now })?;
                Ok(CommandEffect::Insights(crate::usecases::insights::summarize(
                    &events, days, &self.view_tz, now,
                )))
            }
            AppCommand::LoadRange(range) => Ok(CommandEffect::Range(load_range::load_range(
                self.events.as_ref(),
                &self.state,
                range,
                &self.view_tz,
            )?)),

            AppCommand::CreateEvent(input) => {
                let uc = self.usecases(now);
                crate::usecases::create_event::create_event(&uc, input)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::UpdateEvent(input) => {
                let uc = self.usecases(now);
                crate::usecases::update_event::update_event(&uc, input)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::DeleteEvent(id) => {
                let uc = self.usecases(now);
                crate::usecases::delete_event::delete_event(&uc, id)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::PurgeAccount(account) => {
                let n = self.events.purge_account(account)?;
                // 대기 outbox의 그 계정 op는 provider가 사라져 실패로 떨어진다 —
                // 재시도 폭주 대신 상태 갱신만(Quiet).
                let _ = n;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::DeleteCalendar(id) => {
                let cals = self.events.list_calendars()?;
                let target = cals
                    .iter()
                    .find(|c| c.id == id)
                    .ok_or_else(|| AppError::NotFound(format!("calendars:{id}")))?;
                if target.source.provider == domain::ProviderKind::Local
                    && cals.iter().filter(|c| c.source.provider == domain::ProviderKind::Local).count() <= 1
                {
                    return Err(AppError::InvalidInput("마지막 로컬 캘린더는 삭제할 수 없다".into()));
                }
                self.events.purge_calendar(id)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::RestoreEvent(event) => {
                if event.source.provider != domain::ProviderKind::Local {
                    return Err(AppError::InvalidInput("원격 일정은 복원 대신 다시 만들어야 한다".to_string()));
                }
                self.events.restore(&event)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::RespondInvite(input) => {
                let uc = self.usecases(now);
                crate::usecases::respond_invite::respond_invite(&uc, input)?;
                Ok(CommandEffect::Quiet)
            }

            AppCommand::CreateTask(input) => {
                let uc = self.usecases(now);
                let task = crate::usecases::manage_tasks::create_task(&uc, input)?;
                Ok(CommandEffect::TaskCreated(task))
            }
            AppCommand::UpdateTask(input) => {
                let uc = self.usecases(now);
                crate::usecases::manage_tasks::update_task(&uc, input)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::CompleteTask(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_tasks::complete_task(&uc, id, now)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::ReopenTask(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_tasks::reopen_task(&uc, id)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::DeleteTask(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_tasks::delete_task(&uc, id)?;
                Ok(CommandEffect::Quiet)
            }

            AppCommand::SyncAccount(account) => {
                let ctx = self.sync_context();
                let window = default_sync_window(now);
                let result = sync_account_uc::sync_account(&ctx, account, window, now);
                let provider = ctx
                    .providers
                    .instance_for_account(account)
                    .ok()
                    .flatten()
                    .map(|i| i.descriptor.provider)
                    .unwrap_or(domain::ProviderKind::Local);
                Ok(CommandEffect::Synced(vec![crate::sync::AccountSyncOutcome {
                    account_id: Some(account),
                    provider,
                    result,
                }]))
            }
            AppCommand::SyncAll => {
                let ctx = self.sync_context();
                let outcomes = sync_account_uc::sync_all(&ctx, default_sync_window(now), now);
                Ok(CommandEffect::Synced(outcomes))
            }

            AppCommand::SetOverlayMode(target) => {
                let current = self.state.lock().expect("state 잠금").overlay;
                // §26 — 전이 표 밖 목표는 거부하고 현재 상태를 유지한다.
                let target_mode = current.transition(target)?;
                let uc = self.usecases(now);
                let placement = restore_overlay::load_saved_session(&uc)?
                    .and_then(|s| s.placement);
                restore_overlay::save_session(&uc, target_mode, placement.as_ref())?;
                self.state.lock().expect("state 잠금").overlay = target_mode;
                Ok(CommandEffect::Overlay(OverlayEffect { mode: target_mode, placement }))
            }
            AppCommand::SetOverlayPlacement(placement) => {
                let uc = self.usecases(now);
                restore_overlay::save_placement(&uc, &placement)?;
                let mode = self.state.lock().expect("state 잠금").overlay;
                Ok(CommandEffect::Overlay(OverlayEffect { mode, placement: Some(placement) }))
            }
            AppCommand::RestoreOverlay => {
                let uc = self.usecases(now);
                let saved = restore_overlay::load_saved_session(&uc)?;
                let plan = restore_overlay::plan_restore(saved.as_ref());
                // 부팅 초기화 경로 — 런타임 전이표와 별도다(§26 판정:
                // plan이 DesktopEditing을 clamp하므로 표 위반 목표는 나오지
                // 않는다).
                self.state.lock().expect("state 잠금").overlay = plan.mode;
                Ok(CommandEffect::Overlay(OverlayEffect {
                    mode: plan.mode,
                    placement: plan.placement,
                }))
            }

            AppCommand::UpdateSettings(input) => {
                let uc = self.usecases(now);
                let version = crate::usecases::update_settings::update_settings(&uc, input)?;
                Ok(CommandEffect::Settings { version })
            }

            AppCommand::DrainOutbox => {
                let report = self.drain_outbox_at(now)?;
                Ok(CommandEffect::Drained(report))
            }
            AppCommand::RetryFailedOutbox => {
                self.outbox.retry_failed(&self.failed_ops)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::GetEvent(id) => {
                let event = self
                    .events
                    .get(id)?
                    .ok_or_else(|| AppError::NotFound(format!("events:{id}")))?;
                Ok(CommandEffect::Event(event))
            }
            AppCommand::ListCalendars => Ok(CommandEffect::Calendars(
                self.events.list_calendars()?,
            )),
            AppCommand::CreateCalendar(input) => {
                let uc = self.usecases(now);
                Ok(CommandEffect::Calendar(
                    crate::usecases::manage_calendars::create_calendar(&uc, input)?,
                ))
            }
            AppCommand::UpdateCalendar(input) => {
                let uc = self.usecases(now);
                Ok(CommandEffect::Calendar(
                    crate::usecases::manage_calendars::update_calendar(&uc, input)?,
                ))
            }
            AppCommand::ListCategories => {
                let uc = self.usecases(now);
                Ok(CommandEffect::Categories(
                    crate::usecases::manage_categories::list_categories(&uc)?,
                ))
            }
            AppCommand::CreateCategory(input) => {
                let uc = self.usecases(now);
                Ok(CommandEffect::Category(
                    crate::usecases::manage_categories::create_category(&uc, input)?,
                ))
            }
            AppCommand::UpdateCategory(input) => {
                let uc = self.usecases(now);
                Ok(CommandEffect::Category(
                    crate::usecases::manage_categories::update_category(&uc, input)?,
                ))
            }
            AppCommand::DeleteCategory(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_categories::delete_category(&uc, id)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::SetEventCategory { event_id, category_id } => {
                let uc = self.usecases(now);
                crate::usecases::manage_categories::set_event_category(&uc, event_id, category_id)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::PurgeTombstones(keys) => {
                let keys: Vec<crate::TombstoneKey> = keys.into_iter().map(Into::into).collect();
                let purged = self.events.purge_tombstones(&keys)?;
                Ok(CommandEffect::Purged(purged))
            }
            AppCommand::ListFailedOutbox => {
                Ok(CommandEffect::OutboxFailed(self.list_failed_outbox()?))
            }
            AppCommand::DiscardFailedOutbox(ids) => {
                let n = self.discard_failed_outbox(&ids)?;
                Ok(CommandEffect::OutboxDiscarded(n))
            }
            AppCommand::ListTasks => {
                let uc = self.usecases(now);
                Ok(CommandEffect::Tasks(crate::usecases::manage_tasks::list_tasks(
                    &uc,
                )?))
            }
            AppCommand::EnsureLocalCalendar => {
                let uc = self.usecases(now);
                crate::usecases::ensure_local_calendar::ensure_local_calendar(&uc)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::ReadSettings(keys) => {
                let uc = self.usecases(now);
                let mut snapshot = Vec::with_capacity(keys.len());
                for key in &keys {
                    let value = crate::usecases::update_settings::read_setting(&uc, key)?;
                    snapshot.push((key.clone(), value));
                }
                Ok(CommandEffect::SettingsSnapshot(snapshot))
            }
            AppCommand::GetDailyNote(date) => Ok(CommandEffect::Note(self.notes.find_daily(date)?)),
            AppCommand::GetDatedNote { kind, date } => Ok(CommandEffect::Note(self.notes.find_dated(kind, date)?)),
            AppCommand::GetMeetingNote { event_id, date } => {
                Ok(CommandEffect::Note(self.notes.find_meeting(event_id, date)?))
            }
            AppCommand::SaveNote(mut note) => {
                let existing = self.existing_note_for(&note)?;
                if let Some(old) = &existing {
                    note.id = old.id;
                    note.created_at = old.created_at;
                    note.pinned = old.pinned;
                    note.folder_id = old.folder_id;
                }
                let existed = existing.is_some();
                if note.is_empty() {
                    if let Some(old) = existing {
                        self.notes.delete(old.id)?;
                    }
                    return Ok(CommandEffect::Note(None));
                }
                note.updated_at = now;
                self.notes.upsert(&note)?;
                let note = if existed { note } else { self.notes.get(note.id)?.unwrap_or(note) };
                Ok(CommandEffect::Note(Some(note)))
            }
            AppCommand::SaveNoteDraft(mut note) => {
                let existed = if let Some(old) = self.existing_note_for(&note)? {
                    note.id = old.id;
                    note.created_at = old.created_at;
                    note.pinned = old.pinned;
                    note.folder_id = old.folder_id;
                    true
                } else {
                    false
                };
                note.updated_at = now;
                self.notes.upsert(&note)?;
                let note = if existed { note } else { self.notes.get(note.id)?.unwrap_or(note) };
                Ok(CommandEffect::Note(Some(note)))
            }
            AppCommand::GetNote(id) => Ok(CommandEffect::Note(self.notes.get(id)?)),
            AppCommand::SetNotePinned { id, pinned } => {
                if self.notes.set_pinned(id, pinned)? {
                    Ok(CommandEffect::Note(self.notes.get(id)?))
                } else {
                    Ok(CommandEffect::Note(None))
                }
            }
            AppCommand::DeleteNote(id) => {
                self.notes.delete(id)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::MoveNoteToTrash(id) => {
                let now = domain::chrono::Utc::now().fixed_offset();
                Ok(CommandEffect::Applied(self.notes.trash_note(id, now)?))
            }
            AppCommand::RestoreNoteFromTrash(id) => Ok(CommandEffect::Applied(self.notes.restore_note(id)?)),
            AppCommand::EmptyTrash => Ok(CommandEffect::Trashed(self.notes.empty_trash()?)),
            AppCommand::ListTrash { limit, offset } => Ok(CommandEffect::Trash(self.notes.list_trash(limit, offset)?)),
            AppCommand::ListNotes { start, end } => Ok(CommandEffect::Notes(self.notes.list_range(start, end)?)),
            AppCommand::ListRecentNotes { kinds, limit, offset, folder, tag } => {
                let filter = domain::NoteFilter { folder, tag };
                Ok(CommandEffect::Notes(self.notes.list_recent(&kinds, limit, offset, &filter)?))
            }
            AppCommand::SearchNotes { query, limit, folder, tag } => {
                let filter = domain::NoteFilter { folder, tag };
                Ok(CommandEffect::Notes(self.notes.search(&query, limit, &filter)?))
            }
            AppCommand::CreateFolder { name, parent } => {
                let name = domain::normalize_folder_name(&name).map_err(AppError::InvalidInput)?;
                let f = domain::Folder { id: domain::FolderId::generate(), name, parent_id: parent };
                match self.folders.create(&f)? {
                    FolderWrite::NotFound => Err(AppError::NotFound(format!("folders:{}", parent.map(|p| p.to_string()).unwrap_or_default()))),
                    w => folder_write(w).map(|_| CommandEffect::Folder(f)),
                }
            }
            AppCommand::RenameFolder { id, name } => {
                let name = domain::normalize_folder_name(&name).map_err(AppError::InvalidInput)?;
                Ok(CommandEffect::Applied(folder_write(self.folders.rename(id, &name)?)?))
            }
            AppCommand::MoveFolder { id, new_parent } => {
                Ok(CommandEffect::Applied(folder_write(self.folders.move_to(id, new_parent)?)?))
            }
            AppCommand::DeleteFolder { id } => Ok(CommandEffect::Applied(self.folders.delete(id)?)),
            AppCommand::ListFolders => {
                let counts = self.folders.note_counts()?;
                Ok(CommandEffect::Folders(domain::build_tree(&self.folders.list()?, &counts.direct, counts.unfiled)))
            }
            AppCommand::SetNoteFolder { id, folder } => Ok(CommandEffect::Applied(self.folders.set_note_folder(id, folder)?)),
            AppCommand::SetNoteTags { id, tags } => {
                let tags = domain::normalize_tags(&tags).map_err(AppError::InvalidInput)?;
                Ok(CommandEffect::Applied(self.tags.set_note_tags(id, &tags)?))
            }
            AppCommand::ListTags => Ok(CommandEffect::Tags(self.tags.list_counts()?)),
            AppCommand::RenameTag { from, to } => {
                let to = domain::normalize_tags(&[to]).map_err(AppError::InvalidInput)?.pop().ok_or_else(|| AppError::InvalidInput("빈 태그 이름".into()))?;
                // 이름 열은 NOCASE — 대소문자만 다른 이름은 UPDATE가 아무것도 못 바꾼다(적대검토).
                if from.eq_ignore_ascii_case(&to) {
                    return Err(AppError::InvalidInput("대소문자만 다른 이름으로는 바꿀 수 없습니다".into()));
                }
                self.tags.rename_tag(&from, &to)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::DeleteTag { tag } => {
                self.tags.delete_tag(&tag)?;
                Ok(CommandEffect::Quiet)
            }
            AppCommand::ListNoteTags { ids } => Ok(CommandEffect::NoteTags(self.tags.tags_for(&ids)?)),
            AppCommand::GetNoteMeta { id } => {
                let meta = match self.notes.get(id)? {
                    Some(n) => {
                        let tags = self.tags.tags_for(&[id])?.remove(&id).unwrap_or_default();
                        Some(domain::NoteMeta { folder_id: n.folder_id, tags })
                    }
                    None => None,
                };
                Ok(CommandEffect::NoteMeta(meta))
            }

            // ── 생활(v10) — 도구 노출은 전부 제외(민감 데이터)다 ──
            // 쓰기 성공은 `CommandEffect::Life`(최신 스냅샷)로 돌려준다 —
            // UI가 명령 변형 나열 대신 효과 타입만 보고 재로딩하게 하는
            // 계약(스펙 §5). 새 생활 쓰기 변형도 effect만 돌리면 재로딩된다.
            AppCommand::LoadLife => {
                let uc = self.usecases(now);
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeUpsertBill(bill) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::upsert_bill(&uc, bill)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeDeleteBill(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::delete_bill(&uc, id)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifePayBill { bill_id, period, amount } => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::pay_bill(&uc, bill_id, period, amount)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeUnpayBill { bill_id, period } => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::unpay_bill(&uc, bill_id, period)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeUpsertSubscription(sub) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::upsert_subscription(&uc, sub)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeDeleteSubscription(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::delete_subscription(&uc, id)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeSetSubscriptionStatus { id, status } => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::set_subscription_status(&uc, id, status)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeUpsertPerson(person) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::upsert_person(&uc, person)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeDeletePerson(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::delete_person(&uc, id)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeCheckin { person_id, memo } => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::checkin(&uc, person_id, memo)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeUndoCheckin(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::undo_checkin(&uc, id)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeUpsertOccasion(occasion) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::upsert_occasion(&uc, occasion)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeDeleteOccasion(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::delete_occasion(&uc, id)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifePaySubscription { sub_id, paid_on, amount } => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::pay_subscription(&uc, sub_id, paid_on, amount)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeUpsertSaving(goal) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::upsert_saving(&uc, goal)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeDeleteSaving(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::delete_saving(&uc, id)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeAddSavingAmount { id, delta } => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::add_saving_amount(&uc, id, delta)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeImportLife { payload } => {
                let uc = self.usecases(now);
                let report = crate::usecases::life_io::import_life(&uc, &payload)?;
                let snapshot = crate::usecases::manage_life::load_life(&uc)?;
                Ok(CommandEffect::LifeImported { report, snapshot })
            }
            // ── 생활 3차 확장(v16) — 같은 F2 계약: 쓰기 성공은 Life 효과 ──
            AppCommand::LifeAddPersonDate { person_id, kind, date } => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::add_person_date(&uc, person_id, kind, date)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeDeletePersonDate(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::delete_person_date(&uc, id)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeAddGift(mut gift) => {
                let uc = self.usecases(now);
                // id는 커맨드 경계에서 발급한다 — 호출부는 id를 채우지 않는다.
                gift.id = domain::GiftId::generate();
                crate::usecases::manage_life::add_gift(&uc, gift)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeDeleteGift(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::delete_gift(&uc, id)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeTogglePersonFavorite(id) => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::toggle_person_favorite(&uc, id)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeSetSubPaused { sub_id, paused_until } => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::set_sub_paused(&uc, sub_id, paused_until)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeAddSavingContribution { saving_id, amount, on_date } => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::add_saving_contribution(&uc, saving_id, amount, on_date)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
            AppCommand::LifeReorderSubscriptions { ordered_ids } => {
                let uc = self.usecases(now);
                crate::usecases::manage_life::reorder_subscriptions(&uc, ordered_ids)?;
                Ok(CommandEffect::Life(crate::usecases::manage_life::load_life(&uc)?))
            }
        }
    }

    /// 유스케이스 번들을 빌려준다.
    fn usecases(&self, now: domain::chrono::DateTime<domain::chrono::FixedOffset>) -> Usecases<'_> {
        Usecases {
            events: self.events.as_ref(),
            categories: self.categories.as_ref(),
            tasks: self.tasks.as_ref(),
            bills: self.bills.as_ref(),
            subs: self.subs.as_ref(),
            people: self.people.as_ref(),
            occasions: self.occasions.as_ref(),
            savings: self.savings.as_ref(),
            providers: self.providers.as_ref(),
            settings: self.settings.as_ref(),
            queue: self.queue.as_ref(),
            sink: self.sink.as_ref(),
            outbox: self.outbox.as_ref(),
            pending_ops: &self.pending_ops,
            state: &self.state,
            view_tz: &self.view_tz,
            now,
        }
    }

    /// sync 유스케이스용 공유 컨텍스트 — 계정별 스레드로 Arc clone된다.
    pub(crate) fn sync_context(&self) -> SyncContext {
        SyncContext {
            events: self.events.clone(),
            providers: self.providers.clone(),
            queue: self.queue.clone(),
            sink: self.sink.clone(),
            state: self.state.clone(),
            pending_ops: self.pending_ops.clone(),
            view_tz: self.view_tz.clone(),
        }
    }

    /// drain용 컨텍스트.
    fn drain_context(&self) -> DrainContext {
        DrainContext {
            events: self.events.clone(),
            tasks: self.tasks.clone(),
            providers: self.providers.clone(),
            pending_ops: self.pending_ops.clone(),
            failed_ops: self.failed_ops.clone(),
        }
    }
}
