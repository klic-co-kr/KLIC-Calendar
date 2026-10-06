//! 인물 사진 아바타 저장소(생활 대시보드 증분) — 스키마 변경 없이 파일 존재
//! 여부로만 동작한다. `{data_dir}/life-avatars/{person_id}.{ext}` 한 장이
//! 아바타고, 웹뷰에는 노트 첨부([`crate::note_render`])와 같은 asset handler
//! 경로 `/life-avatars/…`로 나간다(노트 id 검증과 같은 ULID 형식 검증으로
//! 경로 탐색을 막는다).
//!
//! - 저장: rfd 파일 선택 → 바이트 복사(상한 5MB). 확장자 바뀌면 옛 파일을
//!   지워 한 사람이 항상 한 장만 갖게 한다.
//! - 삭제: 파일 제거(행 편집 팝오버의 "사진 삭제").
//! - 새로고침: `ui.life_avatar_ver` 단조 카운터 bump — img src의 `?v=`가
//!   바뀌며 웹뷰 캐시까지 갱신된다.

use std::path::{Path, PathBuf};

/// 웹뷰 URL 접두(asset handler 이름과 같다).
pub const URL_PREFIX: &str = "/life-avatars/";
/// 아바타 1장 최대 크기(바이트).
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;
/// 받는 이미지 확장자(소문자 기준) — serve 검증과 같은 목록.
const EXTS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

/// PersonId(ULID 26자, Crockford base32) 형식 — 노트 id와 같은 규칙.
fn valid_person_id(id: &str) -> bool {
    id.len() == 26 && id.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
}

fn ext_of(name: &str) -> Option<String> {
    let e = name.rsplit('.').next()?;
    (e != name && !e.is_empty()).then(|| e.to_ascii_lowercase())
}

fn is_image_ext(e: &str) -> bool {
    EXTS.contains(&e)
}

// ---------------------------------------------------------------------------
// 저장소(root 주입형 — 테스트는 tempdir로)
// ---------------------------------------------------------------------------

fn find_in(root: &Path, person_id: &str) -> Option<String> {
    if !valid_person_id(person_id) {
        return None;
    }
    EXTS.iter().find(|e| root.join(format!("{person_id}.{e}")).is_file()).map(|e| e.to_string())
}

fn save_in(root: &Path, person_id: &str, src: &Path) -> Result<String, String> {
    if !valid_person_id(person_id) {
        return Err("인물 id 오류".into());
    }
    let meta = std::fs::metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
    if !meta.is_file() {
        return Err("폴더는 사진으로 쓸 수 없습니다".into());
    }
    if meta.len() > MAX_BYTES {
        return Err(format!("사진이 너무 큽니다(최대 {}MB)", MAX_BYTES / 1024 / 1024));
    }
    let Some(ext) = src.file_name().and_then(|n| n.to_str()).and_then(ext_of) else {
        return Err("이미지 파일이 아닙니다(png · jpg · webp · gif)".into());
    };
    if !is_image_ext(&ext) {
        return Err("이미지 파일이 아닙니다(png · jpg · webp · gif)".into());
    }
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    // 확장자가 달라지면 옛 파일을 지운다 — 한 사람은 항상 한 장.
    if let Some(old) = find_in(root, person_id) {
        if old != ext {
            let _ = std::fs::remove_file(root.join(format!("{person_id}.{old}")));
        }
    }
    std::fs::copy(src, root.join(format!("{person_id}.{ext}"))).map_err(|e| e.to_string())?;
    Ok(ext)
}

fn remove_in(root: &Path, person_id: &str) -> Result<(), String> {
    if !valid_person_id(person_id) {
        return Err("인물 id 오류".into());
    }
    match find_in(root, person_id) {
        Some(ext) => std::fs::remove_file(root.join(format!("{person_id}.{ext}"))).map_err(|e| e.to_string()),
        None => Ok(()), // 없으면 삭제 완료와 같다(멱등)
    }
}

fn root() -> PathBuf {
    crate::context::data_dir_current().join("life-avatars")
}

/// 아바타 확장자 — 있으면 Some(확장자), 없으면 None(첫글자 타일 폴백).
pub fn find(person_id: &str) -> Option<String> {
    find_in(&root(), person_id)
}

/// 선택한 파일을 아바타로 복사 — 반환은 저장된 확장자.
pub fn save(person_id: &str, src: &Path) -> Result<String, String> {
    save_in(&root(), person_id, src)
}

/// 아바타 삭제(없어도 성공 — 멱등).
pub fn remove(person_id: &str) -> Result<(), String> {
    remove_in(&root(), person_id)
}

/// 웹뷰 img src — `?v=`는 캐시 무효화(버전 카운터).
pub fn url(person_id: &str, ext: &str, ver: u64) -> String {
    format!("{URL_PREFIX}{person_id}.{ext}?v={ver}")
}

/// `/life-avatars/{id}.{ext}`(쿼리 무시) → (바이트, MIME). 검증 실패·없음은 None.
pub fn serve_in(root: &Path, path: &str) -> Option<(Vec<u8>, &'static str)> {
    let rest = path.strip_prefix(URL_PREFIX).or_else(|| path.strip_prefix(&URL_PREFIX[1..]))?;
    let rest = rest.split(['?', '#']).next()?;
    let (id, file_ext) = rest.split_once('.')?;
    if !valid_person_id(id) || !is_image_ext(file_ext) {
        return None;
    }
    let bytes = std::fs::read(root.join(format!("{id}.{file_ext}"))).ok()?;
    // note_render::mime은 파일명(확장자 포함)을 받는다 — 점을 붙여 부른다.
    Some((bytes, crate::note_render::mime(&format!("a.{file_ext}"))))
}

/// 웹뷰 `/life-avatars/…` 응답 훅 — 루트 컴포넌트에서 1회(첨부 handler와 같은 계약).
pub fn use_avatar_handler() {
    dioxus::desktop::use_asset_handler("life-avatars", |req, responder| {
        use dioxus::desktop::wry::http::Response;
        let resp = match serve_in(&root(), req.uri().path()) {
            Some((bytes, mime)) => Response::builder()
                .header("Content-Type", mime)
                .header("Content-Security-Policy", "default-src 'none'; img-src 'self'")
                .header("X-Content-Type-Options", "nosniff")
                .body(std::borrow::Cow::Owned(bytes)),
            None => Response::builder().status(404).body(std::borrow::Cow::Borrowed(&b""[..])),
        };
        if let Ok(r) = resp {
            responder.respond(r);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "01J9ZZZZZZZZZZZZZZZZZZZZZZ";

    #[test]
    fn id_형식은_ulid_26자만_받는다() {
        assert!(valid_person_id(ID));
        assert!(!valid_person_id("short"));
        assert!(!valid_person_id("../etc"));
        assert!(!valid_person_id(&format!("{ID}.png")));
    }

    #[test]
    fn 저장_조회_삭제_왕복() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let src = root.join("in.png");
        std::fs::write(&src, b"PNG").unwrap();
        assert_eq!(find_in(root, ID), None, "저장 전 없음");
        assert_eq!(save_in(root, ID, &src).unwrap(), "png");
        assert_eq!(find_in(root, ID), Some("png".into()));
        // 확장자 교체 — 옛 png는 지워지고 webp만 남는다.
        let src2 = root.join("in.webp");
        std::fs::write(&src2, b"WEBP").unwrap();
        assert_eq!(save_in(root, ID, &src2).unwrap(), "webp");
        assert_eq!(find_in(root, ID), Some("webp".into()));
        assert!(!root.join(format!("{ID}.png")).exists(), "옛 확장자 제거");
        // 삭제 — 멱등(없어도 성공).
        remove_in(root, ID).unwrap();
        remove_in(root, ID).unwrap();
        assert_eq!(find_in(root, ID), None);
    }

    #[test]
    fn 크기_상한과_이미지_확장자만_받는다() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let big = root.join("big.png");
        std::fs::write(&big, vec![0u8; MAX_BYTES as usize + 1]).unwrap();
        assert!(save_in(root, ID, &big).is_err(), "5MB 초과 거부");
        let txt = root.join("a.txt");
        std::fs::write(&txt, b"x").unwrap();
        assert!(save_in(root, ID, &txt).is_err(), "텍스트 거부");
        assert!(save_in(root, "../evil", &txt).is_err(), "id 형식 거부");
    }

    #[test]
    fn serve는_쿼리를_무시하고_탐색을_막는다() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let src = root.join("in.jpg");
        std::fs::write(&src, b"JPG").unwrap();
        save_in(root, ID, &src).unwrap();
        let (bytes, mime) = serve_in(root, &format!("{URL_PREFIX}{ID}.jpg?v=3")).unwrap();
        assert_eq!((bytes.as_slice(), mime), (b"JPG".as_slice(), "image/jpeg"));
        assert!(serve_in(root, &format!("{URL_PREFIX}short.jpg")).is_none(), "id 형식");
        assert!(serve_in(root, &format!("{URL_PREFIX}{ID}.html")).is_none(), "확장자 화이트리스트");
        assert!(serve_in(root, &format!("{URL_PREFIX}..%2F{x}.jpg", x = ID)).is_none());
        assert_eq!(url(ID, "jpg", 7), format!("/life-avatars/{ID}.jpg?v=7"));
    }
}
