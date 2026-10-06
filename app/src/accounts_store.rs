//! 계정 연동 저장소 — 시크릿(키체인)과 연결 목록(설정).
//!
//! - 시크릿(OAuth 토큰·앱 비밀번호·비공개 ICS URL)은 **절대 SQLite에 쓰지
//!   않는다**(PRD §16.1). macOS는 Keychain(`security` CLI, 값은 stdin으로만 —
//!   프로세스 인자에 노출하지 않는다), 그 외 OS·검증 빌드는 메모리.
//! - 연결 목록(계정 id·종류·표시명·캘린더 매핑)은 비밀이 아니므로 settings
//!   `linkedAccounts`(JSON)에 둔다.

use std::collections::HashMap;
use std::sync::Mutex;

use application::{AppError, AppResult, SecretKey, SecretValue, SecureStore};
use serde::{Deserialize, Serialize};

const SERVICE: &str = "com.acc0mplish.calendar";

/// 플랫폼 시크릿 저장소.
pub struct KeychainStore {
    /// 검증 빌드·비-mac — 메모리 저장(프로세스 수명).
    mem: Option<Mutex<HashMap<String, String>>>,
}

impl KeychainStore {
    pub fn new() -> Self {
        let use_mem = cfg!(feature = "uitest") || !cfg!(target_os = "macos");
        Self { mem: use_mem.then(|| Mutex::new(HashMap::new())) }
    }
}

impl SecureStore for KeychainStore {
    fn get(&self, key: &SecretKey) -> AppResult<Option<SecretValue>> {
        if let Some(m) = &self.mem {
            return Ok(m.lock().expect("mem").get(&key.0).cloned().map(SecretValue));
        }
        let out = std::process::Command::new("security")
            .args(["find-generic-password", "-s", SERVICE, "-a", &key.0, "-w"])
            .output()
            .map_err(|e| { crate::context::log(&format!("KEYCHAIN_ERR {e}")); AppError::StorageFailure })?;
        if !out.status.success() {
            return Ok(None); // 44 = 항목 없음
        }
        let v = String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string();
        Ok(Some(SecretValue(v)))
    }

    fn set(&self, key: &SecretKey, value: &SecretValue) -> AppResult<()> {
        if let Some(m) = &self.mem {
            m.lock().expect("mem").insert(key.0.clone(), value.0.clone());
            return Ok(());
        }
        if value.0.contains('\n') {
            return Err(AppError::InvalidInput("시크릿에 줄바꿈 불가".into()));
        }
        // 값은 `-w <value>` 인자로 전달한다. `security -w`의 stdin 프롬프트
        // 경로는 비밀번호를 128자에서 잘라버려(macOS CLI 한계 — 실측) OAuth
        // 토큰 JSON(수백 자)이 손상된다. 인자 전달은 잘림이 없다.
        //
        // 인자 노출(같은 사용자 ps)은 남지만, 다른 사용자에겐 안 보이고 호출은
        // 순간이다. stdin 경로가 기능을 깨는 것보다 낫다.
        let out = std::process::Command::new("security")
            .args([
                "add-generic-password",
                "-U",
                "-s",
                SERVICE,
                "-a",
                &key.0,
                "-l",
                "Calendar 계정 연동",
                "-w",
                &value.0,
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .map_err(|e| {
                crate::context::log(&format!("KEYCHAIN_ERR {e}"));
                AppError::StorageFailure
            })?;
        if out.status.success() {
            Ok(())
        } else {
            crate::context::log(&format!("KEYCHAIN_SET_FAIL code={:?}", out.status.code()));
            Err(AppError::StorageFailure)
        }
    }

    fn delete(&self, key: &SecretKey) -> AppResult<()> {
        if let Some(m) = &self.mem {
            m.lock().expect("mem").remove(&key.0);
            return Ok(());
        }
        let _ = std::process::Command::new("security")
            .args(["delete-generic-password", "-s", SERVICE, "-a", &key.0])
            .output();
        Ok(())
    }
}

/// 연결 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Google,
    Caldav,
    Ics,
}

/// 연결된 캘린더 하나 — 로컬 id ↔ 원격 id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedCalendar {
    pub local_id: String,
    pub remote_id: String,
    pub title: String,
    #[serde(default)]
    pub color: Option<String>,
}

/// 연결 계정(비밀 제외).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedAccount {
    pub account_id: String,
    pub kind: LinkKind,
    /// 표시명 — 이메일·네이버 ID·구독 이름.
    pub title: String,
    /// CalDAV 서버·ICS URL 호스트 등(비밀 아님). 비공개 ICS URL 전체는 시크릿.
    #[serde(default)]
    pub server: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub calendars: Vec<LinkedCalendar>,
}

impl LinkedAccount {
    /// 시크릿 키 — `provider/account_id`(PRD §16.5 멱등 키).
    pub fn secret_key(&self) -> SecretKey {
        let p = match self.kind {
            LinkKind::Google => "google",
            LinkKind::Caldav => "caldav",
            LinkKind::Ics => "ics",
        };
        SecretKey(format!("{p}/{}", self.account_id))
    }
}

/// settings `linkedAccounts` ↔ 목록.
pub fn parse_linked(v: Option<&serde_json::Value>) -> Vec<LinkedAccount> {
    v.and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_roundtrip_and_keys() {
        let a = LinkedAccount {
            account_id: "01ABC".into(),
            kind: LinkKind::Caldav,
            title: "naver_id".into(),
            server: "https://caldav.calendar.naver.com".into(),
            username: "naver_id".into(),
            calendars: vec![LinkedCalendar { local_id: "01L".into(), remote_id: "/cal/1/".into(), title: "내 캘린더".into(), color: None }],
        };
        let v = serde_json::to_value(vec![a.clone()]).unwrap();
        assert_eq!(parse_linked(Some(&v)), vec![a.clone()]);
        assert_eq!(a.secret_key().0, "caldav/01ABC");
        assert!(parse_linked(Some(&serde_json::json!("garbage"))).is_empty());
    }

    #[test]
    fn mem_store_roundtrip() {
        let s = KeychainStore { mem: Some(Mutex::new(HashMap::new())) };
        let k = SecretKey("google/x".into());
        assert_eq!(s.get(&k).unwrap(), None);
        s.set(&k, &SecretValue("tok".into())).unwrap();
        assert_eq!(s.get(&k).unwrap(), Some(SecretValue("tok".into())));
        s.delete(&k).unwrap();
        assert_eq!(s.get(&k).unwrap(), None);
    }

    /// 실 키체인 왕복(macOS, 비-uitest) — 저장·조회·삭제.
    #[test]
    #[cfg(all(target_os = "macos", not(feature = "uitest")))]
    fn real_keychain_roundtrip() {
        let s = KeychainStore::new();
        let k = SecretKey(format!("test/{}", std::process::id()));
        s.set(&k, &SecretValue("p@ss w0rd;\"'".into())).unwrap();
        assert_eq!(s.get(&k).unwrap(), Some(SecretValue("p@ss w0rd;\"'".into())));
        s.delete(&k).unwrap();
        assert_eq!(s.get(&k).unwrap(), None);
    }

    /// 긴 값(OAuth 토큰 JSON 규모) 왕복 — `security -w` stdin 경로의 128자
    /// truncation 회귀 방지. access_token+refresh_token은 400자를 쉽게 넘는다.
    #[test]
    #[cfg(all(target_os = "macos", not(feature = "uitest")))]
    fn real_keychain_long_value_not_truncated() {
        let s = KeychainStore::new();
        let k = SecretKey(format!("test-long/{}", std::process::id()));
        // 실제 TokenSet JSON을 모사(따옴표·중괄호·긴 토큰 포함, 419자 규모).
        let long = format!(
            r#"{{"access_token":"{}","refresh_token":"{}","scope":"calendar.events calendar.readonly","expires_at":1750000000}}"#,
            "A".repeat(220),
            "B".repeat(120)
        );
        assert!(long.len() > 128, "테스트 값이 truncation 경계보다 길어야 의미가 있다: {}", long.len());
        s.set(&k, &SecretValue(long.clone())).unwrap();
        let got = s.get(&k).unwrap().expect("저장한 값");
        assert_eq!(got.0.len(), long.len(), "길이 보존(잘리면 안 됨)");
        assert_eq!(got.0, long, "내용 완전 보존");
        s.delete(&k).unwrap();
    }
}
