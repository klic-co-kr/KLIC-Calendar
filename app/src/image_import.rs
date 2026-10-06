//! 외부 이미지 주소(http·https) → 노트 첨부로 내려받기.
//!
//! 링크로 두면 원본이 사라질 때 깨지고, 노트를 열 때마다 외부 서버에 요청이 나간다
//! (추적·출처 노출). 그래서 외부 이미지는 한 번 내려받아 첨부로 저장하고 본문 주소를
//! 첨부 경로로 바꾼다. SVG(스크립트 가능)·이미지가 아닌 응답·거대 파일은 받지 않는다.

use std::time::Duration;

use provider_api::{HttpMethod, HttpRequest, HttpTransport};

const MAX_URL: usize = 2048;
/// 가져오기 상한 — 붙여넣기 이미지와 같은 상한을 쓰되 transport 응답 상한(16MB) 안쪽.
const MAX_IMPORT_BYTES: usize = 15 * 1024 * 1024;

/// 가져올 수 있는 주소인가 — http(s)만. 사설망·로컬 주소도 허용한다(내 PC의 앱이 내 노트의 이미지를
/// 받는 것이고, 응답은 이미지 형식 검증을 통과한 것만 저장한다). 공백·제어문자·따옴표 등은 거부.
pub fn is_importable_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")) else { return false };
    if url.len() > MAX_URL || url.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '\'' | '`')) {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty()
}

/// 응답 Content-Type → 확장자. 허용 이미지(붙여넣기와 같은 4종)만 — SVG 등은 None.
pub fn ext_for_mime(content_type: &str) -> Option<&'static str> {
    match content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/svg+xml" => Some("svg"),
        _ => None,
    }
}

/// 본문 앞 바이트로 형식을 확인한다 — 서버가 Content-Type을 거짓으로 줘도 이미지만 저장.
pub fn sniff_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else if looks_like_svg(bytes) {
        Some("svg")
    } else {
        None
    }
}

/// SVG 판정 — BOM·공백·XML 선언·주석 뒤 앞부분(2KB)에 `<svg`가 있는 텍스트. 표시는 `<img>`라 내부
/// 스크립트는 실행되지 않고, 첨부 서버가 `default-src 'none'` CSP로 응답해 직접 열어도 막힌다.
fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(2048)];
    let Ok(text) = std::str::from_utf8(head).or_else(|e| std::str::from_utf8(&head[..e.valid_up_to()])) else { return false };
    let t = text.trim_start_matches('\u{feff}').trim_start();
    (t.starts_with("<svg") || t.starts_with("<?xml") || t.starts_with("<!--") || t.starts_with("<!DOCTYPE svg")) && t.to_ascii_lowercase().contains("<svg")
}

/// 주소의 마지막 경로 조각 → 저장 파일명(확장자는 sniff 결과로 교체). 비면 시각 이름.
pub fn file_name_for(url: &str, ext: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or("");
    let last = path.rsplit('/').next().unwrap_or("");
    let stem = last.rsplit_once('.').map_or(last, |(s, _)| s);
    let stem: String = stem.chars().filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' ')).take(60).collect();
    if stem.trim().is_empty() {
        format!("가져온-이미지-{}.{ext}", application::chrono::Local::now().format("%Y%m%d-%H%M%S"))
    } else {
        format!("{stem}.{ext}")
    }
}

/// 내려받아 `note_id` 첨부로 저장 — 반환은 저장된 파일명. 블로킹(스레드에서 호출).
pub fn import(note_id: &str, url: &str) -> Result<String, String> {
    if !is_importable_url(url) {
        return Err("지원하지 않는 주소입니다(http·https만)".into());
    }
    // 프록시 결정은 앱 공용 경로(수동 설정 > 시스템 탐지 > DIRECT)를 따른다 — 클라이언트가 우회하지 않게.
    let transport = provider_ics::UreqTransport::new(&crate::net::options(Duration::from_secs(20)));
    let req = HttpRequest {
        method: HttpMethod::Get,
        url: url.to_string(),
        headers: vec![("Accept".into(), "image/png, image/jpeg, image/gif, image/webp".into()), ("User-Agent".into(), "PlanCalendar/1.0".into())],
        body: None,
        timeout: Some(Duration::from_secs(20)),
    };
    let resp = application::executor::block_on(transport.execute(req)).map_err(|e| format!("받지 못했습니다({e:?})"))?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("서버 응답 {}", resp.status));
    }
    if resp.body.is_empty() || resp.body.len() > MAX_IMPORT_BYTES {
        return Err("이미지 크기가 맞지 않습니다(최대 15MB)".into());
    }
    let header_ext = resp.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-type")).and_then(|(_, v)| ext_for_mime(v));
    let ext = sniff_ext(&resp.body).ok_or("PNG·JPEG·GIF·WebP·SVG 이미지가 아닙니다")?;
    if header_ext.is_none() {
        // 형식이 맞아도 Content-Type이 이미지가 아니면(HTML 오류 페이지 위장 등) 받지 않는다.
        return Err("이미지가 아닌 응답입니다".into());
    }
    crate::note_render::save_bytes(note_id, &file_name_for(url, ext), &resp.body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_https_모두_허용하고_이상한_주소만_거부() {
        assert!(is_importable_url("https://example.com/a.png"));
        assert!(is_importable_url("http://example.com/a.png"));
        assert!(is_importable_url("http://localhost:8080/a.png"));
        assert!(is_importable_url("http://192.168.0.5/a.png"));
        assert!(is_importable_url("https://intranet/a.png"));
        assert!(is_importable_url("http://[::1]/a.png"));
        assert!(!is_importable_url("ftp://example.com/a.png"));
        assert!(!is_importable_url("javascript:alert(1)"));
        assert!(!is_importable_url("http:///a.png"));
        assert!(!is_importable_url("https://example.com/a b.png"));
        assert!(!is_importable_url("data:image/png;base64,AAAA"));
    }

    #[test]
    fn 형식은_매직바이트로_판정한다() {
        assert_eq!(sniff_ext(b"\x89PNG\r\n\x1a\nxxxx"), Some("png"));
        assert_eq!(sniff_ext(b"\xff\xd8\xff\xe0"), Some("jpg"));
        assert_eq!(sniff_ext(b"GIF89a.."), Some("gif"));
        assert_eq!(sniff_ext(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(sniff_ext(b"<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"), Some("svg"));
        assert_eq!(sniff_ext("\u{feff}<?xml version=\"1.0\"?>\n<svg></svg>".as_bytes()), Some("svg"));
        assert_eq!(sniff_ext(b"<html><body><svg></svg></body></html>"), None, "HTML은 SVG가 아니다");
        assert_eq!(sniff_ext(b"<html>"), None);
    }

    #[test]
    fn mime_허용은_다섯_종류뿐() {
        assert_eq!(ext_for_mime("image/png"), Some("png"));
        assert_eq!(ext_for_mime("Image/JPEG; charset=x"), Some("jpg"));
        assert_eq!(ext_for_mime("image/svg+xml"), Some("svg"));
        assert_eq!(ext_for_mime("text/html"), None);
    }

    #[test]
    fn 파일명은_주소에서_정리한다() {
        assert_eq!(file_name_for("https://x.y/img/photo.final.png?v=2", "png"), "photofinal.png");
        assert_eq!(file_name_for("https://x.y/a/b%20c.jpg", "jpg"), "b20c.jpg");
        assert!(file_name_for("https://x.y/", "png").starts_with("가져온-이미지-"));
        assert_eq!(file_name_for("https://x.y/../../etc", "png"), "etc.png");
    }
}
