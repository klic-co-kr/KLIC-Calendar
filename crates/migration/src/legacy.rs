//! 레거시 Electron 데이터 파서·스캐너(Phase 8 — 계획 2026-09-10-migration-todos).
//!
//! 근거(창작 없음 — ref/ 원본 실측):
//! - `app-data.json` = `{todos: [...]}` — main.js:789-795(get/set), 항목은
//!   `{id, text, done, due}` — 레거시 localtodo helper(ref/:35-109).
//!   `gt:` 접두 id는 Google Tasks 미러(로컬 소유 아님) → 이관 제외·카운트.
//! - `ics-subscriptions.json` — URL에 `user:pass@` credential 포함 가능
//!   (§28.2 분해 규칙). 이번 단계는 파싱·분해·카운트만 — 저장은 후속.
//! - 루트 2개 스캔(구 `Roaming/planb-calendar` ↔ 현 `Roaming/PlanB Calendar`)
//!   — data-inventory §1. 경로 자체는 호출자가 주입한다(플랫폼 무지).

use std::path::PathBuf;

use domain::chrono::NaiveDate;
use serde::Deserialize;

/// §28.2 LEGACY_STORE_FILES 7종(data-inventory §2.78 — 레거시 루트 간
/// 복사 대상) + 인벤토리 카운트 원본 event-cache.json(#8) — 스캔 대상.
pub const LEGACY_STORE_FILES: [&str; 10] = [
    "google-auth.json",
    "ms-auth.json",
    "notion-auth.json",
    "caldav-accounts.json",
    "ics-subscriptions.json",
    "widgets.json",
    "app-data.json",
    "event-cache.json",
    "ui-settings.json",
    "telemetry.json",
];

/// 레거시 로컬 할 일 1행(helpers 실측 포맷).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LegacyTodo {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub done: bool,
    /// "YYYY-MM-DD" 또는 null/빈칸.
    #[serde(default)]
    pub due: Option<String>,
}

/// app-data.json 루트(공유 할 일 외 키는 무시) — 행은 원시 `Value`로 받아
/// 행 단위 복구(불량 1행이 파일 전체를 죽이지 않게).
#[derive(Debug, Default, Deserialize)]
struct AppDataRaw {
    #[serde(default)]
    todos: Vec<serde_json::Value>,
}

/// 파싱 결과 — 불량행(빈 text·id)은 조용히 버리고 카운트만(§28 검증 원본).
#[derive(Debug, Default, PartialEq)]
pub struct ParsedTodos {
    /// 이관 대상(로컬 소유).
    pub local: Vec<LegacyTodo>,
    /// Google 미러("gt:" 접두) — 개수 검증에만 쓴다.
    pub mirror_count: usize,
    /// 빈 text/id 등 폐기행.
    pub skipped_invalid: usize,
    /// 행 단위 역직렬화 실패(타입 불일치 등) — 그 행만 폐기.
    pub corrupt_rows: usize,
    /// 중복 id 폐기행 — 첫 행만 이관(레거시는 중복을 고치지 않는다).
    pub duplicates: usize,
    /// 파일 전체 파손(외곽 JSON·구조 실패) — 이관 후보 불가 플래그.
    pub file_corrupt: bool,
}

/// app-data.json 본문 파싱(순수). due 문자열은 유효 날짜만 유지.
/// 행 단위 역직렬화 — 타입 불량행은 그 행만 폐기하고 `corrupt_rows`로
/// 가린다. 외곽 JSON·구조 실패는 `file_corrupt`(후보 불가 — 이관 측에서
/// 마커 잠금 방어).
pub fn parse_app_data(content: &str) -> ParsedTodos {
    let mut out = ParsedTodos::default();
    let Ok(data) = serde_json::from_str::<AppDataRaw>(content) else {
        out.file_corrupt = true;
        return out;
    };
    let mut seen = std::collections::HashSet::new();
    for row in data.todos {
        let Ok(t) = serde_json::from_value::<LegacyTodo>(row) else {
            out.corrupt_rows += 1;
            continue;
        };
        if t.text.trim().is_empty() || t.id.trim().is_empty() {
            out.skipped_invalid += 1;
            continue;
        }
        if t.id.starts_with("gt:") {
            out.mirror_count += 1;
            continue;
        }
        if !seen.insert(t.id.clone()) {
            out.duplicates += 1;
            continue;
        }
        // due 파싱 실패는 날짜 버림(행은 유지) — helpers도 불량 due를 무시.
        let todo = LegacyTodo { due: valid_due(t.due.as_deref()), ..t };
        out.local.push(todo);
    }
    out
}

fn valid_due(due: Option<&str>) -> Option<String> {
    let d = due?.trim();
    if d.is_empty() {
        return None;
    }
    NaiveDate::parse_from_str(d, "%Y-%m-%d").ok().map(|_| d.to_string())
}

/// ics-subscriptions.json 항목(필요 최소 — 카운트·URL 분해).
#[derive(Debug, Deserialize)]
pub struct IcsSubscription {
    pub url: String,
    #[serde(default)]
    pub name: Option<String>,
}

/// URL credential 분해 결과(§28.2 — 정화 URL + 참조용 자격).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedUrl {
    /// 자격증명 제거 URL — 저장소 저장 대상.
    pub clean: String,
    /// `user:pass` 원문 — Secure Store 몫(이 크레이트는 보관만).
    pub credentials: Option<String>,
}

/// `https://user:pass@host/path` → 정화 URL + 자격 분해(순수).
/// user:pass@ 없으면 그대로. 파싱 실패(빈·스킴 없음)는 원문 유지·자격 없음.
pub fn sanitize_feed_url(url: &str) -> SanitizedUrl {
    let Ok(mut parts) = url::Url::parse(url) else {
        return SanitizedUrl { clean: url.to_string(), credentials: None };
    };
    if parts.host_str().is_none() {
        return SanitizedUrl { clean: url.to_string(), credentials: None };
    }
    // borrow 순서 — 자격을 소유 문자열로 복사한 뒤 파트를 지운다.
    let username = parts.username().to_string();
    let creds = match parts.password() {
        Some(pass) => Some(format!("{username}:{pass}")),
        None if !username.is_empty() => Some(username),
        None => None,
    };
    if creds.is_some() {
        let _ = parts.set_username("");
        let _ = parts.set_password(None);
        SanitizedUrl { clean: parts.to_string(), credentials: creds }
    } else {
        // 무변경 케이스는 원문 보존(재직렬화가 trailing slash 등 바꾸는 것 방지).
        SanitizedUrl { clean: url.to_string(), credentials: None }
    }
}

/// 루트 1개에서 발견한 파일(내용 통째 — 크기 작음, 7종 모두 KB급).
#[derive(Debug)]
pub struct LegacyFile {
    pub name: String,
    pub content: String,
}

/// 스캔 결과 — 루트별 발견 파일(원본 미수정 — §28 규칙 1).
#[derive(Debug, Default)]
pub struct LegacyInventory {
    pub found: Vec<(PathBuf, LegacyFile)>,
    /// 루트별 누락 파일명(진단·리포트용).
    pub missing: Vec<(PathBuf, String)>,
}

/// 루트 목록 스캔(구→현 순서 — data-inventory: 이중 경로 병합은 호출자/후속).
pub fn scan_legacy_roots(roots: &[PathBuf]) -> LegacyInventory {
    let mut inv = LegacyInventory::default();
    for root in roots {
        for name in LEGACY_STORE_FILES {
            let path = root.join(name);
            match std::fs::read_to_string(&path) {
                Ok(content) => inv.found.push((
                    path.clone(),
                    LegacyFile { name: name.to_string(), content },
                )),
                Err(_) => inv.missing.push((path.clone(), name.to_string())),
            }
        }
    }
    inv
}

/// inventory에서 특정 파일 전부 수집(2루트 중복 시 전부 — 병합 판정은 소비자).
pub fn files_named<'a>(inv: &'a LegacyInventory, name: &str) -> Vec<&'a LegacyFile> {
    inv.found.iter().filter(|(_, f)| f.name == name).map(|(_, f)| f).collect()
}
