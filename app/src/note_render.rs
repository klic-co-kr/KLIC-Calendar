//! 노트 본문 렌더(마크다운+HTML → 살균 HTML)와 첨부 파일 저장소.
//!
//! - 렌더: pulldown-cmark(GFM 표·체크리스트·취소선·각주) → ammonia 살균. 스크립트·
//!   `on*` 속성·`javascript:` URL은 제거되고, 이미지·표·`details` 등 블로그 서식은 남는다.
//! - 첨부: `data_dir/attachments/<노트 id>/<파일>`에 복사하고, 본문에는
//!   `/attachments/<노트 id>/<퍼센트 인코딩 파일명>`으로 건다. 웹뷰는 그 경로를 asset
//!   handler([`serve`])로 받는다 — 노트 id(ULID)·파일명 검증으로 경로 탐색을 막는다.
//! - Google 반영용 본문([`for_google`])은 기기 밖에서 열 수 없는 첨부 링크를 `[첨부: 이름]`
//!   텍스트로 바꾼다.

use std::path::{Path, PathBuf};

/// 첨부 URL 접두.
pub const URL_PREFIX: &str = "/attachments/";
/// 첨부 1건 최대 크기(바이트).
pub const MAX_BYTES: u64 = 100 * 1024 * 1024;

// ---------------------------------------------------------------------------
// 렌더
// ---------------------------------------------------------------------------

fn sanitizer() -> ammonia::Builder<'static> {
    let mut b = ammonia::Builder::default();
    b.add_tags(["input", "video", "audio", "source", "button"])
        .add_tag_attributes("input", ["type", "checked", "disabled"])
        .add_tag_attributes("video", ["src", "controls", "width", "height", "poster"])
        .add_tag_attributes("audio", ["src", "controls"])
        .add_tag_attributes("source", ["src", "type"])
        .add_tag_attributes("img", ["loading", "width", "referrerpolicy"])
        .add_tag_attributes("td", ["align"])
        .add_tag_attributes("th", ["align"])
        .add_generic_attributes(["id", "class"])
        .url_schemes(["http", "https", "mailto"].into_iter().collect())
        .link_rel(Some("noopener noreferrer"));
    b
}

/// 마크다운(+인라인 HTML) → 살균된 HTML.
pub fn render(markdown: &str) -> String {
    use pulldown_cmark::{html, Options, Parser};
    let opts = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_HEADING_ATTRIBUTES;
    // 너비 표기 이미지를 먼저 인라인 HTML로 바꾼다(배치 5 §9).
    let pre = image_width_md(markdown);
    let mut raw = String::with_capacity(pre.len() * 3 / 2);
    html::push_html(&mut raw, Parser::new_ext(&pre, opts));
    let raw = callout_html(&raw);
    let raw = code_html(&raw);
    let raw = highlight_html(&raw);
    sanitizer().clean(&raw).to_string()
}

/// 콜아웃 포장(배치 3 §9) — pulldown은 `> [!note] 제목`을 보통 인용으로 뽑으므로
/// 출력 HTML에서 **블록인용 첫 문단 바로 뒤의** `[!종류]` 마커만 바꾼다.
/// blockquote에 `co co-<종류>` 클래스, 마커는 배지 span으로. 나머지는 그대로.
pub fn callout_html(html: &str) -> String {
    const KINDS: &[&str] = &["note", "tip", "warning", "important", "caution"];
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find("<blockquote>") {
        out.push_str(&rest[..i]);
        let after = &rest[i + "<blockquote>".len()..];
        // 공백 없이 바로 <p>가 나와야 한다 — 인용 밖 본문·코드 속 blockquote는 건드리지 않는다.
        let ws = after.len() - after.trim_start_matches(['\n', ' ']).len();
        if after[ws..].starts_with("<p>[!") {
            let body_start = ws + 3;
            let line_end = after[body_start..].find('\n').map_or(after.len(), |x| body_start + x);
            if let Some(close) = after[body_start..line_end].find(']').map(|x| body_start + x) {
                let kind = &after[body_start + 2..close];
                if KINDS.contains(&kind) {
                    out.push_str(&format!("<blockquote class=\"co co-{kind}\">"));
                    out.push_str(&after[..body_start]);
                    out.push_str(&format!("<span class=\"co-badge\">{kind}</span>"));
                    rest = &after[close + 1..];
                    continue;
                }
            }
        }
        out.push_str("<blockquote>");
        rest = after;
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// 코드 구문 강조(배치 5 §2) — 에디터(highlight.js)와 같은 4토큰 규칙을 Rust로.
// ---------------------------------------------------------------------------

/// 이미지 너비 표기(배치 5 §9) — `![alt](/attachments/… =300)`를 pulldown **전에**
/// `<img … width="300">` 인라인 HTML로 바꾼다. CommonMark는 공백 뒤 `=300`을
/// 목적지로 못 읽어 원문으로 남는다. 첨부·http(s) 경로만, 폭은 1–4096. 순수 — 테스트 대상.
pub fn image_width_md(markdown: &str) -> String {
    // 코드(펜스 블록·`인라인 스팬`) 안은 원문 통과 — 예시 이미지 문법을 건드리지 않게(적대검토).
    let mut out = String::with_capacity(markdown.len());
    let mut fence: Option<&'static str> = None;
    for line in markdown.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if let Some(f) = fence {
            out.push_str(line);
            if trimmed.starts_with(f) && trimmed.trim_end_matches(['`', '~']).is_empty() {
                fence = None;
            }
            continue;
        }
        let open = ["```", "~~~"].iter().find(|m| trimmed.starts_with(**m));
        if let Some(f) = open {
            fence = Some(f);
            out.push_str(line);
            continue;
        }
        // 인라인 코드 스팬(`…`)은 홀짝으로 가린다 — 스팬 밖 구간만 치환.
        let mut tail = line;
        while let Some(tick) = tail.find('`') {
            out.push_str(&image_width_segment(&tail[..tick]));
            out.push('`');
            tail = &tail[tick + 1..];
            let close = tail.find('`');
            match close {
                Some(p) => {
                    out.push_str(&tail[..=p]);
                    tail = &tail[p + 1..];
                }
                None => {
                    out.push_str(tail);
                    tail = "";
                    break;
                }
            }
        }
        out.push_str(&image_width_segment(tail));
    }
    out
}

/// 코드 스팬 밖 구간의 이미지 너비 치환 — 기존 스캔 몫.
fn image_width_segment(seg: &str) -> String {
    let mut out = String::with_capacity(seg.len());
    let mut rest = seg;
    while let Some(bang) = rest.find("![") {
        let Some(close_alt_rel) = rest[bang..].find("](") else { break };
        let close_alt = bang + close_alt_rel;
        let alt = &rest[bang + 2..close_alt];
        if alt.contains('\n') || alt.contains('[') || alt.contains(']') {
            out.push_str(&rest[..close_alt + 2]);
            rest = &rest[close_alt + 2..];
            continue;
        }
        let dest_start = close_alt + 2;
        let dest_end = rest[dest_start..].find([')', ' ']).map_or(rest.len(), |p| dest_start + p);
        let dest = &rest[dest_start..dest_end];
        let after = &rest[dest_end..];
        let mut width = 0u32;
        let mut consumed = 0usize;
        if let Some(a) = after.strip_prefix(' ').and_then(|a| a.strip_prefix('=')) {
            let digits = a.chars().take_while(|c| c.is_ascii_digit()).count();
            if digits > 0 && a[digits..].starts_with(')') {
                if let Ok(w) = a[..digits].parse::<u32>() {
                    if (1..=4096).contains(&w) {
                        width = w;
                        consumed = 2 + digits;
                    }
                }
            }
        }
        let remote = dest.starts_with("https://") || dest.starts_with("http://");
        if width > 0 && (dest.starts_with("/attachments/") || remote) && after[consumed..].starts_with(')') {
            out.push_str(&rest[..bang]);
            // 외부 이미지는 리퍼러를 보내지 않는다(추적·출처 노출 최소화).
            let rp = if remote { " referrerpolicy=\"no-referrer\"" } else { "" };
            out.push_str(&format!(
                "<img src=\"{}\" alt=\"{}\" loading=\"lazy\" width=\"{width}\"{rp}>",
                escape_html(dest),
                escape_html(alt)
            ));
            rest = &after[consumed + 1..];
            continue;
        }
        let skip = after.find(')').map_or(dest_end, |p| dest_end + p + 1);
        out.push_str(&rest[..skip]);
        rest = &rest[skip..];
    }
    out.push_str(rest);
    out
}


/// 언어 별칭 정리 — 에디터 detectLang과 같은 집합.
fn code_lang(info: &str) -> Option<&'static str> {
    let key = info.trim().to_ascii_lowercase();
    let key = key.split([' ', '{']).next().unwrap_or("");
    Some(match key {
        "js" | "javascript" | "jsx" | "ts" | "typescript" | "tsx" | "mjs" | "cjs" => "js",
        "rust" | "rs" => "rust",
        "py" | "python" | "python3" | "py3" | "rb" => "py",
        "bash" | "sh" | "shell" | "zsh" | "console" => "bash",
        "sql" | "postgres" | "postgresql" | "mysql" | "sqlite" => "sql",
        "json" | "json5" | "jsonc" => "json",
        "css" | "scss" | "less" => "css",
        _ => return None,
    })
}

fn keywords(lang: &str) -> &'static [&'static str] {
    match lang {
        "js" => &["const", "let", "var", "function", "return", "if", "else", "for", "while", "class", "new", "import", "export", "from", "async", "await", "try", "catch", "finally", "throw", "switch", "case", "break", "continue", "typeof", "instanceof", "in", "of", "do", "yield", "static", "get", "set", "extends", "super", "this", "delete", "void"],
        "rust" => &["fn", "let", "mut", "pub", "struct", "enum", "impl", "trait", "use", "mod", "match", "if", "else", "for", "while", "loop", "return", "self", "Self", "crate", "super", "where", "async", "await", "move", "ref", "const", "static", "type", "dyn", "as", "in", "unsafe"],
        "py" => &["def", "return", "if", "elif", "else", "for", "while", "class", "import", "from", "as", "with", "try", "except", "finally", "raise", "lambda", "yield", "pass", "break", "continue", "and", "or", "not", "in", "is", "global", "nonlocal", "assert", "async", "await", "del", "self"],
        "bash" => &["if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac", "function", "return", "local", "export", "source", "in", "echo", "cd", "exit"],
        "sql" => &["SELECT", "FROM", "WHERE", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE", "TABLE", "ALTER", "DROP", "JOIN", "LEFT", "RIGHT", "INNER", "OUTER", "ON", "GROUP", "BY", "ORDER", "HAVING", "LIMIT", "OFFSET", "AND", "OR", "NOT", "NULL", "AS", "DISTINCT", "COUNT", "SUM", "AVG", "MIN", "MAX", "INDEX", "PRIMARY", "KEY", "FOREIGN", "REFERENCES", "UNION", "EXISTS", "CASE", "WHEN", "THEN", "END", "WITH", "RETURNING"],
        "css" => &["@media", "@import", "@keyframes", "@font-face", "important", "from", "to"],
        _ => &[],
    }
}

/// 코드 텍스트 → (시작, 끝, 종류) 토큰. 종류는 com|str|num|kw. 오프셋은 바이트.
/// 에디터 쪽(정규식)과 같은 규칙 — 주석·문자열 먼저, 숫자·키워드는 단어 경계. 순수.
pub fn code_tokens(src: &str, lang: &str) -> Vec<(usize, usize, &'static str)> {
    let Some(lang) = code_lang(lang) else { return Vec::new() };
    let kws = keywords(lang);
    let line_com: Option<&str> = match lang {
        "js" | "rust" => Some("//"),
        "py" | "bash" => Some("#"),
        "sql" => Some("--"),
        _ => None,
    };
    let block_com = matches!(lang, "js" | "rust" | "sql" | "css");
    let quotes: &[char] = match lang {
        "js" => &['"', '\'', '`'],
        "py" | "bash" | "css" => &['"', '\''],
        "sql" => &['\''],
        _ => &['"'],
    };
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < src.len() {
        let rest = &src[i..];
        if block_com && rest.starts_with("/*") {
            let end = rest[2..].find("*/").map_or(src.len(), |p| i + 2 + p + 2);
            out.push((i, end, "com"));
            i = end;
            continue;
        }
        if let Some(mk) = line_com {
            if rest.starts_with(mk) {
                let end = rest.find('\n').map_or(src.len(), |p| i + p);
                out.push((i, end, "com"));
                i = end;
                continue;
            }
        }
        let first = rest.as_bytes()[0];
        let c = rest.chars().next().unwrap();
        if quotes.contains(&c) {
            // 문자열 — 백슬래시 이스케이프, sql은 '' 두 번 겹침.
            let mut j = i + c.len_utf8();
            while j < src.len() {
                if lang == "sql" && src[j..].starts_with("''") {
                    j += 2;
                    continue;
                }
                let cj = src[j..].chars().next().unwrap();
                if cj == '\\' && lang != "sql" {
                    j += cj.len_utf8();
                    if j < src.len() {
                        j += src[j..].chars().next().unwrap().len_utf8();
                    }
                    continue;
                }
                j += cj.len_utf8();
                if cj == c {
                    break;
                }
            }
            let end = j.min(src.len());
            out.push((i, end, "str"));
            i = end;
            continue;
        }
        if first.is_ascii_digit() && (i == 0 || !is_word(src.as_bytes()[i - 1])) {
            let mut j = i;
            while j < src.len() && (src.as_bytes()[j].is_ascii_digit() || src.as_bytes()[j] == b'.') {
                j += 1;
            }
            out.push((i, j, "num"));
            i = j;
            continue;
        }
        if is_word(first) {
            let mut j = i;
            while j < src.len() && is_word(src.as_bytes()[j]) {
                j += 1;
            }
            let word = &src[i..j];
            if kws.iter().any(|k| *k == word) {
                out.push((i, j, "kw"));
            }
            i = j;
            continue;
        }
        i += c.len_utf8();
    }
    out
}

/// pulldown의 최소 엔티티 되돌림 — 코드 본문을 토큰화하려면 원문이 필요하다.
fn decode_entities(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&amp;", "&")
}

/// HTML 이스케이프 — 토큰화한 원문을 다시 넣을 때.
fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

/// 보기 구문 강조(배치 5 §2) — `<pre><code …>본문</code></pre>`을 찾아 아는 언어면
/// 본문을 되돌려 토큰화하고 `<span class="tok-*">`를 씌워 다시 이스케이프한다.
pub fn code_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(pre) = rest.find("<pre>") {
        // <code…>까지 — 언어는 class="language-x"에서.
        let Some(code_open_rel) = rest[pre..].find("<code") else { break };
        let code_open = pre + code_open_rel;
        let Some(gt) = rest[code_open..].find('>') else { break };
        let open_tag = &rest[code_open..=code_open + gt];
        let Some(close_rel) = rest[code_open..].find("</code>") else { break };
        let close = code_open + close_rel;
        let inner = &rest[code_open + gt + 1..close];
        // <code> 닫고 나서 </pre>가 이어져야 pulldown 출력 형태다.
        if !rest[close + "</code>".len()..].starts_with("</pre>") {
            out.push_str(&rest[..pre + 5]);
            rest = &rest[pre + 5..];
            continue;
        }
        let lang = open_tag
            .find("language-")
            .and_then(|p| {
                let tail = &open_tag[p + "language-".len()..];
                let end = tail.find(['"', ' ']).unwrap_or(tail.len());
                Some(&tail[..end])
            })
            .unwrap_or("");
        let text = decode_entities(inner);
        let toks = code_tokens(&text, lang);
        let _ = &text; // (토큰화에 사용)
        let mut body = String::with_capacity(inner.len());
        let mut cur = 0usize;
        for (f, t, kind) in toks {
            if f < cur {
                continue; // 겹침 방어
            }
            body.push_str(&escape_html(&text[cur..f]));
            body.push_str(&format!("<span class=\"tok-{kind}\">{}</span>", escape_html(&text[f..t])));
            cur = t;
        }
        body.push_str(&escape_html(&text[cur..]));
        // codebox — 우측 상단 헤더(언어 표기 + 복사 버튼). 복사는 전역 위임 리스너(tooltip.js)가 담당.
        out.push_str(&rest[..pre]);
        out.push_str("<div class=\"ne-codebox\"><div class=\"ne-codehead\">");
        if !lang.is_empty() {
            out.push_str(&format!("<span class=\"ne-codelang\">{lang}</span>"));
        }
        out.push_str("<button type=\"button\" class=\"ne-copy\" aria-label=\"코드 복사\" title=\"복사\">⧉</button></div>");
        out.push_str(&rest[pre..code_open + gt + 1]);
        out.push_str(&body);
        out.push_str("</code></pre></div>");
        rest = &rest[close + "</code>".len() + "</pre>".len()..];
    }
    out.push_str(rest);
    out
}

/// 하이라이트 포장(배치 4 §4) — 본문 텍스트의 `==내용==`을 `<mark>`로 바꾼다./// 코드(`<code>`·`<pre>` 블록) 안은 그대로. 안쪽이 태그·개행을 담거나 공백뿐이거나
/// `=`로 시작·끝나면(`===`) 건드리지 않는다. `mark`는 ammonia 기본 허용 태그다.
pub fn highlight_html(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    loop {
        // 다음 코드 블록(<code·<pre) 앞까지만 강조를 본다.
        let next = ["<code", "<pre"]
            .iter()
            .filter_map(|t| rest.find(t).map(|i| (i, *t)))
            .min_by_key(|(i, _)| *i);
        let Some((i, tag)) = next else {
            out.push_str(&hl_span(rest));
            break;
        };
        let close = if tag == "<code" { "</code>" } else { "</pre>" };
        match rest[i..].find(close) {
            Some(rel) => {
                let end = i + rel + close.len();
                out.push_str(&hl_span(&rest[..i]));
                out.push_str(&rest[i..end]);
                rest = &rest[end..];
            }
            // 닫는 태그가 없는 비정상 출력 — 남은 전부를 코드 취급해 그대로 둔다.
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}

/// 코드 밖 구간의 `==내용==` → `<mark>내용</mark>`.
/// `&lt;…&gt;`로 이스케이프된 원시 태그 구간은 통째로 원문 — 속성값 속 `==`까지
/// 강조로 뭉개지 않게(적대검토).
fn hl_span(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while !rest.is_empty() {
        let eq = rest.find("==");
        let esc = rest.find("&lt;");
        let next = match (eq, esc) {
            (Some(a), Some(b)) => Some(if a <= b { (true, a) } else { (false, b) }),
            (Some(a), None) => Some((true, a)),
            (None, Some(b)) => Some((false, b)),
            (None, None) => None,
        };
        let Some((is_eq, at)) = next else {
            out.push_str(rest);
            break;
        };
        if !is_eq {
            // 이스케이프 태그 — &gt;까지(없으면 끝까지) 원문으로 넘긴다.
            let end = rest[at..].find("&gt;").map_or(rest.len(), |p| at + p + "&gt;".len());
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        // == 처리 — 닫는 짝이 없거나, 짝 사이에 이스케이프 태그가 끼면 짝이 아니다.
        let after = &rest[at + 2..];
        let close = after.find("==").unwrap_or(usize::MAX);
        let esc_in = after.find("&lt;").unwrap_or(usize::MAX);
        if close == 0 || close == usize::MAX || esc_in < close {
            out.push_str(&rest[..at + 2]);
            rest = after;
            continue;
        }
        let inner = &after[..close];
        let ok = !inner.contains('<')
            && !inner.contains('>')
            && !inner.contains('\n')
            && !inner.contains('&')
            && !inner.trim().is_empty()
            && !inner.starts_with(['=', ' ', '\t'])
            && !inner.ends_with(['=', ' ', '\t']);
        if ok {
            out.push_str(&rest[..at]);
            out.push_str("<mark>");
            out.push_str(inner);
            out.push_str("</mark>");
            rest = &after[close + 2..];
        } else {
            out.push_str(&rest[..at + 2]);
            rest = after;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 파일명 · URL
// ---------------------------------------------------------------------------

/// 퍼센트 인코딩(RFC 3986 unreserved 외 전부).
pub fn encode(name: &str) -> String {
    let mut s = String::with_capacity(name.len());
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// 퍼센트 디코딩 — 형식 오류·UTF-8 아님은 None.
pub fn decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// 저장 파일명 정리 — 경로 구분자·제어문자 제거, 앞 점 제거, 길이 제한. 비면 "file".
pub fn clean_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut s: String = base
        .chars()
        .map(|c| if c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c })
        .collect();
    s = s.trim().trim_start_matches('.').to_string();
    if s.chars().count() > 120 {
        let (stem, ext) = split_ext(&s);
        let keep: String = stem.chars().take(100).collect();
        s = if ext.is_empty() { keep } else { format!("{keep}.{ext}") };
    }
    if s.is_empty() { "file".into() } else { s }
}

fn split_ext(name: &str) -> (String, String) {
    match name.rfind('.') {
        Some(i) if i > 0 => (name[..i].to_string(), name[i + 1..].to_string()),
        _ => (name.to_string(), String::new()),
    }
}

/// 노트 id 형식(ULID 26자, Crockford base32) — 경로 탐색 방지.
pub fn valid_note_id(id: &str) -> bool {
    id.len() == 26 && id.bytes().all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
}

fn valid_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && !name.starts_with('.')
}

pub fn is_image(name: &str) -> bool {
    let e = split_ext(name).1.to_ascii_lowercase();
    matches!(e.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "heic" | "avif")
}

pub fn is_video(name: &str) -> bool {
    matches!(split_ext(name).1.to_ascii_lowercase().as_str(), "mp4" | "webm" | "mov" | "m4v")
}

pub fn mime(name: &str) -> &'static str {
    match split_ext(name).1.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        // SVG는 스크립트를 담을 수 있다 — img로만 쓰이지만 직접 열람 대비 일반 바이너리로.
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        "heic" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" | "csv" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// 본문에 넣을 마크다운 — 이미지는 `![이름](url)`, 영상은 `<video>`, 그 외는 링크.
pub fn markdown_for(note_id: &str, name: &str) -> String {
    let url = format!("{URL_PREFIX}{note_id}/{}", encode(name));
    let label = name.replace(['[', ']'], "");
    if is_image(name) {
        format!("![{label}]({url})")
    } else if is_video(name) {
        format!("<video src=\"{url}\" controls width=\"100%\"></video>")
    } else {
        format!("📎 [{label}]({url})")
    }
}

/// `/attachments/<id>/<인코딩 이름>` → (id, 이름). 형식이 틀리면 None.
pub fn parse_url(path: &str) -> Option<(String, String)> {
    let rest = path.strip_prefix(URL_PREFIX).or_else(|| path.strip_prefix(&URL_PREFIX[1..]))?;
    let rest = rest.split(['?', '#']).next()?;
    let (id, enc) = rest.split_once('/')?;
    let name = decode(enc)?;
    (valid_note_id(id) && valid_file_name(&name)).then(|| (id.to_string(), name))
}

// ---------------------------------------------------------------------------
// 저장소
// ---------------------------------------------------------------------------

fn root() -> PathBuf {
    crate::context::data_dir_current().join("attachments")
}

fn note_dir_in(root: &Path, note_id: &str) -> Option<PathBuf> {
    valid_note_id(note_id).then(|| root.join(note_id))
}

/// 겹치지 않는 파일명 — `a.png`, `a (2).png`, …
fn unique_name(dir: &Path, name: &str) -> String {
    if !dir.join(name).exists() {
        return name.to_string();
    }
    let (stem, ext) = split_ext(name);
    (2..)
        .map(|n| if ext.is_empty() { format!("{stem} ({n})") } else { format!("{stem} ({n}).{ext}") })
        .find(|c| !dir.join(c).exists())
        .expect("무한 반복자")
}

/// 바이트 저장(붙여넣기 이미지 등) — 반환은 실제 파일명.
pub fn save_bytes_in(root: &Path, note_id: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("파일이 너무 큽니다(최대 {}MB)", MAX_BYTES / 1024 / 1024));
    }
    let dir = note_dir_in(root, note_id).ok_or("노트 id 오류")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = unique_name(&dir, &clean_name(name));
    std::fs::write(dir.join(&name), bytes).map_err(|e| e.to_string())?;
    Ok(name)
}

/// 파일 복사 첨부 — 반환은 실제 파일명.
pub fn copy_in(root: &Path, note_id: &str, src: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(src).map_err(|e| format!("{}: {e}", src.display()))?;
    if !meta.is_file() {
        return Err("폴더는 첨부할 수 없습니다".into());
    }
    if meta.len() > MAX_BYTES {
        return Err(format!("파일이 너무 큽니다(최대 {}MB)", MAX_BYTES / 1024 / 1024));
    }
    let dir = note_dir_in(root, note_id).ok_or("노트 id 오류")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let raw = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let name = unique_name(&dir, &clean_name(&raw));
    std::fs::copy(src, dir.join(&name)).map_err(|e| e.to_string())?;
    Ok(name)
}

/// 노트의 첨부 목록(이름, 크기) — 이름순.
pub fn list_in(root: &Path, note_id: &str) -> Vec<(String, u64)> {
    let Some(dir) = note_dir_in(root, note_id) else { return Vec::new() };
    let mut out: Vec<(String, u64)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| (e.file_name().to_string_lossy().to_string(), e.metadata().map(|m| m.len()).unwrap_or(0)))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

pub fn remove_file_in(root: &Path, note_id: &str, name: &str) -> Result<(), String> {
    let dir = note_dir_in(root, note_id).ok_or("노트 id 오류")?;
    if !valid_file_name(name) {
        return Err("파일명 오류".into());
    }
    std::fs::remove_file(dir.join(name)).map_err(|e| e.to_string())
}

/// 노트 첨부 폴더 통째 삭제(노트 삭제·미저장 폐기).
pub fn remove_all_in(root: &Path, note_id: &str) {
    if let Some(dir) = note_dir_in(root, note_id) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

pub fn save_bytes(note_id: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
    save_bytes_in(&root(), note_id, name, bytes)
}
pub fn copy(note_id: &str, src: &Path) -> Result<String, String> {
    copy_in(&root(), note_id, src)
}
pub fn list(note_id: &str) -> Vec<(String, u64)> {
    list_in(&root(), note_id)
}
pub fn remove_file(note_id: &str, name: &str) -> Result<(), String> {
    remove_file_in(&root(), note_id, name)
}
pub fn remove_all(note_id: &str) {
    remove_all_in(&root(), note_id)
}

/// 첨부 파일 경로(외부 앱으로 열기용).
pub fn path_of(note_id: &str, name: &str) -> Option<PathBuf> {
    (valid_file_name(name)).then(|| note_dir_in(&root(), note_id)).flatten().map(|d| d.join(name)).filter(|p| p.is_file())
}

/// asset handler 응답 본문 — (바이트, MIME). 검증 실패·없음은 None.
pub fn serve(path: &str) -> Option<(Vec<u8>, &'static str)> {
    let (id, name) = parse_url(path)?;
    let p = note_dir_in(&root(), &id)?.join(&name);
    let bytes = std::fs::read(p).ok()?;
    Some((bytes, mime(&name)))
}

/// 웹뷰 `/attachments/…` 응답 훅 — 루트 컴포넌트에서 1회.
pub fn use_attachment_handler() {
    dioxus::desktop::use_asset_handler("attachments", |req, responder| {
        use dioxus::desktop::wry::http::Response;
        let resp = match serve(req.uri().path()) {
            Some((bytes, mime)) => Response::builder()
                .header("Content-Type", mime)
                .header("Content-Security-Policy", "default-src 'none'; img-src 'self'; media-src 'self'; style-src 'unsafe-inline'")
                .header("X-Content-Type-Options", "nosniff")
                .body(std::borrow::Cow::Owned(bytes)),
            None => Response::builder().status(404).body(std::borrow::Cow::Borrowed(&b""[..])),
        };
        if let Ok(r) = resp {
            responder.respond(r);
        }
    });
}

/// "1.2 MB" 표기.
pub fn size_label(n: u64) -> String {
    match n {
        n if n >= 1024 * 1024 => format!("{:.1} MB", n as f64 / 1024.0 / 1024.0),
        n if n >= 1024 => format!("{} KB", n / 1024),
        n => format!("{n} B"),
    }
}

// ---------------------------------------------------------------------------
// Google 반영용 본문
// ---------------------------------------------------------------------------

/// 첨부 링크·이미지·영상을 `[이미지: 이름]`·`[첨부: 이름]`으로 바꾼다(기기 밖에서 못 여는 경로).
pub fn for_google(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    // 마크다운 [..](/attachments/..) / ![..](/attachments/..)
    while let Some(pos) = rest.find(&format!("]({URL_PREFIX}")) {
        let head = &rest[..pos];
        let Some(open) = head.rfind('[') else {
            out.push_str(&rest[..pos + 2]);
            rest = &rest[pos + 2..];
            continue;
        };
        let img = open > 0 && head.as_bytes()[open - 1] == b'!';
        let label = &head[open + 1..];
        let Some(close) = rest[pos..].find(')') else { break };
        out.push_str(&head[..if img { open - 1 } else { open }]);
        let name = label.trim();
        out.push_str(&if img { format!("[이미지: {name}]") } else { format!("[첨부: {name}]") });
        rest = &rest[pos + close + 1..];
    }
    out.push_str(rest);
    // HTML <img|video ... src="/attachments/..."> 태그.
    let mut s = String::with_capacity(out.len());
    let mut r = out.as_str();
    while let Some(lt) = r.find('<') {
        let Some(gt) = r[lt..].find('>') else { break };
        let tag = &r[lt..lt + gt + 1];
        let lower = tag.to_ascii_lowercase();
        s.push_str(&r[..lt]);
        if (lower.starts_with("<img") || lower.starts_with("<video")) && tag.contains(URL_PREFIX) {
            s.push_str(if lower.starts_with("<img") { "[이미지]" } else { "[영상]" });
        } else if lower == "</video>" {
        } else {
            s.push_str(tag);
        }
        r = &r[lt + gt + 1..];
    }
    s.push_str(r);
    s
}

#[cfg(test)]
mod tests {

    #[test]
    fn callout_html은_첫_마커만_바꾼다() {
        let src = "<blockquote>\n<p>[!note] 제목\n내용</p>\n</blockquote>\n<p>보통 [!tip] 마커는 그대로</p>\n";
        let got = callout_html(src);
        assert!(got.contains("<blockquote class=\"co co-note\">"), "{got}");
        assert!(got.contains("<p><span class=\"co-badge\">note</span> 제목"), "{got}");
        assert!(!got.contains("[!note]"), "{got}");
        assert!(got.contains("보통 [!tip] 마커는 그대로"), "본문 텍스트 마커는 그대로: {got}");
    }

    #[test]
    fn callout_html은_모르는_종류와_블록밖을_건드리지_않는다() {
        let src = "<blockquote>\n<p>[!mystery] x</p>\n</blockquote>";
        assert_eq!(callout_html(src), src);
        let inline = "<p>인용 아님 &lt;blockquote&gt; [!note] 텍스트</p>";
        assert_eq!(callout_html(inline), inline);
        assert!(render("> [!warning] 조심\n> 몸").contains("co-warning"), "render 경로에서도 콜아웃");
        assert!(render("> 그냥 인용").contains("<blockquote>\n"), "일반 인용은 그대로");
    }

    #[test]
    fn 이미지_너비는_첨부_경로만_폭을_얹는다() {
        let got = image_width_md("![사진](/attachments/a/b.png =300)");
        assert_eq!(got, "<img src=\"/attachments/a/b.png\" alt=\"사진\" loading=\"lazy\" width=\"300\">");
        assert_eq!(image_width_md("![사진](/attachments/a/b.png)"), "![사진](/attachments/a/b.png)", "표기 없으면 원문");
        assert_eq!(image_width_md("![사진](https://x.y/p.png =300)"), "<img src=\"https://x.y/p.png\" alt=\"사진\" loading=\"lazy\" width=\"300\" referrerpolicy=\"no-referrer\">", "https 외부 이미지도 폭 지정");
        assert_eq!(image_width_md("![사진](http://x.y/p.png =300)"), "<img src=\"http://x.y/p.png\" alt=\"사진\" loading=\"lazy\" width=\"300\" referrerpolicy=\"no-referrer\">", "http도 폭 지정");
        assert_eq!(image_width_md("![사진](ftp://x.y/p.png =300)"), "![사진](ftp://x.y/p.png =300)", "다른 스킴 제외");
        assert_eq!(image_width_md("![사진](javascript:alert(1) =300)"), "![사진](javascript:alert(1) =300)", "위험 스킴 제외");
        assert_eq!(image_width_md("![사진](/attachments/a/b.png =0)"), "![사진](/attachments/a/b.png =0)", "폭 0은 무효");
        assert_eq!(image_width_md("![사진](/attachments/a/b.png =9999)"), "![사진](/attachments/a/b.png =9999)", "상한 초과 무효");
        let two = image_width_md("![가](/attachments/a/p.png =40) ![나](/attachments/b/q.png =60)");
        assert!(two.contains("width=\"40\"") && two.contains("width=\"60\""), "{two}");
        assert!(render("![사진](/attachments/a/b.png =300)").contains("width=\"300\""), "render 경로에서도");
    }

    #[test]
    fn 코드_강조는_토큰을_나누고_보기에_span을_씌운다() {
        // 토크나이저 — JS 규칙.
        let t = code_tokens("const a = 1; // 메모", "js");
        assert_eq!(t[0], (0, 5, "kw"));
        assert_eq!(t[1], (10, 11, "num"));
        assert_eq!(t[2], (13, 22, "com"), "오프셋은 바이트(UTF-8)");
        assert_eq!(code_tokens("# 주석\ndef", "py")[0], (0, 8, "com"), "py는 # 주석, 바이트 오프셋");
        assert_eq!(code_tokens("let x", "rust")[0], (0, 3, "kw"));
        assert_eq!(code_tokens("-- 메모", "sql")[0], (0, 9, "com"), "sql은 -- 주석");
        assert!(code_tokens("constant", "js").is_empty(), "단어 경계");
        assert!(code_tokens("const", "txt").is_empty(), "모르는 언어");
        // 엔티티 되돌림.
        assert_eq!(decode_entities("&lt;a &amp; &quot;b&quot; &#x27;c&#x27; &gt;"), "<a & \"b\" 'c' >");

        // 보기 경로 — pre 블록에 span.
        let html = render("```js\nconst a = 1;\n```");
        assert!(html.contains("<span class=\"tok-kw\">const</span>"), "{html}");
        assert!(html.contains("<span class=\"tok-num\">1</span>"), "{html}");
        // 모르는 언어 — 원문 그대로.
        let plain = render("```txt\nconst a = 1;\n```");
        assert!(!plain.contains("tok-kw"));
        // 본문 속 ==는 코드 안에서도 무사(하이라이트와 상호 간섭 없음).
        let mixed = render("==강조==\n```py\n# 주석\n```");
        assert!(mixed.contains("<mark>강조</mark>"));
        assert!(mixed.contains("tok-com"));
    }

    #[test]
    fn highlight_html은_강조를_mark로_코드는_건드리지_않는다() {
        assert_eq!(highlight_html("<p>a ==b== c</p>"), "<p>a <mark>b</mark> c</p>");
        assert_eq!(highlight_html("<p>==한글 강조==</p>"), "<p><mark>한글 강조</mark></p>");
        assert_eq!(highlight_html("<code>==x==</code>"), "<code>==x==</code>", "인라인 코드는 그대로");
        assert_eq!(
            highlight_html("<pre><code>==x==</code></pre>\n<p>다 ==y==</p>"),
            "<pre><code>==x==</code></pre>\n<p>다 <mark>y</mark></p>",
            "펜스 밖만 강조"
        );
        assert_eq!(highlight_html("<p>====</p>"), "<p>====</p>");
        assert_eq!(highlight_html("<p>== ==</p>"), "<p>== ==</p>", "공백뿐인 안쪽");
        assert_eq!(highlight_html("<p>가 == 나</p>"), "<p>가 == 나</p>", "비교문은 짝이 아니다");
        assert_eq!(highlight_html("<p>a===b</p>"), "<p>a===b</p>", "===는 강조가 아니다");
        assert_eq!(highlight_html("<p>==<em>태그</em>==</p>"), "<p>==<em>태그</em>==</p>", "안쪽에 태그면 그대로");
        assert_eq!(
            highlight_html("<code class=\"language-md\">==x==</code>"),
            "<code class=\"language-md\">==x==</code>",
            "속성 달린 코드 태그도 코드다"
        );
        assert_eq!(
            highlight_html("<p>&lt;img alt=\"a==b==c\"&gt;</p>"),
            "<p>&lt;img alt=\"a==b==c\"&gt;</p>",
            "이스케이프된 원시 HTML 속성값은 건드리지 않는다"
        );
        assert!(render("==강조==").contains("<p><mark>강조</mark></p>"), "render 경로에서도 하이라이트");
    }
    use super::*;

    const ID: &str = "01J9ZZZZZZZZZZZZZZZZZZZZZZ";

    #[test]
    fn renders_gfm_and_strips_scripts() {
        let html = render("# 제목\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n- [x] 완료\n- [ ] 남음\n\n~~취소~~ **굵게**\n\n<img src=\"/attachments/x/a.png\" onerror=\"alert(1)\"><script>alert(2)</script>\n\n[링크](javascript:alert(3)) [ok](https://example.com)");
        assert!(html.contains("<h1>제목</h1>"));
        assert!(html.contains("<table>") && html.contains("<td>1</td>"));
        assert!(html.contains("type=\"checkbox\"") && html.contains("checked"));
        assert!(html.contains("<del>취소</del>") && html.contains("<strong>굵게</strong>"));
        assert!(html.contains("src=\"/attachments/x/a.png\""), "상대 경로 이미지 유지: {html}");
        assert!(!html.contains("onerror") && !html.contains("<script") && !html.contains("alert(2)"), "{html}");
        assert!(!html.contains("javascript:"), "{html}");
        assert!(html.contains("href=\"https://example.com\"") && html.contains("noopener"));
    }

    #[test]
    fn keeps_blog_html() {
        let html = render("<details><summary>더보기</summary>내용</details>\n\n<video src=\"/attachments/x/v.mp4\" controls></video>");
        assert!(html.contains("<details>") && html.contains("<summary>더보기</summary>"));
        assert!(html.contains("<video") && html.contains("controls"));
    }

    #[test]
    fn names_and_urls_roundtrip() {
        assert_eq!(clean_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_name("C:\\a\\보고서 v2?.pdf"), "보고서 v2_.pdf");
        assert_eq!(clean_name(".hidden"), "hidden");
        assert_eq!(clean_name(""), "file");
        let md = markdown_for(ID, "스크린샷 1.png");
        assert_eq!(md, format!("![스크린샷 1.png](/attachments/{ID}/%EC%8A%A4%ED%81%AC%EB%A6%B0%EC%83%B7%201.png)"));
        let url = md.split('(').nth(1).unwrap().trim_end_matches(')');
        assert_eq!(parse_url(url), Some((ID.to_string(), "스크린샷 1.png".to_string())));
        assert!(markdown_for(ID, "a.pdf").starts_with("📎 [a.pdf]("));
        assert!(markdown_for(ID, "v.mp4").starts_with("<video src="));
    }

    #[test]
    fn parse_url_blocks_traversal() {
        assert_eq!(parse_url("/attachments/../x/a.png"), None);
        assert_eq!(parse_url(&format!("/attachments/{ID}/..%2Fsecret")), None, "인코딩된 / 거부");
        assert_eq!(parse_url(&format!("/attachments/{ID}/%2E%2E")), None);
        assert_eq!(parse_url(&format!("/attachments/{ID}/.env")), None);
        assert_eq!(parse_url("/attachments/short/a.png"), None, "id 형식");
        assert_eq!(parse_url(&format!("/attachments/{ID}/a.png?x=1")), Some((ID.into(), "a.png".into())));
    }

    #[test]
    fn store_copy_unique_list_remove() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let src = root.join("in.png");
        std::fs::write(&src, b"PNG").unwrap();
        assert_eq!(copy_in(root, ID, &src).unwrap(), "in.png");
        assert_eq!(copy_in(root, ID, &src).unwrap(), "in (2).png", "같은 이름은 번호");
        assert_eq!(save_bytes_in(root, ID, "../붙여넣기.png", b"x").unwrap(), "붙여넣기.png");
        assert_eq!(list_in(root, ID).iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["in (2).png", "in.png", "붙여넣기.png"]);
        remove_file_in(root, ID, "in.png").unwrap();
        assert!(remove_file_in(root, ID, "../in.png").is_err());
        assert_eq!(list_in(root, ID).len(), 2);
        assert!(copy_in(root, "bad", &src).is_err());
        remove_all_in(root, ID);
        assert!(list_in(root, ID).is_empty());
    }

    #[test]
    fn google_body_replaces_local_attachment_refs() {
        let body = format!(
            "결정 사항\n![화면.png](/attachments/{ID}/a.png)\n📎 [견적.pdf](/attachments/{ID}/b.pdf)\n[외부](https://x.y)\n<img src=\"/attachments/{ID}/c.png\" width=\"300\">\n<video src=\"/attachments/{ID}/v.mp4\" controls></video>"
        );
        assert_eq!(
            for_google(&body),
            "결정 사항\n[이미지: 화면.png]\n📎 [첨부: 견적.pdf]\n[외부](https://x.y)\n[이미지]\n[영상]"
        );
        assert_eq!(for_google("평문 <b>굵게</b>"), "평문 <b>굵게</b>");
    }

    #[test]
    fn size_labels() {
        assert_eq!(size_label(500), "500 B");
        assert_eq!(size_label(2048), "2 KB");
        assert_eq!(size_label(3 * 1024 * 1024 / 2), "1.5 MB");
    }
}

#[cfg(test)]
mod code_header_tests {
    use super::*;

    #[test]
    fn 보기_코드블록에_언어_헤더와_복사_버튼이_붙는다() {
        let raw = "<pre><code class=\"language-rust\">fn main() {}</code></pre>";
        let html = code_html(raw);
        assert!(html.contains("ne-codebox"), "박스 감쌈: {html}");
        assert!(html.contains("ne-codelang\">rust</span>"), "언어 표기: {html}");
        assert!(html.contains("class=\"ne-copy\""), "복사 버튼: {html}");
        assert!(html.contains("<pre><code class=\"language-rust\">"), "본문 보존: {html}");
        // 언어 없는 블록 — 빈 표기 없이 버튼만.
        let plain = code_html("<pre><code>plain</code></pre>");
        assert!(!plain.contains("ne-codelang"), "언어 없으면 표기 생략: {plain}");
        assert!(plain.contains("ne-copy"));
    }
}
