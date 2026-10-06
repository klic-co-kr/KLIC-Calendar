//! ICS 텍스트 파서 — RFC 5545 수제 최소 파서 (PRD §9.3, 계약 문서 §5.4).
//!
//! 레거시 `ics.js:86-235`의 손구현 파서 계약을 Rust로 이식하되, 관측된
//! 한계는 PRD 방향으로 개선한다 (개선·유지 판정은 각 항목 doc 주석):
//!
//! - **folding 해제**: CRLF/CR → LF 통일 후 `\n[ \t]` 연속 결합 (§5.4 관측
//!   준수, RFC 5545 §3.1 — WSP 한 글자만 제거).
//! - **텍스트 이스케이프**: 레거시는 맹목 치환(순서 버그로 `\\n` 오해 가능)
//!   이었으나, 신구조는 상태 기계로 `\\` `\n` `\N` `\,` `\;`만 해석하고
//!   나머지는 백슬래시를 보존한다 (개선).
//! - **파싱 대상 선정**: 계약 문서 §5.4는 레거시가 SUMMARY/DTSTART/DTEND/
//!   UID/RRULE 한정이었음을 기록한다. 신구조는 PRD §8.3·§10.3 요구
//!   (EXDATE·RECURRENCE-ID·VALARM TRIGGER·SEQUENCE·LAST-MODIFIED)까지
//!   추출한다 (개선). ATTENDEE·ORGANIZER는 여전히 범위 밖(Phase 3 v1
//!   스코프 — 읽기 전용 구독 feed에 참석자 쓰기 경로가 없다).
//! - **견고성**: 콜론 없는 줄·빈 이름·짝 없는 BEGIN/END는 스킵하고 통계로
//!   남긴다 — 한 줄의 오염이 feed 전체를 죽이지 않는다 (degrade 관측 §5.3
//!   과 같은 방향).

/// 파이프라인 전체 관측 통계 (파서 + 정규화).
///
/// 조용한 스킵을 금지하는 계약(§0.2 "빈 목록 = 성공" 방지)의 데이터 쪽
/// 방어다 — 무엇이 몇 개나 버려졌는지 provider 경계 밖으로 노출해
/// application이 degrade를 판정할 수 있게 한다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParseStats {
    /// 폴딩 해제 후 처리한 논리 줄 수.
    pub content_lines: usize,
    /// 파싱 불가로 스킵한 줄 수 (콜론 부재·빈 이름·짝 없는 END).
    pub skipped_lines: usize,
    /// 발견한 VEVENT 수 (예외 포함).
    pub vevents_seen: usize,
    /// UID·DTSTART 부재 등으로 버린 VEVENT 수 (RFC 5545 필수 속성 결손).
    pub invalid_events_skipped: usize,
    /// 마스터 없이 RECURRENCE-ID만 있는 고아 예외 수.
    pub orphan_exceptions: usize,
    /// 동일 UID의 두 번째 이후 마스터 수 (첫 마스터를 유지한다).
    pub duplicate_masters: usize,
    /// TZID가 chrono-tz로 해석되지 않아 부동(display) 존 폴백한 횟수
    /// (레거시 TZID 무시 동작의 잔존 형태 — 계약 문서 §5.4 한계 표기 유지).
    pub tzid_unresolved_fallback: usize,
    /// 미지원 RRULE(FREQ 불명·검증 실패)로 규칙을 버리고 첫 발생만 남긴 수
    /// (레거시 관측 동작 유지 — 계약 문서 §5.4).
    pub unsupported_rrule_dropped: usize,
    /// 종일 0길이(DTEND == DTSTART) → 24시간 승격 횟수 (§5.7-5 관측 케이스).
    pub zero_length_all_day: usize,
    /// 시간형 0길이/역전 → 1시간 폴백 횟수 (§5.4 레거시 폴백 계약).
    pub zero_length_timed: usize,
    /// DTEND 부재 폴백 횟수 (종일 +1일·시간형 +1시간).
    pub missing_dtend: usize,
    /// DTSTART/DTEND 종류 불일치(DATE vs DATE-TIME 혼용) → 폴백 횟수.
    pub mixed_dt_kinds: usize,
    /// 도메인 표현이 없어 버린 VALARM 트리거 수(양의 duration 등).
    pub skipped_reminders: usize,
}

/// 폴딩 해제된 콘텐츠 라인 (RFC 5545 §3.1 해제 후).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentLine {
    /// 대문자로 정규화한 이름 (RFC 5545 이름은 대소문자 무구별).
    pub name: String,
    /// `(KEY, value)` 파라미터 — KEY는 대문자 정규화, value는 따옴표 벗김.
    pub params: Vec<(String, String)>,
    /// 원본 값 문자열 — TEXT 이스케이프는 [`unescape_text`]로 별도 해제.
    pub value: String,
}

/// 중첩 컴포넌트 (VCALENDAR/VEVENT/VALARM/VTIMEZONE …).
///
/// BEGIN/END 스택으로 구성하며, END 없이 파일이 끝난 컴포넌트는 관용적으로
/// 루트에 붙인다 (일부 발행기의 절단 feed 방어).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Component {
    pub name: String,
    pub props: Vec<ContentLine>,
    pub children: Vec<Component>,
}

impl Component {
    /// 이름으로 첫 프로퍼티 값 조회.
    pub fn prop(&self, name: &str) -> Option<&ContentLine> {
        self.props.iter().find(|p| p.name == name)
    }

    /// 이름으로 모든 프로퍼티 값 목록 조회 (EXDATE 다중 라인 등).
    pub fn props_named(&self, name: &str) -> Vec<&ContentLine> {
        self.props.iter().filter(|p| p.name == name).collect()
    }
}

/// 원본 텍스트를 논리 라인으로 폴딩 해제한다 (RFC 5545 §3.1).
///
/// CRLF·CR·LF를 모두 허용한다(레거시 ics.js:86-89 관측 동작 유지 — 실제
/// 피처스는 발행기마다 개행이 다르다). 이어지는 줄이 공백/탭으로 시작하면
/// WSP 한 글자만 제거하고 결합한다.
pub fn unfold(input: &str) -> Vec<String> {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut out: Vec<String> = Vec::new();
    for raw in normalized.split('\n') {
        if raw.is_empty() {
            continue;
        }
        if raw.starts_with(' ') || raw.starts_with('\t') {
            match out.last_mut() {
                // WSP 한 글자 제거 후 결합 (RFC 5545 §3.1).
                Some(last) => last.push_str(&raw[1..]),
                // 첫 줄이 곧바로 continuation인 비정상 입력 — 자체 줄로 취급.
                None => out.push(raw[1..].to_string()),
            }
        } else {
            out.push(raw.to_string());
        }
    }
    out
}

/// 논리 라인 하나를 `(이름, 파라미터, 값)`으로 분해한다.
///
/// 값 안 따옴표(`CN="Doe, John: X"`) 속 콜론은 구분자가 아니다 — 인용
/// 상태를 추적해 첫 콜론을 찾는다 (레거시 단순 indexOf 대비 개선).
/// 파싱 불가(콜론 부재·빈 이름)면 `None` — 호출자가 스킵한다.
pub fn parse_line(line: &str) -> Option<ContentLine> {
    let mut in_quotes = false;
    let mut split_idx = None;
    for (i, b) in line.bytes().enumerate() {
        match b {
            b'"' => in_quotes = !in_quotes,
            b':' if !in_quotes => {
                split_idx = Some(i);
                break;
            }
            _ => {}
        }
    }
    let idx = split_idx?;
    let (left, right) = line.split_at(idx);
    let value = &right[1..];

    let left = left.trim();
    if left.is_empty() {
        return None;
    }
    let mut parts = left.split(';');
    let name = parts.next()?.trim().to_ascii_uppercase();
    if name.is_empty() {
        return None;
    }

    let mut params = Vec::new();
    for part in parts {
        if let Some(eq) = part.find('=') {
            let key = part[..eq].trim().to_ascii_uppercase();
            let value = part[eq + 1..].trim();
            // 인용된 값의 따옴표 벗김 (값 내부 이스케이프는 TEXT 해제 몫).
            let value = value.strip_prefix('"').unwrap_or(value);
            let value = value.strip_suffix('"').unwrap_or(value);
            if !key.is_empty() {
                params.push((key, value.to_string()));
            }
        }
    }
    Some(ContentLine { name, params, value: value.to_string() })
}

/// RFC 5545 §3.3.11 TEXT 이스케이프 해제 (상태 기계).
///
/// `\\`→백슬래시, `\n`/`\N`→개행, `\,`→쉼표, `\;`→세미콜론. 규격 밖
/// 이스케이프는 백슬래시와 문자를 모두 보존한다(관용). 레거시의 순차
/// 치환(`ics.js:90-92`)은 `\\n`(백슬래시+리터럴 n)을 개행으로 오해할 수
/// 있어 상태 기계로 대체했다 (개선 — 판정 기록).
pub fn unescape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') | Some('N') => out.push('\n'),
            Some(',') => out.push(','),
            Some(';') => out.push(';'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// 전체 텍스트를 컴포넌트 트리로 파싱한다.
///
/// 루트 벡터는 최상위 컴포넌트(VCALENDAR 등) 목록이다. END 짝이 맞지 않는
/// 줄은 스킵 통계에 넣고, 닫히지 않은 컴포넌트는 열린 순서대로 루트에
/// 붙인다. VTIMEZONE·VALARM도 컴포넌트로 잡힌다 — VEVENT 추출은
/// `normalize::collect_vevents`가 재귀로 하며, VTIMEZONE 내부 RRULE이
/// VEVENT 파싱에 새지 않는 것이 이 구조의 보장이다.
pub fn parse_components(input: &str, stats: &mut ParseStats) -> Vec<Component> {
    // 컴포넌트 조립 작업 단위: (이름, 프로퍼티, 완성된 자식들).
    struct Frame {
        name: String,
        props: Vec<ContentLine>,
        children: Vec<Component>,
    }

    let mut stack: Vec<Frame> =
        vec![Frame { name: String::from("ROOT"), props: Vec::new(), children: Vec::new() }];

    for line in unfold(input) {
        stats.content_lines += 1;
        let Some(cl) = parse_line(&line) else {
            stats.skipped_lines += 1;
            continue;
        };
        match cl.name.as_str() {
            "BEGIN" => stack.push(Frame {
                name: cl.value.trim().to_ascii_uppercase(),
                props: Vec::new(),
                children: Vec::new(),
            }),
            "END" => {
                if stack.len() > 1 {
                    let frame = stack.pop().expect("len > 1 보장");
                    let comp =
                        Component { name: frame.name, props: frame.props, children: frame.children };
                    stack.last_mut().expect("ROOT은 항상 있다").children.push(comp);
                } else {
                    stats.skipped_lines += 1;
                }
            }
            _ => stack.last_mut().expect("ROOT은 항상 있다").props.push(cl),
        }
    }

    // 닫히지 않은 컴포넌트는 열린 순서를 유지하며 루트로 승격한다.
    let mut root = stack.remove(0);
    for frame in stack {
        root.children.push(Component { name: frame.name, props: frame.props, children: frame.children });
    }
    root.children
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfold_joins_crlf_lf_and_tab_continuations() {
        // 계약 문서 §5.4: CRLF/CR → LF 통일 후 `[ \t]` 연속 결합.
        let input = "SUMMARY:한\r\n 줄과\r\t탭 줄\nEND:V\r\n";
        let lines = unfold(input);
        assert_eq!(lines, vec!["SUMMARY:한줄과탭 줄", "END:V"]);
    }

    #[test]
    fn unfold_keeps_non_continuation_lines_separate() {
        let lines = unfold("A:1\nB:2\n\n\nC:3");
        assert_eq!(lines, vec!["A:1", "B:2", "C:3"]);
    }

    #[test]
    fn parse_line_splits_on_first_unquoted_colon() {
        let cl = parse_line("ATTENDEE;CN=\"Doe, John: CTO\";PARTSTAT=ACCEPTED:mailto:j@x.com")
            .expect("인용 콜론은 구분자가 아니다");
        assert_eq!(cl.name, "ATTENDEE");
        assert_eq!(cl.value, "mailto:j@x.com");
        assert_eq!(cl.params[0], ("CN".to_string(), "Doe, John: CTO".to_string()));
        assert_eq!(cl.params[1], ("PARTSTAT".to_string(), "ACCEPTED".to_string()));
    }

    #[test]
    fn parse_line_normalizes_name_and_param_case() {
        let cl = parse_line("dtstart;TZID=Asia/Seoul:20261102T100000").expect("파싱");
        assert_eq!(cl.name, "DTSTART");
        assert_eq!(cl.params, vec![("TZID".to_string(), "Asia/Seoul".to_string())]);
    }

    #[test]
    fn parse_line_rejects_unusable_lines() {
        assert!(parse_line("no colon here").is_none());
        assert!(parse_line(":value only").is_none());
        assert!(parse_line(";ONLYPARAM:value").is_none());
    }

    #[test]
    fn unescape_text_handles_all_rfc_escapes() {
        assert_eq!(unescape_text("a\\nb"), "a\nb");
        assert_eq!(unescape_text("a\\Nb"), "a\nb");
        assert_eq!(unescape_text("a\\,b\\;c"), "a,b;c");
        assert_eq!(unescape_text("a\\\\b"), "a\\b");
        // 상태 기계 개선: 백슬래시+리터럴 n은 개행이 아니다 (레거시 순차 치환 버그).
        assert_eq!(unescape_text("\\\\n"), "\\n");
        // 규격 밖 이스케이프는 보존.
        assert_eq!(unescape_text("a\\xb"), "a\\xb");
        assert_eq!(unescape_text("trailing\\"), "trailing\\");
    }

    #[test]
    fn components_nest_and_skip_garbage_lines() {
        let input = "BEGIN:VCALENDAR\nVERSION:2.0\ngarbage line\nBEGIN:VEVENT\nUID:x\n\
                     BEGIN:VALARM\nTRIGGER:-PT30M\nEND:VALARM\nEND:VEVENT\nEND:VCALENDAR\n";
        let mut stats = ParseStats::default();
        let roots = parse_components(input, &mut stats);
        assert_eq!(roots.len(), 1);
        let cal = &roots[0];
        assert_eq!(cal.name, "VCALENDAR");
        assert_eq!(cal.prop("VERSION").expect("VERSION").value, "2.0");
        assert_eq!(stats.skipped_lines, 1, "콜론 없는 줄 스킵");
        let event = &cal.children[0];
        assert_eq!(event.name, "VEVENT");
        assert_eq!(event.prop("UID").expect("UID").value, "x");
        let alarm = &event.children[0];
        assert_eq!(alarm.name, "VALARM");
        assert_eq!(alarm.prop("TRIGGER").expect("TRIGGER").value, "-PT30M");
    }

    #[test]
    fn unterminated_components_are_promoted_to_root() {
        let input = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:x";
        let mut stats = ParseStats::default();
        let roots = parse_components(input, &mut stats);
        assert_eq!(roots.len(), 2, "VCALENDAR와 미종료 VEVENT 모두 루트에");
        assert_eq!(roots[1].name, "VEVENT");
    }

    #[test]
    fn unmatched_end_is_counted_as_skipped() {
        let mut stats = ParseStats::default();
        let roots = parse_components("END:VEVENT\nA:1", &mut stats);
        // 짝 없는 END는 버려지고 A:1만 ROOT 프로퍼티가 된다.
        assert!(roots.is_empty());
        assert_eq!(stats.skipped_lines, 1);
    }

    #[test]
    fn component_lookup_helpers() {
        let input = "BEGIN:VEVENT\nUID:a\nEXDATE:20261104T100000\nEXDATE:20261109T100000\nEND:VEVENT\n";
        let mut stats = ParseStats::default();
        let roots = parse_components(input, &mut stats);
        let event = &roots[0];
        assert_eq!(event.props_named("EXDATE").len(), 2);
        assert!(event.prop("RRULE").is_none());
    }
}
