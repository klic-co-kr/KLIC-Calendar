//! 빌드 스크립트 — 비밀 없이 OAuth 클라이언트 ID를 컴파일 환경에 주입한다.
//!
//! 우선순위: 이미 설정된 환경변수 `GOOGLE_CLIENT_ID` > 리포 루트/`app` 디렉터리의
//! `.env` 파일. 어느 쪽도 없으면 아무것도 하지 않는다(내장 ID 없이 빌드 —
//! 사용자가 설정에서 직접 입력하는 흐름으로 폴백).
//!
//! `.env`는 `.gitignore` 대상이라 커밋되지 않으므로, 오픈소스 공개 시 실제
//! 클라이언트 ID가 소스·git 히스토리에 남지 않는다. 릴리스/CI는 환경변수를
//! 직접 주입하면 된다.

use std::path::PathBuf;

fn main() {
    // 값이 바뀌면 재빌드 — 런타임이 아니라 컴파일 시점 상수(option_env!)이므로
    // .env·환경변수 변경을 반영하려면 rerun 지시가 필요하다.
    println!("cargo:rerun-if-env-changed=GOOGLE_CLIENT_ID");
    println!("cargo:rerun-if-env-changed=GOOGLE_CLIENT_SECRET");

    // app 디렉터리(CARGO_MANIFEST_DIR)와 워크스페이스 루트(../)에서 .env를 찾는다.
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let candidates = [manifest_dir.join(".env"), manifest_dir.join("..").join(".env")];

    // 각 키: 이미 환경변수로 주어졌으면 그대로 두고(CI/릴리스), 아니면 .env에서 찾는다.
    inject_from_env_or_files("GOOGLE_CLIENT_ID", &candidates);
    inject_from_env_or_files("GOOGLE_CLIENT_SECRET", &candidates);
}

/// 환경변수가 이미 있으면 아무것도 안 하고(cargo가 그대로 전달), 없으면 후보
/// `.env`들에서 값을 찾아 컴파일 환경(rustc-env)으로 주입한다.
fn inject_from_env_or_files(key: &str, candidates: &[PathBuf]) {
    if std::env::var_os(key).is_some() {
        return;
    }
    for path in candidates {
        println!("cargo:rerun-if-changed={}", path.display());
        let Ok(contents) = std::fs::read_to_string(path) else {
            continue;
        };
        if let Some(value) = parse_env_value(&contents, key) {
            println!("cargo:rustc-env={key}={value}");
            return;
        }
    }
}

/// 최소 .env 파서 — `KEY=VALUE` 한 줄, `#` 주석·따옴표·앞뒤 공백 처리.
fn parse_env_value(contents: &str, key: &str) -> Option<String> {
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (k, v) = line.split_once('=')?;
        if k.trim() != key {
            continue;
        }
        let v = v.trim().trim_matches('"').trim_matches('\'').trim();
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    None
}
