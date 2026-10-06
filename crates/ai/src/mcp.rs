//! 외부 도구 연동(MCP) — **원격 HTTP(streamable) 서버 전용**.
//! stdio 자식 프로세스 방식은 Windows·mac 혼종 환경에서 로컬 실행파일 의존이
//! 생겨 빼고(2026-10-05 판정), URL 기반 원격 서버만 지원한다 — OS 무관 동일 동작.
//! 턴마다 접속해 도구를 합치고 끝나면 연결을 닫는다.

use rig::core::tool::DynamicTool;
use rig_rmcp::tools_from_server;
use rig_rmcp::rmcp::service::{serve_client, RunningService};
use rig_rmcp::rmcp::transport::StreamableHttpClientTransport;
use rig_rmcp::rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rig_rmcp::rmcp::service::ServerSink;
use rig_rmcp::rmcp::RoleClient;
use serde::{Deserialize, Serialize};

/// 원격 MCP 서버 구성 — URL + 선택 Bearer 토큰.
/// 예: https://mcp.naver.com/sse · https://gateway.internal/mcp
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McpServerCfg {
    pub name: String,
    /// streamable HTTP 엔드포인트(…/mcp 또는 …/sse).
    pub url: String,
    /// Authorization: Bearer <token> — 없으면 미첨부.
    #[serde(default)]
    pub token: Option<String>,
}

/// 턴이 쓸 외부 도구 묶음 — 서비스(연결)를 살려 두는 보관소.
pub struct McpSession {
    /// run 스코프이 살려 둔다(버리면 연결이 닫힌다).
    pub keep: Vec<RunningService<RoleClient, ()>>,
    pub tools: Vec<DynamicTool>,
    /// 서버별 실패 사유 — 모델 응답 앞에 시스템 노트로 붙인다.
    pub errors: Vec<String>,
}

/// 설정의 서버 목록에 각각 접속해 도구를 모은다. 한 서버 실패는 전체를 죽이지 않는다.
pub async fn connect(cfgs: &[McpServerCfg]) -> McpSession {
    let mut keep = Vec::new();
    let mut tools = Vec::new();
    let mut errors = Vec::new();
    for c in cfgs {
        match connect_one(c).await {
            Ok((svc, list)) => {
                tools.extend(list);
                keep.push(svc);
            }
            Err(e) => errors.push(format!("{}: {e}", c.name)),
        }
    }
    McpSession { keep, tools, errors }
}

async fn connect_one(
    c: &McpServerCfg,
) -> Result<(RunningService<RoleClient, ()>, Vec<DynamicTool>), String> {
    let mut cfg = StreamableHttpClientTransportConfig::with_uri(c.url.clone());
    if let Some(t) = &c.token {
        cfg = cfg.auth_header(t.clone());
    }
    let transport = StreamableHttpClientTransport::from_config(cfg);
    let svc = serve_client((), transport).await.map_err(|e| format!("접속 실패: {e:?}"))?;
    let sink: &ServerSink = svc.peer();
    let listed = sink
        .list_all_tools()
        .await
        .map_err(|e| format!("도구 목록 조회 실패: {e}"))?;
    let mcp_tools = tools_from_server(listed, sink);
    let dyns = mcp_tools.into_iter().map(Into::into).collect();
    Ok((svc, dyns))
}

/// 설정 직렬화 — app 설정 KV에 그대로 담는다.
pub fn to_json(cfgs: &[McpServerCfg]) -> String {
    serde_json::to_string(cfgs).unwrap_or_else(|_| "[]".into())
}

pub fn from_json(raw: &str) -> Vec<McpServerCfg> {
    serde_json::from_str(raw).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 서버_목록_json_왕복() {
        let list = vec![
            McpServerCfg { name: "사내위키".into(), url: "https://mcp.internal/mcp".into(), token: Some("tk".into()) },
            McpServerCfg { name: "날씨".into(), url: "https://mcp.example/sse".into(), token: None },
        ];
        let back = from_json(&to_json(&list));
        assert_eq!(back, list);
        assert!(from_json("깨진값").is_empty());
    }
}
