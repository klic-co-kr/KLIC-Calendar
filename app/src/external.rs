//! OS 연동 소형 헬퍼 — 클립보드 복사·외부 URL 열기.
//!
//! 셸 문자열을 만들지 않는다: `Command` 인자 배열로만 넘기고(명령 주입 방지),
//! URL은 http(s)만 허용한다. ui-test 검증용으로 마지막 복사 텍스트·마지막
//! 열기 요청을 보관한다(uitest 빌드에서는 실제 브라우저를 열지 않는다).

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Mutex;

static LAST_COPIED: Mutex<Option<String>> = Mutex::new(None);
static LAST_OPENED: Mutex<Option<String>> = Mutex::new(None);

/// 텍스트를 시스템 클립보드로. 실패는 Err(사유).
pub fn copy_text(text: &str) -> Result<(), String> {
    if let Ok(mut g) = LAST_COPIED.lock() {
        *g = Some(text.to_string());
    }
    if cfg!(feature = "uitest") {
        return Ok(()); // 검증 빌드 — 사용자 클립보드를 덮어쓰지 않는다.
    }
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("pbcopy");
    #[cfg(windows)]
    let mut cmd = Command::new("clip");
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut cmd = Command::new("xclip");
    #[cfg(not(any(target_os = "macos", windows)))]
    cmd.args(["-selection", "clipboard"]);
    let mut child = cmd.stdin(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    child
        .stdin
        .take()
        .ok_or("stdin 없음")?
        .write_all(text.as_bytes())
        .map_err(|e| e.to_string())?;
    child.wait().map_err(|e| e.to_string())?;
    Ok(())
}

/// http(s) URL만 기본 브라우저로 연다.
/// 파일을 파일 관리자에서 표시(macOS Finder). 검증 빌드는 실제 기동을 생략한다.
pub fn reveal_in_finder(path: &std::path::Path) -> Result<(), String> {
    if cfg!(feature = "uitest") {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map_err(|e| format!("Finder 열기 실패: {e}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        Err("이 플랫폼에서는 미지원".into())
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("http(s) URL만 열 수 있습니다".into());
    }
    if let Ok(mut g) = LAST_OPENED.lock() {
        *g = Some(url.to_string());
    }
    if cfg!(feature = "uitest") {
        return Ok(()); // 검증 빌드 — 실제 브라우저 기동 생략.
    }
    #[cfg(target_os = "macos")]
    let r = Command::new("open").arg(url).spawn();
    #[cfg(windows)]
    let r = Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(not(any(target_os = "macos", windows)))]
    let r = Command::new("xdg-open").arg(url).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

/// `.ics` 파일 선택 대화상자 — None = 취소. macOS는 AppleScript `choose file`
/// (추가 의존성 없이 네이티브 패널). 그 외 OS는 미지원 안내.
/// 일반 파일 여러 개 선택 — 노트 첨부용.
///
/// dioxus 0.7.10의 `<input type=file>`는 accept 없이도 확장자 `*` 리터럴 필터를
/// rfd에 넘겨 macOS 열기 패널에서 모든 파일이 비활성화된다(실측 2026-10-02).
/// 여기서는 rfd를 직접 호출해 필터 없이 연다(ICS 선택과 같은 스레드 차단 패턴).
pub fn pick_files() -> Result<Option<Vec<std::path::PathBuf>>, String> {
    #[cfg(all(not(feature = "uitest"), any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let picked = rfd::FileDialog::new().pick_files();
        Ok(picked)
    }
    #[cfg(any(feature = "uitest", not(any(target_os = "macos", target_os = "windows", target_os = "linux"))))]
    {
        let _ = ();
        Ok(None)
    }
}

/// 마크다운 파일 여러 개 선택 — 가져오기용(.md·.markdown 필터).
pub fn pick_markdown_files() -> Result<Option<Vec<std::path::PathBuf>>, String> {
    #[cfg(all(not(feature = "uitest"), any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let picked = rfd::FileDialog::new()
            .add_filter("Markdown", &["md", "markdown"])
            .pick_files();
        Ok(picked)
    }
    #[cfg(any(feature = "uitest", not(any(target_os = "macos", target_os = "windows", target_os = "linux"))))]
    {
        let _ = ();
        Ok(None)
    }
}

/// 생활 백업 JSON 파일 선택 — 가져오기용(v15). None = 취소. 검증 빌드는
/// 대화상자 없이 None(가져오기 경로 UI만 검증).
pub fn pick_life_json() -> Result<Option<std::path::PathBuf>, String> {
    #[cfg(all(not(feature = "uitest"), any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let picked = rfd::FileDialog::new()
            .add_filter("생활 백업 JSON", &["json"])
            .pick_file();
        Ok(picked)
    }
    #[cfg(any(feature = "uitest", not(any(target_os = "macos", target_os = "windows", target_os = "linux"))))]
    {
        let _ = ();
        Ok(None)
    }
}

/// 생활 CSV 파일 선택 — CSV 가져오기용(3차 3b). None = 취소. 검증 빌드는
/// JSON 선택과 같은 None(경로 UI만 검증).
pub fn pick_life_csv() -> Result<Option<std::path::PathBuf>, String> {
    #[cfg(all(not(feature = "uitest"), any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let picked = rfd::FileDialog::new().add_filter("생활 CSV", &["csv"]).pick_file();
        Ok(picked)
    }
    #[cfg(any(feature = "uitest", not(any(target_os = "macos", target_os = "windows", target_os = "linux"))))]
    {
        let _ = ();
        Ok(None)
    }
}

/// 인물 아바타 이미지 선택 — png·jpg·jpeg·webp·gif. None = 취소. 검증 빌드는
/// 대화상자 없이 None(업로드 경로 UI만 검증).
pub fn pick_life_photo() -> Result<Option<std::path::PathBuf>, String> {
    #[cfg(all(not(feature = "uitest"), any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let picked = rfd::FileDialog::new()
            .add_filter("이미지", &["png", "jpg", "jpeg", "webp", "gif"])
            .pick_file();
        Ok(picked)
    }
    #[cfg(any(feature = "uitest", not(any(target_os = "macos", target_os = "windows", target_os = "linux"))))]
    {
        let _ = ();
        Ok(None)
    }
}

pub fn pick_ics_file() -> Result<Option<std::path::PathBuf>, String> {
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("osascript")
            .args([
                "-e",
                "try",
                "-e",
                "POSIX path of (choose file with prompt \"가져올 .ics 파일\" of type {\"ics\", \"public.calendar-event\"})",
                "-e",
                "on error number -128",
                "-e",
                "return \"\"",
                "-e",
                "end try",
            ])
            .output()
            .map_err(|e| e.to_string())?;
        let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok((!p.is_empty()).then(|| std::path::PathBuf::from(p)))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("이 OS에서는 아직 파일 선택을 지원하지 않습니다".into())
    }
}

#[cfg_attr(not(feature = "uitest"), allow(dead_code))]
pub fn last_copied() -> Option<String> {
    LAST_COPIED.lock().ok().and_then(|g| g.clone())
}

#[cfg_attr(not(feature = "uitest"), allow(dead_code))]
pub fn last_opened() -> Option<String> {
    LAST_OPENED.lock().ok().and_then(|g| g.clone())
}

#[cfg(test)]
mod tests {
    #[test]
    fn rejects_non_http() {
        assert!(super::open_url("file:///etc/passwd").is_err());
        assert!(super::open_url("javascript:alert(1)").is_err());
    }
}

/// 로컬 파일을 OS 기본 앱으로 연다(노트 첨부). 존재하는 일반 파일만, 인자 배열로만 넘긴다.
pub fn open_path(path: &std::path::Path) -> Result<(), String> {
    if !path.is_file() {
        return Err("파일이 없습니다".into());
    }
    if cfg!(feature = "uitest") {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    let r = Command::new("open").arg(path).spawn();
    #[cfg(windows)]
    let r = Command::new("explorer").arg(path).spawn();
    #[cfg(not(any(target_os = "macos", windows)))]
    let r = Command::new("xdg-open").arg(path).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}
