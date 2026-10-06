//! Google Tasks DTO ↔ canonical [`domain::Task`] 정규화 (계약 문서 §2.4)와
//! 쓰기 방향 body 조립.
//!
//! ## 읽기 방향 매핑 (§2.4 관측 — google-tasks.js:33-42)
//!
//! | 원본(Task resource) | 정규화 | canonical 대응 |
//! |---|---|---|
//! | `id` | 원격 식별 — [`SourceRef::remote_id`] | `origin = Remote(SourceRef)` |
//! | `title` | 없으면 `'(제목 없음)'` | `title` |
//! | `notes` | 빈 값 → `None` | `notes` |
//! | `due` | `slice(0,10)` — **날짜만 유효, 시각은 서버가 버림**(§2.4) | `due: Option<NaiveDate>` (EC-LG-03 타입 방어) |
//! | `status` | `'completed'`만 Completed, 그 외 needsAction | `status` |
//! | `completed` | rfc3339 → `completed_at` | `completed_at` |
//! | `position` | 통과 — tasklist 내 정렬 키(§2.7-3) | `position` |
//! | `updated` | 통과 | `Revision::Opaque`(§0.5) |
//! | `tasklist` | tasklist **id** 통과(판정 1) | `tasklist` |
//! | `webViewLink` | **폐기** — canonical Task에 슬롯 없음(판정 3) | — |
//! | `deleted` | true → 발행 제외 + 삭제 리포트(§2.3, §2.7-2) | [`TaskStats`]·삭제 id 목록 |
//!
//! ### 판정 1 — `task.tasklist`에는 tasklist **id**를 넣는다
//!
//! 레거시는 표시용 `tasklistTitle`(없으면 '할 일' 폴백)을 항목에 심었다
//! (§2.4). canonical 계층은 **식별자가 정본**이므로 id를 심는다 — 이유는
//! (a) 쓰기 경로(update)가 PATCH 경로 `/lists/{tasklist}/tasks/{task}`를
//! 조립해야 하는데 port [`UpdateTask`](provider_api::UpdateTask)는
//! tasklist 참조를 별도로 갖지 않아 `task.tasklist`가 유일한 근원이고,
//! (b) 표시명은 가변 메타데이터라 [`TaskList`](provider_api::TaskList)
//! (id+title)의 조인으로 application이 얻는다. 레거시 '할 일' 폴백은
//! [`normalize_tasklist`]의 기본명 폴백으로 옮겼다(provider-api port
//! 문서가 허용한 두 처리 중 기본명 폴백 선택 — §2.7-6의 에러는 쓰기
//! 방향만 요구한다).
//!
//! ### 판정 2 — 항목 단위 정규화 실패는 스킵 + 통계
//!
//! 읽기 배치에서 개별 항목이 id 누락·due/completed 파싱 실패면 그 항목만
//! 건너뛰고 [`TaskStats::invalid_skipped`]에 계수한다(CalDAV §4.7-7
//! "개별 파싱 실패 건너뜁"·provider-google normalize_batch 선례). 전체
//! 승격은 계정 단위 실패(§0.2)·envelope 잘림(items 키 누락)에만 적용한다
//! — 한 항목의 부정합이 조회 전체를 죽이면 "빈 목록"급 과잉 반응이고,
//! 조용히 삼키면 관측이 불가능하므로 통계로 남긴다.
//!
//! ### 판정 3 — `webViewLink`는 폐기한다
//!
//! 레거시 `link` 필드는 UI 평탄 모델의 유물이고 canonical [`Task`]에는
//! 슬롯이 없다(PRD §9.3 — UI는 canonical만 받는다). 원본 데이터를
//! 변형(notes에 붙이기 등)하지 않는 원칙에 따라 버리고 승격하지도
//! 않는다. 슬롯 신설이 필요해지면 domain 확장으로 처리한다.
//!
//! ## 쓰기 방향 (§2.4/§2.7 — google-tasks.js:107-129)
//!
//! - due는 `{YYYY-MM-DD}T00:00:00.000Z`로 조립(§2.4 — 시각은 서버가 버림).
//! - 제목 trim 후 빈 문자열이면 에러(§2.7-6) — port 어휘
//!   [`ProviderError::InvalidRemoteData`]로 승격한다(판정 4: provider-api에
//!   입력 검증 variant가 없어 §9.3 역방향 방어 어휘를 빌린다. AppError
//!   매핑 계층에서 Validation 계열로 갈아타는 것은 application 몫).
//! - 완료 해제는 `completed: null` **명시**(§2.7-5 — 안 하면 완료시각
//!   잔류).
//! - notes 해제는 `""`(빈 문자열) — 레거시가 `''` 폴백으로 평탄화한
//!   형태와 왕복 정합(§2.4 notes 폴백).
//! - due 삭제는 미지원 — 레거시 쓰기에 due 제거 경로가 없다(§2.4 쓰기는
//!   due 조립만 관측). "레거시가 하지 않는 일은 하지 않는다"(계약 문서
//!   출처 표기 규칙)에 따라 `due: None`은 필드 생략으로 직렬화한다.

use domain::chrono::{DateTime, FixedOffset, NaiveDate};
use domain::{AccountId, ProviderKind, Revision, SourceRef, Task, TaskOrigin, TaskStatus, TaskId};
use provider_api::{ProviderError, ProviderResult, TaskList};
use serde::{Deserialize, Serialize};

/// tasklist 표시명 기본 폴백(§2.4 — tasklistTitle 없으면 '할 일').
pub const TASKLIST_TITLE_FALLBACK: &str = "할 일";
/// 항목 제목 기본 폴백(§2.4 — title 없으면 '(제목 없음)').
pub const TASK_TITLE_FALLBACK: &str = "(제목 없음)";

/// 정규화 통계 — 조용한 스킵·삭제 리포트의 관측 장치(§0.2 방어,
/// provider-google `NormalizeStats`·provider-ics `ParseStats` 선례 준용).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TaskStats {
    /// 응답에서 본 할 일 항목 수(deleted 포함).
    pub tasks_seen: u32,
    /// fan-out이 거친 tasklist 수.
    pub lists_seen: u32,
    /// 페이지네이션으로 받은 응답 페이지 수.
    pub pages_fetched: u32,
    /// `deleted: true` — 발행에서 제외하고 삭제 리포트로 넘긴 항목 수
    /// (§2.3/§2.7-2).
    pub deleted_seen: u32,
    /// 항목 단위 정규화 실패로 건너뛴 항목 수(판정 2).
    pub invalid_skipped: u32,
}

// ---------------------------------------------------------------------------
// wire DTO (Google Tasks API v1 — 계약 문서 §2.2 대상 필드)
// ---------------------------------------------------------------------------

/// tasklists.list 항목(tasklists 자원).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleTasklist {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub updated: Option<String>,
}

/// tasklists.list 응답 envelope.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleTasklistPage {
    /// `None` = envelope 잘림 → 승격 대상. `[]` = 정상 빈 목록(§0.2 구분).
    #[serde(default)]
    pub items: Option<Vec<GoogleTasklist>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_page_token: Option<String>,
}

/// tasks.list 항목(Task 자원).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleTask {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    /// `'needsAction'` | `'completed'` — 그 외 값도 needsAction으로
    /// 정규화한다(§2.4: 'completed'만 completed).
    #[serde(default)]
    pub status: Option<String>,
    /// RFC 3339 — **날짜 부분만 유효**(§2.4 due 시각 버림).
    #[serde(default)]
    pub due: Option<String>,
    /// 완료 시각(RFC 3339).
    #[serde(default)]
    pub completed: Option<String>,
    /// tasklist 내 정렬 키(§2.4 — 통과).
    #[serde(default)]
    pub position: Option<String>,
    /// 개정 토큰 — 저장만 하고 증분 판정에는 미사용(§0.5 → Opaque).
    #[serde(default)]
    pub updated: Option<String>,
    /// 삭제 마킹(§2.3 — 응답에 남는 삭제 항목).
    #[serde(default)]
    pub deleted: Option<bool>,
    #[serde(default)]
    pub hidden: Option<bool>,
    /// 레거시 `link` — canonical에 슬롯 없음(판정 3 — 폐기).
    #[serde(default)]
    pub web_view_link: Option<String>,
}

/// tasks.list 응답 envelope.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleTaskPage {
    /// `None` = envelope 잘림 → 승격 대상. `[]` = 정상 빈 목록(§0.2 구분).
    #[serde(default)]
    pub items: Option<Vec<GoogleTask>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_page_token: Option<String>,
}

// ---------------------------------------------------------------------------
// 읽기 방향
// ---------------------------------------------------------------------------

/// tasklists.list 항목 → canonical [`TaskList`] (§2.4).
///
/// id 누락은 스킵이 아니라 승격 대상이다 — tasklist는 fan-out의 **키**라
/// id 없는 항목을 건너뛰면 그 목록의 할 일 전체가 조용히 사라진다(§0.2의
/// 항목판). 제목은 trim 후 빈 값이면 [`TASKLIST_TITLE_FALLBACK`] 기본명
/// 폴백(판정 1).
pub fn normalize_tasklist(raw: GoogleTasklist, account_id: AccountId) -> ProviderResult<TaskList> {
    let id = raw
        .id
        .filter(|s| !s.trim().is_empty())
        .ok_or(ProviderError::InvalidRemoteData)?;
    let title = match raw.title.as_deref().map(str::trim) {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => String::from(TASKLIST_TITLE_FALLBACK),
    };
    let revision = match raw.updated {
        Some(u) if !u.trim().is_empty() => Revision::Opaque(u),
        _ => Revision::Unversioned,
    };
    Ok(TaskList { id: provider_api::TaskListId(id), account_id, title, revision })
}

/// due 정규화 (§2.4 — `String(due).slice(0,10)`).
///
/// 앞 10바이트가 `YYYY-MM-DD`인지 검사해 파싱한다 — 레거시 slice가 사실
/// 한 것과 동일하되, canonical [`NaiveDate`]가 표현 불가능한 쓰레기값은
/// `None`으로 돌려 호출부가 스킵 통계로 보낸다(판정 2 — 레거시는 쓰레기를
/// 그대로 노출했으나 canonical 타입이 애초에 담지 못한다).
pub fn normalize_due(value: &str) -> Option<NaiveDate> {
    let head = value.get(0..10)?;
    let bytes = head.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    NaiveDate::parse_from_str(head, "%Y-%m-%d").ok()
}

/// completed 시각 정규화 — RFC 3339 절대 시각.
pub fn normalize_completed(value: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(value.trim()).ok()
}

/// deleted 마킹을 제외한 나머지 필드의 공통 정규화 코어 — deleted·통계
/// 처리는 호출부(단일/배치)가 각자의 계약대로 한다.
fn task_from_raw(
    raw: GoogleTask,
    account_id: AccountId,
    tasklist_id: &str,
    stats: &mut TaskStats,
) -> ProviderResult<Task> {
    // 스킵 계수의 단일 소비자는 task_from_raw다 — 호출부(batch)는
    // Err를 재계수하지 않는다(판정 2).
    let Some(remote_id) = raw.id.filter(|s| !s.trim().is_empty()) else {
        stats.invalid_skipped += 1;
        return Err(ProviderError::InvalidRemoteData);
    };

    let title = match raw.title.as_deref().map(str::trim) {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => String::from(TASK_TITLE_FALLBACK),
    };
    // 레거시 '' 폴백은 평탄 모델 유물 — canonical Option으로 빈 값을 흡수한다.
    let notes = raw
        .notes
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());

    let status = match raw.status.as_deref() {
        Some("completed") => TaskStatus::Completed,
        _ => TaskStatus::NeedsAction,
    };
    // status가 지배한다 — needsAction에 completed 시각이 잔류하면 domain
    // 불변식(Completed ↔ completed_at)이 깨진다(Task::reopen 계약, §2.7-5).
    let completed_at = match (status, raw.completed.as_deref()) {
        (TaskStatus::NeedsAction, _) => None,
        (TaskStatus::Completed, None) => None,
        (TaskStatus::Completed, Some(at)) => match normalize_completed(at) {
            Some(at) => Some(at),
            None => {
                stats.invalid_skipped += 1;
                return Err(ProviderError::InvalidRemoteData);
            }
        },
    };

    let due = match raw.due.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => match normalize_due(d) {
            Some(d) => Some(d),
            None => {
                stats.invalid_skipped += 1;
                return Err(ProviderError::InvalidRemoteData);
            }
        },
        None => None,
    };

    let revision = match raw.updated {
        Some(u) if !u.trim().is_empty() => Revision::Opaque(u),
        _ => Revision::Unversioned,
    };

    Ok(Task {
        id: TaskId::generate(),
        title,
        notes,
        status,
        due,
        completed_at,
        origin: TaskOrigin::Remote(SourceRef::new(
            ProviderKind::GoogleTasks,
            account_id,
            Some(remote_id),
        )),
        tasklist: Some(tasklist_id.to_string()),
        position: raw.position,
        revision,
        in_progress: false,
        parent: None,
    })
}

/// 단일 항목 → canonical [`Task`] — 쓰기 응답(insert/patch)의 엄격 경로.
/// 실패는 승격된다. 삭제 마킹 항목은 쓰기 응답으로 성립할 수 없으므로
/// 승격한다(읽기 배치의 삭제 리포트는 [`normalize_batch`]가 담당).
pub fn normalize_task(
    raw: GoogleTask,
    account_id: AccountId,
    tasklist_id: &str,
    stats: &mut TaskStats,
) -> ProviderResult<Task> {
    stats.tasks_seen += 1;
    if raw.deleted.unwrap_or(false) {
        return Err(ProviderError::InvalidRemoteData);
    }
    task_from_raw(raw, account_id, tasklist_id, stats)
}

/// tasks.list 수집분 일괄 정규화 — 항목 단위 스킵 + 삭제 리포트(§2.3,
/// 판정 2).
///
/// 반환: (발행 canonical 목록, 삭제 리포트 remote_id 목록). 삭제 리포트는
/// application이 로컬 정본(SQLite `tasks`)의 원격 항목 정리에 쓴다.
pub fn normalize_batch(
    items: Vec<GoogleTask>,
    account_id: AccountId,
    tasklist_id: &str,
    stats: &mut TaskStats,
) -> (Vec<Task>, Vec<String>) {
    let mut live = Vec::new();
    let mut deleted_ids = Vec::new();
    for item in items {
        stats.tasks_seen += 1;
        if item.deleted.unwrap_or(false) {
            // §2.3/§2.7-2 — 삭제 마킹은 발행하지 않고 리포트로 넘긴다.
            stats.deleted_seen += 1;
            if let Some(id) = item.id.as_deref().filter(|s| !s.trim().is_empty()) {
                deleted_ids.push(id.to_string());
            }
            continue;
        }
        // 스킵 계수는 task_from_raw가 이미 했다 — Err는 재계수하지 않는다.
        if let Ok(task) = task_from_raw(item, account_id, tasklist_id, stats) {
            live.push(task);
        }
    }
    (live, deleted_ids)
}

// ---------------------------------------------------------------------------
// 쓰기 방향
// ---------------------------------------------------------------------------

/// 쓰기 모드 — create(insert)와 update(patch)는 직렬화 규칙이 다르다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    /// tasks.insert — 원본에 없는 필드는 생략한다(서버 기본값).
    Create,
    /// tasks.patch — 해제 의미는 **명시적 null/빈 값**으로 보낸다
    /// (§1.4 patch null-clearing 선례·§2.7-5 completed:null).
    Patch,
}

/// 제목 검증 (§2.7-6 — trim 후 빈 값 에러).
fn validated_title(title: &str) -> ProviderResult<String> {
    let t = title.trim();
    if t.is_empty() {
        // 판정 4 — port 어휘 부재로 §9.3 역방향 방어 어휘를 빌린다.
        return Err(ProviderError::InvalidRemoteData);
    }
    Ok(t.to_string())
}

/// due 조립 (§2.4 — `{YYYY-MM-DD}T00:00:00.000Z`).
pub fn build_due_value(due: NaiveDate) -> String {
    format!("{due}T00:00:00.000Z")
}

/// canonical Task → 원격 body (§2.4 쓰기).
///
/// - `WriteMode::Patch`에서 notes는 `Some(s) → s`, `None → ""`(해제)다.
/// - 완료 해제는 `completed: null` 명시(§2.7-5). 완료인데 `completed_at`
///   이 없으면 completed 필드를 생략해 서버 기록에 맡긴다(판정 — 시각을
///   지어내지 않는다; status 전이 신호는 전달된다).
/// - needsAction insert에도 `completed: null`을 명시한다 — 생성 경로와
///   patch 경로의 왕복 대칭을 유지하기 위함(해석상 무해).
pub fn build_task_body(task: &Task, mode: WriteMode) -> ProviderResult<serde_json::Value> {
    let title = validated_title(&task.title)?;
    let mut body = serde_json::Map::new();
    body.insert(String::from("title"), serde_json::Value::String(title));

    let notes = match mode {
        WriteMode::Create => task.notes.clone(),
        WriteMode::Patch => Some(task.notes.clone().unwrap_or_default()),
    };
    if let Some(notes) = notes {
        body.insert(String::from("notes"), serde_json::Value::String(notes));
    }

    if let Some(due) = task.due {
        body.insert(
            String::from("due"),
            serde_json::Value::String(build_due_value(due)),
        );
    }

    match task.status {
        TaskStatus::NeedsAction => {
            body.insert(
                String::from("status"),
                serde_json::Value::String(String::from("needsAction")),
            );
            // §2.7-5 — null 명시 없이는 완료시각이 잔류한다.
            body.insert(String::from("completed"), serde_json::Value::Null);
        }
        TaskStatus::Completed => {
            body.insert(
                String::from("status"),
                serde_json::Value::String(String::from("completed")),
            );
            if let Some(at) = task.completed_at {
                body.insert(
                    String::from("completed"),
                    serde_json::Value::String(at.to_rfc3339()),
                );
            }
        }
    }

    Ok(serde_json::Value::Object(body))
}
