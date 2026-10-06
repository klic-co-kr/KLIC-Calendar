//! HTTP transport port (PRD §9.4 — Phase 1).
//!
//! provider가 HTTP client를 직접 생성하면 프록시가 우회된다 (PRD §9.4).
//! 레거시 `proxy.js`는 프록시 URL을 1회 결정해 3개 HTTP 엔진에 주입해
//! 회사망 ETIMEDOUT을 해결했고, ICS 구독은 이 주입을 빠뜨려 회사 프록시
//! 환경에서 실패하는 갭이 관측됐다 (계약 문서 §0.4 [갭]) — 모든 provider가
//! 주입받은 transport만 쓰게 강제하는 것이 이 port의 존재 이유다.
//!
//! 구현체는 이 crate에 없다 — adapter가 reqwest 등으로 구현하고
//! application이 결정 우선순위(수동 설정 > OS/PAC 자동 탐지 > DIRECT,
//! 레거시 규격 준거)에 따라 [`TransportOptions`]를 만들어 주입한다.
//! 프록시 credential은 OS Secure Store에 보관한다 (PRD §16.1).

use crate::error::ProviderResult;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// transport가 허용하는 HTTP 메서드.
///
/// CalDAV adapter가 `REPORT`·`PROPFIND`를 쓴다 (계약 문서 §4.2) — 일반
/// REST 메서드만 두면 CalDAV가 transport를 우회하게 되므로 DAV 메서드를
/// 포함한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    /// CalDAV calendar-query/multiget (계약 문서 §4.3).
    Report,
    /// WebDAV discovery (계약 문서 §4.2).
    Propfind,
}

impl HttpMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            HttpMethod::Get => "GET",
            HttpMethod::Post => "POST",
            HttpMethod::Put => "PUT",
            HttpMethod::Patch => "PATCH",
            HttpMethod::Delete => "DELETE",
            HttpMethod::Head => "HEAD",
            HttpMethod::Report => "REPORT",
            HttpMethod::Propfind => "PROPFIND",
        }
    }
}

/// transport 실행 단위 요청.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    /// 요청 헤더 (인증 토큰 포함). transport 구현체는 헤더를 로그에
    /// 평문으로 남기지 않는다 (PRD §16.3 Logging).
    pub headers: Vec<(String, String)>,
    /// 요청 본문 (CalDAV REPORT/PROPFIND의 XML 등).
    pub body: Option<Vec<u8>>,
    /// 요청별 타임아웃. `None`이면 transport 기본값을 쓴다. 레거시 관측값:
    /// ICS 15초, CalDAV 60초, 프록시 연결 테스트 8초 (계약 문서 §0.4/§4.5/
    /// §5.5) — 초과 시 [`crate::error::ProviderError::Timeout`].
    pub timeout: Option<Duration>,
}

/// transport 실행 결과.
///
/// 상태코드 → [`crate::error::ProviderError`] 정규화는 transport가 아니라
/// provider adapter가 한다 (PRD §9.3, §27 — transport는 HTTP 사실만
/// 전달한다).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// `Retry-After` 헤더(초 단위) 해석 — 429 →
    /// [`crate::error::ProviderError::RateLimited`] 정규화 시 쓴다
    /// (계약 문서 §0.3: Notion Retry-After 준수 관측).
    pub fn retry_after(&self) -> Option<Duration> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("retry-after"))
            .and_then(|(_, v)| v.trim().parse::<u64>().ok())
            .map(Duration::from_secs)
    }
}

/// 프록시 결정 출처 — 상태로 노출해 진단 가능하게 한다 (PRD §9.4,
/// 레거시 proxy.js:178-180 관측).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProxySource {
    /// 설정 > 프록시 수동 값.
    Manual,
    /// OS/PAC 자동 탐지.
    System,
    /// 프록시 미사용(직접 연결) — 이 경우 transport는 아무 변경도 하지
    /// 않는다 (proxy.js:157-163 관측).
    Direct,
}

/// transport 구성. application이 결정 우선순위(수동 > 자동 > DIRECT,
/// 수동 값이 비어 있으면 자동 감지 폴백 — proxy.js:101-107 관측)에 따라
/// 만들어 주입한다.
///
/// 환경변수(`HTTPS_PROXY` 등)는 결정 '소스'로 읽지 않는다 — 수동 설정값이
/// env로 오염되어 수동을 지워도 되살아나는 leak이 생긴다 (proxy.js:29-32
/// 관측). env는 적용 시 쓰기 전용이다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransportOptions {
    /// 프록시 URL. `None`이면 DIRECT.
    pub proxy_url: Option<String>,
    pub proxy_source: ProxySource,
    /// 요청별 타임아웃 미지정 시 기본값.
    pub default_timeout: Duration,
}

/// 프록시·타임아웃이 주입되는 HTTP 전송 port (PRD §9.4).
///
/// provider·integrations는 자체 HTTP client를 생성하지 않고 이 trait만
/// 쓴다. 구현체는 adapter crate가 담당하며 이 crate에는 없다.
#[async_trait]
pub trait HttpTransport: Send + Sync {
    async fn execute(&self, request: HttpRequest) -> ProviderResult<HttpResponse>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_roundtrip_through_json() {
        let o = TransportOptions {
            proxy_url: Some("http://proxy.corp:8080".to_string()),
            proxy_source: ProxySource::Manual,
            default_timeout: Duration::from_secs(30),
        };
        let json = serde_json::to_string(&o).expect("serialize");
        let back: TransportOptions = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(o, back);
    }

    #[test]
    fn retry_after_is_parsed_case_insensitively() {
        let r = HttpResponse {
            status: 429,
            headers: vec![("retry-after".to_string(), " 30 ".to_string())],
            body: Vec::new(),
        };
        assert_eq!(r.retry_after(), Some(Duration::from_secs(30)));

        let r = HttpResponse {
            status: 200,
            headers: vec![("Retry-After".to_string(), "not-a-number".to_string())],
            body: Vec::new(),
        };
        assert_eq!(r.retry_after(), None);
    }

    #[test]
    fn dav_methods_render_uppercase() {
        assert_eq!(HttpMethod::Report.as_str(), "REPORT");
        assert_eq!(HttpMethod::Propfind.as_str(), "PROPFIND");
    }
}
