//! 순수 전송 어댑터 — ureq(프록시 가능)를 rig `HttpClientExt`로.
//! 스파이크(spike/rig-probe/src/ureq_http.rs)에서 이식, 프록시 주입을 더했다(G1 note 마감).

use bytes::Bytes;
use futures::channel::mpsc;
use futures::future::BoxFuture;
use futures::SinkExt;
use rig::core::http_client::{self as rig_http, HttpClientExt, LazyBody, MultipartForm, StreamingResponse};
use rig::core::wasm_compat::{WasmCompatSend, WasmCompatSendStream};
use std::sync::Arc;

#[derive(Clone)]
pub struct UreqHttpClient {
    agent: Arc<ureq::Agent>,
    /// 요청 단위 동의 게이트(2-1 리뷰 I1) — run 도중 철회되면 남은 턴도 전송 0건.
    consent: crate::engine::Consent,
}

impl UreqHttpClient {
    /// 프록시 URL(없으면 직접 연결). 나쁜 값은 Agent 생성 실패로 전파 —
    /// ureq::Proxy는 이상한 스킴도 파싱해버려(실측: javascript:…가 외부 다이얼로
    /// 이어짐) 먼저 직접 검증한다(조용한 우회 금지, 2차 검토 원칙).
    pub fn new(proxy_url: Option<&str>, consent: crate::engine::Consent) -> Result<UreqHttpClient, String> {
        let mut builder = ureq::AgentBuilder::new().redirects(5);
        if let Some(url) = proxy_url {
            let v = validate_proxy_url(url).ok_or_else(|| format!("프록시 URL 오류({url})"))?;
            let proxy = ureq::Proxy::new(v).map_err(|e| format!("프록시 URL 오류({url}): {e}"))?;
            builder = builder.proxy(proxy);
        }
        Ok(UreqHttpClient { agent: Arc::new(builder.build()), consent })
    }

    #[allow(clippy::result_large_err)]
    fn gate(&self) -> Result<(), rig_http::Error> {
        if self.consent.granted() {
            Ok(())
        } else {
            Err(transport_err("외부 전송 동의가 철회되었습니다 — 요청을 보내지 않았습니다"))
        }
    }
}

/// 프록시 URL 검증 — http(s)·호스트·u16 포트. app::net과 같은 규칙(app 의존 없이 재구현).
fn validate_proxy_url(url: &str) -> Option<String> {
    let scheme = if url.starts_with("https://") { "https" } else if url.starts_with("http://") { "http" } else { return None };
    let rest = &url[scheme.len() + 3..];
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit_once('@').map(|(_, a)| a).unwrap_or(authority);
    let (host, port) = if let Some(close) = authority.find(']') {
        (authority[..=close].to_string(), authority[close + 1..].strip_prefix(':')?.to_string())
    } else {
        let (h, p) = authority.rsplit_once(':')?;
        (h.to_string(), p.to_string())
    };
    if host.is_empty() || host.parse::<u16>().is_ok() {
        return None;
    }
    port.parse::<u16>().ok()?;
    let host = if !host.starts_with('[') {
        match host.parse::<std::net::IpAddr>() {
            Ok(ip) if ip.is_ipv6() => format!("[{host}]"),
            _ => host,
        }
    } else {
        host
    };
    Some(format!("{scheme}://{host}:{port}"))
}

fn transport_err(msg: impl std::fmt::Display) -> rig_http::Error {
    rig_http::Error::instance(std::io::Error::other(msg.to_string()))
}

fn set_headers(mut req: ureq::Request, headers: &http::HeaderMap) -> ureq::Request {
    for (k, v) in headers.iter() {
        if let Ok(val) = v.to_str() {
            req = req.set(k.as_str(), val);
        }
    }
    req
}

fn status_of(response: &ureq::Response) -> http::StatusCode {
    http::StatusCode::from_u16(response.status()).expect("status")
}

#[allow(refining_impl_trait, clippy::result_large_err, clippy::redundant_closure)]
impl HttpClientExt for UreqHttpClient {
    fn send<T, U>(&self, req: http::Request<T>) -> BoxFuture<'static, rig_http::Result<http::Response<LazyBody<U>>>>
    where
        T: Into<Bytes>,
        T: WasmCompatSend,
        U: From<Bytes>,
        U: WasmCompatSend + 'static,
    {
        if let Err(e) = self.gate() {
            return Box::pin(async move { Err(e) });
        }
        let (parts, body) = req.into_parts();
        let bytes: Bytes = body.into();
        let agent = self.agent.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let request = set_headers(agent.request(parts.method.as_str(), &parts.uri.to_string()), &parts.headers);
                let response = match request.send_bytes(&bytes) {
                    Ok(r) => r,
                    Err(ureq::Error::Status(_, r)) => r,
                    Err(e) => return Err(transport_err(format!("ureq error: {e}"))),
                };
                let status = status_of(&response);
                if !status.is_success() {
                    let text = response.into_string().unwrap_or_default();
                    return Err(rig_http::Error::non_success_with_details(status, http::HeaderMap::new(), text));
                }
                let headers: Vec<(String, String)> = response
                    .headers_names()
                    .into_iter()
                    .filter_map(|name| response.header(&name).map(|v| (name.clone(), v.to_string())))
                    .collect();
                let mut builder = http::Response::builder().status(status);
                if let Some(hm) = builder.headers_mut() {
                    for (name, value) in headers {
                        if let (Ok(name), Ok(val)) =
                            (http::HeaderName::from_bytes(name.as_bytes()), http::HeaderValue::from_str(value.as_str()))
                        {
                            hm.append(name, val);
                        }
                    }
                }
                let bytes = Bytes::from(response.into_string().unwrap_or_default().into_bytes());
                let body: LazyBody<U> = Box::pin(async move { Ok(U::from(bytes)) });
                builder.body(body).map_err(|e| transport_err(e))
            })
            .await
            .unwrap_or_else(|e| Err(transport_err(format!("blocking task panicked: {e}"))))
        })
    }

    fn send_multipart<U>(&self, _req: http::Request<MultipartForm>) -> BoxFuture<'static, rig_http::Result<http::Response<LazyBody<U>>>>
    where
        U: From<Bytes>,
        U: WasmCompatSend + 'static,
    {
        Box::pin(async { Err(transport_err("multipart는 이 어댑터에서 지원하지 않는다")) })
    }

    fn send_streaming<T>(&self, req: http::Request<T>) -> BoxFuture<'static, rig_http::Result<StreamingResponse>>
    where
        T: Into<Bytes>,
        T: WasmCompatSend,
    {
        let (parts, body) = req.into_parts();
        let bytes: Bytes = body.into();
        let agent = self.agent.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let request = set_headers(agent.request(parts.method.as_str(), &parts.uri.to_string()), &parts.headers);
                let response = match request.send_bytes(&bytes) {
                    Ok(r) => r,
                    Err(ureq::Error::Status(_, r)) => r,
                    Err(e) => return Err(transport_err(format!("ureq error: {e}"))),
                };
                let status = status_of(&response);
                if !status.is_success() {
                    let text = response.into_string().unwrap_or_default();
                    return Err(rig_http::Error::non_success_with_details(status, http::HeaderMap::new(), text));
                }
                let headers: Vec<(String, String)> = response
                    .headers_names()
                    .into_iter()
                    .filter_map(|name| response.header(&name).map(|v| (name.clone(), v.to_string())))
                    .collect();
                let reader: Box<dyn std::io::Read + Send> = Box::new(response.into_reader());
                let (mut tx, rx) = mpsc::channel::<rig_http::Result<Bytes>>(8);
                std::thread::spawn(move || {
                    let mut reader = reader;
                    let mut buf = [0u8; 1024];
                    loop {
                        match std::io::Read::read(&mut reader, &mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                if futures::executor::block_on(tx.send(Ok(Bytes::copy_from_slice(&buf[..n])))).is_err() {
                                    break; // 수신자 drop — 취소(G4)
                                }
                            }
                        }
                    }
                });
                let mut builder = http::Response::builder().status(status);
                if let Some(hm) = builder.headers_mut() {
                    for (name, value) in headers {
                        if let (Ok(name), Ok(val)) =
                            (http::HeaderName::from_bytes(name.as_bytes()), http::HeaderValue::from_str(&value))
                        {
                            hm.append(name, val);
                        }
                    }
                }
                let stream: std::pin::Pin<Box<dyn WasmCompatSendStream<InnerItem = rig_http::Result<Bytes>>>> = Box::pin(rx);
                builder.body(stream).map_err(|e| transport_err(e))
            })
            .await
            .unwrap_or_else(|e| Err(transport_err(format!("blocking task panicked: {e}"))))
        })
    }
}

