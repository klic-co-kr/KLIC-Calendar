//! WebDAV multistatus 파서 — 네임스페이스 접두사(`d:`·`D:`·`cal:`·기본 ns)와
//! 무관하게 **로컬 이름**으로 읽는다. 서버마다 접두사가 제각각이기 때문이다.

use std::collections::HashMap;

use quick_xml::events::Event;
use quick_xml::Reader;

/// `<response>` 하나.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DavResponse {
    pub href: String,
    /// 로컬 이름 → 텍스트(href 값을 품는 속성은 그 안의 `<href>` 텍스트).
    pub props: HashMap<String, String>,
    /// resourcetype에 `calendar`가 있는가.
    pub is_calendar: bool,
    /// supported-calendar-component-set의 comp name 목록.
    pub components: Vec<String>,
}

fn local(name: &[u8]) -> String {
    let s = String::from_utf8_lossy(name);
    s.rsplit(':').next().unwrap_or(&s).to_string()
}

/// 속성 안의 `<href>`를 그 속성 값으로 올리는 속성들.
const HREF_PROPS: [&str; 2] = ["current-user-principal", "calendar-home-set"];

/// multistatus → responses. 형식 오류는 None.
pub fn parse_multistatus(xml: &str) -> Option<Vec<DavResponse>> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut out = Vec::new();
    let mut cur: Option<DavResponse> = None;
    // 경로(로컬 이름 스택).
    let mut stack: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut saw_multistatus = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let n = local(e.name().as_ref());
                if n == "multistatus" {
                    saw_multistatus = true;
                }
                if n == "response" {
                    cur = Some(DavResponse::default());
                }
                stack.push(n);
                text.clear();
            }
            Ok(Event::Empty(e)) => {
                let n = local(e.name().as_ref());
                if let Some(r) = cur.as_mut() {
                    let in_rt = stack.iter().any(|s| s == "resourcetype");
                    if in_rt && n == "calendar" {
                        r.is_calendar = true;
                    }
                    if n == "comp" && stack.iter().any(|s| s == "supported-calendar-component-set") {
                        for a in e.attributes().flatten() {
                            if local(a.key.as_ref()) == "name" {
                                r.components.push(String::from_utf8_lossy(&a.value).to_uppercase());
                            }
                        }
                    }
                }
            }
            Ok(Event::Text(t)) => {
                if let Ok(s) = t.unescape() {
                    text.push_str(&s);
                }
            }
            Ok(Event::CData(c)) => {
                text.push_str(&String::from_utf8_lossy(&c.into_inner()));
            }
            Ok(Event::End(e)) => {
                let n = local(e.name().as_ref());
                stack.pop();
                if let Some(r) = cur.as_mut() {
                    let parent = stack.last().map(String::as_str).unwrap_or("");
                    if n == "href" {
                        if parent == "response" {
                            r.href = text.trim().to_string();
                        } else if HREF_PROPS.contains(&parent) {
                            r.props.insert(parent.to_string(), text.trim().to_string());
                        }
                    } else if parent == "prop" && !HREF_PROPS.contains(&n.as_str()) {
                        // calendar-data는 공백·개행 보존, 그 외는 trim.
                        let v = if n == "calendar-data" { text.clone() } else { text.trim().to_string() };
                        if !v.is_empty() {
                            r.props.insert(n.clone(), v);
                        }
                    }
                }
                if n == "response" {
                    if let Some(r) = cur.take() {
                        out.push(r);
                    }
                }
                text.clear();
            }
            Ok(Event::Eof) => break,
            Err(_) => return None,
            _ => {}
        }
    }
    saw_multistatus.then_some(out)
}

/// XML 텍스트 이스케이프(href 등 요청 본문 삽입용).
pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
