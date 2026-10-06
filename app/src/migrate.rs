//! 부팅 레거시 이관 훅(계획 2026-09-10-legacy-migration-wiring Task 3).
//!
//! migration 크레이트(파서·이관 계약)를 앱 부팅에 조립 — UI settings
//! hydrate(views.rs register_settings_hydrate)보다 **먼저** 실행돼 이관
//! settings가 첫 화면에 그대로 반영된다. §28 규칙 준수는 migration 크레이트
//! 계약(멱등 마커·트랜잭션)을 그대로 재사용 — 여기서 새 이관 로직을
//! 만들지 않는다.
//!
//! 규칙(계획 Global Constraints):
//! 1. 원본 미삭제·멱등 — migration 크레이트 계약 재사용.
//! 2. settings 기록은 기존 키 보존(부재 시만 set).
//! 3. 이관 실패가 부팅을 죽이지 않는다(context::log 후 계속) —
//!    AppDataCorrupt는 로그 명시 후 settings·overlay 시도 없이 반환.
//! 4. 인벤토리 빈 부트는 완전 no-op(마커·settings 기록 없음).

use std::path::PathBuf;

use application::overlay::{OverlayMode, OverlaySessionSnapshot, OVERLAY_SETTINGS_KEY};
use domain::chrono::Utc;
use migration::legacy::scan_legacy_roots;
use migration::{audit_legacy, collect_overlay_instances, map_ui_settings, migrate_todos, overlay_mode_for};
use storage::Store;

/// 레거시 Electron 데이터 루트 — 플랫폼 판정. ref/src/main.js:41-45 실측:
/// Electron appData 기준 2루트이며 **새 루트(RUNTIME_APP_DIR "PlanB
/// Calendar")가 항상 정본**(todos.rs 정본 계약과 동일 순서로 주입).
pub fn legacy_roots() -> Vec<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let base = PathBuf::from(appdata);
            return vec![base.join("PlanB Calendar"), base.join("planb-calendar")];
        }
        return Vec::new();
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let base = PathBuf::from(home).join("Library/Application Support");
            return vec![base.join("PlanB Calendar"), base.join("planb-calendar")];
        }
        return Vec::new();
    }
    #[allow(unreachable_code)]
    Vec::new()
}

/// 부팅 이관 — 실패는 로그만 남기고 부팅을 계속한다(규칙 3).
pub fn run_legacy_migration(store: &Store, roots: &[PathBuf]) {
    let inv = scan_legacy_roots(roots);
    if inv.found.is_empty() {
        return; // 규칙 4 — 완전 no-op(마커·settings 기록 없음).
    }
    // 로컬 계정 — 캘린더 시딩(EnsureLocalCalendar)이 main에서 선행한다.
    let Some(account) = storage::calendar_repository::list(store)
        .unwrap_or_default()
        .into_iter()
        .find(|c| c.source.provider == domain::ProviderKind::Local)
        .map(|c| c.source.account_id)
    else {
        crate::context::log("이관 스킵 — 로컬 캘린더 없음");
        return;
    };

    // todos — §28 계약(migration 크레이트) 그대로. 파손 Err는 마커 없이
    // 중단: 데이터 무결성이 설정 이관보다 우선한다(규칙 3).
    let now = Utc::now().fixed_offset();
    match migrate_todos(store, &inv, account, now) {
        Ok(report) => {
            crate::context::log(&format!(
                "레거시 todos 이관 — total {} · migrated {} · mirror {} · already {}",
                report.legacy_total, report.migrated, report.skipped_mirror, report.already_migrated
            ));
        }
        Err(e) => {
            crate::context::log(&format!("레거시 todos 이관 실패 — {e}"));
            return;
        }
    }

    // settings 19키 — 기존 키 보존(규칙 2): 부재 시만 기록. hydrate 키
    // 목록(views.rs register_settings_hydrate)과 동일 명칭이라 이기면
    // 첫 화면부터 소비된다.
    let mut written = 0usize;
    for (key, value) in map_ui_settings(&inv) {
        match storage::settings_repository::get::<serde_json::Value>(store, &key) {
            Ok(Some(_)) => {}
            Ok(None) => {
                if storage::settings_repository::set(store, &key, &value).is_ok() {
                    written += 1;
                }
            }
            Err(e) => crate::context::log(&format!("이관 settings 읽기 실패({key}) — {e}")),
        }
    }
    if written > 0 {
        crate::context::log(&format!("레거시 settings 이관 — {written}키 기록(기존 키 보존)"));
    }

    // overlay — widgets.json 인스턴스 모드 시딩(키 없을 때만). placement
    // 좌표 변환(레거시 가상화면 DIP → 모니터 상대 물리좌표)은 모니터 열거가
    // 필요해 Windows 실기 단계다 — 여기선 모드만(migration/overlay.rs 판정).
    let instances = collect_overlay_instances(&inv);
    if !instances.is_empty() {
        let already = storage::settings_repository::get::<OverlaySessionSnapshot>(
            store,
            OVERLAY_SETTINGS_KEY,
        )
        .ok()
        .flatten();
        if already.is_none() {
            let mode = match overlay_mode_for(&instances[0]) {
                "DesktopLocked" => OverlayMode::DesktopLocked,
                _ => OverlayMode::Widget,
            };
            let snapshot = OverlaySessionSnapshot { mode, placement: None };
            if storage::settings_repository::set(store, OVERLAY_SETTINGS_KEY, &snapshot).is_ok() {
                crate::context::log(&format!(
                    "레거시 오버레이 시딩 — {} 인스턴스 → {mode:?} 모드",
                    instances.len()
                ));
            }
        }
    }

    // §28.2 감사 요약 — app.log 1줄.
    let a = audit_legacy(&inv);
    crate::context::log(&format!(
        "레거시 감사 — todos {}(+mirror {}) · events {} · ics {} · widgets {} · files {}/{}",
        a.todos, a.todos_mirror, a.events_cached, a.ics.count, a.overlay_instances, a.files_found, a.files_expected
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{AccountId, Calendar, CalendarColor, CalendarId, ProviderKind, SourceRef};

    fn temp_store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("calendar.db")).unwrap();
        (dir, store)
    }

    /// 로컬 계정+캘린더 시딩(EnsureLocalCalendar 상당 — 훅은 캘린더 목록에서
    /// 로컬 계정을 찾는다).
    fn seed_local(store: &Store) -> AccountId {
        let account = AccountId::generate();
        storage::calendar_repository::upsert_account(store, account, ProviderKind::Local, Some("로컬"))
            .unwrap();
        storage::calendar_repository::upsert(
            store,
            &Calendar {
                id: CalendarId::generate(),
                source: SourceRef { provider: ProviderKind::Local, account_id: account, remote_id: None },
                title: "기본".into(),
                color: CalendarColor::default_palette(),
                visible: true,
            },
        )
        .unwrap();
        account
    }

    /// 레거시 루트 fixture — 새 루트 1개(정본)에 3종 파일.
    fn legacy_fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("app-data.json"),
            r#"{"todos":[{"id":"t1","text":"이관 항목","done":false}]}"#,
        )
        .unwrap();
        // plan_settings — _persist 실측 포맷(객체 통째 1회 stringify, 타입값 유지).
        let inner = serde_json::json!({ "weekMon": false, "t24": false, "overlapThreshold": 42 });
        std::fs::write(
            dir.path().join("ui-settings.json"),
            serde_json::json!({ "kv": { "plan_settings": inner.to_string() } }).to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("widgets.json"),
            r#"{"instances":[{"id":"w_1","locked":false,"opacity":0.8}]}"#,
        )
        .unwrap();
        dir
    }

    fn setting_raw(store: &Store, key: &str) -> Option<String> {
        storage::settings_repository::get::<serde_json::Value>(store, key)
            .unwrap()
            .map(|e| serde_json::to_string(&e.value).unwrap())
    }

    #[test]
    fn 이관_전체경로는_todos_settings_오버레이를_기록한다() {
        let (_d, store) = temp_store();
        seed_local(&store);
        let root = legacy_fixture();
        run_legacy_migration(&store, &[root.path().to_path_buf()]);

        // todos — tasks 1건(로컬 원본).
        let tasks = storage::task_repository::list(&store).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title, "이관 항목");

        // settings — 기존값 없는 키만 기록(타입값 원본).
        assert_eq!(setting_raw(&store, "weekMon").as_deref(), Some("false"));
        assert_eq!(setting_raw(&store, "t24").as_deref(), Some("false"));
        assert_eq!(setting_raw(&store, "overlapThreshold").as_deref(), Some("42"));

        // overlay — 인스턴스 모드 시딩(placement 변환은 Windows 실기 후속).
        let raw = setting_raw(&store, OVERLAY_SETTINGS_KEY).expect("overlay.session 시딩");
        assert!(raw.contains("Widget"), "unlocked 인스턴스 → Widget: {raw}");

        // 2회 실행 — 멱등(마커·기존값 보존으로 중복 없음).
        run_legacy_migration(&store, &[root.path().to_path_buf()]);
        assert_eq!(storage::task_repository::list(&store).unwrap().len(), 1);
    }

    #[test]
    fn 기존_키는_이기관으로_덮지_않는다() {
        let (_d, store) = temp_store();
        seed_local(&store);
        // 사용자가 신규 앱에서 이미 설정한 값 — 보존(§28 규칙 2).
        storage::settings_repository::set(&store, "weekMon", &serde_json::json!(true)).unwrap();
        let preset_session = OverlaySessionSnapshot { mode: OverlayMode::Disabled, placement: None };
        storage::settings_repository::set(&store, OVERLAY_SETTINGS_KEY, &preset_session).unwrap();

        let root = legacy_fixture();
        run_legacy_migration(&store, &[root.path().to_path_buf()]);

        assert_eq!(setting_raw(&store, "weekMon").as_deref(), Some("true"), "기존값 보존");
        assert!(
            setting_raw(&store, OVERLAY_SETTINGS_KEY).unwrap().contains("Disabled"),
            "overlay.session 보존"
        );
        // 없는 키(t24)는 여전히 이관된다.
        assert_eq!(setting_raw(&store, "t24").as_deref(), Some("false"));
    }

    #[test]
    fn 빈_루트는_noop다() {
        let (_d, store) = temp_store();
        seed_local(&store);
        let empty = tempfile::tempdir().unwrap();
        run_legacy_migration(&store, &[empty.path().to_path_buf()]);
        assert_eq!(storage::task_repository::list(&store).unwrap().len(), 0);
        assert!(setting_raw(&store, "weekMon").is_none(), "settings 미기록");
        assert!(setting_raw(&store, OVERLAY_SETTINGS_KEY).is_none(), "overlay 미시딩");
        assert!(setting_raw(&store, migration::TODOS_MARKER_KEY).is_none(), "마커 없음");
    }

    #[test]
    fn 파손_app_data는_마커없이_중단한다() {
        let (_d, store) = temp_store();
        seed_local(&store);
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("app-data.json"), r#"{"todos": bad"#).unwrap();
        // ui-settings도 있어도 — 데이터 무결성 우선(규칙 3: 설정만 먹는 건
        // 사용자 오해다) 전체 중단.
        let inner = serde_json::json!({ "weekMon": false });
        std::fs::write(
            dir.path().join("ui-settings.json"),
            serde_json::json!({ "kv": { "plan_settings": inner.to_string() } }).to_string(),
        )
        .unwrap();
        run_legacy_migration(&store, &[dir.path().to_path_buf()]);
        assert!(storage::task_repository::list(&store).unwrap().is_empty());
        assert!(setting_raw(&store, migration::TODOS_MARKER_KEY).is_none(), "마커 미기록");
        assert!(setting_raw(&store, "weekMon").is_none(), "설정도 기록 없음");
    }
}
