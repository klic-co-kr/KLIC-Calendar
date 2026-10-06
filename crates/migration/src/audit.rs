//! §28.2 감사 리포트 — 레거시 카운트 원본 3종 + todos(계획 2차).
//!
//! 포맷 근거(ref/ 실측, 창작 없음):
//! - `event-cache.json` = `{google:[], ms:[], ics:[], caldav:[], notion:[],
//!   gtasks:[], gtaskLists:[], gtasksAccount}` — 레거시 eventcache helper(ref/)
//!   `_saveEventCache`(main.js:772-786 tmp+rename 원자적 기록). **이관 대상
//!   아님(캐시·재생성)** — 개수 검증 "Legacy Events (cached)"의 카운트 원본.
//! - `ics-subscriptions.json` = electron-store `{subs: [...]}` — ics.js:8-17
//!   KEY 'subs'. 항목 url 자격 분해는 legacy::sanitize_feed_url.
//! - `widgets.json` = electron-store `{instances: [...]}` — widgets.js:8-9
//!   KEY 'instances'. §28.2 "Overlay Instances" 카운트.

use crate::legacy::{files_named, sanitize_feed_url, LegacyInventory, SanitizedUrl};
use serde::Deserialize;

/// event-cache.json 루트 — 배열 필드만 세고 나머지(gtasksAccount 등)는
/// 카운트에서 제외(할 일 원본은 gtasks — 이는 todos 아님, Google 원격).
#[derive(Debug, Default, Deserialize)]
pub struct EventCache {
    #[serde(default)]
    pub google: Vec<serde_json::Value>,
    #[serde(default)]
    pub ms: Vec<serde_json::Value>,
    #[serde(default)]
    pub ics: Vec<serde_json::Value>,
    #[serde(default)]
    pub caldav: Vec<serde_json::Value>,
    #[serde(default)]
    pub notion: Vec<serde_json::Value>,
}

impl EventCache {
    /// 캐시된 일정(달력 이벤트) 총 개수 — gtasks/gtaskLists 제외(할 일).
    pub fn event_count(&self) -> usize {
        self.google.len() + self.ms.len() + self.ics.len() + self.caldav.len() + self.notion.len()
    }
}

/// ics-subscriptions.json(electron-store 래퍼 `{subs:[...]}`).
#[derive(Debug, Default, Deserialize)]
pub struct IcsSubscriptions {
    #[serde(default)]
    pub subs: Vec<IcsSub>,
}

/// 구독 1행 — 이번 단계 필요 최소(자격 분해 결과 포함).
#[derive(Debug, Clone, Deserialize)]
pub struct IcsSub {
    pub url: String,
    #[serde(default)]
    pub name: Option<String>,
}

/// 구독 카운트 + 자격 분해 결과 목록(Secure Store 이관 원료).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct IcsAudit {
    pub count: usize,
    /// (정화 URL, 자격) — 자격 None = 자격 없는 구독.
    pub sanitized: Vec<(String, Option<String>)>,
}

/// widgets.json(electron-store 래퍼 `{instances:[...]}`) — 카운트만.
#[derive(Debug, Default, Deserialize)]
pub struct WidgetsFile {
    #[serde(default)]
    pub instances: Vec<serde_json::Value>,
}

/// §28.2 감사 리포트 — 카운트 원본 총합(2루트 중복은 todos와 동일 정본
/// 규칙: 첫 내용 있는 파일. 카운트 원본은 감사 목적이라 모두 합산하지
/// 않는다 — 복사본 이중 계상 방지).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LegacyAudit {
    /// app-data.json 로컬 todos(미러 제외).
    pub todos: usize,
    /// Google 미러 todos(gt: 접두).
    pub todos_mirror: usize,
    /// event-cache 캐시 일정 총수.
    pub events_cached: usize,
    /// ICS 구독 수 + 자격 분해.
    pub ics: IcsAudit,
    /// 위젯 인스턴스 수.
    pub overlay_instances: usize,
    /// 발견 파일 수 / 요청 7종×루트 수 대비.
    pub files_found: usize,
    pub files_expected: usize,
}

/// inventory로 감사 리포트 조립(순수 — 이관하지 않는다).
pub fn audit_legacy(inv: &LegacyInventory) -> LegacyAudit {
    let mut audit = LegacyAudit {
        files_found: inv.found.len(),
        files_expected: inv.found.len() + inv.missing.len(),
        ..LegacyAudit::default()
    };
    // todos — migrate_todos와 같은 정본 규칙(첫 내용 있는 파일).
    for f in files_named(inv, "app-data.json") {
        let p = crate::legacy::parse_app_data(&f.content);
        let empty = p.local.is_empty() && p.mirror_count == 0 && p.skipped_invalid == 0;
        if audit.todos == 0 && audit.todos_mirror == 0 {
            audit.todos = p.local.len();
            audit.todos_mirror = p.mirror_count;
            if !empty {
                break;
            }
        }
    }
    // event-cache — 마찬가지 첫 내용 있는 파일.
    for f in files_named(inv, "event-cache.json") {
        if let Ok(cache) = serde_json::from_str::<EventCache>(&f.content) {
            let n = cache.event_count();
            if n > 0 || audit.events_cached == 0 {
                audit.events_cached = audit.events_cached.max(n);
                if n > 0 {
                    break;
                }
            }
        }
    }
    // ics-subscriptions — 자격 분해 포함.
    for f in files_named(inv, "ics-subscriptions.json") {
        if let Ok(subs) = serde_json::from_str::<IcsSubscriptions>(&f.content) {
            if !subs.subs.is_empty() || audit.ics.count == 0 {
                audit.ics = IcsAudit {
                    count: subs.subs.len(),
                    sanitized: subs
                        .subs
                        .iter()
                        .map(|s| {
                            let SanitizedUrl { clean, credentials } = sanitize_feed_url(&s.url);
                            (clean, credentials)
                        })
                        .collect(),
                };
                if !subs.subs.is_empty() {
                    break;
                }
            }
        }
    }
    // widgets.
    for f in files_named(inv, "widgets.json") {
        if let Ok(w) = serde_json::from_str::<WidgetsFile>(&f.content) {
            if !w.instances.is_empty() || audit.overlay_instances == 0 {
                audit.overlay_instances = audit.overlay_instances.max(w.instances.len());
                if !w.instances.is_empty() {
                    break;
                }
            }
        }
    }
    audit
}
