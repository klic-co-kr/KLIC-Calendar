//! 앱 공용 HTTP 전송 구성 — 프록시 규약(§9.4)의 app 구현.
//!
//! 저장소 규약: 외부 HTTP는 `provider_api::HttpTransport`로만 내보내고, 프록시 결정은
//! application의 `resolve_transport_options`(수동 > 시스템 > DIRECT)에 맡긴다. 이 모듈은 그
//! 재료(수동 값은 설정 `proxyUrl`, 시스템 값은 macOS `scutil --proxy` 탐지)를 공급한다.
//! `image_import`와 `accounts::init`이 같은 경로를 쓴다 — 클라이언트가 프록시를 우회하지 않게.

use std::time::Duration;

use application::ports::http_transport::{resolve_transport_options, TransportConfigSource};
use provider_api::TransportOptions;

/// 설정 > 프록시 수동 값의 키. UI는 아직 없다(고급 — 백업 복원·설정 JSON으로 넣는다).
pub const KEY_PROXY_URL: &str = "proxyUrl";

/// 프록시 URL 검증 — http(s)·호스트·포트(u16). 나쁜 값은 None으로 흘려 DIRECT로
/// 조용히 빠지지 않게, 부르는 쪽이 크게 기록해야 한다(2차 검토: 조용한 우회 금지).
pub fn validate_proxy_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit_once('@').map(|(_, a)| a).unwrap_or(authority);
    let (host, port) = if authority.starts_with('[') {
        let close = authority.find(']')?;
        let host = &authority[..=close];
        let port = authority[close + 1..].strip_prefix(':')?;
        (host.to_string(), port.to_string())
    } else {
        authority.rsplit_once(':').map(|(h, p)| (h.to_string(), p.to_string()))?
    };
    if host.is_empty() || host.parse::<u16>().is_ok() {
        return None; // 포트 누락 판정에서 호스트만 남은 경우 제외
    }
    port.parse::<u16>().ok()?;
    let host = if host.starts_with('[') {
        host // 이미 브래킷 된 IPv6
    } else if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        if ip.is_ipv6() {
            format!("[{host}]") // 브래킷 없는 IPv6 — ureq가 거부한다
        } else {
            host
        }
    } else {
        host
    };
    Some(format!("{}//{host}:{port}", if url.starts_with("https") { "https:" } else { "http:" }))
}

/// `scutil --proxy` 출력에서 HTTPS(없으면 HTTP) 프록시를 읽어 URL로.
/// 순수 — 테스트 대상. 켜져 있지 않거나 호스트가 없으면 None.
pub fn parse_scutil_proxy(output: &str) -> Option<String> {
    let val = |key: &str| -> Option<String> {
        output.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case(key).then(|| v.trim().to_string()).filter(|v| !v.is_empty())
        })
    };
    for (enable, host_key, port_key) in
        [("HTTPSEnable", "HTTPSProxy", "HTTPSPort"), ("HTTPEnable", "HTTPProxy", "HTTPPort")]
    {
        if val(enable).as_deref() != Some("1") {
            continue;
        }
        let Some(host) = val(host_key) else { continue };
        let port = val(port_key).unwrap_or_else(|| "80".into());
        let candidate = if host.parse::<std::net::IpAddr>().map(|i| i.is_ipv6()).unwrap_or(false) {
            format!("http://[{host}]:{port}") // 브래킷 없는 IPv6 — 보정(2차 검토)
        } else {
            format!("http://{host}:{port}")
        };
        return validate_proxy_url(&candidate).or(Some(candidate).filter(|_| {
            // 검증 실패(포트 이상 등)는 조용히 DIRECT로 두지 않고 기록한다.
            crate::context::log(&format!("PROXY_INVALID scutil {host}:{port}"));
            false
        }));
    }
    None
}

/// 시스템 프록시 탐지 — macOS `scutil --proxy` 1회 실행 후 캐시. 실패·비macOS는 None.
fn system_proxy_url() -> Option<String> {
    static CACHE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| {
            if !cfg!(target_os = "macos") {
                return None;
            }
            let out = std::process::Command::new("scutil").arg("--proxy").output().ok()?;
            let text = String::from_utf8_lossy(&out.stdout);
            parse_scutil_proxy(&text)
        })
        .clone()
}

/// 수동 값(설정 `proxyUrl`) + 시스템 탐지로 결정을 만든다. 서비스가 살아 있을 때만 수동을 읽는다.
pub fn options(default_timeout: Duration) -> TransportOptions {
    let manual = crate::context::ctx()
        .service
        .dispatch(application::AppCommand::ReadSettings(vec![KEY_PROXY_URL.into()]))
        .ok()
        .and_then(|e| match e {
            application::CommandEffect::SettingsSnapshot(kv) => kv
                .into_iter()
                .find(|(k, _)| k == KEY_PROXY_URL)
                .and_then(|(_, v)| v)
                .and_then(|v| v.as_str().map(str::to_string)),
            _ => None,
        });
    Source { manual }.options(default_timeout)
}

/// 서비스 초기화 전(설정 읽기 불가) — 시스템 탐지만으로 결정한다.
pub fn options_system_only(default_timeout: Duration) -> TransportOptions {
    Source { manual: None }.options(default_timeout)
}

struct Source {
    manual: Option<String>,
}

impl TransportConfigSource for Source {
    fn manual_proxy_url(&self) -> Option<String> {
        self.manual.as_deref().and_then(|u| match validate_proxy_url(u) {
            Some(v) => Some(v),
            None => {
                // 설정 수동값이 나쁘면 조용히 무시하지 않는다 — 회사망 침묵 장애의 온상(§9.4).
                crate::context::log(&format!("PROXY_INVALID 설정 {KEY_PROXY_URL} 값이 http(s) 프록시 URL이 아닙니다: 무시하고 시스템 탐지로 진행"));
                None
            }
        })
    }
    fn system_proxy_url(&self) -> Option<String> {
        system_proxy_url()
    }
}

trait SourceExt {
    fn options(&self, timeout: Duration) -> TransportOptions;
}
impl SourceExt for Source {
    fn options(&self, timeout: Duration) -> TransportOptions {
        resolve_transport_options(self, timeout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_프록시를_읽는다() {
        let out = "<dictionary> {\n  HTTPSEnable : 1\n  HTTPSPort : 7890\n  HTTPSProxy : 127.0.0.1\n  HTTPEnable : 0\n}\n";
        assert_eq!(parse_scutil_proxy(out).as_deref(), Some("http://127.0.0.1:7890"));
    }

    #[test]
    fn https가_꺼졌으면_http_프록시로_폴백() {
        let out = "HTTPSEnable : 0\nHTTPSProxy : h\nHTTPEnable : 1\nHTTPPort : 3128\nHTTPProxy : proxy.corp\n";
        assert_eq!(parse_scutil_proxy(out).as_deref(), Some("http://proxy.corp:3128"));
    }

    #[test]
    fn 꺼져있거나_호스트가_없으면_없다() {
        assert_eq!(parse_scutil_proxy("HTTPSEnable : 0\nHTTPSProxy : h:1\n"), None);
        assert_eq!(parse_scutil_proxy("HTTPSEnable : 1\nHTTPSPort : 8080\n"), None, "호스트 없음");
        assert_eq!(parse_scutil_proxy(""), None);
    }

    #[test]
    fn 프록시_url_검증() {
        assert_eq!(validate_proxy_url("http://p.corp:3128").as_deref(), Some("http://p.corp:3128"));
        assert_eq!(validate_proxy_url("https://p.corp:3128").as_deref(), Some("https://p.corp:3128"));
        assert_eq!(validate_proxy_url("javascript:alert(1)"), None);
        assert_eq!(validate_proxy_url("http://p.corp:99999"), None, "포트 u16 초과");
        assert_eq!(validate_proxy_url("http://p.corp"), None, "포트 누락");
        assert_eq!(validate_proxy_url("http://fe80::1:7890").as_deref(), Some("http://[fe80::1]:7890"), "브래킷 보정");
        assert_eq!(validate_proxy_url("http://[::1]:7890").as_deref(), Some("http://[::1]:7890"));
    }

    #[test]
    fn 포트가_없으면_80으로() {
        let out = "HTTPSEnable : 1\nHTTPSProxy : p.corp\n";
        assert_eq!(parse_scutil_proxy(out).as_deref(), Some("http://p.corp:80"));
    }
}
