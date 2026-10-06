//! Secure store port — 토큰·시크릿 저장 경계 (PRD §16.1·§16.2·§24
//! ports/secure_store.rs). **trait만 정의한다** — 구현은 platform 계층이
//! 소유하고(Windows Credential Manager/DPAPI, macOS Keychain — §16.2),
//! app composition root가 주입한다. application은 이 port를 통해서만
//! 시크릿에 접근하며 평문 파일 저장은 §16.1 위반이다.

use crate::error::AppResult;

/// secure-store 키 — 멱등 키 규약 `"provider/account_id"` (PRD §16.5:
/// 쓰기는 덮어쓰기로 멱등, 잠금 순서는 항상 Secure Store → SQLite).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SecretKey(pub String);

/// 저장 값(토큰·app password·private feed URL credential 등 §16.1 목록).
///
/// v1 판정 기록: zeroize-on-drop 같은 메모리 위생은 platform 구현 몫으로
/// 남긴다 — 이 port는 "저장 경계의 존재"가 계약이고, 값 수명은 app이
/// 결정한다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretValue(pub String);

/// 시크릿 저장 경계 (§16.1 저장 금지 목록의 유일한 합법적 창고).
pub trait SecureStore: Send + Sync {
    /// 키 조회. 없으면 `None`.
    fn get(&self, key: &SecretKey) -> AppResult<Option<SecretValue>>;

    /// 키 저장 — 이미 있으면 덮어쓴다(멱등, §16.5).
    fn set(&self, key: &SecretKey, value: &SecretValue) -> AppResult<()>;

    /// 키 삭제. 없어도 성공(멱등).
    fn delete(&self, key: &SecretKey) -> AppResult<()>;
}
