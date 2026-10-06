//! AppCommand — UI가 application을 구동하는 유일한 명령 경계 (PRD §25).
//!
//! 계약: "Dioxus component는 command를 발생시키고 결과 state를 구독한다"
//! (§25). dispatch는 [`ApplicationService`](crate::service::
//! ApplicationService)가 수행하며, 즉시 필요한 산출물은
//! [`CommandEffect`]로, 구독 상태는 [`AppState`](crate::state::AppState)
//! 스냅샷으로 돌아온다. UI는 provider 객체·저장소를 절대 직접 쓰지
//! 않는다(§3 P0, §11.2).

use domain::{AccountId, Calendar, Category, Event, EventId, Folder, FolderFilter, FolderId, FolderTree, Note, NoteId, NoteMeta, TagCount, TaskId, TimeRange};
use domain::chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::overlay::{OverlayMode, OverlayPlacement};
use crate::state::ConflictRecord;
use crate::sync::{AccountSyncOutcome, DrainReport};
use crate::usecases::create_event::CreateEventInput;
use crate::usecases::load_range::{LoadRangeResult, OccurrenceItem};
use crate::usecases::manage_tasks::{CreateTaskInput, UpdateTaskInput};
use crate::usecases::respond_invite::RespondInviteInput;
use crate::usecases::manage_calendars::{CreateCalendarInput, UpdateCalendarInput};
use crate::usecases::manage_categories::{CreateCategoryInput, UpdateCategoryInput};
use crate::usecases::manage_life::LoadLifeResult;
use crate::usecases::update_event::UpdateEventInput;
use crate::usecases::update_settings::UpdateSettingsInput;
use crate::Task;

/// §25 명칭 유지 — 뷰포트 창은 domain의 절대 시각 창(`TimeRange`)이다.
/// end는 배타적(§8.3 전통).
pub type DateRange = TimeRange;

/// UI 명령 (PRD §25 나열 + 유스케이스 진입 필요분: UpdateSettings,
/// RestoreOverlay, DrainOutbox, RetryFailedOutbox, PurgeTombstones,
/// GetEvent, ListCalendars).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AppCommand {
    /// 뷰포트 로드 — 표시 창 밖이면 근접창 SyncRequest 제안(§10.4).
    LoadRange(DateRange),
    CreateEvent(CreateEventInput),
    UpdateEvent(UpdateEventInput),
    DeleteEvent(EventId),
    /// 삭제 취소(실행 취소) — 로컬 일정의 tombstone을 지우고 원본 그대로
    /// 되살린다(§10.3 명시 복원 경로). 원격 일정은 InvalidInput — 호출자가
    /// 새 일정 생성으로 대체한다(원격 삭제는 이미 outbox로 나갔을 수 있다).
    RestoreEvent(Event),
    /// 계정 연결 해제 — 로컬 사본(일정·캘린더·커서·할 일) 삭제. 원격 무접촉.
    PurgeAccount(AccountId),
    /// 캘린더 1개 제거 — 그 캘린더의 로컬 일정·커서와 캘린더 행 삭제. 원격 무접촉
    /// (원격 캘린더는 app이 연결 바인딩에서도 빼야 다음 동기화에 되살아나지 않는다).
    /// 마지막 로컬 캘린더는 거부한다(기본 캘린더 필수 — §9.2).
    DeleteCalendar(domain::CalendarId),
    /// 단일 일정 조회 — 편집 폼·EventDetail의 대상 행 로드(§17.1 Phase 5 쓰기 전제,
    /// §10.1 읽기 경로). 없으면 dispatch가 NotFound로 승격한다(§27).
    GetEvent(EventId),
    /// 시간 통계(계획 time-insights) — 최근 N일 timed 집계. 신규 저장소
    /// 쿼리 없이 query_range를 재사용한다.
    GetInsights { days: u32 },
    /// 전수 제목 검색(계획 search-events) — 창 밖 포함, 반복 원본 1회.
    SearchEvents { query: String, limit: u32 },
    /// 캘린더 메타데이터 목록 — 설정 체크리스트·생성 폼 셀렉트(§10.1).
    ListCalendars,
    /// 로컬 캘린더 생성(사이드바 "캘린더 추가") — 효과는 `Calendar`.
    CreateCalendar(CreateCalendarInput),
    /// 캘린더 수정 — 표시 여부(전체)·제목·색(로컬만). 효과는 `Calendar`.
    UpdateCalendar(UpdateCalendarInput),
    /// 카테고리 목록(v9) — 사이드바 필터·에디터 드롭다운. 효과는 `Categories`.
    ListCategories,
    /// 카테고리 생성 — 효과 `Category`.
    CreateCategory(CreateCategoryInput),
    /// 카테고리 수정(전체 교체) — 효과 `Category`.
    UpdateCategory(UpdateCategoryInput),
    /// 카테고리 삭제 — 배정 일괄 해제(저장소 트랜잭션). 도구 비노출.
    DeleteCategory(domain::CategoryId),
    /// 이벤트 카테고리 배정/해제 — 배정 전용 경로, outbox 미발행(로컬 전용).
    SetEventCategory {
        event_id: EventId,
        category_id: Option<domain::CategoryId>,
    },
    RespondInvite(RespondInviteInput),
    CreateTask(CreateTaskInput),
    UpdateTask(UpdateTaskInput),
    CompleteTask(TaskId),
    /// 완료 해제 — completed_at까지 청소한다(§9.0.2, 계약 문서 §2.7-5).
    ReopenTask(TaskId),
    DeleteTask(TaskId),
    SyncAccount(AccountId),
    SyncAll,
    SetOverlayMode(OverlayMode),
    SetOverlayPlacement(OverlayPlacement),
    /// versioned 설정 갱신(CAS 옵션).
    UpdateSettings(UpdateSettingsInput),
    /// 부팅 복원 — 저장 세션에서 overlay 상태를 초기화한다(§15, §26).
    RestoreOverlay,
    /// outbox 소비 — app 루프·네트워크 복귀 트리거가 호출한다(§10.4).
    DrainOutbox,
    /// 최대 시도 초과 op의 재개 — 사용자 노출 상태의 명시 해제(§10.4).
    RetryFailedOutbox,
    /// tombstone GC — provider 영구삭제 확인이 선행된 키만 (§10.3).
    PurgeTombstones(Vec<PurgeKey>),
    /// `failed`로 확정된 outbox 항목의 영속 조회 — 재시작 후에도 유지되는
    /// 사용자 노출 상태(§10.4).
    ListFailedOutbox,
    /// `failed` outbox 항목의 폐기 — status 가드로 pending·done은
    /// 지워지지 않고, 실삭제 수를 보고한다(§10.4).
    DiscardFailedOutbox(Vec<String>),
    /// 저장소 전체 할 일 목록 — 할 일 패널 읽기 경로(§9.0.2).
    ListTasks,
    /// 기본 캘린더 보장 — 빈 저장소에 "기본" 캘린더 1행을 시딩한다.
    /// PRD §9.2:691 기본 캘린더 v1 필수 — 시딩이 없으면 신규 DB에서
    /// 이벤트 쓰기의 calendar FK 게이트가 전면 실패한다(멱등).
    EnsureLocalCalendar,
    /// 설정 읽기 — 키 목록의 현재값 스냅샷(§11.1 — UI는 Settings
    /// Repository 구독만으로는 현재값이 없어 토글 초기 상태를 만들 수
    /// 없다). 미존재 키는 `None`으로 돌아온다.
    ReadSettings(Vec<String>),
    /// 업무일지 조회 — 효과 `Note(Option)`.
    GetDailyNote(NaiveDate),
    /// 날짜 슬롯 노트 조회(업무일지·주간보고) — 효과 `Note(Option)`.
    GetDatedNote { kind: domain::NoteKind, date: NaiveDate },
    /// 회의 노트 조회(일정, 회차 날짜) — 효과 `Note(Option)`.
    GetMeetingNote { event_id: EventId, date: NaiveDate },
    /// 노트 저장(upsert, updated_at 갱신). 본문이 비면 삭제한다 — 효과 `Note`.
    SaveNote(Note),
    DeleteNote(NoteId),
    /// 휴지통으로(soft delete) — 효과 `Applied`(행 없거나 이미 휴지통이면 false).
    MoveNoteToTrash(NoteId),
    /// 휴지통에서 복원 — 슬롯 노트(업무일지·주간보고·회의)는 살아 있는 같은 슬롯이
    /// 있으면 저장소 unique 제약으로 실패한다. 효과 `Applied`.
    RestoreNoteFromTrash(NoteId),
    /// 휴지통 비우기 — 완전 삭제한 노트 수. 효과 `Trashed(usize)`.
    EmptyTrash,
    /// 휴지통 목록(최근 삭제순) — 효과 `Trash`.
    ListTrash { limit: u32, offset: u32 },
    /// [start, end) 날짜 범위 노트 — 표시 마커용. 효과 `Notes`.
    ListNotes { start: NaiveDate, end: NaiveDate },
    /// id로 노트 조회(자유 메모 포함) — 효과 `Note(Option)`.
    GetNote(NoteId),
    /// 고정 토글 — 효과 `Note(Option)`(갱신본, 없으면 None). updated_at 불변.
    SetNotePinned { id: NoteId, pinned: bool },
    /// 초안 저장 — 빈 본문이어도 삭제하지 않는다(자동 저장 전용). 효과 `Note(Some)`.
    SaveNoteDraft(Note),
    /// 노트 제목·본문 검색 — 3글자 이상 FTS5, 미만 LIKE. 효과 `Notes`(최신 날짜순). 필터 AND(R2).
    SearchNotes { query: String, limit: u32, folder: FolderFilter, tag: Option<String> },
    /// 최근 수정순(고정 우선) — 효과 `Notes`. 워크스페이스 사이드바. 필터 AND(R1).
    ListRecentNotes { kinds: Vec<domain::NoteKind>, limit: u32, offset: u32, folder: FolderFilter, tag: Option<String> },
    /// 폴더 생성 — 효과 `Folder`. 이름 중복·부모 없음은 InvalidInput·NotFound.
    CreateFolder { name: String, parent: Option<FolderId> },
    /// 폴더 이름 변경 — 효과 `Applied`(없으면 false). 중복은 InvalidInput.
    RenameFolder { id: FolderId, name: String },
    /// 폴더 이동 — 효과 `Applied`. 순환·중복은 InvalidInput.
    /// 폴더·대상 부모가 없으면 오류 없이 `Applied(false)`(스펙 §4) — CreateFolder의 NotFound와 의도적으로 다름.
    MoveFolder { id: FolderId, new_parent: Option<FolderId> },
    /// 폴더 삭제(자식·노트 승격) — 효과 `Applied`.
    DeleteFolder { id: FolderId },
    /// 폴더 트리 + 하위 포함 노트 수 — 효과 `Folders`.
    ListFolders,
    /// 노트 소속 변경(updated_at 불변) — 효과 `Applied`(노트·폴더 없으면 false).
    SetNoteFolder { id: NoteId, folder: Option<FolderId> },
    /// 노트 태그 전량 교체(updated_at 불변) — 효과 `Applied`. 이름 규칙 위반은 InvalidInput.
    SetNoteTags { id: NoteId, tags: Vec<String> },
    /// 태그 이름 바꾸기(배치 5 §3) — 전 노트. 효과 `Quiet`(목록은 org rev로 갱신).
    RenameTag { from: String, to: String },
    /// 태그 삭제(배치 5 §3) — 전 노트에서 뗀다. 효과 `Quiet`.
    DeleteTag { tag: String },
    /// 사용 중인 태그와 개수(이름순) — 효과 `Tags`.
    ListTags,
    /// 여러 노트의 태그 일괄 — 효과 `NoteTags`(사이드바 행 칩, N+1 방지).
    ListNoteTags { ids: Vec<NoteId> },
    /// 편집기 머리줄 메타 — 효과 `NoteMeta`(노트 없으면 None).
    GetNoteMeta { id: NoteId },
    /// 생활 전체 조회 — 효과 `Life(LoadLifeResult)`. 도구 노출은 전부
    /// 제외(민감 데이터 — tool_policy 스펙 §5).
    LoadLife,
    /// 납기 생성·수정 — 빈 이름·납기일 1~31 밖은 InvalidInput.
    LifeUpsertBill(domain::Bill),
    /// 납기 소프트삭제(archived) — 복구 가능.
    LifeDeleteBill(domain::BillId),
    /// 완납 — 당월 기간만(그 외 InvalidInput).
    LifePayBill { bill_id: domain::BillId, period: String, amount: Option<i64> },
    /// 완납 해제 — pay와 같은 당월 규약.
    LifeUnpayBill { bill_id: domain::BillId, period: String },
    /// 구독 생성·수정 — 빈 이름은 InvalidInput.
    LifeUpsertSubscription(domain::Subscription),
    /// 구독 삭제 = 해지 전환(archived 개념 없음) — 되돌리기는 상태 복구.
    LifeDeleteSubscription(domain::SubscriptionId),
    /// 구독 상태 전환 — Cancelled 전환은 해지일(오늘)을 남긴다.
    LifeSetSubscriptionStatus { id: domain::SubscriptionId, status: domain::SubStatus },
    /// 인물 생성·수정 — 빈 이름·주기 0은 InvalidInput.
    LifeUpsertPerson(domain::Person),
    /// 인물 소프트삭제(archived) — 복구 가능.
    LifeDeletePerson(domain::PersonId),
    /// 체크인 기록 추가(당일 중복 허용).
    LifeCheckin { person_id: domain::PersonId, memo: Option<String> },
    /// 마지막 체크인 1건 취소.
    LifeUndoCheckin(domain::PersonId),
    /// 경조사 생성·수정(v13) — 빈 상대 이름은 InvalidInput. 날짜·종류는
    /// 도메인 타입이 이미 검증.
    LifeUpsertOccasion(domain::Occasion),
    /// 경조사 삭제 — 하드 삭제(장부 한 줄).
    LifeDeleteOccasion(domain::OccasionId),
    /// 구독 결제 기록(v14) — append-only 로그. next_due는 앵커 파생 그대로라
    /// 기록이 무엇을 전진시키지 않는다. 과거 회차 소급 기입도 허용.
    LifePaySubscription {
        sub_id: domain::SubscriptionId,
        paid_on: NaiveDate,
        amount: i64,
    },
    /// 저축 목표 생성·수정(v14) — 빈 이름·음수 금액은 InvalidInput.
    LifeUpsertSaving(domain::SavingGoal),
    /// 저축 목표 소프트삭제(archived) — 복구 가능.
    LifeDeleteSaving(domain::SavingGoalId),
    /// 저축 금액 가산(v14) — 0 미만 클램프. 목표 금액 불변.
    LifeAddSavingAmount { id: domain::SavingGoalId, delta: i64 },
    /// 생활 데이터 가져오기(v15) — export 규격(`life_io::LifeExport` 모양의
    /// JSON)을 종별 **병합 업서트**한다. 전체 교체가 아니다 — payload에 없는
    /// 기존 행은 그대로 두고, id가 겹치는 행만 payload 내용으로 덮어쓴다.
    /// 무효 행(빈 이름·범위 밖 값)과 해석 실패 행은 조용히 건너뛴다. 효과는
    /// `Life`(최신 스냅샷) — 도구 노출은 제외(민감 데이터).
    LifeImportLife { payload: String },
    /// 인물 추가 기념일 추가(v16) — 생일 외 연 반복 기념일. 빈 종류는
    /// InvalidInput. 존재하지 않는 인물은 storage FK 위반으로 실패.
    LifeAddPersonDate { person_id: domain::PersonId, kind: String, date: NaiveDate },
    /// 인물 추가 기념일 삭제(v16) — 하드 삭제, 행 없어도 조용히 성공.
    LifeDeletePersonDate(domain::PersonDateId),
    /// 선물 기록 추가(v16) — 준/받은 선물·선물 아이디어. 빈 품목은 InvalidInput.
    /// id는 dispatch가 생성한다(호출부가 채우지 않는다).
    LifeAddGift(domain::Gift),
    /// 선물 기록 삭제(v16) — 하드 삭제, 행 없어도 조용히 성공.
    LifeDeleteGift(domain::GiftId),
    /// 인물 즐겨찾기 반전(v16) — favorite 0↔1. 보관된 인물은 NotFound.
    LifeTogglePersonFavorite(domain::PersonId),
    /// 구독 일시중지 진입·복귀(v16) — Some(재개 예정일)은 Paused 진입 +
    /// paused_until 저장, None은 Active 복귀 + 재개 예정일 제거.
    LifeSetSubPaused { sub_id: domain::SubscriptionId, paused_until: Option<NaiveDate> },
    /// 저축 기여 로그(v16) — append-only 로그 + 클램프 규약(0 미만 금지)으로
    /// current_amount 반영. 보관된 목표는 NotFound(로그도 쌓지 않는다).
    LifeAddSavingContribution { saving_id: domain::SavingGoalId, amount: i64, on_date: NaiveDate },
    /// 구독 수동 재정렬(v16) — 목록 순서대로 0부터 sort_order 기록. 목록에
    /// 없는 구독은 기존값 보존.
    LifeReorderSubscriptions { ordered_ids: Vec<domain::SubscriptionId> },
}

/// tombstone GC 대상 — storage `TombstoneKey`의 직렬화 가능 미러.
/// storage 타입은 serde를 파생하지 않아 command 직렬화(UI 브리지)를
/// 위해 application 소유형으로 받는다(§10.3 키 3요소 동일).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PurgeKey {
    pub account_id: AccountId,
    pub provider: crate::ProviderKind,
    pub remote_id: String,
}

impl From<PurgeKey> for crate::TombstoneKey {
    fn from(k: PurgeKey) -> Self {
        crate::TombstoneKey { account_id: k.account_id, provider: k.provider, remote_id: k.remote_id }
    }
}

/// dispatch의 즉시 산출물 — 상태 구독과 별도로 돌아가는 반환값.
/// UI가 필요 없는 variant는 무시하면 된다.
use crate::TimeInsightsReport;

#[derive(Debug, Clone, PartialEq)]
pub enum CommandEffect {
    /// 산출물 없음 — 결과는 상태 구독으로.
    Quiet,
    /// 뷰포트 로드 결과(회차 전개 포함).
    Range(LoadRangeResult),
    /// 시간 통계 리포트(계획 time-insights).
    Insights(TimeInsightsReport),
    /// 전수 검색 결과(계획 search-events) — 회차(원본 1회) 단위.
    SearchResults(Vec<OccurrenceItem>),
    /// 동기화 결과(계정별).
    Synced(Vec<AccountSyncOutcome>),
    /// overlay 목표값 — platform 실행은 app 몫(§26 판정 기록).
    Overlay(OverlayEffect),
    /// outbox 소비 결과.
    Drained(DrainReport),
    /// 제거된 tombstone 수.
    Purged(usize),
    /// 설정 새 버전.
    Settings {
        /// 설정 새 버전.
        version: i64,
    },
    /// 생성된 할 일.
    TaskCreated(Task),
    /// GetEvent 결과 — 단일 행(없으면 NotFound 승격, delete_event 선례).
    Event(Event),
    /// ListCalendars 결과 — 저장소 전체 캘린더(빈 목록 허용).
    Calendars(Vec<Calendar>),
    /// 생성·수정된 캘린더 1건.
    Calendar(Calendar),
    /// 카테고리 목록(v9).
    Categories(Vec<Category>),
    /// 생성·수정된 카테고리 1건.
    Category(Category),
    /// `failed` outbox 항목 조회 결과 — 최근 갱신순(§10.4).
    OutboxFailed(Vec<OutboxFailedEntry>),
    /// `failed` outbox 항목 폐기 결과 — 실삭제 수.
    OutboxDiscarded(usize),
    /// 할 일 목록 조회 결과 — `TaskRepository::list` 재수출(§9.0.2).
    Tasks(Vec<Task>),
    /// 설정 읽기 결과 — 요청 키 순서대로 (키, 현재값) 누적. 미존재 키는
    /// `None`(`read_setting` 계약).
    SettingsSnapshot(Vec<(String, Option<serde_json::Value>)>),
    /// 노트 조회·저장 결과(조회 미존재 = `None`, 저장 후 빈 본문 삭제 = `None`).
    Note(Option<Note>),
    /// 범위 노트 목록.
    Notes(Vec<Note>),
    /// 휴지통 목록(노트 + 삭제 시각).
    Trash(Vec<domain::TrashEntry>),
    /// 완전 삭제 등 개수 결과.
    Trashed(usize),
    /// 생성된 폴더.
    Folder(Folder),
    /// 폴더 트리.
    Folders(FolderTree),
    /// 태그와 개수.
    Tags(Vec<TagCount>),
    /// 노트별 태그.
    NoteTags(std::collections::HashMap<NoteId, Vec<String>>),
    /// 노트 메타.
    NoteMeta(Option<NoteMeta>),
    /// 적용 여부 — 대상이 없으면 false.
    Applied(bool),
    /// 생활 전체 조회 결과 — 납기·완납·구독·인물·체크인·경조사 정본 스냅샷.
    Life(LoadLifeResult),
    /// 생활 가져오기 결과(v15) — 종별 보고(적용·건너뜀)와 최신 스냅샷. 보고가
    /// 필요한 유일한 생활 쓰기다 — 건너뜀 행은 오류가 아니라 계약(무효·중복·
    /// 고아 행 스킵)이라 효과로 알리지 않으면 무음 스킵이 된다.
    LifeImported {
        /// 종별 적용·건너뜀 건수.
        report: crate::usecases::life_io::ImportReport,
        /// 가져온 뒤의 생활 전체 스냅샷(`Life`와 같은 계약).
        snapshot: LoadLifeResult,
    },
}

/// `failed` outbox 항목의 UI 미러 — storage [`storage::outbox_repository::
/// OutboxEntry`]는 serde를 파생하지 않고 payload 전체를 노출하므로
/// PurgeKey 선례처럼 application 소유형으로 재구성한다. op·entity는
/// `OutboxOp::kind()`·`entity()` 계약 문자열로 채운다.
#[derive(Debug, Clone, PartialEq)]
pub struct OutboxFailedEntry {
    /// outbox 항목 id — 폐기·재시도 지시에 그대로 되돌려 보낸다.
    pub id: String,
    /// op 종류 — "event.create" 등 계약 문자열.
    pub op: String,
    /// 대상 로컬 id 문자열.
    pub entity: String,
    pub attempts: i64,
    pub max_attempts: i64,
    pub next_attempt_at: domain::chrono::DateTime<domain::chrono::FixedOffset>,
    pub last_error: Option<String>,
}

impl From<storage::outbox_repository::OutboxEntry<crate::sync::OutboxOp>> for OutboxFailedEntry {
    fn from(e: storage::outbox_repository::OutboxEntry<crate::sync::OutboxOp>) -> Self {
        Self {
            id: e.id,
            op: e.payload.kind().to_string(),
            entity: e.payload.entity(),
            attempts: e.attempts,
            max_attempts: e.max_attempts,
            next_attempt_at: e.next_attempt_at,
            last_error: e.last_error,
        }
    }
}

/// overlay 실행 지시 — app이 platform port로 번역한다.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayEffect {
    pub mode: OverlayMode,
    pub placement: Option<OverlayPlacement>,
}

/// 감지된 충돌의 재수출 — UI가 §27 Conflict 상태를 소비할 때.
pub type ConflictNotice = ConflictRecord;

/// 회차 뷰의 재수출 — UI가 읽기 모델을 소비할 때.
pub type RangeItem = OccurrenceItem;
