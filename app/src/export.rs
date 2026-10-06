//! 3차 GitHub 조사(wigolo, 2026-09-30 저녁) 순수 함수 모음.
//!
//! - 날짜로 이동 — caltui `:` date jump · Compass 키보드 동등성 · Proton 단축키.
//! - CSV 내보내기(Outlook 열 형식) — SteveTheKiller/Killendar "CSV in Outlook's
//!   column format both ways".
//! - 인쇄용 월 HTML — Killendar "a themed month-by-month web page out with a print
//!   stylesheet" · Pebbles-Calendar(인쇄 PDF 달력).
//!
//! 모두 UI·저장소 비의존 순수 함수 — 단위 테스트 대상.

use application::chrono::{Datelike, Duration, NaiveDate, Timelike};
use application::{OccurrenceItem, TzName};
use domain::EventTime;

// ───────────────────────────── 날짜로 이동 ─────────────────────────────

/// 이동 명령 접두·접미어 — 떼고 날짜만 해석한다.
const GOTO_WORDS: [&str; 8] = ["날짜로 이동", "로 이동", "으로 이동", "이동", "가기", "goto", "go", "g"];

/// 팔레트 입력 → 이동할 날짜(순수). 해석 못 하면 `None`.
///
/// 지원: `2026-10-15`·`2026.10.15`·`2026/10/15`, `2027년 3월`(1일)·`2027년 3월 5일`,
/// `10월`(올해 1일)·`10월 15일`, `10/15`·`10.15`, `15일`(이번 달), 오늘·내일·모레·
/// 어제·그제, `+3`/`-7`(오늘 기준 일수), `다음 달`·`지난 달`·`다음 주`·`지난 주`.
/// 자연어 일정 파서와 달리 연도를 넘기지 않는다(과거로 이동도 의도일 수 있다).
pub fn parse_goto_date(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    let mut t = text.trim().to_lowercase();
    for w in GOTO_WORDS {
        if let Some(r) = t.strip_suffix(w) {
            t = r.trim().to_string();
        }
        if let Some(r) = t.strip_prefix(&format!("{w} ")) {
            t = r.trim().to_string();
        }
    }
    let t = t.trim_end_matches(['로', '으']).trim();
    if t.is_empty() {
        return None;
    }
    match t {
        "오늘" | "today" => return Some(today),
        "내일" | "tomorrow" => return Some(today + Duration::days(1)),
        "모레" => return Some(today + Duration::days(2)),
        "어제" | "yesterday" => return Some(today - Duration::days(1)),
        "그제" | "그저께" => return Some(today - Duration::days(2)),
        "다음 주" | "다음주" => return Some(today + Duration::days(7)),
        "지난 주" | "지난주" | "저번 주" | "저번주" => return Some(today - Duration::days(7)),
        "다음 달" | "다음달" => return today.checked_add_months(application::chrono::Months::new(1)),
        "지난 달" | "지난달" | "저번 달" | "저번달" => {
            return today.checked_sub_months(application::chrono::Months::new(1))
        }
        _ => {}
    }
    // 상대 일수.
    if let Some(n) = t.strip_prefix('+').and_then(|n| n.parse::<i64>().ok()) {
        return today.checked_add_signed(Duration::days(n.min(3650)));
    }
    if let Some(n) = t.strip_prefix('-').and_then(|n| n.parse::<i64>().ok()) {
        return today.checked_sub_signed(Duration::days(n.min(3650)));
    }
    // 숫자 구분자 형식 — 2026-10-15 / 10-15 / 10.15 / 10/15.
    let parts: Vec<&str> = t.split(['-', '.', '/']).map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.len() >= 2 && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit())) {
        let n: Vec<u32> = parts.iter().filter_map(|p| p.parse().ok()).collect();
        return match n.as_slice() {
            [y, m, d] if *y >= 1900 => NaiveDate::from_ymd_opt(*y as i32, *m, *d),
            [y, m] if *y >= 1900 => NaiveDate::from_ymd_opt(*y as i32, *m, 1),
            [m, d] => NaiveDate::from_ymd_opt(today.year(), *m, *d),
            _ => None,
        };
    }
    // 한국어 년·월·일 토큰.
    let (mut y, mut m, mut d) = (None::<i32>, None::<u32>, None::<u32>);
    for w in t.split_whitespace() {
        let (num, unit) = w.split_at(w.find(|c: char| !c.is_ascii_digit()).unwrap_or(w.len()));
        let Ok(v) = num.parse::<u32>() else { return None };
        match unit {
            "년" => y = Some(v as i32),
            "월" => m = Some(v),
            "일" => d = Some(v),
            _ => return None,
        }
    }
    match (y, m, d) {
        (None, None, None) => None,
        (y, Some(m), d) => NaiveDate::from_ymd_opt(y.unwrap_or(today.year()), m, d.unwrap_or(1)),
        (Some(y), None, None) => NaiveDate::from_ymd_opt(y, 1, 1),
        (None, None, Some(d)) => NaiveDate::from_ymd_opt(today.year(), today.month(), d),
        _ => None,
    }
}

/// 입력이 순수한 이동 명령인가 — 이동 접두어(g·go·goto)로 시작하거나 날짜 외 단어가
/// 없으면 참. 이때는 자연어 일정 프리뷰("g"라는 제목의 일정)를 띄우지 않는다.
pub fn is_pure_goto(text: &str, today: NaiveDate) -> bool {
    let t = text.trim().to_lowercase();
    if parse_goto_date(&t, today).is_none() {
        return false;
    }
    let first = t.split_whitespace().next().unwrap_or("");
    matches!(first, "g" | "go" | "goto") || t.ends_with("이동") || t.ends_with("가기")
        || !t.chars().any(|c| c.is_alphabetic() && !matches!(c, '년' | '월' | '일'))
        || matches!(t.as_str(), "오늘" | "내일" | "모레" | "어제" | "그제" | "그저께" | "다음 주" | "다음주" | "지난 주" | "지난주" | "다음 달" | "다음달" | "지난 달" | "지난달" | "today" | "tomorrow" | "yesterday")
}

/// 이동 미리보기 라벨 — "2026년 10월 15일 (목)" + 오늘 기준 상대 표기.
pub fn goto_label(date: NaiveDate, today: NaiveDate) -> String {
    const WD: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
    let diff = (date - today).num_days();
    let rel = match diff {
        0 => "오늘".to_string(),
        1 => "내일".to_string(),
        -1 => "어제".to_string(),
        n if n > 0 => format!("{n}일 뒤"),
        n => format!("{}일 전", -n),
    };
    format!(
        "{}년 {}월 {}일 ({}) · {rel}",
        date.year(),
        date.month(),
        date.day(),
        WD[date.weekday().num_days_from_monday() as usize]
    )
}

// ───────────────────────────── CSV(Outlook) ─────────────────────────────

/// Outlook 가져오기 열(영문 헤더 — Outlook·Google 가져오기가 인식하는 이름).
pub const CSV_HEADER: [&str; 8] =
    ["Subject", "Start Date", "Start Time", "End Date", "End Time", "All day event", "Description", "Location"];

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn us_date(d: NaiveDate) -> String {
    format!("{:02}/{:02}/{}", d.month(), d.day(), d.year())
}

fn us_time(h: u32, m: u32) -> String {
    let (ampm, h12) = if h < 12 { ("AM", h) } else { ("PM", h - 12) };
    format!("{}:{:02} {ampm}", if h12 == 0 { 12 } else { h12 }, m)
}

/// 회차들 → Outlook CSV(UTF-8 BOM·CRLF — Excel이 한글을 깨지 않게). 반복은
/// 펼친 회차 단위다(CSV에는 반복 규칙 열이 없다). 시간은 `view_tz` 벽시계.
pub fn to_outlook_csv(items: &[OccurrenceItem], view_tz: &TzName) -> String {
    let mut rows: Vec<(String, String)> = Vec::new(); // (정렬 키, 줄)
    for it in items {
        let e = &it.event;
        let desc = e.description.clone().unwrap_or_default();
        let loc = e.location.as_ref().map(|l| l.display_name.clone()).unwrap_or_default();
        let (sd, st, ed, et, all_day, key) = match &it.occurrence.when {
            EventTime::AllDay { start, end_exclusive } => {
                // Outlook 종일은 끝 날짜를 포함 마지막 날로 적는다.
                let last = (*end_exclusive - Duration::days(1)).max(*start);
                (us_date(*start), String::new(), us_date(last), String::new(), "True", format!("{start}T00:00"))
            }
            EventTime::Timed { start, end, .. } => {
                let s = start.with_timezone(&view_tz.tz());
                let en = end.with_timezone(&view_tz.tz());
                (
                    us_date(s.date_naive()),
                    us_time(s.hour(), s.minute()),
                    us_date(en.date_naive()),
                    us_time(en.hour(), en.minute()),
                    "False",
                    s.naive_local().format("%Y-%m-%dT%H:%M").to_string(),
                )
            }
        };
        let line = [csv_field(&e.title), sd, st, ed, et, all_day.to_string(), csv_field(&desc), csv_field(&loc)].join(",");
        rows.push((key, line));
    }
    rows.sort();
    let mut out = String::from("\u{feff}");
    out.push_str(&CSV_HEADER.join(","));
    out.push_str("\r\n");
    for (_, l) in rows {
        out.push_str(&l);
        out.push_str("\r\n");
    }
    out
}

// ───────────────────────────── 인쇄용 월 HTML ─────────────────────────────

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// 인쇄용 노트 HTML — 제목·날짜·본문(마크다운 살균 렌더). 단독 파일(외부 리소스 없음), A4 세로.
/// 브라우저에서 ⌘P로 PDF. 제목은 이스케이프, 본문은 note_render 살균기에 맡긴다.
pub fn note_print_html(title: &str, body: &str, date: NaiveDate) -> String {
    let rendered = crate::note_render::render(body);
    let esc = html_escape(title);
    format!(
        r#"<!doctype html>
<html lang="ko">
<head>
<meta charset="utf-8">
<title>{esc}</title>
<style>
  :root {{ color-scheme: light; }}
  body {{ font-family: "Apple SD Gothic Neo", "Malgun Gothic", sans-serif; max-width: 760px; margin: 0 auto; padding: 32px 24px; color: #111; line-height: 1.7; }}
  header {{ border-bottom: 2px solid #111; padding-bottom: 12px; margin-bottom: 24px; }}
  header h1 {{ font-size: 26px; margin: 0 0 6px; }}
  header .meta {{ color: #666; font-size: 13px; }}
  img {{ max-width: 100%; }}
  table {{ border-collapse: collapse; }}
  th, td {{ border: 1px solid #ccc; padding: 4px 8px; }}
  pre {{ background: #f5f5f5; border: 1px solid #e0e0e0; border-left: 3px solid #bbb; padding: 12px 14px; border-radius: 8px; overflow: auto; }}
  pre, code {{ font-family: ui-monospace, Menlo, Consolas, monospace; }}
  code {{ font-size: .88em; background: #f2f2f2; border-radius: 4px; padding: .08em 4px; }}
  pre code {{ background: none; padding: 0; font-size: 12.5px; line-height: 1.55; }}
  .tok-kw {{ color: #8250df; font-weight: 600; }}
  .tok-str {{ color: #116329; }}
  .tok-com {{ color: #6e7781; font-style: italic; }}
  .tok-num {{ color: #953800; }}
  @media print {{
    body {{ padding: 0; }}
    header {{ border-bottom-color: #000; }}
    a {{ color: inherit; }}
  }}
</style>
</head>
<body>
<header><h1>{esc}</h1><div class="meta">{date}</div></header>
<main>
{rendered}
</main>
</body>
</html>
"#,
        date = date.format("%Y-%m-%d"),
    )
}

/// 한 달 격자 날짜(주 시작 설정 반영, 5~6주).
fn month_grid(month_first: NaiveDate, week_mon: bool) -> Vec<NaiveDate> {
    let off = if week_mon {
        month_first.weekday().num_days_from_monday()
    } else {
        month_first.weekday().num_days_from_sunday()
    } as i64;
    let start = month_first - Duration::days(off);
    let next = month_first.checked_add_months(application::chrono::Months::new(1)).expect("다음 달");
    let days = (next - start).num_days();
    let weeks = (days + 6) / 7;
    (0..weeks * 7).map(|i| start + Duration::days(i)).collect()
}

/// 인쇄용 월 달력 HTML(단독 파일 — 외부 리소스 없음, A4 가로 인쇄 스타일).
/// `holidays`는 (날짜, 이름). 셀마다 최대 6개 일정 + "외 N개".
pub fn month_print_html(
    month_first: NaiveDate,
    items: &[OccurrenceItem],
    view_tz: &TzName,
    week_mon: bool,
    holidays: &[(NaiveDate, String)],
    accent: &str,
) -> String {
    let grid = month_grid(month_first, week_mon);
    let heads: Vec<&str> = if week_mon {
        vec!["월", "화", "수", "목", "금", "토", "일"]
    } else {
        vec!["일", "월", "화", "수", "목", "금", "토"]
    };
    // 날짜별 일정(종일 먼저, 그다음 시각 순).
    let mut by_day: std::collections::BTreeMap<NaiveDate, Vec<(String, String)>> = Default::default();
    for it in items {
        match &it.occurrence.when {
            EventTime::AllDay { start, end_exclusive } => {
                let mut d = *start;
                while d < *end_exclusive {
                    by_day.entry(d).or_default().push(("0".into(), html_escape(&it.event.title)));
                    d += Duration::days(1);
                }
            }
            EventTime::Timed { start, .. } => {
                let s = start.with_timezone(&view_tz.tz());
                by_day.entry(s.date_naive()).or_default().push((
                    format!("1{:02}{:02}", s.hour(), s.minute()),
                    format!("<b>{:02}:{:02}</b> {}", s.hour(), s.minute(), html_escape(&it.event.title)),
                ));
            }
        }
    }
    let accent = if crate::theme::parse_hex_color(accent).is_some() { accent } else { crate::theme::FALLBACK_ACCENT };
    let mut body = String::new();
    for week in grid.chunks(7) {
        body.push_str("<tr>");
        for d in week {
            let mut cls = Vec::new();
            if d.month() != month_first.month() {
                cls.push("out");
            }
            let hol = holidays.iter().find(|(h, _)| h == d).map(|(_, n)| n.as_str());
            use application::chrono::Weekday;
            if hol.is_some() || d.weekday() == Weekday::Sun {
                cls.push("red");
            } else if d.weekday() == Weekday::Sat {
                cls.push("sat");
            }
            body.push_str(&format!("<td class=\"{}\"><div class=\"dn\"><span>{}</span>", cls.join(" "), d.day()));
            if let Some(n) = hol {
                body.push_str(&format!("<em>{}</em>", html_escape(n)));
            }
            body.push_str("</div>");
            if let Some(list) = by_day.get_mut(d) {
                list.sort();
                for (_, label) in list.iter().take(6) {
                    body.push_str(&format!("<div class=\"ev\">{label}</div>"));
                }
                if list.len() > 6 {
                    body.push_str(&format!("<div class=\"more\">외 {}개</div>", list.len() - 6));
                }
            }
            body.push_str("</td>");
        }
        body.push_str("</tr>\n");
    }
    let title = format!("{}년 {}월", month_first.year(), month_first.month());
    format!(
        r#"<!doctype html>
<html lang="ko"><head><meta charset="utf-8"><title>{title}</title>
<style>
@page {{ size: A4 landscape; margin: 10mm; }}
* {{ box-sizing: border-box; }}
body {{ margin: 0; padding: 16px; font-family: 'Pretendard', -apple-system, 'Apple SD Gothic Neo', 'Malgun Gothic', sans-serif; color: #1a1d29; }}
h1 {{ margin: 0 0 10px; font-size: 22px; }}
h1 small {{ color: #8b92a3; font-size: 12px; font-weight: 500; margin-left: 8px; }}
table {{ width: 100%; border-collapse: collapse; table-layout: fixed; }}
th {{ font-size: 12px; color: #4a5060; padding: 6px 0; border-bottom: 2px solid {accent}; }}
td {{ height: 104px; vertical-align: top; border: 1px solid #dfe3ea; padding: 4px 5px; font-size: 10.5px; overflow: hidden; }}
.dn {{ display: flex; justify-content: space-between; gap: 4px; font-size: 12px; font-weight: 700; margin-bottom: 2px; }}
.dn em {{ font-style: normal; font-weight: 500; font-size: 10px; order: -1; }}
.red .dn {{ color: #d92d20; }} .sat .dn {{ color: #2e6bff; }}
.out {{ background: #f6f7f9; }} .out .dn, .out .ev {{ opacity: .45; }}
.ev {{ white-space: nowrap; overflow: hidden; text-overflow: ellipsis; line-height: 1.45; }}
.ev b {{ font-weight: 600; color: #4a5060; font-variant-numeric: tabular-nums; }}
.more {{ color: #8b92a3; }}
@media print {{ body {{ padding: 0; }} .noprint {{ display: none; }} }}
.noprint {{ margin: 0 0 10px; font-size: 12px; color: #4a5060; }}
</style></head>
<body><h1>{title}<small>Calendar에서 내보냄</small></h1>
<p class="noprint">인쇄: ⌘P / Ctrl+P (가로 방향 권장)</p>
<table><thead><tr>{heads}</tr></thead><tbody>
{body}</tbody></table></body></html>
"#,
        heads = heads.iter().map(|h| format!("<th>{h}</th>")).collect::<String>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    #[test]
    fn goto_date_formats() {
        let today = d(2026, 9, 30);
        assert_eq!(parse_goto_date("2026-10-15", today), Some(d(2026, 10, 15)));
        assert_eq!(parse_goto_date("2027.3.1", today), Some(d(2027, 3, 1)));
        assert_eq!(parse_goto_date("2027/03", today), Some(d(2027, 3, 1)));
        assert_eq!(parse_goto_date("10/15", today), Some(d(2026, 10, 15)));
        assert_eq!(parse_goto_date("3월", today), Some(d(2026, 3, 1)), "연도 넘김 없음 — 과거 이동 허용");
        assert_eq!(parse_goto_date("2027년 3월 5일로 이동", today), Some(d(2027, 3, 5)));
        assert_eq!(parse_goto_date("15일", today), Some(d(2026, 9, 15)));
        assert_eq!(parse_goto_date("내일", today), Some(d(2026, 10, 1)));
        assert_eq!(parse_goto_date("다음 달", today), Some(d(2026, 10, 30)));
        assert_eq!(parse_goto_date("+10", today), Some(d(2026, 10, 10)));
        assert_eq!(parse_goto_date("-30", today), Some(d(2026, 8, 31)));
        assert_eq!(parse_goto_date("g 2026-12-25", today), Some(d(2026, 12, 25)));
        assert_eq!(parse_goto_date("2026년", today), Some(d(2026, 1, 1)));
    }

    #[test]
    fn note_print_html은_제목을_이스케이프하고_본문을_렌더한다() {
        let h = note_print_html(
            "회<strong>의</strong><script>alert(1)</script>",
            "# 안녕\n\n본문 **굵게**",
            d(2026, 10, 1),
        );
        assert!(!h.contains("<script>alert"), "제목은 이스케이프");
        assert!(h.contains("회&lt;strong&gt;의"), "{h}");
        assert!(h.contains("<h1>안녕</h1>"), "본문 마크다운 렌더: {h}");
        assert!(h.contains("<strong>굵게</strong>"));
        assert!(h.contains("2026-10-01"), "날짜 표기");
        assert!(h.contains("@media print"), "인쇄 스타일");
        assert!(!h.contains("http://") && !h.contains("https://"), "외부 리소스 없음");
    }

    #[test]
    fn goto_date_rejects_non_dates() {
        let today = d(2026, 9, 30);
        for s in ["", "회의", "내일 회의", "2월 30일", "13/1", "3시", "abc-def", "이동"] {
            assert_eq!(parse_goto_date(s, today), None, "{s}");
        }
    }

    #[test]
    fn pure_goto_detection() {
        let today = d(2026, 9, 30);
        for t in ["g 10월 15일", "2026-12-25", "10월 15일", "10/15", "내일", "3월로 이동", "+7"] {
            assert!(is_pure_goto(t, today), "{t}");
        }
        for t in ["내일 회의", "10월 15일 치과", "회의"] {
            assert!(!is_pure_goto(t, today), "{t}");
        }
    }

    #[test]
    fn goto_label_relative() {
        let today = d(2026, 9, 30);
        assert_eq!(goto_label(d(2026, 10, 15), today), "2026년 10월 15일 (목) · 15일 뒤");
        assert_eq!(goto_label(today, today), "2026년 9월 30일 (수) · 오늘");
        assert_eq!(goto_label(d(2026, 9, 29), today), "2026년 9월 29일 (화) · 어제");
    }

    #[test]
    fn csv_quoting_and_times() {
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(us_time(0, 5), "12:05 AM");
        assert_eq!(us_time(12, 0), "12:00 PM");
        assert_eq!(us_time(15, 30), "3:30 PM");
        assert_eq!(us_date(d(2026, 3, 9)), "03/09/2026");
    }

    #[test]
    fn month_grid_shapes() {
        // 2026-02-01은 일요일 — 월요일 시작이면 1월 26일부터, 6주 미만.
        let g = month_grid(d(2026, 2, 1), true);
        assert_eq!(g[0], d(2026, 1, 26));
        assert_eq!(g.len() % 7, 0);
        assert!(g.contains(&d(2026, 2, 28)));
        let s = month_grid(d(2026, 2, 1), false);
        assert_eq!(s[0], d(2026, 2, 1), "일요일 시작이면 1일부터");
        assert_eq!(s.len(), 28, "2026년 2월 일요일 시작 = 정확히 4주");
    }

    fn seoul() -> TzName {
        TzName::new("Asia/Seoul").unwrap()
    }

    fn timed(title: &str, day: NaiveDate, sh: u32, eh: u32) -> OccurrenceItem {
        use application::{AccountId, CalendarId, EventId, SourceRef};
        let when = EventTime::from_wall_clock(day.and_hms_opt(sh, 0, 0).unwrap(), day.and_hms_opt(eh, 0, 0).unwrap(), seoul()).unwrap();
        let mut e = application::Event::new(EventId::generate(), SourceRef::local(AccountId::generate()), CalendarId::generate(), title, when.clone());
        e.location = Some(domain::Location::new("회의실 A, 3층"));
        OccurrenceItem { occurrence: application::Occurrence { original_date: day, when }, event: e }
    }

    fn all_day(title: &str, start: NaiveDate, days: u32) -> OccurrenceItem {
        use application::{AccountId, CalendarId, EventId, SourceRef};
        let when = EventTime::all_day_days(start, days).unwrap();
        let e = application::Event::new(EventId::generate(), SourceRef::local(AccountId::generate()), CalendarId::generate(), title, when.clone());
        OccurrenceItem { occurrence: application::Occurrence { original_date: start, when }, event: e }
    }

    #[test]
    fn outlook_csv_rows_sorted_and_quoted() {
        let items = vec![
            timed("오후 \"리뷰\"", d(2026, 10, 2), 15, 16),
            all_day("추석 연휴", d(2026, 9, 24), 3),
            timed("스탠드업", d(2026, 10, 1), 9, 10),
        ];
        let csv = to_outlook_csv(&items, &seoul());
        assert!(csv.starts_with('\u{feff}'), "BOM");
        let lines: Vec<&str> = csv.trim_start_matches('\u{feff}').split("\r\n").filter(|l| !l.is_empty()).collect();
        assert_eq!(lines[0], CSV_HEADER.join(","));
        assert_eq!(lines[1], "추석 연휴,09/24/2026,,09/26/2026,,True,,", "종일 끝 = 마지막 날 포함");
        assert_eq!(lines[2], "스탠드업,10/01/2026,9:00 AM,10/01/2026,10:00 AM,False,,\"회의실 A, 3층\"");
        assert!(lines[3].starts_with("\"오후 \"\"리뷰\"\"\",10/02/2026,3:00 PM"), "{}", lines[3]);
        assert_eq!(lines.len(), 4);
    }

    #[test]
    fn month_print_html_cells() {
        let items = vec![
            timed("<script>x</script>", d(2026, 10, 1), 9, 10),
            all_day("여행", d(2026, 10, 3), 2),
        ];
        let hol = vec![(d(2026, 10, 3), "개천절".to_string())];
        let html = month_print_html(d(2026, 10, 1), &items, &seoul(), true, &hol, "#2E6BFF");
        assert!(html.contains("<title>2026년 10월</title>"));
        assert!(html.contains("&lt;script&gt;"), "제목 이스케이프");
        assert!(!html.contains("<script>"));
        assert!(html.contains("<b>09:00</b>"));
        assert_eq!(html.matches(">여행<").count(), 2, "2일 종일은 두 칸");
        assert!(html.contains("<em>개천절</em>"));
        assert!(html.contains("@page { size: A4 landscape"));
        assert!(html.contains("border-bottom: 2px solid #2E6BFF"));
        assert_eq!(html.matches("<tr>").count(), 1 + 5, "머리 + 2026년 10월 월요일 시작 5주");
        let bad = month_print_html(d(2026, 10, 1), &[], &seoul(), false, &[], "red; }</style><script>");
        assert!(!bad.contains("<script>"), "accent도 hex만 허용");
    }

    #[test]
    fn html_escapes_titles() {
        assert_eq!(html_escape("<b>&\""), "&lt;b&gt;&amp;&quot;");
    }
}
