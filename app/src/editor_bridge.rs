//! CodeMirror 편집기 브리지 — 메시지 화이트리스트 파싱·명령 직렬화·번들 상수.

use serde_json::{json, Value};

pub const BUNDLE: &str = include_str!("../assets/note_editor.js");
pub const BUNDLE_SHA256: &str = include_str!("../assets/note_editor.js.sha256");

/// 붙여넣기 허용 이미지(SVG 제외 — 스크립트 가능).
const PASTE_MIMES: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp"];

#[derive(Debug, Clone, PartialEq)]
pub enum EditorMsg {
    Ready,
    Change(String),
    Focus(bool),
    Compose(bool),
    Escape,
    OpenLink(String),
    /// 편집기 포커스를 잃을 때의 커서 — 노트별 기억(배치 3 §6).
    Selection(u64),
    /// 위키링크 위 0.6초 — 빈 제목이면 카드를 치운다(배치 3 §10).
    HoverLink { title: String, x: f64, y: f64 },
    PasteImage { mime: String, bytes: Vec<u8> },
    /// 본문의 외부(https) 이미지 주소 — 내려받아 첨부로 바꾼다.
    ImportImage(String),
    Error(String),
}

pub fn parse_msg(v: &Value) -> Option<EditorMsg> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let b = |k: &str| v.get(k).and_then(Value::as_bool);
    Some(match v.get("type")?.as_str()? {
        "ready" => EditorMsg::Ready,
        "change" => EditorMsg::Change(s("doc")?),
        "focus" => EditorMsg::Focus(b("focused")?),
        "compose" => EditorMsg::Compose(b("active")?),
        "escape" => EditorMsg::Escape,
        "openLink" => EditorMsg::OpenLink(s("url")?),
        "selection" => EditorMsg::Selection(v.get("pos").and_then(Value::as_u64)?),
        "hoverLink" => EditorMsg::HoverLink {
            title: s("title")?,
            x: v.get("x").and_then(Value::as_f64).unwrap_or(0.0),
            y: v.get("y").and_then(Value::as_f64).unwrap_or(0.0),
        },
        "error" => EditorMsg::Error(s("message").unwrap_or_default()),
        "importImage" => {
            let url = s("url")?;
            if !crate::image_import::is_importable_url(&url) {
                return None;
            }
            EditorMsg::ImportImage(url)
        }
        "pasteImage" => {
            use base64::Engine as _;
            let mime = s("mime")?;
            if !PASTE_MIMES.contains(&mime.as_str()) {
                return None;
            }
            let data = s("data")?;
            let b64 = data.split_once(',').map(|x| x.1)?;
            if (b64.len() as u64) * 3 / 4 > crate::note_render::MAX_BYTES {
                return None;
            }
            let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
            EditorMsg::PasteImage { mime, bytes }
        }
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolSpec {
    /// 선택을 감싼다(앞, 뒤, 빈 선택 자리표시).
    Wrap(&'static str, &'static str, &'static str),
    /// 선택한 줄마다 앞에.
    Prefix(&'static str),
    /// 블록 삽입.
    Block(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorCmd {
    SetDoc(String),
    Insert(String),
    Tool(ToolSpec),
    /// 커서 옮기기(노트별 기억 복원) — 문서 길이로 몰아넣는 건 에디터 몫.
    SetCursor(u64),
    /// 완성 후보 제목·태그 — `[[`·`#` 자동완성(배치 4 §1·2). ready 직후 1회.
    SetLists { titles: Vec<String>, tags: Vec<String> },
    /// 타이프라이터 스크롤 토글(배치 4 §5).
    Typewriter(bool),
    /// 노트 잠금(배치 4 §6) — 읽기 전용 전환.
    SetReadonly(bool),
    /// 워드랩 토글(배치 5 §6).
    WordWrap(bool),
    /// 줄 번호 토글(배치 5 §10).
    LineNumbers(bool),
    /// 체크박스 일괄 토글(배치 5 §7) — 방향은 에디터가 본문을 보고 정한다.
    CheckAll,
    /// 외부 이미지를 첨부로 저장했다 — 본문 주소를 첨부 경로로 바꾼다.
    ImageImported { url: String, path: String },
    /// 가져오기 실패 — 자리표시를 치우고 링크 원문으로 둔다.
    ImageImportFailed { url: String },
    Focus,
    Destroy,
}

impl EditorCmd {
    pub fn to_json(&self) -> Value {
        match self {
            EditorCmd::SetDoc(d) => json!({"type":"setDoc","doc":d}),
            EditorCmd::Insert(t) => json!({"type":"insert","text":t}),
            EditorCmd::Tool(ToolSpec::Wrap(a, b, ph)) => json!({"type":"tool","tool":{"kind":"wrap","a":a,"b":b,"ph":ph}}),
            EditorCmd::Tool(ToolSpec::Prefix(p)) => json!({"type":"tool","tool":{"kind":"prefix","p":p}}),
            EditorCmd::Tool(ToolSpec::Block(b)) => json!({"type":"tool","tool":{"kind":"block","b":b}}),
            EditorCmd::SetCursor(pos) => json!({"type":"setCursor","pos":pos}),
            EditorCmd::SetLists { titles, tags } => json!({"type":"setLists","titles":titles,"tags":tags}),
            EditorCmd::Typewriter(on) => json!({"type":"typewriter","on":on}),
            EditorCmd::SetReadonly(on) => json!({"type":"setReadonly","on":on}),
            EditorCmd::WordWrap(on) => json!({"type":"wordWrap","on":on}),
            EditorCmd::LineNumbers(on) => json!({"type":"lineNumbers","on":on}),
            EditorCmd::CheckAll => json!({"type":"checkAll"}),
            EditorCmd::ImageImported { url, path } => json!({"type":"imageImported","url":url,"path":path}),
            EditorCmd::ImageImportFailed { url } => json!({"type":"imageImportFailed","url":url}),
            EditorCmd::Focus => json!({"type":"focus"}),
            EditorCmd::Destroy => json!({"type":"destroy"}),
        }
    }
}

pub const TOOLS: &[(&str, &str, ToolSpec)] = &[
    ("H1", "제목 1", ToolSpec::Prefix("# ")),
    ("H2", "제목 2", ToolSpec::Prefix("## ")),
    ("H3", "제목 3", ToolSpec::Prefix("### ")),
    ("B", "굵게 (⌘B)", ToolSpec::Wrap("**", "**", "굵게")),
    ("I", "기울임 (⌘I)", ToolSpec::Wrap("*", "*", "기울임")),
    ("S", "취소선", ToolSpec::Wrap("~~", "~~", "취소")),
    ("`", "인라인 코드 (⌘E)", ToolSpec::Wrap("`", "`", "code")),
    ("🔗", "링크", ToolSpec::Wrap("[", "](https://)", "링크")),
    ("•", "글머리 목록", ToolSpec::Prefix("- ")),
    ("1.", "번호 목록", ToolSpec::Prefix("1. ")),
    ("☐", "체크리스트 (⌘⇧L, 할 일 연동)", ToolSpec::Prefix("- [ ] ")),
    ("❝", "인용", ToolSpec::Prefix("> ")),
    ("{ }", "코드 블록", ToolSpec::Wrap("\n```\n", "\n```\n", "코드")),
    ("▦", "표", ToolSpec::Block("| 항목 | 내용 |\n| --- | --- |\n|  |  |")),
    ("▸", "접기(details)", ToolSpec::Block("<details>\n<summary>제목</summary>\n\n내용\n\n</details>")),
    ("—", "구분선", ToolSpec::Block("---")),
];

/// 편집기 1개 마운트 + 명령 수신 루프(eval 채널). 값은 JSON 리터럴로만 삽입.
pub fn mount_script(key: &str, doc: &str) -> String {
    // JSON 문자열의 '<'를 <로 — 스크립트 문맥 안전.
    let js = |s: &str| serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()).replace('<', "\\u003c");
    format!(
        r#"const key = {key};
const doc = {doc};
let el = null;
for (let i = 0; i < 100 && !(el = document.getElementById('ne-' + key)); i++) await new Promise(r => setTimeout(r, 30));
for (let i = 0; i < 100 && !window.NoteEditor; i++) await new Promise(r => setTimeout(r, 30));
if (!el || !window.NoteEditor) {{
  dioxus.send({{ type: 'error', message: '편집기를 불러오지 못했습니다' }});
}} else {{
  try {{
    window.NoteEditor.mount(el, key, doc, m => dioxus.send(m));
    dioxus.send({{ type: 'ready' }});
    while (true) {{
      const cmd = await dioxus.recv();
      window.NoteEditor.command(key, cmd);
      if (cmd && cmd.type === 'destroy') break;
    }}
  }} catch (e) {{
    dioxus.send({{ type: 'error', message: String(e && e.message || e) }});
  }}
}}"#,
        key = js(key),
        doc = js(doc)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn 허용된_type만_파싱한다() {
        assert_eq!(parse_msg(&json!({"type":"ready"})), Some(EditorMsg::Ready));
        assert_eq!(parse_msg(&json!({"type":"change","doc":"가"})), Some(EditorMsg::Change("가".into())));
        assert_eq!(parse_msg(&json!({"type":"focus","focused":true})), Some(EditorMsg::Focus(true)));
        assert_eq!(parse_msg(&json!({"type":"compose","active":false})), Some(EditorMsg::Compose(false)));
        assert_eq!(parse_msg(&json!({"type":"escape"})), Some(EditorMsg::Escape));
        assert_eq!(parse_msg(&json!({"type":"openLink","url":"https://a.b"})), Some(EditorMsg::OpenLink("https://a.b".into())));
        assert_eq!(parse_msg(&json!({"type":"selection","pos":42})), Some(EditorMsg::Selection(42)));
        assert_eq!(parse_msg(&json!({"type":"selection","pos":-1})), None, "커서는 음수가 없다");
        assert_eq!(parse_msg(&json!({"type":"selection"})), None);
        assert_eq!(
            parse_msg(&json!({"type":"hoverLink","title":"회의","x":12.5,"y":8.0})),
            Some(EditorMsg::HoverLink { title: "회의".into(), x: 12.5, y: 8.0 })
        );
        assert_eq!(parse_msg(&json!({"type":"hoverLink","title":""})), Some(EditorMsg::HoverLink { title: String::new(), x: 0.0, y: 0.0 }), "빈 제목 = 치우기");
        assert_eq!(parse_msg(&json!({"type":"hoverLink"})), None, "제목 필수 — 치울 때도 빈 문자열로");
        assert_eq!(parse_msg(&json!({"type":"eval","code":"x"})), None);
        assert_eq!(parse_msg(&json!({"type":"importImage","url":"https://example.com/a.png"})), Some(EditorMsg::ImportImage("https://example.com/a.png".into())));
        assert!(parse_msg(&json!({"type":"importImage","url":"http://192.168.0.5/a.png"})).is_some(), "http·사설 주소 허용");
        assert_eq!(parse_msg(&json!({"type":"importImage","url":"ftp://example.com/a.png"})), None, "http(s) 외 거부");
        assert_eq!(parse_msg(&json!({"type":"change"})), None, "필드 타입 검증");
        assert_eq!(parse_msg(&json!({"type":"focus","focused":"yes"})), None);
        assert_eq!(parse_msg(&json!("ready")), None);
    }

    #[test]
    fn parse_msg는_큰_change를_받는다() {
        let doc = "가".repeat(1_000_000);
        assert_eq!(parse_msg(&json!({"type":"change","doc":doc.clone()})), Some(EditorMsg::Change(doc)));
    }

    #[test]
    fn 붙여넣기는_이미지_mime만_크기_상한() {
        use base64::Engine as _;
        let png = base64::engine::general_purpose::STANDARD.encode([1u8, 2, 3]);
        let ok = parse_msg(&json!({"type":"pasteImage","mime":"image/png","data":format!("data:image/png;base64,{png}")}));
        assert_eq!(ok, Some(EditorMsg::PasteImage { mime: "image/png".into(), bytes: vec![1, 2, 3] }));
        assert_eq!(parse_msg(&json!({"type":"pasteImage","mime":"text/html","data":format!("data:text/html;base64,{png}")})), None);
        assert_eq!(parse_msg(&json!({"type":"pasteImage","mime":"image/svg+xml","data":format!("data:image/svg+xml;base64,{png}")})), None, "SVG(스크립트 가능) 거부");
        assert_eq!(parse_msg(&json!({"type":"pasteImage","mime":"image/png","data":"data:image/png;base64,@@@"})), None);
    }

    #[test]
    fn 명령은_json으로_직렬화() {
        assert_eq!(EditorCmd::SetDoc("a\"b".into()).to_json(), json!({"type":"setDoc","doc":"a\"b"}));
        assert_eq!(EditorCmd::Tool(ToolSpec::Prefix("- [ ] ")).to_json(), json!({"type":"tool","tool":{"kind":"prefix","p":"- [ ] "}}));
        assert_eq!(EditorCmd::Tool(ToolSpec::Wrap("**", "**", "굵게")).to_json(), json!({"type":"tool","tool":{"kind":"wrap","a":"**","b":"**","ph":"굵게"}}));
        assert_eq!(EditorCmd::SetCursor(42).to_json(), json!({"type":"setCursor","pos":42}));
        assert_eq!(
            EditorCmd::SetLists { titles: vec!["회의".into()], tags: vec!["업무".into()] }.to_json(),
            json!({"type":"setLists","titles":["회의"],"tags":["업무"]})
        );
        assert_eq!(EditorCmd::Typewriter(true).to_json(), json!({"type":"typewriter","on":true}));
        assert_eq!(EditorCmd::SetReadonly(true).to_json(), json!({"type":"setReadonly","on":true}));
    }

    #[test]
    fn mount_script는_값을_json으로_이스케이프한다() {
        let s = mount_script("01J", "</script><img onerror=1>\"`${x}`");
        assert!(s.contains(r#"const key = "01J";"#));
        assert!(!s.contains("</script>"), "닫는 태그가 그대로 들어가지 않음");
    }

    #[test]
    fn 번들_크기와_해시() {
        use sha2::{Digest, Sha256};
        // 배치 4 완성 팝업([[·#·/)까지 더해 350KB를 넘었다 — 로컬 webview 번들이라
        // 380KB로 상향. 이 한도는 번들 무한 성장을 막는 안전판이다.
        assert!(BUNDLE.len() <= 380 * 1024, "번들 {}B > 380KB", BUNDLE.len());
        assert!(BUNDLE.contains("window.NoteEditor"));
        let got = format!("{:x}", Sha256::digest(BUNDLE.as_bytes()));
        assert_eq!(got, BUNDLE_SHA256.trim(), "커밋된 번들이 기록 해시와 다름 — npm run build 재실행");
    }

    #[test]
    fn cjk_강조_정본_케이스_고정() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!("../editor/test/cjk_emphasis.json")).unwrap();
        for c in cases {
            let src = c["src"].as_str().unwrap();
            let strong = crate::note_render::render(src).contains("<strong>");
            assert_eq!(strong, c["strong"].as_bool().unwrap(), "정본(pulldown-cmark) 결과와 cjk_emphasis.json 불일치: {src}");
        }
    }
}
