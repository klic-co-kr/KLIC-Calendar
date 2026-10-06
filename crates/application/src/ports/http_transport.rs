//! HTTP transport 조립 port (PRD §9.4, §24 ports/http_transport.rs).
//!
//! provider·integrations는 [`provider_api::HttpTransport`]만 쓴다 —
//! provider가 client를 직접 생성하면 프록시가 우회된다(§9.4, 레거시
//! proxy.js가 3개 HTTP 엔진에 주입해 해결한 회사망 ETIMEDOUT 사고의
//! 재발 방지). 이 모듈은 transport의 **결정 우선순위**만 application이
//! 소유한다:
//!
//! > 수동 설정 > OS/PAC 자동 탐지 > DIRECT (수동 값이 비어 있으면 자동
//! > 감지로 폴백 — 레거시 proxy.js:101-107 규격 준거)
//!
//! 실제 client(ureq agent 등) 구성은 app composition root가
//! [`TransportConfigSource`]를 구현한 뒤 [`resolve_transport_options`]의
//! 결과로 만들어 provider에 주입한다. 환경변수(`HTTPS_PROXY`)는 결정
//! '소스'로 읽지 않는다 — 적용 시 쓰기 전용(proxy.js:29-32 관측).

use std::time::Duration;

use provider_api::{ProxySource, TransportOptions};

use crate::error::AppResult;

/// 프록시 결정 재료 공급 경계 — app 구현(수동 값은 settings에서, 시스템
/// 값은 OS/PAC 탐지에서).
pub trait TransportConfigSource: Send + Sync {
    /// 설정 > 프록시 수동 값. 미설정이면 `None`.
    fn manual_proxy_url(&self) -> Option<String>;

    /// OS/PAC 자동 탐지 값. 실패·미탐지면 `None`.
    fn system_proxy_url(&self) -> Option<String>;
}

/// 결정 우선순위를 적용해 transport 구성을 만든다 (§9.4).
///
/// 공백만 있는 수동 값은 "미설정"으로 취급한다 — 빈 값이 프록시 URL로
/// 주입되면 client 구성 단계에서 오류로 전락한다(레거시 폴백 규격).
pub fn resolve_transport_options(
    source: &dyn TransportConfigSource,
    default_timeout: Duration,
) -> TransportOptions {
    fn usable(url: Option<String>) -> Option<String> {
        url.map(|u| u.trim().to_string()).filter(|u| !u.is_empty())
    }

    if let Some(url) = usable(source.manual_proxy_url()) {
        TransportOptions {
            proxy_url: Some(url),
            proxy_source: ProxySource::Manual,
            default_timeout,
        }
    } else if let Some(url) = usable(source.system_proxy_url()) {
        TransportOptions {
            proxy_url: Some(url),
            proxy_source: ProxySource::System,
            default_timeout,
        }
    } else {
        TransportOptions { proxy_url: None, proxy_source: ProxySource::Direct, default_timeout }
    }
}

/// transport 조립 경계 — app이 구성한 transport 인스턴스를 공급한다.
/// application은 transport를 호출하지 않는다(호출은 provider 몫) — 이
/// trait은 "provider에 무엇이 주입됐는가"를 port로 고정하는 조립 선언이다.
pub trait HttpTransportAssembly: Send + Sync {
    /// 조립이 끝난 transport를 공급한다. `Err`는 조립 실패(프록시 URL
    /// 파싱 실패 등)다.
    fn transport(&self) -> AppResult<std::sync::Arc<dyn provider_api::HttpTransport>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed {
        manual: Option<String>,
        system: Option<String>,
    }

    impl TransportConfigSource for Fixed {
        fn manual_proxy_url(&self) -> Option<String> {
            self.manual.clone()
        }

        fn system_proxy_url(&self) -> Option<String> {
            self.system.clone()
        }
    }

    fn resolve(manual: Option<&str>, system: Option<&str>) -> TransportOptions {
        resolve_transport_options(
            &Fixed {
                manual: manual.map(str::to_string),
                system: system.map(str::to_string),
            },
            Duration::from_secs(15),
        )
    }

    #[test]
    fn 수동이_최우선이다() {
        let o = resolve(Some("http://manual:8080"), Some("http://system:3128"));
        assert_eq!(o.proxy_url.as_deref(), Some("http://manual:8080"));
        assert_eq!(o.proxy_source, ProxySource::Manual);
    }

    #[test]
    fn 수동이_비면_자동으로_폴백한다() {
        let o = resolve(None, Some("http://system:3128"));
        assert_eq!(o.proxy_source, ProxySource::System);
    }

    #[test]
    fn 공백_manual은_미설정이다() {
        let o = resolve(Some("   "), Some("http://system:3128"));
        assert_eq!(o.proxy_source, ProxySource::System);
    }

    #[test]
    fn 둘_다_없으면_direct다() {
        let o = resolve(None, None);
        assert_eq!(o.proxy_url, None);
        assert_eq!(o.proxy_source, ProxySource::Direct);
        assert_eq!(o.default_timeout, Duration::from_secs(15));
    }
}
