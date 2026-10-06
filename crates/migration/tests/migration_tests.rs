//! migration 통합 테스트 — §28 규칙 계약(멱등·개수검증·미러 제외).

use domain::chrono::{TimeZone, Utc};
use domain::AccountId;
use migration::legacy::{parse_app_data, sanitize_feed_url, scan_legacy_roots};
use migration::{migrate_todos, TODOS_MARKER_KEY};
use storage::{Store, StorageError};

fn temp_store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("calendar.db")).unwrap();
    (dir, store)
}

/// 레거시 루트 1개를 tempdir로 만들고 app-data.json 기록(§28 규칙 1 —
/// 이관 후 원본 재검증으로 미삭제 증명).
fn legacy_root(todos_json: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app-data.json"), todos_json).unwrap();
    dir
}

const SAMPLE: &str = r#"{"todos":[
  {"id":"t1","text":"장보기","done":false,"due":"2026-09-15"},
  {"id":"t2","text":"보고서 제출","done":true},
  {"id":"t3","text":"구글 미러","done":false},
  {"id":"gt:abc","text":"구글 미러 항목","done":true},
  {"id":"","text":"불량 id","done":false},
  {"id":"t5","text":"","done":false}
]}"#;
// t1·t2 유효 / gt: 미러 1 / 빈 id 1 / 빈 text 1 — 그런데 t3은 due 없는
// 로컬 유효행. SAMPLE의 t3 id는 "t3"이고 아래 주석처럼 미러 접두가 아님.

#[test]
fn 파서는_로컬_미러_불량을_가른다() {
    // SAMPLE의 t3은 "구글 미러"라는 제목이지만 id 접두로 판정한다.
    let p = parse_app_data(SAMPLE);
    assert_eq!(p.local.len(), 3, "t1·t2·t3");
    assert_eq!(p.mirror_count, 1, "gt: 접두만 미러");
    assert_eq!(p.skipped_invalid, 2, "빈 id·빈 text");
    // 불량 due는 버린다(행 유지).
    let p2 = parse_app_data(r#"{"todos":[{"id":"x","text":"due 불량","due":"10월15일"}]}"#);
    assert_eq!(p2.local.len(), 1);
    assert!(p2.local[0].due.is_none());
    // 파일 전체 파손 — 침묵 빈값이 아니라 플래그(마커 잠금 방어 원료).
    let f = parse_app_data("{bad");
    assert!(f.file_corrupt, "외곽 JSON 파손은 플래그");
    assert!(f.local.is_empty());
}

/// HIGH #2 — 행 타입 파손은 그 행만 버린다(파일 전체 실종 금지).
#[test]
fn 파서는_행_파손을_행만_버리고_중복_id는_첫행만_살린다() {
    let p = parse_app_data(
        r#"{"todos":[
          {"id":"t1","text":"a","done":false},
          {"id":"t2","text":5},
          {"id":"t3","text":"b"}
        ]}"#,
    );
    assert_eq!(p.local.len(), 2, "text가 숫자인 t2만 폐기");
    assert_eq!(p.corrupt_rows, 1);
    assert!(!p.file_corrupt, "파일 자체는 유효");
    // 중복 id — 레거시는 중복을 고치지 않는다: 첫 행만 이관.
    let d = parse_app_data(r#"{"todos":[{"id":"t1","text":"첫"},{"id":"t1","text":"둘"}]}"#);
    assert_eq!(d.local.len(), 1);
    assert_eq!(d.duplicates, 1);
    assert_eq!(d.local[0].text, "첫");
}

#[test]
fn url_자격증명을_분해한다() {
    let s = sanitize_feed_url("https://user:pass@cal.example.com/feed?x=1");
    assert_eq!(s.credentials.as_deref(), Some("user:pass"));
    assert_eq!(s.clean, "https://cal.example.com/feed?x=1");
    // user만 있는 경우.
    let s = sanitize_feed_url("https://bob@cal.example.com/feed");
    assert_eq!(s.credentials.as_deref(), Some("bob"));
    assert_eq!(s.clean, "https://cal.example.com/feed");
    // 자격 없음 — 원문 그대로.
    let s = sanitize_feed_url("https://cal.example.com/feed");
    assert_eq!(s.clean, "https://cal.example.com/feed");
    assert!(s.credentials.is_none());
    // 파싱 불가 — 원문·자격 없음.
    let s = sanitize_feed_url("not a url");
    assert_eq!(s.clean, "not a url");
    assert!(s.credentials.is_none());
}

#[test]
fn 스캐너는_2루트_파일을_수집하고_원본을_유지한다() {
    let old = legacy_root(SAMPLE);
    let current = legacy_root(r#"{"todos":[{"id":"t1","text":"장보기","done":false,"due":"2026-09-15"}]}"#);
    let roots = vec![old.path().to_path_buf(), current.path().to_path_buf()];
    let inv = scan_legacy_roots(&roots);
    // 각 루트 app-data.json 1개씩 + 나머지 6종 missing.
    assert_eq!(inv.found.len(), 2);
    assert_eq!(inv.missing.len(), 18, "10종 목록 × 2루트 − found 2");
    // 원본 미수정 — 스캔 후 내용 동일(§28 규칙 1).
    let after = std::fs::read_to_string(old.path().join("app-data.json")).unwrap();
    assert_eq!(after, SAMPLE);
}

#[test]
fn todos_이관은_개수를_맞추고_2회차에_스킵한다() {
    let (_dir, store) = temp_store();
    let root = legacy_root(SAMPLE);
    let account = AccountId::generate();
    // FK — tasks.account_id → accounts 선행(§8.1 조립 계약).
    storage::calendar_repository::upsert_account(
        &store,
        account,
        domain::ProviderKind::Local,
        Some("이관 로컬"),
    )
    .unwrap();
    let now = Utc.with_ymd_and_hms(2026, 9, 10, 9, 0, 0).unwrap().fixed_offset();
    // 타 계정 선存 태스크 — migrated readback이 계정 필터 실측인지 가른다.
    let foreign = AccountId::generate();
    storage::calendar_repository::upsert_account(
        &store,
        foreign,
        domain::ProviderKind::Local,
        Some("다른 계정"),
    )
    .unwrap();
    storage::task_repository::upsert(
        &store,
        &domain::Task {
            id: domain::TaskId::generate(),
            title: "외부 태스크".into(),
            notes: None,
            status: domain::TaskStatus::NeedsAction,
            due: None,
            completed_at: None,
            origin: domain::TaskOrigin::Local(foreign),
            tasklist: None,
            position: None,
            revision: domain::Revision::Unversioned,
            in_progress: false,
            parent: None,
        },
    )
    .unwrap();
    let inv = scan_legacy_roots(&[root.path().to_path_buf()]);

    let report = migrate_todos(&store, &inv, account, now).unwrap();
    assert_eq!(report.legacy_total, 3);
    assert_eq!(report.migrated, 3, "DB readback — 외부 태스크 제외");
    assert_eq!(report.skipped_mirror, 1);
    assert!(!report.already_migrated);

    // 저장소 개수 검증(§28.2) — 전체 4(외부 1 포함), 이관 계정은 3.
    assert_eq!(count_tasks(&store), 4);
    assert_eq!(count_tasks_of(&store, account), 3);

    // 완료 매핑 — t2 done → Completed.
    let titles_done = storage::task_repository::list(&store).unwrap();
    let report_row = titles_done.iter().find(|t| t.title == "보고서 제출").unwrap();
    assert_eq!(report_row.status, domain::TaskStatus::Completed);
    assert!(report_row.completed_at.is_some());
    let buy = titles_done.iter().find(|t| t.title == "장보기").unwrap();
    assert!(buy.due.is_some());

    // 원본 미삭제(규칙 1).
    assert_eq!(std::fs::read_to_string(root.path().join("app-data.json")).unwrap(), SAMPLE);

    // 2회 실행 — 마커로 스킵, 개수 불변(규칙 2·7).
    let again = migrate_todos(&store, &inv, account, now).unwrap();
    assert!(again.already_migrated);
    assert_eq!(again.legacy_total, 3);
    assert_eq!(count_tasks(&store), 4, "재이관 없음(외부 1 포함 불변)");

    // 마커 기록 확인(규칙 3).
    let marker = storage::settings_repository::get::<serde_json::Value>(&store, TODOS_MARKER_KEY)
        .unwrap()
        .expect("마커 존재");
    assert_eq!(marker.value["legacy_total"], serde_json::json!(3));
}

fn count_tasks(store: &Store) -> usize {
    storage::task_repository::list(store).unwrap().len()
}

fn count_tasks_of(store: &Store, account: domain::AccountId) -> usize {
    storage::task_repository::list(store)
        .unwrap()
        .into_iter()
        .filter(|t| matches!(&t.origin, domain::TaskOrigin::Local(a) if *a == account))
        .count()
}

// 경고 억제 — StorageError 미사용 경로 방어(시그니처 명시성).
#[allow(dead_code)]
fn _err_type_witness(_: StorageError) {}

/// §28.2 감사 리포트(2차) — 카운트 원본 3종 + 자격 분해 통합.
#[test]
fn 감사는_카운트_원본_3종을_센다() {
    use migration::audit_legacy;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(
        root.join("app-data.json"),
        r#"{"todos":[{"id":"t1","text":"a","done":false},{"id":"gt:x","text":"m","done":true}]}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("event-cache.json"),
        r#"{"google":[{},{}],"ms":[{}],"ics":[],"caldav":[{},{}],"notion":[],"gtasks":[{}],"gtasksAccount":null}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("ics-subscriptions.json"),
        r#"{"subs":[{"url":"https://u:p@cal.example.com/a","name":"A"},{"url":"https://plain.example.com/b"}]}"#,
    )
    .unwrap();
    std::fs::write(root.join("widgets.json"), r#"{"instances":[{"id":"w_1"}]}"#).unwrap();

    let inv = scan_legacy_roots(&[root.to_path_buf()]);
    let a = audit_legacy(&inv);
    assert_eq!(a.todos, 1);
    assert_eq!(a.todos_mirror, 1);
    assert_eq!(a.events_cached, 5, "google2+ms1+caldav2 — gtasks 제외");
    assert_eq!(a.ics.count, 2);
    assert_eq!(a.ics.sanitized[0], ("https://cal.example.com/a".to_string(), Some("u:p".to_string())));
    assert_eq!(a.ics.sanitized[1], ("https://plain.example.com/b".to_string(), None));
    assert_eq!(a.overlay_instances, 1);
    assert_eq!(a.files_found, 4);
    assert_eq!(a.files_expected, 10, "1루트 × 10종");

    // 결손 루트(파일 없음) — 전부 0 카운트로 조용히.
    let empty = tempfile::tempdir().unwrap();
    let inv0 = scan_legacy_roots(&[empty.path().to_path_buf()]);
    let a0 = audit_legacy(&inv0);
    assert_eq!(a0.todos, 0);
    assert_eq!(a0.files_expected, 10);
}

/// widgets 인스턴스 수집 + 모드 매핑(3차).
#[test]
fn 위젯_인스턴스를_수집하고_모드를_판정한다() {
    use migration::{collect_overlay_instances, overlay_mode_for};
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("widgets.json"),
        r#"{"instances":[
          {"id":"w_abc","locked":true,"opacity":0.8,"bounds":{"x":100,"y":50,"w":620,"h":400}},
          {"id":"w_def","locked":false}
        ]}"#,
    )
    .unwrap();
    let inv = scan_legacy_roots(&[dir.path().to_path_buf()]);
    let insts = collect_overlay_instances(&inv);
    assert_eq!(insts.len(), 2);
    assert!(insts[0].locked);
    assert_eq!(insts[0].opacity, Some(0.8));
    let b = insts[0].bounds.unwrap();
    assert_eq!((b.x, b.y, b.w, b.h), (100.0, 50.0, 620.0, 400.0));
    assert_eq!(overlay_mode_for(&insts[0]), "DesktopLocked");
    assert_eq!(overlay_mode_for(&insts[1]), "Widget");
    // 결손 — 빈 벡터.
    let empty = tempfile::tempdir().unwrap();
    let inv0 = scan_legacy_roots(&[empty.path().to_path_buf()]);
    assert!(collect_overlay_instances(&inv0).is_empty());
}

/// HIGH #2 — 후보 전부 파손이면 이관 거부·마커 미기록(§28 규칙 5·7:
/// legacy_total 0 마커가 되면 재이관 금지로 영구 잠금되므로).
#[test]
fn 파손_app_data만_있으면_이관을_거부하고_마커를_남기지_않는다() {
    let (_dir, store) = temp_store();
    let root = legacy_root(r#"{"todos": bad"#);
    let account = AccountId::generate();
    storage::calendar_repository::upsert_account(
        &store,
        account,
        domain::ProviderKind::Local,
        Some("이관 로컬"),
    )
    .unwrap();
    let now = Utc.with_ymd_and_hms(2026, 9, 10, 9, 0, 0).unwrap().fixed_offset();
    let inv = scan_legacy_roots(&[root.path().to_path_buf()]);

    assert!(migrate_todos(&store, &inv, account, now).is_err(), "파손 → Err");
    assert!(
        storage::settings_repository::get::<serde_json::Value>(&store, TODOS_MARKER_KEY)
            .unwrap()
            .is_none(),
        "마커 미기록 — 재실행 가능해야 한다"
    );
    assert_eq!(count_tasks(&store), 0);
    // 재실행 — 여전히 거부(already_migrated 아님).
    assert!(migrate_todos(&store, &inv, account, now).is_err());
    assert_eq!(count_tasks(&store), 0, "부분 커밋 없음(규칙 5)");
}

/// HIGH #3 — 정본 계약: ref/src/main.js:18-19 "새 경로가 항상 정본".
/// 인자 순서 = 우선순위, 새(로밍) 루트 먼저. 구 루트 파손은 후보 제외.
#[test]
fn todos_정본은_새_루트를_따르고_파손_구루트는_건너뛴다() {
    let (_dir, store) = temp_store();
    let account = AccountId::generate();
    storage::calendar_repository::upsert_account(
        &store,
        account,
        domain::ProviderKind::Local,
        Some("이관 로컬"),
    )
    .unwrap();
    let now = Utc.with_ymd_and_hms(2026, 9, 10, 9, 0, 0).unwrap().fixed_offset();

    // 새 루트 1건 vs 구 루트 SAMPLE 3건 — 인자 순서대로 새 루트 정본.
    let current = legacy_root(r#"{"todos":[{"id":"t9","text":"새 루트 항목","done":false}]}"#);
    let old = legacy_root(SAMPLE);
    let inv = scan_legacy_roots(&[current.path().to_path_buf(), old.path().to_path_buf()]);
    let report = migrate_todos(&store, &inv, account, now).unwrap();
    assert_eq!(report.legacy_total, 1, "새 루트(첫 인자) 정본");
    let titles: Vec<_> = storage::task_repository::list(&store)
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect();
    assert_eq!(titles, vec!["새 루트 항목".to_string()]);

    // 구 루트만 파손 — 새 루트 유효면 정상 이관.
    let (_d2, store2) = temp_store();
    storage::calendar_repository::upsert_account(
        &store2,
        account,
        domain::ProviderKind::Local,
        Some("이관 로컬"),
    )
    .unwrap();
    let current2 = legacy_root(r#"{"todos":[{"id":"t1","text":"a","done":false}]}"#);
    let old_corrupt = legacy_root("{bad");
    let inv2 = scan_legacy_roots(&[current2.path().to_path_buf(), old_corrupt.path().to_path_buf()]);
    let r2 = migrate_todos(&store2, &inv2, account, now).unwrap();
    assert_eq!(r2.legacy_total, 1, "파손 구루트는 후보 제외");
    assert_eq!(count_tasks(&store2), 1);
}

/// ui-settings → 신규 키 매핑(4차) — 이중 직렬화 풀기·타입 복원·19키.
#[test]
fn ui_settings를_신규_키로_매핑한다() {
    use migration::map_ui_settings;
    let dir = tempfile::tempdir().unwrap();
    // 레거시 실측 구조 재현 — serde_json으로 조립(이스케이프 수동 조립 회피):
    // kv["plan_settings"] = JSON.stringify({accent:..}) — 객체 통째 문자열.
    let inner = serde_json::json!({
        "accent": "#5AB98B", "theme": "dark", "weekMon": "true", "t24": "false",
        "overlapThreshold": "84", "showWeekend": "false", "defaultAlertMin": "10",
        "view": "month", "originPlace": "home"
    });
    let file = serde_json::json!({
        "kv": { "plan_settings": inner.to_string(), "plan_other": "x" }
    });
    std::fs::write(dir.path().join("ui-settings.json"), file.to_string()).unwrap();
    let m = map_ui_settings(&scan_legacy_roots(&[dir.path().to_path_buf()]));
    assert_eq!(m.get("theme"), Some(&serde_json::json!("dark")));
    assert_eq!(m.get("weekMon"), Some(&serde_json::json!(true)));
    assert_eq!(m.get("t24"), Some(&serde_json::json!(false)));
    assert_eq!(m.get("overlapThreshold"), Some(&serde_json::json!(84)));
    assert_eq!(m.get("defaultAlertMin"), Some(&serde_json::json!(10)));
    assert_eq!(m.get("accent"), Some(&serde_json::json!("#5AB98B")));
    assert!(m.get("view").is_none(), "신규 미소유 키 제외");
    assert!(m.get("originPlace").is_none());
    let empty = tempfile::tempdir().unwrap();
    assert!(map_ui_settings(&scan_legacy_roots(&[empty.path().to_path_buf()])).is_empty());
}

/// HIGH #1 — 레거시 실측 포맷: `_persist`가 객체 통째 1회 stringify
/// (ref/renderer/app.dc.html:4041) — 내부 값은 원 타입(bool·number·배열) 유지.
/// 문자열로 가정한 파싱은 실사용자 전원서 빈 결과를 냈다.
#[test]
fn ui_settings_타입값은_원본_그대로_복원된다() {
    use migration::map_ui_settings;
    let dir = tempfile::tempdir().unwrap();
    let inner = serde_json::json!({
        "weekMon": true, "t24": false, "overlapThreshold": 84,
        "showWeekend": true, "widgetOrder": ["month", "agenda"],
        "alertSound": "chime", "sbsOrder": "left", "view": "month"
    });
    let file = serde_json::json!({ "kv": { "plan_settings": inner.to_string() } });
    std::fs::write(dir.path().join("ui-settings.json"), file.to_string()).unwrap();
    let m = map_ui_settings(&scan_legacy_roots(&[dir.path().to_path_buf()]));
    assert_eq!(m.get("weekMon"), Some(&serde_json::json!(true)), "bool 원본");
    assert_eq!(m.get("t24"), Some(&serde_json::json!(false)));
    assert_eq!(m.get("overlapThreshold"), Some(&serde_json::json!(84)), "숫자 원본");
    assert_eq!(
        m.get("widgetOrder"),
        Some(&serde_json::json!(["month", "agenda"])),
        "배열 원본 통과"
    );
    assert_eq!(m.get("alertSound"), Some(&serde_json::json!("chime")));
    assert_eq!(m.get("sbsOrder"), Some(&serde_json::json!("left")));
    assert!(m.get("view").is_none(), "신규 미소유 키 제외 유지");
}
