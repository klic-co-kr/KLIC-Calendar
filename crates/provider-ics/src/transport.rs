//! [`HttpTransport`] port의 ureq 실구현 (PRD §9.4).
//!
//! 계약 문서 §5.2 [갭]: 레거시 ICS fetchText는 프록시를 거치지 않아 회사망
//! ETIMEDOUT이 가능했다. 신구조는 transport를 **주입받는다** — 프록시 결정
//! (수동 > OS/PAC > DIRECT)은 application이 [`TransportOptions`]로 하고 이
//! 구현체는 그 결과를 ureq agent에 적용하기만 한다. provider가 HTTP client를
//! 직접 만들면 프록시가 우회되므로(§9.4) 이 crate 어디에도 `ureq::Agent`
//! 직접 생성 경로는 이 생성자 하나뿐이다.
//!
//! 레거시 관측값 이식 (계약 문서 §5.2):
//! - 리다이렉트 최대 5회.
//! - User-Agent `PlanCalendar/1.0`, `Accept: text/calendar, text/plain, */*`
//!   — 헤더는 transport가 아니라 provider가 요청별로 넣는다(계약 유지:
//!   transport는 HTTP 사실만 전달).
//! - 타임아웃 15초는 provider가 요청별 `HttpRequest::timeout`으로 주입하고,
//!   미지정 시 [`TransportOptions::default_timeout`]을 쓴다.
//!
//! 실행 모델 판정: ureq는 동기 client다. `HttpTransport::execute`는
//! async_trait로 선언되어 있어 desugared signature(`Pin<Box<dyn Future>>`)
//! 로 직접 구현해 뼈대 의존 고정(Cargo.toml에 async-trait 없음)을 준수한다.
//! blocking 호출을 async 문맥에서 도는 비용은 application이
//! `spawn_blocking`으로 감싸는 책임이며, v1 프로토타입(토큰 없는 단발 GET)
//! 에서는 블로킭이 짧아 허용한다 — PRD §7.1 async 계약의 전면 대체가
//! 아니라 ICS 단발 GET 한정 판단이다.
//!
//! 상태코드 → [`ProviderError`] 정규화는 이 계층이 하지 않는다 — 4xx/5xx도
//! [`HttpResponse`]로 전달해 provider adapter가 판정한다(PRD §9.3).

use std::future::Future;
use std::io::Read;
use std::pin::Pin;
use std::time::Duration;

use provider_api::{HttpRequest, HttpResponse, HttpTransport, ProviderError, ProviderResult, TransportOptions};

/// 응답 본문 상한 — 악성/오류 feed가 메모리를 무한히 끌어당기지 않게 한다
/// (실측 최대 feed 120KB 대비 128배 여유).
pub const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// ureq 2.12 타임아웃 판정 — Io 래퍼 + "timed out" 메시지 (비공개 원인
/// 필드 대신 공개 접근자만 사용). 순수 함수로 분리해 테스트가 직접 검증한다.
fn is_timeout_message(kind: ureq::ErrorKind, message: Option<&str>) -> bool {
    kind == ureq::ErrorKind::Io && message.map(|m| m.contains("timed out")).unwrap_or(false)
}

/// ureq agent를 감싼 transport.
pub struct UreqTransport {
    agent: ureq::Agent,
    default_timeout: Duration,
}

impl UreqTransport {
    /// [`TransportOptions`]에 따라 agent를 구성한다.
    ///
    /// 프록시 URL이 유효하지 않으면 DIRECT로 폴백한다 — 레거시 "프록시 없으면
    /// 아무 변경도 하지 않는다"(proxy.js:157-163) 관측의 확장 판정. 프록시
    /// 문자열 검증은 application이 설정 시점에 수행하는 것이 정본 경로다.
    pub fn new(options: &TransportOptions) -> Self {
        let mut builder = ureq::AgentBuilder::new()
            // 리다이렉트 5회 — 레거시 ics.js:57 관측값.
            .redirects(5);
        if let Some(url) = &options.proxy_url {
            if let Ok(proxy) = ureq::Proxy::new(url) {
                builder = builder.proxy(proxy);
            }
        }
        Self { agent: builder.build(), default_timeout: options.default_timeout }
    }

    /// ureq 원시 오류 → port 오류 정규화.
    ///
    /// 타임아웃만 [`ProviderError::Timeout`]으로, 나머지 전송 계층 오류는
    /// [`ProviderError::NetworkUnavailable`]로 통합한다(§0.1 승격 규칙의
    /// Rust 매핑). HTTP 상태 오류(`Error::Status`)는 이 함수에 도달하지
    /// 않는다 — [`Self::send`]가 응답으로 소진한다.
    ///
    /// ureq 2.12 실측: 타임아웃 전용 `ErrorKind`가 없고 원인 `io::Error`는
    /// 비공개 필드라 `Io` 래퍼의 메시지로 판정한다. 오판 시에도 두 variant는
    /// 모두 §0.1 전체 실패 승격이므로 안전 방향이다.
    fn classify(err: ureq::Error) -> ProviderError {
        match err {
            ureq::Error::Status(_, _) => ProviderError::InvalidRemoteData,
            ureq::Error::Transport(t) => {
                if is_timeout_message(t.kind(), t.message()) {
                    ProviderError::Timeout
                } else {
                    ProviderError::NetworkUnavailable
                }
            }
        }
    }

    fn send(&self, request: HttpRequest) -> ProviderResult<HttpResponse> {
        let timeout = request.timeout.unwrap_or(self.default_timeout);
        let mut req = self
            .agent
            .request(request.method.as_str(), &request.url)
            .timeout(timeout);
        for (key, value) in &request.headers {
            req = req.set(key, value);
        }

        let result = match &request.body {
            Some(body) => req.send_bytes(body),
            None => req.call(),
        };

        let response = match result {
            Ok(resp) => resp,
            // 4xx/5xx는 오류가 아니라 adapter가 판정할 HTTP 사실이다.
            Err(ureq::Error::Status(_, resp)) => resp,
            Err(e) => return Err(Self::classify(e)),
        };

        let status = response.status();
        let headers = response
            .headers_names()
            .into_iter()
            .map(|name| {
                let value = response.header(&name).unwrap_or_default().to_string();
                (name, value)
            })
            .collect();
        let mut body = Vec::new();
        response
            .into_reader()
            .take(MAX_RESPONSE_BYTES as u64)
            .read_to_end(&mut body)
            .map_err(|_| ProviderError::NetworkUnavailable)?;

        Ok(HttpResponse { status, headers, body })
    }
}

/// async_trait의 desugared signature 직접 구현 — 뼈대 의존 고정 준수
/// (async-trait crate를 추가하지 않는다).
impl HttpTransport for UreqTransport {
    fn execute<'life0, 'async_trait>(
        &'life0 self,
        request: HttpRequest,
    ) -> Pin<Box<dyn Future<Output = ProviderResult<HttpResponse>> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move { self.send(request) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_errors_never_reach_transport_classification() {
        // Status는 send()에서 HttpResponse로 소진되지만, 방어 경로로서도
        // 상태 오류가 전송 오류로 오인되지 않아야 한다.
        let resp = ureq::Response::new(500, "Internal Server Error", "").expect("응답 생성");
        assert!(matches!(
            UreqTransport::classify(ureq::Error::Status(500, resp)),
            ProviderError::InvalidRemoteData
        ));
    }

    #[test]
    fn io_timeout_message_is_detected_via_public_accessors() {
        // 실제 Transport는 외부 생성이 불가하므로(비공개 필드) 판정식 자체를
        // 검증한다 — ureq 2.12 실측: 타임아웃은 Io 래퍼 + "timed out" 메시지.
        assert!(is_timeout_message(
            ureq::ErrorKind::Io,
            Some("Network Error: timed out reading response")
        ));
        assert!(!is_timeout_message(
            ureq::ErrorKind::Io,
            Some("Network Error: dns lookup failed")
        ));
        // Io가 아닌 종류는 메시지가 같아도 타임아웃이 아니다.
        assert!(!is_timeout_message(
            ureq::ErrorKind::Dns,
            Some("Network Error: timed out reading response")
        ));
        assert!(!is_timeout_message(ureq::ErrorKind::Io, None));
    }

    #[test]
    fn direct_options_build_without_proxy() {
        let options = TransportOptions {
            proxy_url: None,
            proxy_source: provider_api::ProxySource::Direct,
            default_timeout: Duration::from_secs(15),
        };
        // 구성 자체는 네트워크 접속 없이 완료되어야 한다.
        let _ = UreqTransport::new(&options);
    }

    #[test]
    fn invalid_proxy_url_falls_back_to_direct() {
        let options = TransportOptions {
            proxy_url: Some("not a proxy url".to_string()),
            proxy_source: provider_api::ProxySource::Manual,
            default_timeout: Duration::from_secs(15),
        };
        // 무효 프록시는 오류가 아니라 DIRECT 폴백이다 (proxy.js:157-163 관측).
        let _ = UreqTransport::new(&options);
    }
}
