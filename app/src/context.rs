//! Composition root 소유의 프로세스 전역 컨텍스트 (PRD §5).
//!
//! 판정 기록: dioxus context 대신 `OnceLock`을 쓴다 — tray 이벤트 훅
//! 클로저(`'static`)와 백그라운드 std::thread가 [`ApplicationService`]
//! 를 필요로 하며, 이 둘의 수명은 component scope를 넘는다. 조립과
//! 소유는 app(composition root)의 책임이므로 전역 레지스트리도 app이
//! 소유한다. service는 이곳을 통해서만 얻는다(§7 조립 경계).

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use application::{ApplicationService, TzName};

/// app 전역 컨텍스트 — 조립된 service와 표시 존.
pub struct AppContext {
    pub service: Arc<ApplicationService>,
    pub view_tz: TzName,
}

static CTX: OnceLock<AppContext> = OnceLock::new();
static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();

/// 파일 로그 개시 — `windows_subsystem = "windows"`로 콘솔이 없으므로
/// 부팅·검증 증거는 전부 이 로그로 남긴다(spike slog 선례).
pub fn init(log_dir: PathBuf) {
    let _ = LOG_PATH.set(log_dir.join("app.log"));
    log("BOOT composition root 시작");
}

/// 이번 실행의 실제 데이터 루트(init 인자 — ui-test tempdir 포함).
pub fn data_dir_current() -> PathBuf {
    LOG_PATH
        .get()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(data_dir)
}

/// 타임스탬프 로그 1줄 추가. 실패는 조용히 무시한다(관측 수단이 스스로
/// 죽이지 않는다).
pub fn log(msg: &str) {
    use std::io::Write;
    if let Some(path) = LOG_PATH.get() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(
                f,
                "[{}] {msg}",
                application::chrono::Utc::now().to_rfc3339()
            );
        }
    }
}

/// 조립 완료 후 1회 설정.
pub fn set(ctx: AppContext) {
    // OnceLock::set의 Err는 원값 소유를 되돌려준다 — Debug 요구를 피하기
    // 위해 is_err로만 판정한다(원값은 폐기; 설정 순서 위반은 프로그래밍
    // 오류라 panic이 맞다).
    if CTX.set(ctx).is_err() {
        panic!("AppContext는 1회만 설정한다");
    }
}

/// 전역 컨텍스트 — main에서 set 이후에만 호출된다.
pub fn ctx() -> &'static AppContext {
    CTX.get().expect("AppContext 미초기화 — main 조립 선행 필요")
}

/// 데이터 루트 — early access 별도 루트 가칭 `%APPDATA%/Calendar-RS`.
///
/// 레거시 두 루트(`Roaming/planb-calendar`, `Roaming/PlanB Calendar`)와
/// 이름이 달라 병록 규칙(§28.1)을 만족한다 — 레거시 데이터와 절대 접촉
/// 하지 않는다(마이그레이션은 별도 Phase). 브랜딩 제거 방침에 따라
/// 중립명을 쓴다(초기 가칭 대체 — 판정 기록).
pub fn data_dir() -> PathBuf {
    match std::env::var_os("APPDATA") {
        Some(base) => PathBuf::from(base).join("Calendar-RS"),
        // 비-Windows 개발 환경 폴백 — 상대 경로라 실행 위치 의존.
        None => PathBuf::from("calendar-rs-data"),
    }
}
