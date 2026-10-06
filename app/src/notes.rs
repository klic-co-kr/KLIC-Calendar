//! 노트 1차(MVP) — 업무일지·회의 노트(로컬 SQLite 정본) + 회의 노트의 Google 일정 메모 반영.
//!
//! - 노트 정본은 로컬(`notes` 테이블). Google에는 노트가 아니라 **일정 메모 안의
//!   요약 블록**만 쓴다(구분선 사이). 블록 밖의 기존 메모는 그대로 두고, 외부 동기화
//!   도구의 끝줄(`[SyncHash: …]` 등 줄 필터에 걸리는 줄)은 계속 맨 끝에 남긴다.
//! - 반복 일정은 시리즈 메모 하나를 공유하므로 블록은 하나 — 가장 최근 저장한 회차의
//!   노트가 들어간다(헤더에 날짜 표기).
//! - 템플릿은 저장본(원문) 기준으로 채운다 — 화면 마스킹(김O경)이 노트·Google에
//!   구워지지 않게.

use std::collections::HashSet;

use application::{AppCommand, CommandEffect, EventId, NaiveDate, Note, NoteKind, OccurrenceItem};
use application::chrono::{DateTime, FixedOffset};
use dioxus::prelude::*;

use crate::context;
use crate::state::UiState;
use crate::viewmodel;

/// 메모 블록 시작 줄(뒤에 ` · YYYY-MM-DD`).
pub const BLOCK_START: &str = "──── 📝 회의 노트";
/// 메모 블록 끝 줄.
pub const BLOCK_END: &str = "──── 📝 끝";
/// Google 메모에 넣을 본문 상한(문자) — Google description 한도(8k) 여유.
const BLOCK_MAX_CHARS: usize = 3000;

// ---------------------------------------------------------------------------
// 순수 — 체크리스트 ↔ 할 일
// ---------------------------------------------------------------------------

/// 노트에서 만든 할 일 표식(할 일 notes 칸에 넣는다 — UI에 노출되지 않는다).
pub fn note_marker(id: &application::NoteId) -> String {
    format!("[note:{id}]")
}

/// `- [ ] 제목` / `* [x] 제목` 한 줄 해석 → (완료, 제목). 제목이 비면 None.
fn parse_check_line(line: &str) -> Option<(bool, String)> {
    let t = line.trim_start();
    let rest = t.strip_prefix("- ").or_else(|| t.strip_prefix("* "))?;
    let (done, text) = if let Some(r) = rest.strip_prefix("[ ]") {
        (false, r)
    } else if let Some(r) = rest.strip_prefix("[x]").or_else(|| rest.strip_prefix("[X]")) {
        (true, r)
    } else {
        return None;
    };
    let text = text.trim();
    (!text.is_empty()).then(|| (done, text.to_string()))
}

/// 노트 본문의 체크리스트 항목(순서 유지, 같은 제목은 처음 것만).
pub fn parse_checklist(body: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    for l in body.lines() {
        if let Some((d, t)) = parse_check_line(l) {
            if !out.iter().any(|(_, x)| *x == t) {
                out.push((d, t));
            }
        }
    }
    out
}

/// 체크리스트 진행률 — (완료, 전체). 체크박스가 하나도 없으면 None.
/// 같은 제목 항목은 parse_checklist 규칙을 따라 하나로 센다.
pub fn checklist_progress(body: &str) -> Option<(usize, usize)> {
    let items = parse_checklist(body);
    if items.is_empty() {
        return None;
    }
    let done = items.iter().filter(|(d, _)| *d).count();
    Some((done, items.len()))
}

/// 연결된 할 일의 완료 상태를 노트 체크박스에 반영(제목 일치 줄만). 바뀐 게 없으면 원문.
pub fn apply_task_status(body: &str, status: &[(String, bool)]) -> String {
    let mut changed = false;
    let lines: Vec<String> = body
        .lines()
        .map(|l| {
            let Some((done, text)) = parse_check_line(l) else { return l.to_string() };
            let Some((_, want)) = status.iter().find(|(t, _)| *t == text) else { return l.to_string() };
            if *want == done {
                return l.to_string();
            }
            changed = true;
            let (from, to) = if *want { ("[ ]", "[x]") } else if l.contains("[X]") { ("[X]", "[ ]") } else { ("[x]", "[ ]") };
            l.replacen(from, to, 1)
        })
        .collect();
    if !changed {
        return body.to_string();
    }
    let mut s = lines.join("\n");
    if body.ends_with('\n') {
        s.push('\n');
    }
    s
}

/// 템플릿 자리표시 치환 — `{{key}}`. 모르는 키는 그대로 둔다.
pub fn render_template(tpl: &str, vars: &[(&str, String)]) -> String {
    let mut s = tpl.to_string();
    for (k, v) in vars {
        s = s.replace(&format!("{{{{{k}}}}}"), v);
    }
    s
}

/// 업무일지 기본 템플릿(설정 `noteTemplateDaily`가 비면 사용).
pub const DEFAULT_DAILY_TEMPLATE: &str =
    "# {{date}} 업무일지\n\n## 오늘 일정\n{{agenda}}\n\n## 한 일\n- \n\n## 이슈 · 메모\n- \n\n## 내일\n- [ ] \n";
/// 회의 노트 기본 템플릿(설정 `noteTemplateMeeting`이 비면 사용).
pub const DEFAULT_MEETING_TEMPLATE: &str =
    "- 일시: {{when}}\n{{attendees}}{{links}}\n## 논의\n- \n\n## 결정\n- \n\n## 할 일\n- [ ] \n";

pub const KEY_TPL_DAILY: &str = "noteTemplateDaily";
pub const KEY_TPL_MEETING: &str = "noteTemplateMeeting";
pub const KEY_TASK_SYNC: &str = "noteTaskSync";
pub const KEY_REFLECT: &str = "noteReflectGoogle";

/// 노트 설정(템플릿·할 일 연동·Google 반영 기본값).
#[derive(Debug, Clone, PartialEq)]
pub struct NoteSettings {
    pub daily_tpl: String,
    pub meeting_tpl: String,
    pub task_sync: bool,
    pub reflect: bool,
}

pub fn read_settings() -> NoteSettings {
    let keys = vec![KEY_TPL_DAILY.into(), KEY_TPL_MEETING.into(), KEY_TASK_SYNC.into(), KEY_REFLECT.into()];
    let kv = match context::ctx().service.dispatch(AppCommand::ReadSettings(keys)) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv,
        _ => Vec::new(),
    };
    let get = |k: &str| kv.iter().find(|(key, _)| key == k).and_then(|(_, v)| v.clone());
    let text = |k: &str, d: &str| get(k).and_then(|v| v.as_str().map(str::to_string)).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| d.to_string());
    NoteSettings {
        daily_tpl: text(KEY_TPL_DAILY, DEFAULT_DAILY_TEMPLATE),
        meeting_tpl: text(KEY_TPL_MEETING, DEFAULT_MEETING_TEMPLATE),
        task_sync: get(KEY_TASK_SYNC).and_then(|v| v.as_bool()).unwrap_or(true),
        reflect: get(KEY_REFLECT).and_then(|v| v.as_bool()).unwrap_or(true),
    }
}

// ---------------------------------------------------------------------------
// 순수 — 메모 블록 병합
// ---------------------------------------------------------------------------

fn collapse(lines: &[&str]) -> String {
    // 연속 빈 줄 1개로, 앞뒤 빈 줄 제거.
    let mut out: Vec<&str> = Vec::new();
    for l in lines {
        if l.trim().is_empty() && out.last().is_none_or(|p| p.trim().is_empty()) {
            continue;
        }
        out.push(l);
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// 메모에서 노트 블록을 걷어낸다(없으면 정리만).
pub fn strip_block(desc: &str) -> String {
    let lines: Vec<&str> = desc.lines().collect();
    let start = lines.iter().position(|l| l.trim_start().starts_with(BLOCK_START));
    let end = start.and_then(|s| lines[s..].iter().position(|l| l.trim() == BLOCK_END).map(|i| s + i));
    match (start, end) {
        (Some(s), Some(e)) => {
            let rest: Vec<&str> = lines[..s].iter().chain(lines[e + 1..].iter()).copied().collect();
            collapse(&rest)
        }
        _ => desc.trim_end().to_string(),
    }
}

/// 메모에 노트 블록을 넣거나 교체한다. `body`가 비면 블록을 뺀다.
/// `tail_filters`(줄 필터)에 걸리는 끝줄들은 블록 뒤로 유지한다.
pub fn merge_block(desc: &str, date: NaiveDate, body: Option<&str>, tail_filters: &[String]) -> String {
    let base = strip_block(desc);
    let Some(body) = body.map(str::trim).filter(|b| !b.is_empty()) else {
        return base;
    };
    let body: String = if body.chars().count() > BLOCK_MAX_CHARS {
        format!("{}…\n(전체 내용은 Calendar 앱 노트)", body.chars().take(BLOCK_MAX_CHARS).collect::<String>())
    } else {
        body.to_string()
    };
    let block = format!("{BLOCK_START} · {date}\n{body}\n{BLOCK_END}");
    let lines: Vec<&str> = base.lines().collect();
    // 끝에서부터 빈 줄·필터 줄 묶음 — 필터 줄이 하나라도 있어야 꼬리로 본다.
    let mut k = lines.len();
    while k > 0 && (lines[k - 1].trim().is_empty() || crate::privacy::line_hidden(lines[k - 1], tail_filters)) {
        k -= 1;
    }
    let tail: Vec<&str> = lines[k..].iter().copied().filter(|l| !l.trim().is_empty()).collect();
    let (head, tail) = if tail.is_empty() { (base.as_str().to_string(), String::new()) } else { (collapse(&lines[..k]), tail.join("\n")) };
    [head.trim_end().to_string(), block, tail].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n\n")
}

/// 메모 안의 링크 줄(http/https URL) — 회의 템플릿 "관련" 칸.
pub fn extract_links(desc: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tok in desc.split_whitespace() {
        let t = tok.trim_matches(|c: char| matches!(c, '<' | '>' | '(' | ')' | '[' | ']' | ',' | '"' | '\''));
        if (t.starts_with("http://") || t.starts_with("https://")) && !out.iter().any(|o| o == t) {
            out.push(t.to_string());
        }
    }
    out
}

/// 업무일지 템플릿 — 그날 일정(시각 · 제목). `tpl`의 `{{date}}`·`{{agenda}}` 치환.
pub fn daily_template_with(tpl: &str, date: NaiveDate, agenda: &[(String, String)]) -> String {
    let list = if agenda.is_empty() {
        "- ".to_string()
    } else {
        agenda.iter().map(|(time, title)| format!("- {time} {title}")).collect::<Vec<_>>().join("\n")
    };
    render_template(tpl, &[("date", date.format("%Y-%m-%d (%a)").to_string()), ("agenda", list)])
}

/// 기본 템플릿의 업무일지.
pub fn daily_template(date: NaiveDate, agenda: &[(String, String)]) -> String {
    daily_template_with(DEFAULT_DAILY_TEMPLATE, date, agenda)
}

/// 회의 노트 템플릿 — `{{when}}`·`{{attendees}}`(줄)·`{{links}}`(줄)·`{{title}}` 치환.
pub fn meeting_template_with(tpl: &str, title: &str, when: &str, attendees: &[String], links: &[String]) -> String {
    let att = if attendees.is_empty() { String::new() } else { format!("- 참석: {}\n", attendees.join(", ")) };
    let lk: String = links.iter().map(|l| format!("- 관련: {l}\n")).collect();
    render_template(tpl, &[("title", title.to_string()), ("when", when.to_string()), ("attendees", att), ("links", lk)])
}

/// 기본 템플릿의 회의 노트.
pub fn meeting_template(when: &str, attendees: &[String], links: &[String]) -> String {
    meeting_template_with(DEFAULT_MEETING_TEMPLATE, "", when, attendees, links)
}

// ---------------------------------------------------------------------------
// 열린 노트 대상 · 표시 마커
// ---------------------------------------------------------------------------

/// 노트 패널이 연 대상.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteTarget {
    pub kind: NoteKind,
    pub date: NaiveDate,
    pub event_id: Option<EventId>,
    /// 패널 머리 제목(일정 제목 / "업무일지").
    pub title: String,
    /// 회의 템플릿 "일시" 칸.
    pub when: String,
    /// 알려진 노트 id. `Some`이면 id로 로드(자유 메모는 항상 Some), `None`이면 슬롯 조회.
    pub id: Option<application::NoteId>,
    /// 새 노트가 첫 저장 때 들어갈 폴더(R5). 저장된 노트를 연 대상은 그 노트의 폴더(표시용).
    pub folder: Option<application::FolderId>,
}

impl NoteTarget {
    /// 저장된 노트에서 대상 — 목록·검색·이슈 허브 공용.
    pub fn from_note(n: &Note) -> Self {
        let title = match n.kind {
            NoteKind::Daily => "업무일지".into(),
            NoteKind::Weekly => "주간보고".into(),
            NoteKind::Meeting | NoteKind::Memo => n.title.clone(),
        };
        Self { kind: n.kind, date: n.date, event_id: n.event_id, title, when: n.date.format("%-m/%-d (%a)").to_string(), id: Some(n.id), folder: n.folder_id }
    }

    /// 새 자유 메모(아직 저장 전) — `id`는 미리 발급한 draft id.
    pub fn new_memo(id: application::NoteId, date: NaiveDate, folder: Option<application::FolderId>) -> Self {
        Self { kind: NoteKind::Memo, date, event_id: None, title: String::new(), when: String::new(), id: Some(id), folder }
    }
}

// ── 분류 필터(스펙 2026-10-02 §3) — 순수 함수 ──

/// 새 메모가 상속할 폴더 — 특정 폴더 필터일 때만(R5).
pub fn inherit_folder(f: &application::NoteFilter) -> Option<application::FolderId> {
    match f.folder {
        application::FolderFilter::Folder(id) => Some(id),
        _ => None,
    }
}

/// 태그 칩 클릭 — 같은 태그면 해제, 아니면 그 태그 1개로(교체).
pub fn toggle_tag(f: &application::NoteFilter, tag: &str) -> application::NoteFilter {
    let same = f.tag.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(tag));
    application::NoteFilter { folder: f.folder, tag: if same { None } else { Some(tag.to_string()) } }
}

/// 폴더 선택 — 태그 필터는 유지(교집합).
pub fn select_folder(f: &application::NoteFilter, folder: application::FolderFilter) -> application::NoteFilter {
    application::NoteFilter { folder, tag: f.tag.clone() }
}

/// 행 태그 칩 — 앞 `max`개 + 나머지 개수("+n").
pub fn chip_overflow(tags: &[String], max: usize) -> (Vec<String>, usize) {
    (tags.iter().take(max).cloned().collect(), tags.len().saturating_sub(max))
}

/// 폴더 점 색상(hue) — id 해시(FNV-1a), 커스터마이즈는 범위 밖.
pub fn folder_hue(id: application::FolderId) -> u16 {
    text_hue(&id.to_string())
}

/// 문자열 → 결정적 hue(0..360) — 태그 칩 색 점 등 표시 전용.
pub fn text_hue(s: &str) -> u16 {
    let mut h: u32 = 0x811c9dc5;
    for b in s.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x01000193);
    }
    (h % 360) as u16
}

/// 삭제 확인 안내 — (직속 자식 폴더 수, 직속 노트 수). 트리의 note_count는 하위 포함이라 뺀다.
pub fn delete_summary(t: &application::FolderTree, id: application::FolderId) -> (usize, u32) {
    let me = t.entries.iter().find(|e| e.folder.id == id).map(|e| e.note_count).unwrap_or(0);
    let kids: Vec<&application::FolderEntry> = t.entries.iter().filter(|e| e.folder.parent_id == Some(id)).collect();
    let kid_sum: u32 = kids.iter().map(|e| e.note_count).sum();
    (kids.len(), me.saturating_sub(kid_sum))
}

/// 자기 포함 하위 폴더 id — 폴더 이동 대상에서 제외(순환 방지 UI측).
pub fn subtree_ids(t: &application::FolderTree, id: application::FolderId) -> std::collections::HashSet<application::FolderId> {
    let mut out: std::collections::HashSet<application::FolderId> = [id].into_iter().collect();
    loop {
        let before = out.len();
        for e in &t.entries {
            if e.folder.parent_id.is_some_and(|p| out.contains(&p)) {
                out.insert(e.folder.id);
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

/// 선택 폴더의 최상위 조상 — 레일에서 강조할 타일. 트리에 없거나 부모 사슬이 끊기거나 순환이면 `None`.
pub fn root_of(t: &application::FolderTree, id: application::FolderId) -> Option<application::FolderId> {
    let mut cur = t.entries.iter().find(|e| e.folder.id == id)?;
    for _ in 0..=t.entries.len() {
        let Some(parent) = cur.folder.parent_id else { return Some(cur.folder.id) };
        cur = t.entries.iter().find(|e| e.folder.id == parent)?;
    }
    None
}

/// 폴더 삭제 뒤의 필터 — 지운 폴더를 보고 있었다면 "전체"로(태그는 유지), 아니면 그대로.
pub fn filter_after_delete(f: &application::NoteFilter, deleted: application::FolderId) -> application::NoteFilter {
    if f.folder == application::FolderFilter::Folder(deleted) {
        select_folder(f, application::FolderFilter::All)
    } else {
        f.clone()
    }
}

/// 폴더별 아이콘 키 맵 — 표시 전용. 키 유효성 검사는 표시 단계(`icons::resolve_icon_key`).
pub type FolderIcons = std::collections::HashMap<application::FolderId, String>;

/// 메모 목록 정렬 — 설정 KV `noteSort` 값. 기본은 최근 수정순(기존 동작).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoteSort {
    #[default]
    Updated,
    Created,
    Title,
}

impl NoteSort {
    pub fn next(self) -> Self {
        match self {
            NoteSort::Updated => NoteSort::Created,
            NoteSort::Created => NoteSort::Title,
            NoteSort::Title => NoteSort::Updated,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            NoteSort::Updated => "최근 수정",
            NoteSort::Created => "생성순",
            NoteSort::Title => "제목",
        }
    }

    pub fn parse(v: &str) -> Self {
        match v {
            "created" => NoteSort::Created,
            "title" => NoteSort::Title,
            _ => NoteSort::Updated,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            NoteSort::Updated => "updated",
            NoteSort::Created => "created",
            NoteSort::Title => "title",
        }
    }
}

pub const KEY_NOTE_SORT: &str = "noteSort";

pub fn read_note_sort() -> NoteSort {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![KEY_NOTE_SORT.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| k == KEY_NOTE_SORT)
            .and_then(|(_, v)| v)
            .and_then(|v| v.as_str().map(NoteSort::parse))
            .unwrap_or_default(),
        _ => NoteSort::default(),
    }
}

pub fn write_note_sort(s: NoteSort) -> bool {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: KEY_NOTE_SORT.into(),
            value: serde_json::Value::String(s.as_str().into()),
            expected_version: None,
        }))
        .is_ok()
}

// ── 메모 글자 크기(⌘+/⌘−/⌘0) ──

/// 메모 본문 글자 크기(px) — CSS `.ne-host .cm-editor`가 `var(--note-zoom)`으로 곱한다.
pub const KEY_NOTE_FONT: &str = "noteFontSize";
pub const NOTE_FONT_DEFAULT: u32 = 15;
pub const NOTE_FONT_MIN: u32 = 12;
pub const NOTE_FONT_MAX: u32 = 24;

/// 미설정(0)은 기본값, 나머지는 12–24로 잠근다.
pub fn clamp_font_size(v: u32) -> u32 {
    if v == 0 { NOTE_FONT_DEFAULT } else { v.clamp(NOTE_FONT_MIN, NOTE_FONT_MAX) }
}

pub fn read_note_font() -> u32 {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![KEY_NOTE_FONT.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| k == KEY_NOTE_FONT)
            .and_then(|(_, v)| v)
            .and_then(|v| v.as_u64())
            .map(|v| clamp_font_size(v as u32))
            .unwrap_or(NOTE_FONT_DEFAULT),
        _ => NOTE_FONT_DEFAULT,
    }
}

pub fn write_note_font(px: u32) -> bool {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: KEY_NOTE_FONT.into(),
            value: serde_json::Value::Number(serde_json::Number::from(px)),
            expected_version: None,
        }))
        .is_ok()
}

/// ⌘+/⌘−는 1px씩, ⌘0은 기본값. 기록 실패도 화면은 바꾼다(표시 전용).
pub fn adjust_font(dir: i32) {
    let cur = read_note_font();
    let next = clamp_font_size(match dir {
        0 => 0,
        d if d < 0 => cur.saturating_sub(d.unsigned_abs()),
        d => cur.saturating_add(d as u32),
    });
    let _ = write_note_font(next);
    apply_font_css(next);
}

/// 저장된 크기를 화면에 적용 — 부팅 복원 때 1회.
pub fn apply_font_size() {
    apply_font_css(read_note_font());
}

fn apply_font_css(px: u32) {
    let zoom = px as f64 / NOTE_FONT_DEFAULT as f64;
    document::eval(&format!("document.documentElement.style.setProperty('--note-zoom', '{zoom}')"));
}

// ── 코드블록 색상(2026-10-05) ──

/// 코드 색상군 — (설정 키, CSS 변수). 값은 #RRGGBB 또는 빈 값(기본).
/// bg=배경, fg=글자, kw=키워드, str=문자열, num=숫자(주석·나머지는 테마 따름).
pub const CODE_COLOR_VARS: &[(&str, &str)] = &[
    ("noteCodeColor", "--note-code-bg"),
    ("noteCodeFg", "--note-code-fg"),
    ("noteTokKw", "--note-tok-kw"),
    ("noteTokStr", "--note-tok-str"),
    ("noteTokNum", "--note-tok-num"),
];

/// 코드블록 배경색(#RRGGBB). 빈 값=기본(잉크 믹스). 저장 키 `noteCodeColor`.
pub const KEY_CODE_COLOR: &str = "noteCodeColor";

/// 유효 hex(#RRGGBB)만 통과 — 나머지는 빈 값(기본)으로 정규화. 순수.
pub fn normalize_hex_color(v: &str) -> String {
    let t = v.trim();
    let hex = t.strip_prefix('#').unwrap_or(t);
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        format!("#{hex}")
    } else {
        String::new()
    }
}

pub fn read_code_color() -> String {
    read_hex_setting(KEY_CODE_COLOR)
}

pub fn write_code_color(hex: &str) -> bool {
    write_hex_setting(KEY_CODE_COLOR, hex)
}

/// 색상군 전체를 화면에 적용 — 부팅 복원·변경 즉시. 빈 값은 변수 제거(기본).
pub fn apply_code_color() {
    for (key, var) in CODE_COLOR_VARS {
        let hex = read_hex_setting(key);
        let js = if hex.is_empty() {
            format!("document.documentElement.style.removeProperty('{var}')")
        } else {
            format!("document.documentElement.style.setProperty('{var}', '{hex}')")
        };
        document::eval(&js);
    }
}

/// 설정 키 하나를 읽어 정규화된 hex로(없으면 빈 값).
pub fn read_hex_setting(key: &str) -> String {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![key.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| v)
            .and_then(|v| v.as_str().map(str::to_string))
            .map(|v| normalize_hex_color(&v))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

pub fn write_hex_setting(key: &str, hex: &str) -> bool {
    let v = normalize_hex_color(hex);
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: key.into(),
            value: if v.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(v) },
            expected_version: None,
        }))
        .is_ok()
}

// ── 타이프라이터 스크롤(배치 4 §5) ──

/// 커서 줄을 화면 한가운데 유지 — 편집기 토글 KV.
pub const KEY_TYPEWRITER: &str = "typewriterScroll";

pub fn read_typewriter() -> bool {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![KEY_TYPEWRITER.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| k == KEY_TYPEWRITER)
            .and_then(|(_, v)| v)
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        _ => false,
    }
}

pub fn write_typewriter(on: bool) -> bool {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: KEY_TYPEWRITER.into(),
            value: serde_json::Value::Bool(on),
            expected_version: None,
        }))
        .is_ok()
}

// ── 워드랩 토글(배치 5 §6) ──

/// 긴 줄 접기 — 기본 켬(마크다운 본문 관례).
pub const KEY_WORD_WRAP: &str = "noteWordWrap";

pub fn read_word_wrap() -> bool {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![KEY_WORD_WRAP.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| k == KEY_WORD_WRAP)
            .and_then(|(_, v)| v)
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        _ => true,
    }
}

pub fn write_word_wrap(on: bool) -> bool {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: KEY_WORD_WRAP.into(),
            value: serde_json::Value::Bool(on),
            expected_version: None,
        }))
        .is_ok()
}

// ── 줄 번호 토글(배치 5 §10) ──

/// 편집기 줄 번호 — 기본 끔(산문에는 소음).
pub const KEY_LINE_NUMBERS: &str = "noteLineNumbers";

pub fn read_line_numbers() -> bool {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![KEY_LINE_NUMBERS.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| k == KEY_LINE_NUMBERS)
            .and_then(|(_, v)| v)
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        _ => false,
    }
}

pub fn write_line_numbers(on: bool) -> bool {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: KEY_LINE_NUMBERS.into(),
            value: serde_json::Value::Bool(on),
            expected_version: None,
        }))
        .is_ok()
}

// ── 휴지통 자동 비우기(배치 4 §7) ──

/// 휴지통 보존기간(일) — **0은 자동 비우기 끔(기본)**. 설정 → 노트에서 바꾼다.
/// 기본을 끔으로 둔 이유: 사용자가 모르는 사이 휴지통이 영구 삭제되는 사고를 막기(적대검토).
pub const KEY_TRASH_RETENTION: &str = "trashRetentionDays";
pub const TRASH_RETENTION_DEFAULT: u64 = 0;
/// 손으로 넣은 비정상 값이 Duration 패닉·미래 cutoff로 이어지지 않게 상한을 둔다.
pub const TRASH_RETENTION_MAX: u64 = 3650;

/// 보존기간 cutoff — 0일은 끔(None), 나머지는 now - days. 순수 — 테스트 대상.
pub fn trash_cutoff(now: DateTime<FixedOffset>, days: u64) -> Option<DateTime<FixedOffset>> {
    (days > 0).then(|| now - application::chrono::Duration::days(days as i64))
}

pub fn read_trash_retention() -> u64 {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![KEY_TRASH_RETENTION.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| k == KEY_TRASH_RETENTION)
            .and_then(|(_, v)| v)
            .and_then(|v| v.as_u64())
            .map(|v| v.min(TRASH_RETENTION_MAX))
            .unwrap_or(TRASH_RETENTION_DEFAULT),
        _ => TRASH_RETENTION_DEFAULT,
    }
}

/// 부팅 때 1회 — 보존기간(0이면 끔) 지난 휴지통 행을 완전 삭제한다. 완전 삭제한 노트 수를
/// 돌려준다. 첨부·버전·Google 반영 정리는 노트별 purge 몫이라 [`purge_note`] 경로를 밟는다 —
/// 한 번의 DELETE로 끝내면 디스크에 첨부가 남는다(휴지통 비우기와 같은 이유, 적대검토 반영).
/// 스캔은 먼저 전부 읽고 지운다 — 페이지를 돌며 지우면 오프셋이 흔들린다.
pub fn purge_expired_trash(ui: &mut UiState) -> usize {
    let now = application::chrono::Utc::now().fixed_offset();
    let Some(cutoff) = trash_cutoff(now, read_trash_retention()) else { return 0 };
    let mut expired: Vec<Note> = Vec::new();
    let mut offset = 0u32;
    loop {
        let list = match context::ctx().service.dispatch(AppCommand::ListTrash { limit: 500, offset }) {
            Ok(CommandEffect::Trash(list)) => list,
            _ => Vec::new(),
        };
        let n = list.len();
        for e in &list {
            if e.deleted_at < cutoff {
                expired.push(e.note.clone());
            }
        }
        if n < 500 {
            break;
        }
        offset += 500;
    }
    for note in &expired {
        purge_note(ui, note);
    }
    expired.len()
}

// ── 마크다운 가져오기(배치 4 §8) ──

/// 가져올 수 있는 파일 경로 — 확장자가 .md·.markdown뿐. 순수 — 테스트 대상.
pub fn is_markdown_path(p: &std::path::Path) -> bool {
    p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown")).unwrap_or(false)
}

/// 가져온 본문 1개 최대 크기 — 이 이상은 실패 처리(UI 스레드 동기 읽기라 상한이 필요하다).
pub const IMPORT_MAX_BYTES: u64 = 5 * 1024 * 1024;

/// 파일명에서 확장자(.markdown·.md)를 벗긴다. 순수 — 테스트 대상.
pub fn strip_md_ext(name: &str) -> &str {
    for ext in [".markdown", ".md"] {
        if let Some(stem) = name.strip_suffix(ext) {
            return stem;
        }
    }
    name
}

/// 가져올 제목 계획 — 기존 제목과 충돌하면 "제목 (2)"·"(3)". 앞서 배정한 것도 회피.
/// 빈 이름은 "가져온 메모". 순수 — 테스트 대상.
pub fn import_plan(names: &[String], existing: &[String]) -> Vec<String> {
    let mut taken: HashSet<String> = existing.iter().filter(|t| !t.trim().is_empty()).cloned().collect();
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let base = if name.trim().is_empty() { "가져온 메모" } else { name.trim() };
        let mut title = base.to_string();
        let mut n = 2;
        while taken.contains(&title) {
            title = format!("{base} ({n})");
            n += 1;
        }
        taken.insert(title.clone());
        out.push(title);
    }
    out
}

/// 마크다운 파일들을 메모로(미분류) — 제목은 파일명, 충돌은 번호. .md·.markdown만,
/// 파일당 [`IMPORT_MAX_BYTES`] 상한. (성공 수, 실패 파일 제목 목록).
pub fn import_markdown(paths: &[std::path::PathBuf]) -> (usize, Vec<String>) {
    let items: Vec<(&std::path::PathBuf, String)> = paths
        .iter()
        .filter(|p| is_markdown_path(p))
        .filter_map(|p| p.file_stem().and_then(|s| s.to_str()).map(|n| (p, strip_md_ext(n).to_string())))
        .collect();
    if items.is_empty() {
        let failed = paths.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
        return (0, failed);
    }
    // 충돌 검사는 최근 500건 기준(백링크와 같은 근사) — 방금 가져온 배치가 캐시에
    // 남아 연속 가져오기가 같은 제목을 또 만들지 않게 뒤에서 캐시를 치운다.
    let existing = completion_titles(&recent_notes_cached());
    let plan = import_plan(&items.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>(), &existing);
    let now = application::chrono::Utc::now().fixed_offset();
    let today = viewmodel::today(&context::ctx().view_tz);
    let mut ok = 0usize;
    let mut failed = Vec::new();
    for ((path, _), title) in items.iter().zip(&plan) {
        let too_big = std::fs::metadata(path).map(|m| m.len() > IMPORT_MAX_BYTES).unwrap_or(false);
        if too_big {
            failed.push(title.clone());
            continue;
        }
        match std::fs::read_to_string(path) {
            Ok(body) => {
                let mut n = Note::new(NoteKind::Memo, today, None, title.clone(), body, now);
                n.folder_id = None;
                if context::ctx().service.dispatch(AppCommand::SaveNote(n)).is_ok() {
                    ok += 1;
                } else {
                    failed.push(title.clone());
                }
            }
            Err(_) => failed.push(title.clone()),
        }
    }
    // 방금 저장한 제목이 옛 캐시로 남으면 다음 가져오기·호버·완성이 틀린다 — 치운다.
    hover_cache_clear();
    (ok, failed)
}

// ── 오늘의 할 일(배치 4 §9) ──

/// 전 노트의 미체크 할 일 — (노트 id, 줄 시작 **UTF-16 오프셋**, 텍스트). 완료된 것은 빠진다.
/// 코드 펜스(```·~~~) 안의 예시 줄은 할 일이 아니다. 노트당 `per_note`개만 — 한 노트가
/// 판을 뺏지 않게. 휴지통 노트는 입력에서 이미 빠져 있다(목록 조회가 소프트삭제를 제외한다).
/// 오프셋은 커서 복원(SetCursor)과 같은 UTF-16 코드 단위. 순수 — 테스트 대상.
pub fn open_tasks(notes: &[Note], per_note: usize) -> Vec<(application::NoteId, usize, String)> {
    let mut out = Vec::new();
    for n in notes {
        let mut in_note = 0usize;
        let mut u16off = 0usize;
        let mut fence: Option<&'static str> = None;
        for line in n.body.split_inclusive('\n') {
            let t = line.trim_end_matches('\n').trim_end_matches('\r');
            let trimmed = t.trim_start();
            if fence.is_some() {
                // 닫는 펜스 — 열 때와 같은 표시(``` 또는 ~~~)로 시작하는 줄.
                if trimmed.starts_with(fence.unwrap()) && trimmed.trim_end_matches(['`', '~']).is_empty() {
                    fence = None;
                }
            } else if let Some(mark) = ["```", "~~~"].iter().find(|m| trimmed.starts_with(**m)) {
                fence = Some(*mark);
            } else if let Some((false, text)) = parse_check_line(t) {
                // 기호뿐인 표기(">"·"..." 같은 자리표시)는 할 일이 아니다(실사용 피드백).
                if text.chars().any(|c| c.is_alphanumeric()) && in_note < per_note {
                    out.push((n.id, u16off, text));
                    in_note += 1;
                    if in_note >= per_note {
                        break;
                    }
                }
            }
            u16off += line.encode_utf16().count();
        }
    }
    out
}

// ── 고아 노트(배치 4 §10) ──

/// 위키링크로 이어지지 않은 메모 — 내보내는 링크도, 받는 링크도 없는 것. 자동 생성 노트
/// (일일·주간보고·회의)는 후보에서 뺀다(링크 없는 게 본래 흔함). 자기 자신만 가리키는 링크는
/// 이어진 것으로 보지 않는다. 순수 — 테스트 대상.
pub fn orphan_notes(notes: &[Note]) -> Vec<application::NoteId> {
    let mut has_out: HashSet<application::NoteId> = HashSet::new();
    let mut has_in: HashSet<application::NoteId> = HashSet::new();
    for n in notes {
        for t in wiki_links_in(&n.body) {
            if let Some(target) = resolve_wiki(&t, notes) {
                if target != n.id {
                    has_out.insert(n.id);
                    has_in.insert(target);
                }
            }
        }
    }
    notes
        .iter()
        .filter(|n| n.kind == NoteKind::Memo && !has_out.contains(&n.id) && !has_in.contains(&n.id))
        .map(|n| n.id)
        .collect()
}

/// 본문 발췌 — 첫 부분 최대 max글자(그래프핌), 줄바꿈은 공백으로. 잘리면 말줄임.
pub fn excerpt(body: &str, max: usize) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    let flat = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return String::new();
    }
    let total = flat.graphemes(true).count();
    let mut s: String = flat.graphemes(true).take(max).collect();
    if total > max {
        s.push('…');
    }
    s
}

/// 호버 프리뷰·위키링크 완성이 함께 쓰는 최근 노트 500건 — 발화 때마다 읽지 않게
/// 3초 TTL로 들고 있다. 둘 다 근사면 충분하다(새 메모는 최대 3초 뒤 보임).
const HOVER_TTL: std::time::Duration = std::time::Duration::from_secs(3);

static HOVER_CACHE: std::sync::LazyLock<std::sync::Mutex<Option<(std::time::Instant, Vec<Note>)>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(None));

fn hover_cache_get(now: std::time::Instant) -> Option<Vec<Note>> {
    let g = HOVER_CACHE.lock().ok()?;
    let (t, list) = g.as_ref()?;
    (now.duration_since(*t) <= HOVER_TTL).then(|| list.clone())
}

fn hover_cache_put(now: std::time::Instant, list: Vec<Note>) {
    if let Ok(mut g) = HOVER_CACHE.lock() {
        *g = Some((now, list));
    }
}

/// 캐시 폐기 — 가져오기처럼 목록이 순식간에 바뀌는 일이 있으면 부른다.
pub fn hover_cache_clear() {
    if let Ok(mut g) = HOVER_CACHE.lock() {
        *g = None;
    }
}

/// 최근 노트 500건 — 호버 프리뷰·완성·가져오기·할 일·고아가 함께 쓴다(3초 TTL).
/// 섹션들이 각자 조회하지 않게 공개 — UI 스레드에서 두 번 세지 않는다(적대검토 반영).
pub(crate) fn recent_notes_cached() -> Vec<Note> {
    match hover_cache_get(std::time::Instant::now()) {
        Some(n) => n,
        None => {
            let fetched = match context::ctx().service.dispatch(AppCommand::ListRecentNotes {
                kinds: vec![NoteKind::Memo, NoteKind::Daily, NoteKind::Weekly, NoteKind::Meeting],
                limit: 500,
                offset: 0,
                folder: application::FolderFilter::default(),
                tag: None,
            }) {
                Ok(CommandEffect::Notes(n)) => n,
                _ => Vec::new(),
            };
            hover_cache_put(std::time::Instant::now(), fetched.clone());
            fetched
        }
    }
}

/// 위키링크 호버 프리뷰 — 제목을 찾아 (표시 제목, 발췌). 개인정보 마스킹 적용.
/// 못 찾으면 None — 카드를 띄우지 않는다(호버 프리뷰 배치 3 §10).
pub fn wiki_hover_preview(title: &str) -> Option<(String, String)> {
    let notes = recent_notes_cached();
    let id = resolve_wiki(title, &notes)?;
    let n = notes.iter().find(|n| n.id == id)?;
    let pcfg = crate::privacy::load();
    let display = crate::privacy::mask_text(&crate::note_tabs::display_title(n), &pcfg);
    let body = crate::privacy::mask_text(&excerpt(&n.body, 160), &pcfg);
    Some((display, body))
}

/// 위키링크 완성 후보 제목(배치 4 §1) — 최근 노트의 제목만 중복 없이, 목록 순서 유지.
/// 빈 제목은 건너뛴다. 순수 — 테스트 대상.
pub fn completion_titles(notes: &[Note]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for n in notes {
        if !n.title.is_empty() && !out.iter().any(|t| t == &n.title) {
            out.push(n.title.clone());
        }
    }
    out
}

/// 편집기 완성 팝업에 내려보낼 제목 목록 — 캐시(3초 TTL)라 최대 3초 늦을 수 있다.
pub fn note_titles() -> Vec<String> {
    completion_titles(&recent_notes_cached())
}

/// 태그 완성 후보(배치 4 §2) — 사용 중인 태그 이름(ListTags와 같은 원천, 이름순).
pub fn all_tag_names() -> Vec<String> {
    match context::ctx().service.dispatch(AppCommand::ListTags) {
        Ok(CommandEffect::Tags(list)) => list.into_iter().map(|t| t.name).collect(),
        _ => Vec::new(),
    }
}

/// 본문 개요 — ATX 제목(#~######, 뒤에 공백) 목록. 코드 펜스(```·~~~) 안은 제외.
/// 되돌림은 (단계, 제목 텍스트, 본문 오프셋) — 오프셋은 **UTF-16 코드 단위**(에디터
/// 위치와 같다, 바이트가 아니다)로, 커서 복원(SetCursor)에 바로 쓴다.
pub fn outline(body: &str) -> Vec<(u8, String, usize)> {
    let mut out = Vec::new();
    let mut in_fence = false;
    let mut off = 0usize;
    for line in body.split_inclusive('\n') {
        let t = line.trim_end_matches('\n').trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            in_fence = !in_fence;
        } else if !in_fence {
            let hashes = t.bytes().take_while(|b| *b == b'#').count();
            if (1..=6).contains(&hashes) && t.as_bytes().get(hashes) == Some(&b' ') {
                let text = t[hashes..].trim_start();
                if !text.is_empty() {
                    let utf16: usize = body[..off].chars().map(char::len_utf16).sum();
                    out.push((hashes as u8, text.to_string(), utf16));
                }
            }
        }
        off += line.len();
    }
    out
}

// ── 노트별 커서 기억(다시 열면 마지막 위치) ──

/// 노트별 마지막 커서 KV 키.
pub const KEY_CURSOR_PREFIX: &str = "noteCursor:";

pub fn cursor_key(id: &application::NoteId) -> String {
    format!("{KEY_CURSOR_PREFIX}{id}")
}

pub fn read_note_cursor(id: &application::NoteId) -> Option<u64> {
    let key = cursor_key(id);
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![key.clone()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| *k == key)
            .and_then(|(_, v)| v)
            .and_then(|v| v.as_u64()),
        _ => None,
    }
}

pub fn write_note_cursor(id: &application::NoteId, pos: u64) -> bool {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: cursor_key(id),
            value: serde_json::Value::Number(serde_json::Number::from(pos)),
            expected_version: None,
        }))
        .is_ok()
}

// ── 노트 잠금(배치 4 §6) — 메모별 읽기 전용 ──

pub const KEY_LOCK_PREFIX: &str = "noteLocked:";

pub fn lock_key(id: &application::NoteId) -> String {
    format!("{KEY_LOCK_PREFIX}{id}")
}

/// KV의 잠금 값 판정 — true만 잠금(없음·이상한 값은 모두 열림). 순수 — 테스트 대상.
pub fn parse_lock(v: Option<&serde_json::Value>) -> bool {
    v.and_then(|v| v.as_bool()).unwrap_or(false)
}

pub fn read_note_locked(id: &application::NoteId) -> bool {
    let key = lock_key(id);
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![key.clone()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => {
            parse_lock(kv.into_iter().find(|(k, _)| *k == key).and_then(|(_, v)| v).as_ref())
        }
        _ => false,
    }
}

pub fn write_note_locked(id: &application::NoteId, on: bool) -> bool {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: lock_key(id),
            value: serde_json::Value::Bool(on),
            expected_version: None,
        }))
        .is_ok()
}

// ── 메모 버전 스냅샷(자동 저장이 덮어쓰기 전의 저장본 보관) ──

/// 스냅샷 1건 — 시각(epoch 초)·당시 저장본.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteVersion {
    pub t: i64,
    pub b: String,
}

pub const VERSIONS_MAX: usize = 20;
/// 이력 총량 상한(바이트) — 노트 하나가 거대해져도 KV가 무한히 커지지 않게.
pub const VERSIONS_MAX_CHARS: usize = 200_000;

/// 이력 키 — 노트 id별 별도 문서.
pub fn versions_key(id: &application::NoteId) -> String {
    format!("noteHistory:{id}")
}

/// 이전 저장본을 이력에 밀어 넣는다 — 직전과 같은 본문은 무시, 개수·총량 상한(오래된 것부터 버림, 최신 1건은 항상 남김).
pub fn push_version(mut list: Vec<NoteVersion>, body: &str, now: i64) -> Vec<NoteVersion> {
    if list.first().is_some_and(|v| v.b == body) {
        return list;
    }
    list.insert(0, NoteVersion { t: now, b: body.to_string() });
    list.truncate(VERSIONS_MAX);
    let mut total: usize = list.iter().map(|v| v.b.len()).sum();
    while list.len() > 1 && total > VERSIONS_MAX_CHARS {
        total -= list.pop().map(|v| v.b.len()).unwrap_or(0);
    }
    list
}

/// 이력 → 설정 JSON(`[{"t":..,"b":..}]`).
pub fn versions_to_json(v: &[NoteVersion]) -> serde_json::Value {
    serde_json::Value::Array(v.iter().map(|x| serde_json::json!({"t": x.t, "b": x.b})).collect())
}

/// 설정 JSON → 이력. 배열이 아니거나 반쪽 항목은 조용히 버린다.
pub fn parse_versions(v: &serde_json::Value) -> Vec<NoteVersion> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    let t = x.get("t")?.as_i64()?;
                    let b = x.get("b")?.as_str()?.to_string();
                    Some(NoteVersion { t, b })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn read_versions(id: &application::NoteId) -> Vec<NoteVersion> {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![versions_key(id)])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| *k == versions_key(id))
            .and_then(|(_, v)| v)
            .map(|v| parse_versions(&v))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

pub fn write_versions(id: &application::NoteId, v: &[NoteVersion]) -> bool {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: versions_key(id),
            value: versions_to_json(v),
            expected_version: None,
        }))
        .is_ok()
}

/// 노트 삭제 시 이력도 치운다 — KV 행 자체는 남지만(설정 삭제 명령 부재) 내용은 비운다.
pub fn clear_versions(id: &application::NoteId) -> bool {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: versions_key(id),
            value: serde_json::Value::Null,
            expected_version: None,
        }))
        .is_ok()
}

/// 이력 항목 표기 — "MM-DD HH:MM"(현지 시각).
pub fn version_label(t: i64) -> String {
    use chrono::TimeZone;
    let Some(dt) = chrono::Local.timestamp_opt(t, 0).single() else { return String::new() };
    dt.format("%m-%d %H:%M").to_string()
}

/// 이전 버전 복원 — 탭으로 열어 초안(미저장)으로 덮는다. 확정 저장은 사용자 몫.
pub fn restore_version(ui: &mut UiState, id: application::NoteId, ver: NoteVersion) -> bool {
    // 잠긴 메모 — 본문을 덮는 복원도 편집이다(적대검토).
    if read_note_locked(&id) {
        ui.notice.set(Some("잠긴 메모입니다 — 🔒을 풀고 복원하세요".into()));
        return false;
    }
    let note = match context::ctx().service.dispatch(AppCommand::GetNote(id)) {
        Ok(CommandEffect::Note(n)) => n,
        _ => None,
    };
    let Some(n) = note else {
        ui.notice.set(Some("노트를 찾지 못했습니다".into()));
        return false;
    };
    open_target(ui, NoteTarget::from_note(&n));
    ui.note_docs.with_mut(|m| {
        if let Some(d) = m.get_mut(&id) {
            // 이미 열린 탭의 저장 안 된 최신 편집은 지우기 전에 이력으로 보관한다 — 복원이 곧 유실이 되지 않게.
            if d.is_dirty() {
                let now = application::chrono::Utc::now().timestamp();
                let list = push_version(read_versions(&id), &d.latest, now);
                let _ = write_versions(&id, &list);
            }
            let seq = d.set_doc.as_ref().map_or(1, |(x, _)| x + 1);
            d.set_doc = Some((seq, ver.b.clone()));
            d.latest = ver.b.clone();
        }
    });
    ui.notice.set(Some("이전 버전을 초안으로 불러왔습니다 — 저장해야 반영됩니다".into()));
    true
}

/// 정렬 적용 — 섹션별 목록에 대해. 안정 정렬이라 동률은 기존(최근 수정) 순서를 유지.
pub fn apply_sort(list: Vec<Note>, sort: NoteSort) -> Vec<Note> {
    let mut v = list;
    match sort {
        NoteSort::Updated => {}
        NoteSort::Created => v.sort_by(|a, b| b.created_at.cmp(&a.created_at)),
        NoteSort::Title => v.sort_by(|a, b| crate::note_tabs::display_title(a).to_lowercase().cmp(&crate::note_tabs::display_title(b).to_lowercase())),
    }
    v
}

/// 폴더 아이콘 맵의 설정 키.
pub const KEY_FOLDER_ICONS: &str = "noteFolderIcons";

/// 설정 JSON → 맵. 객체가 아니거나 항목이 깨졌으면 그 항목(전체)을 조용히 버린다.
pub fn parse_folder_icons(v: &serde_json::Value) -> FolderIcons {
    let Some(obj) = v.as_object() else { return FolderIcons::new() };
    obj.iter()
        .filter_map(|(k, val)| {
            let id: application::FolderId = serde_json::from_value(serde_json::Value::String(k.clone())).ok()?;
            Some((id, val.as_str()?.to_string()))
        })
        .collect()
}

/// 맵 → 설정 JSON(`{ "<folder_id>": "<icon_key>" }`).
pub fn folder_icons_to_json(m: &FolderIcons) -> serde_json::Value {
    serde_json::Value::Object(m.iter().map(|(k, v)| (k.to_string(), serde_json::Value::String(v.clone()))).collect())
}

/// 부팅·마운트 때 1회 읽는다. 실패·미설정은 빈 맵(전부 기본 아이콘).
pub fn read_folder_icons() -> FolderIcons {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![KEY_FOLDER_ICONS.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| k == KEY_FOLDER_ICONS)
            .and_then(|(_, v)| v)
            .map(|v| parse_folder_icons(&v))
            .unwrap_or_default(),
        _ => FolderIcons::new(),
    }
}

/// 맵 전체를 기록한다(마지막 기록이 이김). 표시 전용이라 실패해도 화면 상태는 유지된다.
pub fn write_folder_icons(m: &FolderIcons) -> bool {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: KEY_FOLDER_ICONS.into(),
            value: folder_icons_to_json(m),
            expected_version: None,
        }))
        .is_ok()
}

/// 보이는 범위의 노트 존재 표시.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NoteMarks {
    pub daily: HashSet<NaiveDate>,
    pub meeting: HashSet<(EventId, NaiveDate)>,
}

impl NoteMarks {
    pub fn from_notes(notes: &[Note]) -> Self {
        let mut m = Self::default();
        for n in notes {
            match (n.kind, n.event_id) {
                (NoteKind::Daily, _) => {
                    m.daily.insert(n.date);
                }
                (NoteKind::Meeting, Some(ev)) => {
                    m.meeting.insert((ev, n.date));
                }
                _ => {}
            }
        }
        m
    }

    pub fn has_meeting(&self, item: &OccurrenceItem) -> bool {
        self.meeting.contains(&(item.event.id, item.occurrence.original_date))
    }
}

/// 현재 로드 창의 노트 마커를 다시 읽는다.
pub fn reload_marks(ui: &mut UiState) {
    let tz = context::ctx().view_tz.clone();
    let Some(window) = ui.items.peek().as_ref().map(|r| r.window.clone()) else { return };
    let start = window.start.with_timezone(&tz.tz()).date_naive();
    let end = window.end.with_timezone(&tz.tz()).date_naive() + application::chrono::Duration::days(1);
    if let Ok(CommandEffect::Notes(list)) = context::ctx().service.dispatch(AppCommand::ListNotes { start, end }) {
        let next = NoteMarks::from_notes(&list);
        if *ui.note_marks.peek() != next {
            ui.note_marks.set(next);
        }
    }
}

// ---------------------------------------------------------------------------
// 열기 — 단일 진입점(open_target)으로 라우팅
// ---------------------------------------------------------------------------

/// 열기 경로 판정.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenRoute {
    /// 이미 열린 워크스페이스 탭.
    Tab(application::NoteId),
    /// 메모를 새 탭으로(워크스페이스).
    NewMemoTab(application::NoteId),
    /// 캘린더 모달.
    Modal,
}

// ── 위키링크 [[제목]] ──

/// 위키링크 제목 해석 — 표시 제목과 대소문자 무시 같음, 아니면 부분일치가 유일할 때만.
/// 모호하거나 없으면 None — 엉뚱한 메모를 열지 않는다.
pub fn resolve_wiki(title: &str, notes: &[Note]) -> Option<application::NoteId> {
    let q = title.trim();
    if q.is_empty() {
        return None;
    }
    let title_of = |n: &Note| crate::note_tabs::display_title(n).to_lowercase();
    let q = q.to_lowercase();
    if let Some(n) = notes.iter().find(|n| title_of(n) == q) {
        return Some(n.id);
    }
    let partial: Vec<&Note> = notes.iter().filter(|n| title_of(n).contains(&q)).collect();
    if partial.len() == 1 {
        return Some(partial[0].id);
    }
    None
}

/// 위키링크로 새 메모를 만들 때의 제목 — 공백 정리·80자 제한. 빈 제목은 만들지 않는다.
pub fn wiki_new_title(title: &str) -> Option<String> {
    use unicode_segmentation::UnicodeSegmentation;
    const MAX: usize = 80;
    let t = title.trim();
    if t.is_empty() {
        return None;
    }
    Some(t.graphemes(true).take(MAX).collect())
}

/// 본문 날짜 링크 열기용 파서 — 에디터가 보낸 ISO(`YYYY-MM-DD`)만 받는다.
pub fn date_from_link(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()
}

/// 본문의 위키링크 제목들 — 중복 제거·순서 보존, 공백 정리. 빈 제목·여러 줄은 뺀다.
/// 코드 펜스 판정은 하지 않는다(에디터는 문법 트리로 걸러 보이고, 백링크는 근사로 충분).
pub fn wiki_links_in(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut i = 0;
    while let Some(off) = body[i..].find("[[") {
        let start = i + off + 2;
        let Some(endrel) = body[start..].find("]]") else { break };
        let end = start + endrel;
        if !body[start..end].contains("[[") && !body[start..end].contains('\n') {
            let t = body[start..end].trim();
            // 겹친 여는 괄호(`[[[a]]`)의 조각 "[a"는 링크가 아니다 — 대괄호 포함 제목은 뺀다.
            if !t.is_empty() && !t.contains('[') && !t.contains(']') && seen.insert(t.to_string()) {
                out.push(t.to_string());
            }
            i = end + 2;
        } else {
            i = start;
        }
    }
    out
}

/// title을 링크하는 노트들 — ⌘클릭([`resolve_wiki`])과 같은 일치 규칙(정확, 유일 부분일치).
/// 제목 노트 자신은 제외. 입력 순서(최근 목록 순)를 유지한다.
pub fn backlinks(title: &str, notes: &[Note]) -> Vec<application::NoteId> {
    let q = title.trim().to_lowercase();
    let Some(me) = notes.iter().find(|n| crate::note_tabs::display_title(n).to_lowercase() == q) else {
        return Vec::new();
    };
    notes
        .iter()
        .filter(|n| n.id != me.id)
        .filter(|n| wiki_links_in(&n.body).iter().any(|t| resolve_wiki(t, notes) == Some(me.id)))
        .map(|n| n.id)
        .collect()
}

/// 본문 위키링크 열기 — 최근 노트에서 제목을 찾아 탭으로 열고, 없으면 그 제목으로
/// 새 메모를 만들어 연다(Obsidian 미해결 링크).
pub fn open_wiki(ui: &mut UiState, title: &str) -> bool {
    let notes = match context::ctx().service.dispatch(AppCommand::ListRecentNotes {
        kinds: vec![NoteKind::Memo, NoteKind::Daily, NoteKind::Weekly, NoteKind::Meeting],
        limit: 500,
        offset: 0,
        folder: application::FolderFilter::default(),
        tag: None,
    }) {
        Ok(CommandEffect::Notes(n)) => n,
        _ => Vec::new(),
    };
    let Some(id) = resolve_wiki(title, &notes) else {
        return create_wiki_note(ui, title);
    };
    if let Some(n) = notes.iter().find(|n| n.id == id) {
        open_target(ui, NoteTarget::from_note(n));
        return true;
    }
    false
}

/// 미해결 위키링크 폴백 — 제목을 본문 첫 줄로 새 메모를 만들고 그 탭을 연다.
fn create_wiki_note(ui: &mut UiState, title: &str) -> bool {
    let Some(t) = wiki_new_title(title) else {
        return false;
    };
    let now = application::chrono::Utc::now().fixed_offset();
    let mut n = Note::new(
        NoteKind::Memo,
        viewmodel::today(&context::ctx().view_tz),
        None,
        t.clone(),
        format!("{t}\n"),
        now,
    );
    n.folder_id = inherit_folder(&ui.note_filter.peek());
    match context::ctx().service.dispatch(AppCommand::SaveNote(n.clone())) {
        Ok(_) => {}
        Err(e) => {
            ui.error.set(Some(e.to_string()));
            return false;
        }
    }
    ui.bump_note_rev();
    ui.bump_org_rev();
    open_in_workspace(ui, NoteTarget::from_note(&n), Some(n));
    true
}

pub fn route_for(t: &NoteTarget, loaded: Option<application::NoteId>, tabs: &crate::note_tabs::TabSet) -> OpenRoute {    let id = t.id.or(loaded);
    match id {
        Some(i) if tabs.contains(i) => OpenRoute::Tab(i),
        Some(i) if t.kind == NoteKind::Memo => OpenRoute::NewMemoTab(i),
        _ => OpenRoute::Modal,
    }
}

/// 모드별 열기 경로 — 모달(NotePanel)은 캘린더 분기(views)에서만 렌더되므로 메모
/// 모드의 Modal은 죽은 클릭이고, `ui.note`는 캘린더 복귀 때 잔존 모달로 튄다.
/// 메모 모드에선 비메모 노트도 워크스페이스 탭(NewMemoTab 경로)으로 돌린다(최종 리뷰).
pub fn modal_or_workspace(mode: crate::state::AppMode, t: &NoteTarget, loaded: Option<application::NoteId>, tabs: &crate::note_tabs::TabSet) -> OpenRoute {
    match route_for(t, loaded, tabs) {
        OpenRoute::Modal if mode == crate::state::AppMode::Notes => {
            // 문서 키는 open_in_workspace의 TabDoc::fresh가 노트 id(있으면)로 정한다 —
            // 이 변의 id는 open_target에서 버려진다. 아직 생성되지 않은 슬롯 노트도
            // 탭 초안으로 연다(템플릿만 보여 준 상태는 미저장이 아님 — P2).
            OpenRoute::NewMemoTab(t.id.or(loaded).unwrap_or_else(application::NoteId::generate))
        }
        r => r,
    }
}

/// 노트 열기 단일 진입점 — 노트 1개 = 편집기 1개(스펙 2.4).
pub fn open_target(ui: &mut UiState, t: NoteTarget) {
    ui.hover.set(None);
    let loaded = load(&t);
    let mode = *ui.app_mode.peek(); // peek 대출이 match 팔까지 살지 않게 값부터 뽑는다
    let tabs = ui.note_tabs.peek().clone();
    match modal_or_workspace(mode, &t, loaded.as_ref().map(|n| n.id), &tabs) {
        OpenRoute::Tab(id) => {
            ui.note_tabs.with_mut(|s| {
                s.activate(id);
            });
            set_mode(ui, crate::state::AppMode::Notes);
        }
        OpenRoute::NewMemoTab(id) => {
            open_in_workspace(ui, t, loaded);
            let _ = id;
            set_mode(ui, crate::state::AppMode::Notes);
        }
        OpenRoute::Modal => {
            // 캘린더 모드에서만 온다 — 메모 모드는 modal_or_workspace가 탭으로 돌린다.
            // 열린 모달이 있으면 먼저 확정(교체로 인한 마지막 입력·할 일 연동 유실 방지, Q8).
            // peek 보유자가 if-let 본문까지 살아 복차 대출이 되지 않게 id를 먼저 뽑아 둔다.
            let cur = ui.note.peek().as_ref().and_then(|c| c.id);
            if let Some(cur) = cur {
                if !finalize_doc(ui, cur, None, false) {
                    return; // 확정 실패 — 기존 모달 유지
                }
                ui.note_docs.with_mut(|m| {
                    m.remove(&cur);
                });
            }
            // 모달 문서를 열기 시점(이벤트 핸들러)에 등록 — 컴포넌트 렌더 중 신호 쓰기 없음(P6).
            let initial = match loaded.as_ref() {
                Some(n) => pull_task_status(n),
                None => template_for(&t, ui),
            };
            let mut d = crate::note_tabs::TabDoc::fresh(t.clone(), loaded, initial);
            d.in_modal = true;
            d.mounted = true;
            let mut t = t;
            t.id = Some(d.draft_id); // 모달은 id로 문서를 찾는다
            d.target.id = t.id;
            let id = d.draft_id;
            ui.note_docs.with_mut(|m| {
                m.insert(id, d);
            });
            ui.note.set(Some(t));
        }
    }
}

/// 워크스페이스 탭으로 문서를 연다(문서 등록 + 탭 열기). 탭이 가득 차 거부되면 안내.
pub fn open_in_workspace(ui: &mut UiState, t: NoteTarget, loaded: Option<Note>) {
    let initial = match loaded.as_ref() {
        Some(n) => pull_task_status(n),
        None => template_for(&t, ui),
    };
    let doc = crate::note_tabs::TabDoc::fresh(t, loaded, initial);
    let id = doc.draft_id;
    let docs = ui.note_docs;
    let can_close = |x: application::NoteId| docs.peek().get(&x).map_or(true, |d| !d.is_dirty());
    let outcome = ui.note_tabs.with_mut(|s| s.open(id, can_close));
    match outcome {
        crate::note_tabs::OpenOutcome::Refused => {
            ui.notice.set(Some("탭이 가득 찼습니다(10개) — 저장되지 않은 탭을 먼저 닫아 주세요".into()));
        }
        crate::note_tabs::OpenOutcome::Evicted(old) => {
            // 밀려난 탭은 확정 후 문서 제거 — 확정 실패면 탭 집합을 원상복구하고 새 탭도
            // 열지 않는다. TabSet::open은 Evicted를 반환하기 전에 이미 밀어내기·새 탭 추가·
            // 활성화를 마친 뒤라 되돌리지 않으면 문서 없는 활성 탭이 남는다(Task 9·10 리뷰).
            if !finalize_doc(ui, old, None, false) {
                ui.note_tabs.with_mut(|s| {
                    s.close(id); // 방금 밀어 넣은 새 탭 제거(활성 포인터도 정리)
                    s.activate(old); // 밀려났던 탭을 다시 활성
                });
                ui.notice.set(Some("탭이 가득 찼습니다(10개) — 저장되지 않은 탭을 먼저 닫아 주세요".into()));
                return;
            }
            ui.note_docs.with_mut(|m| {
                m.remove(&old);
                m.entry(id).or_insert(doc);
            });
        }
        _ => ui.note_docs.with_mut(|m| {
            m.entry(id).or_insert(doc);
        }),
    }
    // 탐색 이력(배치 5 §8) — 문서 열기 흐적만. 탭 전환·뒤로·앞으로는 기록하지 않는다.
    ui.note_tabs.with_mut(|s| s.record(id));
}

/// 탐색 뒤로(⌘[) — 이전 위치로. 닫혀 있던 노트면 다시 연다(이때 앞 이력은 잘린다).
pub fn nav_back(ui: &mut UiState) -> bool {
    let target = ui.note_tabs.with_mut(|s| s.back());
    jump_history(ui, target, "이전 위치가 없습니다")
}

/// 탐색 앞으로(⌘]).
pub fn nav_forward(ui: &mut UiState) -> bool {
    let target = ui.note_tabs.with_mut(|s| s.forward());
    jump_history(ui, target, "다음 위치가 없습니다")
}

fn jump_history(ui: &mut UiState, target: Option<application::NoteId>, empty: &str) -> bool {
    let Some(id) = target else {
        ui.notice.set(Some(empty.into()));
        return false;
    };
    if ui.note_tabs.peek().contains(id) {
        ui.note_tabs.with_mut(|s| s.activate(id));
    } else {
        // 닫힌 노트 — 다시 열면 open 경로가 기록을 이어간다.
        match context::ctx().service.dispatch(AppCommand::GetNote(id)) {
            Ok(CommandEffect::Note(Some(n))) => open_target(ui, NoteTarget::from_note(&n)),
            _ => ui.notice.set(Some("삭제된 메모입니다 — 이력에서 건너뛴다".into())),
        }
    }
    true
}

/// 업무일지 열기.
pub fn open_daily(ui: &mut UiState, date: NaiveDate) {
    open_target(ui, NoteTarget { kind: NoteKind::Daily, date, event_id: None, title: "업무일지".into(), when: String::new(), id: None, folder: None });
}

/// 주간보고 열기 — `date`가 속한 주(설정 주 시작).
pub fn open_weekly(ui: &mut UiState, date: NaiveDate) {
    let week_mon = ui.settings.peek().as_ref().map_or(true, |s| s.week_mon);
    let start = crate::weekly::week_start(date, week_mon);
    open_target(ui, NoteTarget { kind: NoteKind::Weekly, date: start, event_id: None, title: "주간보고".into(), when: String::new(), id: None, folder: None });
}

/// 회의 노트 열기 — 일정·회차 날짜·표시 일시.
pub fn open_meeting(ui: &mut UiState, event_id: EventId, date: NaiveDate, title: String, when: String) {
    open_target(ui, NoteTarget { kind: NoteKind::Meeting, date, event_id: Some(event_id), title, when, id: None, folder: None });
}

// ---------------------------------------------------------------------------
// 워크스페이스 탭 — 영속·새 메모·닫기·삭제
// ---------------------------------------------------------------------------

/// 탭 목록의 설정 키.
pub const KEY_TABS: &str = "noteTabs";

/// 열린 탭 저장(설정 KV) — 값이 같으면 쓰지 않는다.
pub fn persist_tabs(ui: &UiState, last: &mut Option<serde_json::Value>) {
    let v = ui.note_tabs.peek().to_json();
    if last.as_ref() == Some(&v) {
        return;
    }
    let _ = context::ctx().service.dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
        key: KEY_TABS.into(),
        value: v.clone(),
        expected_version: None,
    }));
    *last = Some(v);
}

/// 부팅 시 탭 복원 — 없는 id 제외, 문서는 활성화될 때 지연 로드.
pub fn restore_tabs(ui: &mut UiState) {
    let kv = match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![KEY_TABS.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv,
        _ => return,
    };
    let Some(v) = kv.into_iter().find(|(k, _)| k == KEY_TABS).and_then(|(_, v)| v) else { return };
    let (ids, active) = crate::note_tabs::TabSet::from_json(&v);
    // restore의 exists는 Fn이라 캡처 변경이 불가 — RefCell로 모은다.
    let loaded = std::cell::RefCell::new(Vec::new());
    let tabs = crate::note_tabs::TabSet::restore(&ids, active, |id| {
        match context::ctx().service.dispatch(AppCommand::GetNote(id)) {
            Ok(CommandEffect::Note(Some(n))) => {
                loaded.borrow_mut().push(n);
                true
            }
            _ => false,
        }
    });
    let loaded = loaded.into_inner();
    ui.note_docs.with_mut(|m| {
        for n in loaded {
            let initial = pull_task_status(&n);
            m.entry(n.id).or_insert_with(|| crate::note_tabs::TabDoc::fresh(NoteTarget::from_note(&n), Some(n.clone()), initial));
        }
    });
    ui.note_tabs.set(tabs);
}

/// 새 자유 메모 탭 — 첫 입력 전까지 DB에 쓰지 않는다.
pub fn new_memo(ui: &mut UiState) -> application::NoteId {
    let id = application::NoteId::generate();
    let today = viewmodel::today(&context::ctx().view_tz);
    let folder = inherit_folder(&ui.note_filter.peek());
    open_in_workspace(ui, NoteTarget::new_memo(id, today, folder), None);
    id
}

/// 스크래치패드 설정 키 — 하나뿐인 임시 메모의 노트 id.
pub const KEY_SCRATCHPAD: &str = "scratchpadId";

/// cleanup_empty_memos용 — 스크래치패드 보호를 위한 공개 조회.
pub fn read_scratchpad_id_pub() -> Option<application::NoteId> {
    read_scratchpad_id()
}

fn read_scratchpad_id() -> Option<application::NoteId> {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![KEY_SCRATCHPAD.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .into_iter()
            .find(|(k, _)| k == KEY_SCRATCHPAD)
            .and_then(|(_, v)| v)
            .and_then(|v| v.as_str().and_then(|s| serde_json::from_value(serde_json::Value::String(s.into())).ok())),
        _ => None,
    }
}

fn write_scratchpad_id(id: application::NoteId) {
    let _ = context::ctx().service.dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
        key: KEY_SCRATCHPAD.into(),
        value: serde_json::Value::String(id.to_string()),
        expected_version: None,
    }));
}

/// 스크래치패드에 내용이 있는가 — 레일 타일 점 배지용. 첫 줄 제목("스크래치")만 있으면 비어 있는 것.
pub fn scratch_has_content() -> bool {
    let Some(id) = read_scratchpad_id() else { return false };
    match context::ctx().service.dispatch(AppCommand::GetNote(id)) {
        Ok(CommandEffect::Note(Some(n))) => {
            let b = n.body.trim();
            !b.is_empty() && b != "스크래치"
        }
        _ => false,
    }
}

/// 오늘 업무일지에 내용이 있는가 — 레일 타일 점 배지용(최근 노트 캐시 기준).
pub fn today_daily_has_content() -> bool {
    let today = viewmodel::today(&context::ctx().view_tz);
    recent_notes_cached().iter().any(|n| n.kind == NoteKind::Daily && n.date == today && !n.body.trim().is_empty())
}

/// 스크래치패드 열기 — 없으면 지금 만든다. 하나뿐인 임시 메모(⌥S).
pub fn open_scratchpad(ui: &mut UiState) {
    if let Some(id) = read_scratchpad_id() {
        if let Ok(CommandEffect::Note(Some(n))) = context::ctx().service.dispatch(AppCommand::GetNote(id)) {
            open_target(ui, NoteTarget::from_note(&n));
            return;
        }
    }
    let now = application::chrono::Utc::now().fixed_offset();
    let mut n = Note::new(NoteKind::Memo, viewmodel::today(&context::ctx().view_tz), None, "스크래치", "스크래치
", now);
    n.folder_id = None;
    match context::ctx().service.dispatch(AppCommand::SaveNote(n.clone())) {
        Ok(_) => {
            write_scratchpad_id(n.id);
            ui.bump_note_rev();
            open_target(ui, NoteTarget::from_note(&n));
        }
        Err(e) => ui.error.set(Some(e.to_string())),
    }
}

/// 메모 복제 — 본문·폴더·태그·고정을 그대로 새 노트로 만들고 그 탭을 연다.
/// 업무일지·회의처럼 (종류, 날짜/일정) 단위 슬롯 노트는 대상에서 제외한다(스펙 2.4 단일 슬롯).
pub fn duplicate_note(ui: &mut UiState, src: &Note) -> Option<application::NoteId> {
    if src.kind != NoteKind::Memo {
        ui.notice.set(Some("메모만 복제할 수 있습니다".into()));
        return None;
    }
    let mut copy = src.clone();
    copy.id = application::NoteId::generate();
    let now = application::chrono::Utc::now().fixed_offset();
    copy.date = viewmodel::today(&context::ctx().view_tz);
    copy.created_at = now;
    copy.updated_at = now;
    let id = copy.id;
    match context::ctx().service.dispatch(AppCommand::SaveNote(copy.clone())) {
        Ok(_) => {}
        Err(e) => {
            ui.error.set(Some(e.to_string()));
            return None;
        }
    }
    if let Some(tags) = crate::components::note_org::current_tags(src.id) {
        if !tags.is_empty() {
            let _ = context::ctx().service.dispatch(AppCommand::SetNoteTags { id, tags });
        }
    }
    ui.bump_note_rev();
    ui.bump_org_rev();
    let t = NoteTarget::from_note(&copy);
    open_in_workspace(ui, t, Some(copy));
    Some(id)
}

/// 탭 닫기 — 확정 성공 시에만 닫는다.
pub fn close_tab(ui: &mut UiState, id: application::NoteId) -> bool {
    if !finalize_doc(ui, id, None, false) {
        return false;
    }
    ui.note_docs.with_mut(|m| {
        m.remove(&id);
    });
    ui.note_tabs.with_mut(|s| {
        s.close(id);
    });
    // 복원 스택 — 중복은 최근 위치 하나만 남긴다.
    ui.closed_tabs.with_mut(|v| {
        v.retain(|x| *x != id);
        v.push(id);
    });
    true
}

/// 내보내기 파일명 — 제목 첫 줄에서 파일 시스템에 안전한 이름.
/// 인쇄 — exports에 단독 HTML을 쓰고 기본 브라우저로 연다(⌘P로 PDF).
pub fn print_note(ui: &mut UiState, n: &Note) -> Option<std::path::PathBuf> {
    let dir = context::data_dir_current().join("exports");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        ui.error.set(Some(format!("내보내기 폴더 생성 실패: {e}")));
        return None;
    }
    let mut name = export_filename(&crate::note_tabs::display_title(n));
    name.push_str(".html");
    let mut path = dir.join(&name);
    let mut k = 2;
    while path.exists() {
        path = dir.join(format!("{} ({k}).html", name.trim_end_matches(".html")));
        k += 1;
    }
    let html = crate::export::note_print_html(&crate::note_tabs::display_title(n), &n.body, n.date);
    if let Err(e) = std::fs::write(&path, html) {
        ui.error.set(Some(format!("인쇄 파일 생성 실패: {e}")));
        return None;
    }
    if let Err(e) = crate::external::open_path(&path) {
        ui.notice.set(Some(format!("{} — 파일: {}", e, path.display())));
    }
    Some(path)
}

pub fn export_filename(title: &str) -> String {
    let first = title.lines().next().unwrap_or("").trim();
    let mut out: String = first
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            c if (c as u32) < 0x20 => ' ',
            c => c,
        })
        .collect();
    out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = out.trim().chars().take(60).collect::<String>();
    if trimmed.is_empty() { "메모".to_string() } else { trimmed }
}

/// 메모를 데이터 폴더 exports/에 마크다운으로 내보내고 파일 경로를 돌려준다.
pub fn export_note(ui: &mut UiState, n: &Note) -> Option<std::path::PathBuf> {
    // 부팅 시 실제 쓰인 데이터 루트(uitest --data-dir 덮어쓰기 반영). 정적 기본값 data_dir()는 부팅을 모른다.
    let dir = context::data_dir_current().join("exports");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        ui.error.set(Some(format!("내보내기 폴더 생성 실패: {e}")));
        return None;
    }
    let mut name = export_filename(&crate::note_tabs::display_title(n));
    name.push_str(".md");
    let mut path = dir.join(&name);
    // 같은 이름이 있으면 번호를 붙인다 — 기존 파일을 덮지 않는다.
    let mut k = 2;
    while path.exists() {
        path = dir.join(format!("{} ({k}).md", name.trim_end_matches(".md")));
        k += 1;
    }
    // 메모는 제목이 본문 첫 줄에서 온다 — H1을 다시 찍으면 첫 줄이 이중 출력된다.
    let body = if n.kind == NoteKind::Memo {
        format!("{}\n", n.body)
    } else {
        format!("# {}\n\n{}\n", crate::note_tabs::display_title(n), n.body)
    };
    if let Err(e) = std::fs::write(&path, body) {
        ui.error.set(Some(format!("내보내기 실패: {e}")));
        return None;
    }
    ui.notice.set(Some(format!("내보냈습니다: {}", path.display())));
    Some(path)
}

// ── 전체 백업(배치 5 §4) ──

/// 백업 파일 이름 — 표시 제목을 파일명으로(금칙 치환). display_title이 빈 제목도
/// 라벨로 대신하므로("새 메모"·"업무일지 · 날짜") 비어 보이는 파일은 없다.
/// 순수 — 테스트 대상.
pub fn backup_entry_name(n: &Note, _seq: usize) -> String {
    let base = crate::note_tabs::display_title(n);
    let cleaned: String = base
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim();
    let name = if trimmed.is_empty() { format!("메모 {_seq:03}") } else { trimmed.to_string() };
    format!("{name}.md")
}

/// 모든 메모를 exports/backup-YYYYMMDD/에 마크다운으로 — 휴지통은 빠진다.
/// 각 파일 앞에 종류·날짜·폴더·태그 머리(Front Matter)를 붙인다.
/// (성공 수, 대상 수, 폴더 경로) — 부분 실패를 알리기 위해 대상 수를 함께 돌려준다.
pub fn backup_all(ui: &mut UiState) -> (usize, usize, Option<std::path::PathBuf>) {
    // 전체 순회 — 500건씩 페이지를 넘긴다(가져오기·호버와 달리 전체가 대상).
    let kinds = vec![NoteKind::Memo, NoteKind::Daily, NoteKind::Weekly, NoteKind::Meeting];
    let mut notes: Vec<Note> = Vec::new();
    let mut offset = 0u32;
    loop {
        let page = match context::ctx().service.dispatch(AppCommand::ListRecentNotes {
            kinds: kinds.clone(),
            limit: 500,
            offset,
            folder: application::FolderFilter::default(),
            tag: None,
        }) {
            Ok(CommandEffect::Notes(n)) => n,
            _ => Vec::new(),
        };
        let n = page.len();
        notes.extend(page);
        if n < 500 {
            break;
        }
        offset += 500;
    }
    if notes.is_empty() {
        ui.notice.set(Some("백업할 메모가 없습니다".into()));
        return (0, 0, None);
    }
    let today = viewmodel::today(&context::ctx().view_tz);
    let dir = context::data_dir_current().join("exports").join(format!("backup-{}", today));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        ui.error.set(Some(format!("백업 폴더 생성 실패: {e}")));
        return (0, notes.len(), None);
    }
    // 폴더 이름 — 트리에서 id→이름.
    let folder_names: std::collections::HashMap<String, String> =
        match context::ctx().service.dispatch(AppCommand::ListFolders) {
            Ok(CommandEffect::Folders(tree)) => tree
                .entries
                .into_iter()
                .map(|e| (e.folder.id.to_string(), e.folder.name))
                .collect(),
            _ => Default::default(),
        };
    // 태그 — 일괄 조회(ListNoteTags).
    let ids: Vec<application::NoteId> = notes.iter().map(|n| n.id).collect();
    let tag_map = match context::ctx().service.dispatch(AppCommand::ListNoteTags { ids }) {
        Ok(CommandEffect::NoteTags(m)) => m,
        _ => Default::default(),
    };
    let mut ok = 0usize;
    let mut used: std::collections::HashSet<String> = Default::default();
    for (seq, n) in notes.iter().enumerate() {
        let name = backup_entry_name(n, seq + 1);
        // 실행 내 중복에만 번호 — 같은 날 재실행은 같은 이름에 덮어 쓴다(갱신, 적대검토).
        let mut final_name = name.clone();
        let mut k = 2;
        while used.contains(&final_name) {
            final_name = format!("{} ({k}).md", name.trim_end_matches(".md"));
            k += 1;
        }
        used.insert(final_name.clone());
        let path = dir.join(&final_name);
        let folder = n
            .folder_id
            .as_ref()
            .and_then(|f| folder_names.get(&f.to_string()).cloned())
            .unwrap_or_else(|| "미분류".into());
        let tags = tag_map.get(&n.id).cloned().unwrap_or_default();
        let head = format!(
            "---\nkind: {:?}\ndate: {}\nfolder: {}\ntags: [{}]\n---\n\n",
            n.kind,
            n.date,
            folder,
            tags.join(", ")
        );
        let body = if n.kind == NoteKind::Memo {
            format!("{head}{}\n", n.body)
        } else {
            format!("{head}# {}\n\n{}\n", crate::note_tabs::display_title(n), n.body)
        };
        if std::fs::write(&path, body).is_ok() {
            ok += 1;
        }
    }
    (ok, notes.len(), Some(dir))
}

// ── 버전 diff(배치 5 §5) ──

/// 줄 단위 LCS diff — (종류, 줄) 목록. 종류: ' '=공통, '-'=삭제(a에만), '+'=추가(b에만).
/// a=과거, b=현재를 넣으면 '-'는 과거에 있던 줄. 순수 — 테스트 대상.
pub fn line_diff(a: &str, b: &str) -> Vec<(char, String)> {
    let av: Vec<&str> = a.lines().collect();
    let bv: Vec<&str> = b.lines().collect();
    let (n, m) = (av.len(), bv.len());
    // dp[i][j] = av[i..]와 bv[j..]의 LCS 길이.
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if av[i] == bv[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if av[i] == bv[j] {
            out.push((' ', av[i].to_string()));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(('-', av[i].to_string()));
            i += 1;
        } else {
            out.push(('+', bv[j].to_string()));
            j += 1;
        }
    }
    while i < n {
        out.push(('-', av[i].to_string()));
        i += 1;
    }
    while j < m {
        out.push(('+', bv[j].to_string()));
        j += 1;
    }
    out
}

/// 마지막으로 닫은 탭 복원(⌘⇧T) — 노트가 삭제됐으면 스택에서 건너뛰고 알린다.
pub fn reopen_tab(ui: &mut UiState) -> bool {    let mut restored = None;
    while restored.is_none() {
        let next = ui.closed_tabs.peek().last().copied();
        let Some(id) = next else { break };
        match context::ctx().service.dispatch(AppCommand::GetNote(id)) {
            Ok(CommandEffect::Note(Some(n))) => {
                restored = Some(n);
            }
            _ => {
                ui.closed_tabs.with_mut(|v| { v.pop(); });
                if ui.closed_tabs.peek().is_empty() {
                    ui.notice.set(Some("복원할 닫은 탭이 없습니다".into()));
                    return false;
                }
            }
        }
    }
    let Some(n) = restored else {
        ui.notice.set(Some("복원할 닫은 탭이 없습니다".into()));
        return false;
    };
    ui.closed_tabs.with_mut(|v| { v.pop(); });
    open_target(ui, NoteTarget::from_note(&n));
    true
}

/// 노트 삭제(사이드바) — 열린 탭·자동 저장을 먼저 끊고 지운다.
pub fn delete_note(ui: &mut UiState, n: &Note) {
    ui.note_docs.with_mut(|m| {
        if let Some(d) = m.get_mut(&n.id) {
            d.deleted = true;
        }
    });
    ui.note_tabs.with_mut(|s| {
        s.close(n.id);
    });
    // 휴지통(soft delete) — 첨부·버전 이력은 남겨 복원 가능. Google 반영 본문도
    // 건드리지 않는다(되돌릴 수 있으니). 완전 삭제는 purge_note(휴지통 비우기)가 맡는다.
    if let Err(e) = context::ctx().service.dispatch(AppCommand::MoveNoteToTrash(n.id)) {
        ui.error.set(Some(e.to_string()));
    }
    ui.note_docs.with_mut(|m| {
        m.remove(&n.id);
    });
    reload_marks(ui);
    ui.bump_note_rev();
    ui.bump_org_rev();
}

/// 복원 전 슬롯 충돌 — 살아 있는 같은 슬롯(업무일지·주간보고·회의) 노트.
fn trash_slot_taken(n: &Note) -> Option<Note> {
    let eff = match (n.kind, n.event_id) {
        (NoteKind::Daily, _) | (NoteKind::Weekly, _) => {
            context::ctx().service.dispatch(AppCommand::GetDatedNote { kind: n.kind, date: n.date })
        }
        (NoteKind::Meeting, Some(ev)) => {
            context::ctx().service.dispatch(AppCommand::GetMeetingNote { event_id: ev, date: n.date })
        }
        _ => return None,
    };
    match eff {
        Ok(CommandEffect::Note(Some(other))) if other.id != n.id => Some(other),
        _ => None,
    }
}

/// 휴지통에서 복원 — 살아 있는 같은 슬롯이 있으면 안내로 막는다.
pub fn restore_from_trash(ui: &mut UiState, id: application::NoteId) -> bool {
    let note = match context::ctx().service.dispatch(AppCommand::GetNote(id)) {
        Ok(CommandEffect::Note(Some(n))) => n,
        _ => return false,
    };
    if let Some(t) = trash_slot_taken(&note) {
        ui.notice.set(Some(format!(
            "'{}' 자리에 살아 있는 노트가 있어 복원하지 못했습니다",
            crate::note_tabs::display_title(&t)
        )));
        return false;
    }
    match context::ctx().service.dispatch(AppCommand::RestoreNoteFromTrash(id)) {
        Ok(CommandEffect::Applied(true)) => {
            reload_marks(ui);
            ui.bump_note_rev();
            ui.bump_org_rev();
            true
        }
        _ => {
            // 슬롯 검사와 복원 사이에 같은 자리 노트가 생겨 저장소 제약에 걸릴 수 있다.
            ui.notice.set(Some("복원하지 못했습니다 — 같은 자리에 노트가 생겼을 수 있습니다".into()));
            false
        }
    }
}

/// 완전 삭제 — 첨부·버전 이력까지 지우고, 회의 노트는 Google 반영 본문에서 링크를 뺀다.
pub fn purge_note(ui: &mut UiState, n: &Note) {
    let _ = context::ctx().service.dispatch(AppCommand::DeleteNote(n.id));
    crate::note_render::remove_all(&n.id.to_string());
    clear_versions(&n.id);
    if let (NoteKind::Meeting, Some(ev), true) = (n.kind, n.event_id, read_settings().reflect) {
        let _ = reflect_to_event(ui, ev, n.date, None);
    }
    ui.bump_note_rev();
    ui.bump_org_rev();
}

/// 휴지통 비우기 — 남은 노트를 전부 완전 삭제한다. 첨부·버전·Google 반영 정리는
/// 노트별 purge 몫이라 페이지를 돌며 전부 처리한다(한 번의 DELETE로 끝내면
/// 1000개 넘는 노트의 첨부가 디스크에 남는다).
pub fn empty_trash(ui: &mut UiState) {
    let mut total = 0usize;
    loop {
        let list = match context::ctx().service.dispatch(AppCommand::ListTrash { limit: 500, offset: 0 }) {
            Ok(CommandEffect::Trash(list)) => list,
            _ => Vec::new(),
        };
        if list.is_empty() {
            break;
        }
        for e in &list {
            purge_note(ui, &e.note);
        }
        total += list.len();
        if list.len() < 500 {
            break;
        }
    }
    let _ = context::ctx().service.dispatch(AppCommand::EmptyTrash);
    if total > 0 {
        ui.notice.set(Some(format!("휴지통의 메모 {total}개를 완전 삭제했습니다")));
    }
}

// ---------------------------------------------------------------------------
// IO
// ---------------------------------------------------------------------------

pub fn load(t: &NoteTarget) -> Option<Note> {
    let cmd = match (t.id, t.kind, t.event_id) {
        (Some(id), _, _) => AppCommand::GetNote(id),
        (None, NoteKind::Meeting, Some(event_id)) => AppCommand::GetMeetingNote { event_id, date: t.date },
        (None, kind, _) => AppCommand::GetDatedNote { kind, date: t.date },
    };
    match context::ctx().service.dispatch(cmd) {
        Ok(CommandEffect::Note(n)) => n,
        _ => None,
    }
}

/// 새 노트의 템플릿 — 원문(저장본) 기준, 설정 템플릿 사용.
pub fn template_for(t: &NoteTarget, ui: &UiState) -> String {
    let ctx = context::ctx();
    let cfg = read_settings();
    match (t.kind, t.event_id) {
        (NoteKind::Memo, _) => String::new(),
        (NoteKind::Meeting, Some(id)) => {
            let raw = match ctx.service.dispatch(AppCommand::GetEvent(id)) {
                Ok(CommandEffect::Event(e)) => Some(e),
                _ => None,
            };
            let attendees: Vec<String> = raw
                .as_ref()
                .map(|e| e.attendees.iter().map(|a| a.name.clone().unwrap_or_else(|| a.email.clone())).collect())
                .unwrap_or_default();
            let links = raw.as_ref().and_then(|e| e.description.as_deref()).map(|d| extract_links(&strip_block(d))).unwrap_or_default();
            let title = raw.as_ref().map(|e| e.title.clone()).unwrap_or_else(|| t.title.clone());
            meeting_template_with(&cfg.meeting_tpl, &title, &t.when, &attendees, &links)
        }
        (NoteKind::Weekly, _) => crate::weekly::generate(t.date, &ui.calendars.peek()),
        _ => {
            let tz = ctx.view_tz.clone();
            let window = application::DateRange {
                start: tz.resolve_wall_clock(t.date.and_hms_opt(0, 0, 0).expect("자정")),
                end: tz.resolve_wall_clock((t.date + application::chrono::Duration::days(1)).and_hms_opt(0, 0, 0).expect("자정")),
            };
            let mut items = match ctx.service.dispatch(AppCommand::LoadRange(window)) {
                Ok(CommandEffect::Range(r)) => viewmodel::filter_visible_calendars(r.items, &ui.calendars.peek()),
                _ => Vec::new(),
            };
            items.sort_by_key(|i| (!i.event.is_all_day(), i.occurrence.when.wall_start()));
            let agenda: Vec<(String, String)> = items
                .iter()
                .map(|i| (if i.event.is_all_day() { "종일".to_string() } else { viewmodel::agenda_time_label(i, &tz) }, i.event.title.clone()))
                .collect();
            daily_template_with(&cfg.daily_tpl, t.date, &agenda)
        }
    }
}

/// 저장 — 빈 본문이면 삭제. 반환: 저장된 노트(삭제면 None).
/// `draft_id`는 새 노트의 id(첨부를 저장 전에 같은 폴더로 받기 위해 미리 발급).
pub fn save(t: &NoteTarget, existing: Option<&Note>, draft_id: application::NoteId, body: &str) -> Result<Option<Note>, String> {
    let now = application::chrono::Utc::now().fixed_offset();
    let mut note = match existing {
        Some(n) => n.clone(),
        None => {
            let mut n = Note::new(t.kind, t.date, t.event_id, t.title.clone(), "", now);
            n.id = draft_id;
            n.folder_id = t.folder;
            n
        }
    };
    note.body = body.to_string();
    note.title = t.title.clone();
    match context::ctx().service.dispatch(AppCommand::SaveNote(note)) {
        Ok(CommandEffect::Note(n)) => Ok(n),
        Ok(_) => Ok(None),
        Err(e) => Err(format!("{e:?}")),
    }
}

/// 자유 메모 제목 — 본문에서 처음으로 텍스트가 남는 줄, 마크다운 기호 제거, 80 grapheme.
pub fn memo_title(body: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    const MAX: usize = 80;
    let line = body.lines().map(strip_md_line).find(|l| !l.is_empty()).unwrap_or_default();
    line.graphemes(true).take(MAX).collect()
}

/// ATX 제목 기호만 벗긴다 — `#` 1~6개 뒤에 공백 또는 줄 끝이 올 때. `#1002`·`#태그`는 그대로 둔다.
fn strip_atx_marker(s: &str) -> &str {
    let rest = s.trim_start_matches('#');
    let n = s.len() - rest.len();
    if (1..=6).contains(&n) && (rest.is_empty() || rest.starts_with(char::is_whitespace)) {
        rest.trim_start()
    } else {
        s
    }
}

/// 한 줄의 블록 기호(#, >, 목록, 체크박스, 번호)와 인라인 서식(**, __, ~~, `, *, 링크·이미지 문법)을 벗긴다.
fn strip_md_line(line: &str) -> String {
    let mut s = line.trim();
    loop {
        let before = s;
        s = strip_atx_marker(s);
        s = s.trim_start_matches('>').trim_start();
        for p in ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "- ", "* ", "+ "] {
            if let Some(r) = s.strip_prefix(p) {
                s = r.trim_start();
            }
        }
        let digits = s.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 {
            if let Some(r) = s[digits..].strip_prefix(". ").or_else(|| s[digits..].strip_prefix(") ")) {
                s = r.trim_start();
            }
        }
        if s == before {
            break;
        }
    }
    // 링크·이미지 → 표시 텍스트.
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        let (head, tail) = rest.split_at(i);
        let head = head.strip_suffix('!').unwrap_or(head);
        out.push_str(head);
        match (tail.find("]("), tail.find(')')) {
            (Some(close), Some(end)) if close < end => {
                out.push_str(&tail[1..close]);
                rest = &tail[end + 1..];
            }
            _ => {
                out.push('[');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    let out = out.replace("**", "").replace("__", "").replace("~~", "").replace('`', "").replace('*', "");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 초안 저장 — 빈 본문도 저장, 부수 효과 없음(할 일·Google·마커·version 미변경).
pub fn save_draft(t: &NoteTarget, existing: Option<&Note>, draft_id: application::NoteId, body: &str) -> Result<Note, String> {
    let now = application::chrono::Utc::now().fixed_offset();
    let mut note = match existing {
        Some(n) => n.clone(),
        None => {
            let mut n = Note::new(t.kind, t.date, t.event_id, t.title.clone(), "", now);
            n.id = draft_id;
            n.folder_id = t.folder;
            n
        }
    };
    note.body = body.to_string();
    note.title = if t.kind == NoteKind::Memo { memo_title(body) } else { t.title.clone() };
    // 저장본이 바뀌기 전에 이전 저장본을 이력에 보관한다(새 노트·빈 본문은 제외).
    if let Some(prev) = existing {
        if prev.id == note.id && !prev.body.is_empty() && prev.body != body {
            let list = push_version(read_versions(&prev.id), &prev.body, now.timestamp());
            let _ = write_versions(&prev.id, &list);
        }
    }
    match context::ctx().service.dispatch(AppCommand::SaveNoteDraft(note)) {
        Ok(CommandEffect::Note(Some(n))) => Ok(n),
        Ok(other) => Err(format!("예상 밖 효과: {other:?}")),
        Err(e) => Err(format!("{e:?}")),
    }
}

/// Google 반영 동작.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reflect {
    None,
    Write,
    Remove,
}

/// 확정 단계에서 할 일 — 순수 판정(테스트 대상).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinalizeSteps {
    pub delete: bool,
    pub save: bool,
    pub sync_tasks: bool,
    pub reflect: Reflect,
    pub reload_marks: bool,
}

pub fn finalize_steps(body: &str, existed: bool, kind: NoteKind, task_sync: bool, reflect_on: bool) -> FinalizeSteps {
    let meeting = kind == NoteKind::Meeting && reflect_on;
    if body.trim().is_empty() {
        FinalizeSteps {
            delete: existed,
            save: false,
            sync_tasks: false,
            reflect: if meeting && existed { Reflect::Remove } else { Reflect::None },
            reload_marks: existed,
        }
    } else {
        FinalizeSteps { delete: false, save: true, sync_tasks: task_sync, reflect: if meeting { Reflect::Write } else { Reflect::None }, reload_marks: true }
    }
}

/// 확정 결과 — `body`는 보드 상태를 당겨 반영한 최종 본문(편집기와 다르면 갱신 필요).
#[derive(Debug, Clone, PartialEq)]
pub struct Finalized {
    pub note: Option<Note>,
    pub body: String,
    pub msg: String,
}

/// 확정 — 보드 상태 병합 → (빈 본문이면 삭제 | 초안 저장) → 할 일 → Google → 마커.
/// `existing`이 `Some`이면 `draft_id`는 반드시 그 노트의 id여야 한다(첨부 폴더 키·삭제 경로가 이를 가정).
pub fn finalize(
    ui: &mut UiState,
    t: &NoteTarget,
    existing: Option<&Note>,
    draft_id: application::NoteId,
    body: &str,
    reflect_on: bool,
) -> Result<Finalized, String> {
    let cfg = read_settings();
    // 탭이 열린 동안 보드에서 바뀐 완료 상태를 본문에 합친다(되돌림 방지).
    let merged = match existing {
        Some(n) => {
            let mut tmp = n.clone();
            tmp.body = body.to_string();
            pull_task_status(&tmp)
        }
        None => body.to_string(),
    };
    let steps = finalize_steps(&merged, existing.is_some(), t.kind, cfg.task_sync, reflect_on);
    let mut msg = String::new();
    let mut note = existing.cloned();
    if steps.delete {
        if let Some(n) = existing {
            let mut empty = n.clone();
            empty.body = String::new();
            context::ctx().service.dispatch(AppCommand::SaveNote(empty)).map_err(|e| format!("{e:?}"))?;
        }
        crate::note_render::remove_all(&draft_id.to_string());
        clear_versions(&draft_id);
        note = None;
        msg.push_str("빈 노트를 지웠습니다");
    } else if !steps.save && existing.is_none() {
        // 한 번도 쓰지 않은 새 노트 — 미리 받은 첨부만 정리.
        crate::note_render::remove_all(&draft_id.to_string());
    }
    if steps.save {
        let saved = save_draft(t, existing, draft_id, &merged)?;
        if steps.sync_tasks {
            match sync_tasks(ui, &saved) {
                Ok((0, 0)) => {}
                Ok((c, u)) => msg.push_str(&format!("할 일 {c}개 추가 · {u}개 상태 반영")),
                Err(e) => msg.push_str(&format!("할 일 연동 실패: {e}")),
            }
        }
        note = Some(saved);
    }
    if let (Some(ev), true) = (t.event_id, steps.reflect != Reflect::None) {
        let b = (steps.reflect == Reflect::Write).then_some(merged.as_str());
        match reflect_to_event(ui, ev, t.date, b) {
            Ok(true) => msg.push_str(if msg.is_empty() { "Google 일정 메모에 반영" } else { " · Google 일정 메모에 반영" }),
            Ok(false) => {}
            Err(e) => msg.push_str(&format!(" · Google 반영 실패: {e}")),
        }
    }
    if steps.reload_marks {
        reload_marks(ui);
    }
    Ok(Finalized { note, body: merged, msg })
}

/// 문서 1개 확정(닫기·전환·종료 시) — 성공 시 문서 상태 갱신, 본문이 바뀌면 set_doc 요청.
/// `reflect_override`: 모달 토글 값(Some) / 설정 기본값(None).
/// `force`: '지금 반영' 버튼 — 변경이 없어도 실행. 그 외(닫기·전환·종료)는 `needs_finalize()`일 때만(P2).
pub fn finalize_doc(ui: &mut UiState, id: application::NoteId, reflect_override: Option<bool>, force: bool) -> bool {
    let Some(doc) = ui.note_docs.peek().get(&id).cloned() else { return true };
    if doc.deleted || (!force && !doc.needs_finalize()) {
        return true;
    }
    let reflect_on = reflect_override.unwrap_or_else(|| read_settings().reflect);
    match finalize(ui, &doc.target, doc.note.as_ref(), doc.draft_id, &doc.latest, reflect_on) {
        Ok(f) => {
            ui.note_docs.with_mut(|m| {
                if let Some(d) = m.get_mut(&id) {
                    if f.body != d.latest {
                        let seq = d.set_doc.as_ref().map_or(1, |(n, _)| n + 1);
                        d.set_doc = Some((seq, f.body.clone()));
                        d.latest = f.body.clone();
                    }
                    d.saved = f.note.as_ref().map(|n| n.body.clone()).unwrap_or_default();
                    d.deleted = f.note.is_none() && doc.note.is_some();
                    d.note = f.note.clone();
                    d.unfinalized = false;
                }
            });
            if !f.msg.is_empty() {
                ui.notice.set(Some(f.msg));
            }
            ui.note_badge.set(crate::state::NoteBadge::Saved);
            ui.bump_note_rev();
            // 저장 확정 — 본문이 바뀌었으니 할 일·고아 섹션도 다시 본다(적대검토: 자동저장만
            // bump_note_rev로는 체크 토글이 섹션에 반영되지 않았다). 3초 목록 캐시도 비운다 —
            // 방금 저장한 내용이 최대 3초 사라져 보이는 문제(실측).
            ui.bump_org_rev();
            hover_cache_clear();
            true
        }
        Err(e) => {
            ui.note_badge.set(crate::state::NoteBadge::Failed(e.clone()));
            ui.error.set(Some(format!("메모 저장 실패: {e}")));
            false
        }
    }
}

/// 종료 직전 — 모든 열린 문서 확정, 실패분은 복구 파일. 반환: 복구 파일로 남긴 수.
/// 같은 종료에서 두 번 불려도 무해(두 번째는 확정 대상이 없다).
pub fn flush_all(ui: &mut UiState) -> usize {
    let ids: Vec<application::NoteId> = ui.note_docs.peek().iter().filter(|(_, d)| d.needs_finalize()).map(|(id, _)| *id).collect();
    let mut failed = 0;
    for id in ids {
        if !finalize_doc(ui, id, None, false) {
            if let Some(d) = ui.note_docs.peek().get(&id) {
                if crate::note_recovery::write_in(&context::data_dir_current(), d).is_ok() {
                    failed += 1;
                }
            }
        }
    }
    failed
}

/// 자동 저장 훅(루트 1회) — 250ms 주기로 변경 후 1초 지난 문서를 초안 저장.
pub fn use_note_autosave() {
    let mut ui = use_context::<UiState>();
    use_future(move || async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            let now = std::time::Instant::now();
            let due: Vec<application::NoteId> =
                ui.note_docs.peek().iter().filter(|(_, d)| d.due_for_draft(now)).map(|(id, _)| *id).collect();
            for id in due {
                let Some(doc) = ui.note_docs.peek().get(&id).cloned() else { continue };
                ui.note_badge.set(crate::state::NoteBadge::Saving);
                match save_draft(&doc.target, doc.note.as_ref(), doc.draft_id, &doc.latest) {
                    Ok(n) => {
                        ui.note_docs.with_mut(|m| {
                            if let Some(d) = m.get_mut(&id) {
                                if !d.deleted {
                                    d.saved = doc.latest.clone();
                                    d.note = Some(n.clone());
                                }
                            }
                        });
                        ui.note_badge.set(crate::state::NoteBadge::Saved);
                        ui.bump_note_rev();
                    }
                    Err(e) => {
                        // 5초 뒤 재시도: last_change를 미래로 미룬다.
                        ui.note_docs.with_mut(|m| {
                            if let Some(d) = m.get_mut(&id) {
                                d.last_change = Some(now + std::time::Duration::from_secs(4));
                            }
                        });
                        ui.note_badge.set(crate::state::NoteBadge::Failed(e));
                    }
                }
            }
        }
    });
}

/// 회의 노트를 Google(원본 일정) 메모에 반영한다. `body=None`이면 블록 제거.
/// 반환: Ok(true)=갱신함, Ok(false)=변경 없음.
pub fn reflect_to_event(ui: &mut UiState, event_id: EventId, date: NaiveDate, body: Option<&str>) -> Result<bool, String> {
    let mut event = match context::ctx().service.dispatch(AppCommand::GetEvent(event_id)) {
        Ok(CommandEffect::Event(e)) => e,
        Ok(_) => return Err("일정을 찾을 수 없습니다".into()),
        Err(e) => return Err(format!("{e:?}")),
    };
    let filters = crate::privacy::load().line_filters;
    let cur = event.description.clone().unwrap_or_default();
    // 첨부 링크는 이 기기에서만 열린다 — Google에는 이름만.
    let google_body = body.map(crate::note_render::for_google);
    let next = merge_block(&cur, date, google_body.as_deref(), &filters);
    if next.trim_end() == cur.trim_end() {
        return Ok(false);
    }
    event.description = Some(next);
    if crate::views::dispatch_write(ui, AppCommand::UpdateEvent(application::UpdateEventInput { event })) {
        Ok(true)
    } else {
        // dispatch_write가 오류 배너를 이미 세웠다 — 읽기 전용 캘린더 등.
        Err(ui.error.peek().clone().unwrap_or_else(|| "일정 메모를 쓰지 못했습니다".into()))
    }
}

/// 노트에서 만든(연결된) 할 일 — 표식으로 찾는다.
fn linked_tasks(note_id: &application::NoteId) -> Vec<application::Task> {
    let marker = note_marker(note_id);
    match context::ctx().service.dispatch(AppCommand::ListTasks) {
        Ok(CommandEffect::Tasks(list)) => list.into_iter().filter(|t| t.notes.as_deref().is_some_and(|n| n.contains(&marker))).collect(),
        _ => Vec::new(),
    }
}

/// 연결된 할 일의 완료 상태를 본문 체크박스에 반영한 본문(보드에서 체크한 것 → 노트).
pub fn pull_task_status(note: &Note) -> String {
    let status: Vec<(String, bool)> = linked_tasks(&note.id)
        .into_iter()
        .map(|t| (t.title.clone(), t.status == domain::task::TaskStatus::Completed))
        .collect();
    if status.is_empty() {
        return note.body.clone();
    }
    apply_task_status(&note.body, &status)
}

/// 노트 체크리스트 → 할 일. 새 항목은 만들고, 연결된 항목은 완료 상태를 맞춘다.
/// 노트에서 지운 항목의 할 일은 지우지 않는다(실수로 날리지 않게). 반환 (생성, 상태 변경).
pub fn sync_tasks(ui: &mut UiState, note: &Note) -> Result<(usize, usize), String> {
    let items = parse_checklist(&note.body);
    if items.is_empty() {
        return Ok((0, 0));
    }
    let linked = linked_tasks(&note.id);
    let Some(account_id) = crate::components::task_panel::local_account_id() else {
        return Err("할 일 계정을 아직 준비하지 못했습니다".into());
    };
    let origin = match note.kind {
        NoteKind::Daily => format!("업무일지 {}", note.date),
        NoteKind::Meeting => format!("회의 노트 · {} ({})", note.title, note.date),
        NoteKind::Weekly => format!("주간보고 {} 주", note.date),
        NoteKind::Memo => format!("메모 · {}", note.title),
    };
    let (mut created, mut changed) = (0, 0);
    for (done, title) in items {
        let task = match linked.iter().find(|t| t.title == title) {
            Some(t) => t.clone(),
            None => {
                let input = application::CreateTaskInput {
                    account_id,
                    title: title.clone(),
                    notes: Some(format!("{origin}\n{}", note_marker(&note.id))),
                    due: None,
                    tasklist: None,
                    parent: None,
                };
                match context::ctx().service.dispatch(AppCommand::CreateTask(input)) {
                    Ok(CommandEffect::TaskCreated(t)) => {
                        created += 1;
                        t
                    }
                    Ok(_) => continue,
                    Err(e) => return Err(format!("{e:?}")),
                }
            }
        };
        let is_done = task.status == domain::task::TaskStatus::Completed;
        if done != is_done {
            let cmd = if done { AppCommand::CompleteTask(task.id) } else { AppCommand::ReopenTask(task.id) };
            if crate::views::dispatch_write(ui, cmd) {
                changed += 1;
            }
        }
    }
    crate::components::task_panel::reload_tasks(ui);
    Ok((created, changed))
}

/// 키 라우터의 메모 동작.
pub fn note_action(ui: &mut UiState, a: crate::key_route::NoteAction) {
    use crate::key_route::NoteAction;
    match a {
        NoteAction::ToggleMode => {
            let next = match *ui.app_mode.peek() {
                crate::state::AppMode::Calendar => crate::state::AppMode::Notes,
                crate::state::AppMode::Notes => crate::state::AppMode::Calendar,
                // 생활에서 ⌘⇧M은 마지막 캘린더/노트 모드로 돌아간다.
                crate::state::AppMode::Life => *ui.last_cal_note.peek(),
            };
            set_mode(ui, next);
        }
        NoteAction::GoLife => set_mode(ui, crate::state::AppMode::Life),
        other => {
            let seq = ui.note_cmd.peek().map_or(1, |(n, _)| n + 1);
            ui.note_cmd.set(Some((seq, other)));
        }
    }
}

/// 생활 데이터 재조회 — Life 진입·쓰기 후 호출(version 무관, 직접 재조회).
/// 실패는 조용히 기존 스냅샷을 유지한다(쓰기 실패의 errorbar 승격은
/// `views::dispatch_write` 쪽 규약).
pub fn reload_life(ui: &mut UiState) {
    if let Ok(CommandEffect::Life(r)) = context::ctx().service.dispatch(AppCommand::LoadLife) {
        ui.life.set(Some(r));
    }
}

/// 모드 전환 — 노트 모달이 열려 있으면 먼저 모달 확정·닫기를 요청하고 그 뒤 전환한다.
pub fn set_mode(ui: &mut UiState, mode: crate::state::AppMode) {
    if *ui.app_mode.peek() == mode {
        return;
    }
    if mode == crate::state::AppMode::Notes && ui.note.peek().is_some() {
        ui.note_close.set(Some(crate::state::AfterClose::SwitchToNotes(None)));
        return;
    }
    ui.hover.set(None);
    // 메모 → 다른 모드 전환 = 확정 시점(스펙 3.5) — 워크스페이스의 app_mode 구독은
    // 재렌더를 보장하지 않아(실측 2026-10-02) 여기서 결정적으로 확정한다.
    // Life 전환도 포함한다 — 캘린더로 되돌아가지 않고 Life에 머물러도 유실이 없어야.
    if *ui.app_mode.peek() == crate::state::AppMode::Notes && mode != crate::state::AppMode::Notes {
        let ids: Vec<application::NoteId> = ui
            .note_docs
            .peek()
            .iter()
            .filter(|(_, d)| !d.in_modal && d.needs_finalize())
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            finalize_doc(ui, id, None, false);
        }
    }
    if mode == crate::state::AppMode::Life {
        // Life 진입 — 최신 스냅샷으로(쓰기 후 재로딩은 dispatch_write 경로).
        reload_life(ui);
    } else {
        // Life에서 ⌘⇧M으로 돌아올 지점 — 마지막 캘린더/노트 모드를 기록한다.
        ui.last_cal_note.set(mode);
        // Life 이탈 — 열려 있던 생활 팝오버를 닫는다(hover 정리와 같은 계약).
        // 남기면 캘린더 Esc 체인 첫 단계가 팝오버 닫기에 소모된다.
        ui.life_pop.set(None);
    }
    if mode == crate::state::AppMode::Notes {
        // 캘린더→메모 전환 시 ⌘K 검색·도움말 오버레이가 워크스페이스 위에 떠 있고
        // Esc 체인도 워크스페이스에 막힌다 — 전환과 함께 닫는다(최종 리뷰).
        ui.search.set(None);
        ui.help_open.set(false);
    }
    ui.app_mode.set(mode);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 10, 1).unwrap()
    }
    fn f() -> Vec<String> {
        vec!["[SyncHash".into()]
    }

    #[test]
    fn memo_title_기호와_서식을_벗긴다() {
        assert_eq!(memo_title("# 회의 **준비**\n본문"), "회의 준비");
        assert_eq!(memo_title("\n\n  - [ ] 할 일 정리"), "할 일 정리");
        assert_eq!(memo_title("- [x] 끝난 일"), "끝난 일");
        assert_eq!(memo_title("> 인용 ~~취소~~ `코드`"), "인용 취소 코드");
        assert_eq!(memo_title("1. 첫째"), "첫째");
        assert_eq!(memo_title("[링크 글](https://x.y) 뒤"), "링크 글 뒤");
        assert_eq!(memo_title("![스크린샷](/attachments/a/b.png)"), "스크린샷");
        assert_eq!(memo_title("snake_case_name"), "snake_case_name", "밑줄은 보존");
        assert_eq!(memo_title("   \n\t\n"), "");
        assert_eq!(memo_title("![](/attachments/a/b.png)\n둘째 줄"), "둘째 줄", "빈 결과 줄은 건너뜀");
    }

    #[test]
    fn wiki_new_title는_빈_제목을_거절하고_80자를_자른다() {
        assert_eq!(wiki_new_title("  회의 준비  "), Some("회의 준비".into()));
        assert_eq!(wiki_new_title(""), None);
        assert_eq!(wiki_new_title("   "), None);
        let got = wiki_new_title(&"가".repeat(100)).unwrap();
        assert_eq!(got.chars().count(), 80);
    }

    #[test]
    fn hover_cache는_3초까지_만_산다() {
        let now = std::time::Instant::now();
        hover_cache_put(now, Vec::new());
        assert!(hover_cache_get(now).is_some());
        assert!(hover_cache_get(now + std::time::Duration::from_secs(4)).is_none(), "TTL 지나면 버린다");
    }

    #[test]
    fn excerpt는_줄바꿈을_공백으로_잘라내기는_말줄임() {
        assert_eq!(excerpt("첫 줄\n둘째 줄", 100), "첫 줄 둘째 줄");
        assert_eq!(excerpt("가나다라마", 3), "가나다…");
        assert_eq!(excerpt("가나다", 3), "가나다", "딱 맞으면 말줄임 없음");
        assert_eq!(excerpt("   \n\t  ", 10), "", "빈 본문");
        let got = excerpt(&"가".repeat(50), 10);
        assert_eq!(got.chars().count(), 11, "10글자 + 말줄임");
    }

    #[test]
    fn outline은_제목과_오프셋을_펜스밖에서만() {
        let b = "# 첫\n본문\n```\n# 가짜\n```\n## 둘\n#태그 아님\n###\n~~~\n# 가짜2\n~~~\n텍스트";
        assert_eq!(outline(b), vec![(1, "첫".to_string(), 0), (2, "둘".to_string(), 20)], "오프셋은 UTF-16 코드 단위 — 에디터 위치와 같다");
        let ko = "# 하나\n가나다\n## 둘";
        assert_eq!(outline(ko), vec![(1, "하나".to_string(), 0), (2, "둘".to_string(), 9)], "한글 3바이트도 1 단위");
        assert_eq!(outline(""), Vec::new());
        assert_eq!(outline("####### 일곱"), Vec::new(), "7개는 제목이 아님");
        assert_eq!(outline("> # 인용 안"), Vec::new(), "인용 행은 제목 스캔에서 뺀다");
    }

    #[test]
    fn wiki_links_in은_본문의_링크_제목을_중복없이_순서대로() {
        assert_eq!(wiki_links_in("[[A]]와 [[B]], 다시 [[A]]"), vec!["A", "B"]);
        assert_eq!(wiki_links_in("[[  A  ]]"), vec!["A"], "공백 정리");
        assert_eq!(wiki_links_in("[[]] [[ ]]"), Vec::<String>::new(), "빈 제목은 뺀다");
        assert_eq!(wiki_links_in("일반 텍스트 [링크](x)"), Vec::<String>::new(), "마크다운 링크는 아님");
        assert_eq!(wiki_links_in("[[[a]]"), Vec::<String>::new(), "겹친 괄호 조각은 링크가 아님");
        assert_eq!(wiki_links_in("[[A\nB]]"), Vec::<String>::new(), "여러 줄은 아님");
        assert_eq!(wiki_links_in("펜스든 아니든 본문 스캔은 안다: [[코드 안]]"), vec!["코드 안"], "코드 판정은 배선 몫");
    }

    #[test]
    fn backlinks는_정확제목과_유일부분일치를_연결한다() {
        let d = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let now = application::chrono::Utc::now().fixed_offset();
        let a = Note::new(NoteKind::Memo, d, None, "회의 준비", "본문", now);
        let b = Note::new(NoteKind::Memo, d, None, "회의", "[[회의 준비]] 보자", now);
        let c = Note::new(NoteKind::Memo, d, None, "다른", "[[회의]] 와 [[회의 준비]]", now);
        let notes = vec![a.clone(), b.clone(), c.clone()];
        let got = backlinks("회의 준비", &notes);
        assert_eq!(got, vec![b.id, c.id], "최근 순 — b·c가 링크");
        assert!(backlinks("없는 제목", &notes).is_empty());
        let got2 = backlinks("회의", &notes);
        assert_eq!(got2, vec![c.id], "[[회의]]는 정확 일치 — b 제목");
        assert!(!got.contains(&a.id), "자기 링크는 백링크가 아님");
        // 부분일치는 유일할 때만(resolve_wiki 규칙) — [[회의 준]]는 "회의 준비"로 유일 연결.
        let d2 = Note::new(NoteKind::Memo, d, None, "셋", "[[회의 준]]", now);
        let notes2 = vec![a.clone(), b.clone(), c.clone(), d2.clone()];
        assert_eq!(backlinks("회의 준비", &notes2), vec![b.id, c.id, d2.id]);
        let e = Note::new(NoteKind::Memo, d, None, "회의 준비하는 법", "x", now);
        let notes3 = vec![a.clone(), b.clone(), c.clone(), e.clone()];
        assert!(!backlinks("회의 준비", &notes3).iter().any(|id| notes3.iter().any(|n| n.title == "셋" && n.id == *id)), "부분일치 후보가 둘이면 연결 없음");
    }

    #[test]
    fn date_from_link는_iso만_받는다() {
        assert_eq!(date_from_link("2026-10-03"), NaiveDate::from_ymd_opt(2026, 10, 3));
        assert_eq!(date_from_link(" 2026-01-31 "), NaiveDate::from_ymd_opt(2026, 1, 31));
        assert_eq!(date_from_link("2026-02-30"), None, "달력에 없는 날");
        assert_eq!(date_from_link("2026.10.03"), None, "구분자는 ISO만");
        assert_eq!(date_from_link(""), None);
    }

    #[test]
    fn memo_title은_ATX_제목_기호만_벗긴다() {
        assert_eq!(memo_title("# 회의 **준비**"), "회의 준비");
        assert_eq!(memo_title("## 제목"), "제목");
        assert_eq!(memo_title("###### 육"), "육");
        assert_eq!(memo_title("#1002 이슈 확인"), "#1002 이슈 확인");
        assert_eq!(memo_title("#태그 글"), "#태그 글");
        assert_eq!(memo_title("####### 일곱"), "####### 일곱");
        assert_eq!(memo_title("> #1002 이슈"), "#1002 이슈");
        assert_eq!(memo_title("#\n다음 줄"), "다음 줄", "빈 제목 기호만 있는 줄은 건너뜀");
    }

    #[test]
    fn memo_title_grapheme_80개에서_자른다() {
        let ko = "가".repeat(100);
        assert_eq!(memo_title(&ko).chars().count(), 80);
        let family = "👨\u{200d}👩\u{200d}👧".repeat(81);
        let t = memo_title(&family);
        use unicode_segmentation::UnicodeSegmentation;
        assert_eq!(t.graphemes(true).count(), 80);
        assert!(t.ends_with("👧"), "ZWJ 시퀀스를 쪼개지 않음");
        let ivs = "葛\u{E0100}".repeat(90);
        let t = memo_title(&ivs);
        assert!(t.ends_with('\u{E0100}'), "이체자 선택자를 떼지 않음");
        assert_eq!(memo_title("日本語の見出し。続き"), "日本語の見出し。続き");
    }

    #[test]
    fn finalize_steps_비어도_초안은_보존_확정에서만_삭제() {
        let s = finalize_steps("  \n", true, NoteKind::Memo, true, true);
        assert_eq!(s, FinalizeSteps { delete: true, save: false, sync_tasks: false, reflect: Reflect::None, reload_marks: true });
        let s = finalize_steps("", false, NoteKind::Memo, true, true);
        assert_eq!(s, FinalizeSteps { delete: false, save: false, sync_tasks: false, reflect: Reflect::None, reload_marks: false });
    }

    #[test]
    fn finalize_steps_회의는_반영_토글을_따른다() {
        let s = finalize_steps("본문", true, NoteKind::Meeting, true, true);
        assert_eq!(s, FinalizeSteps { delete: false, save: true, sync_tasks: true, reflect: Reflect::Write, reload_marks: true });
        assert_eq!(finalize_steps("본문", true, NoteKind::Meeting, false, false).reflect, Reflect::None);
        assert_eq!(finalize_steps("", true, NoteKind::Meeting, true, true).reflect, Reflect::Remove);
        assert_eq!(finalize_steps("본문", true, NoteKind::Daily, false, true).reflect, Reflect::None, "회의만 반영");
        assert!(!finalize_steps("본문", true, NoteKind::Daily, false, true).sync_tasks);
    }

    #[test]
    fn note_target_from_note는_id를_싣는다() {
        let now = application::chrono::Utc::now().fixed_offset();
        let d = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let n = Note::new(NoteKind::Memo, d, None, "제목", "b", now);
        let t = NoteTarget::from_note(&n);
        assert_eq!(t.id, Some(n.id));
        assert_eq!(t.kind, NoteKind::Memo);
        let m = NoteTarget::new_memo(n.id, d, None);
        assert_eq!((m.kind, m.id, m.event_id), (NoteKind::Memo, Some(n.id), None));
    }

    // ── 메모 글자 크기 ──

    #[test]
    fn clamp_font_size는_12에서_24로_잠근다() {
        assert_eq!(clamp_font_size(0), NOTE_FONT_DEFAULT, "미설정은 기본값");
        assert_eq!(clamp_font_size(15), 15);
        assert_eq!(clamp_font_size(5), 12, "하한");
        assert_eq!(clamp_font_size(30), 24, "상한");
    }

    // ── 메모 버전 스냅샷 ──

    #[test]
    fn push_version은_직전과_같은_본문을_무시한다() {
        let v = push_version(Vec::new(), "첫", 1);
        assert_eq!(v.len(), 1);
        let v = push_version(v, "둘", 2);
        assert_eq!(v, vec![NoteVersion { t: 2, b: "둘".into() }, NoteVersion { t: 1, b: "첫".into() }], "최신이 앞");
        assert_eq!(push_version(v, "둘", 3).len(), 2, "직전과 같으면 무시");
    }

    #[test]
    fn push_version은_개수_상한을_지킨다() {
        let mut v = Vec::new();
        for i in 0..(VERSIONS_MAX as i64 + 10) {
            v = push_version(v, &format!("{i}"), i);
        }
        assert_eq!(v.len(), VERSIONS_MAX);
        assert_eq!(v[0].b, format!("{}", VERSIONS_MAX as i64 + 9), "최신이 앞");
    }

    #[test]
    fn push_version은_총량을_지키되_최신본은_남긴다() {
        let big = "가".repeat(VERSIONS_MAX_CHARS);
        let v = push_version(vec![NoteVersion { t: 1, b: big }], "작은 본문", 2);
        assert_eq!(v, vec![NoteVersion { t: 2, b: "작은 본문".into() }], "하나는 반드시 남는다");
    }

    #[test]
    fn versions는_파서와_레퍼가_왕복한다() {
        let v = vec![NoteVersion { t: 5, b: "본문".into() }];
        assert_eq!(parse_versions(&versions_to_json(&v)), v);
        assert_eq!(parse_versions(&serde_json::json!("깨짐")), Vec::<NoteVersion>::new());
        assert_eq!(parse_versions(&serde_json::json!([{"t": "x"}, {"b": "y"}])), Vec::<NoteVersion>::new(), "반쪽 항목은 버린다");
    }

    #[test]
    fn version_label은_월일_시분_열한_글자() {
        let s = version_label(1_791_216_000);
        assert_eq!(s.chars().count(), 11, "{s}");
        assert_eq!(s.as_bytes()[2], b'-', "{s}");
        assert_eq!(s.as_bytes()[5], b' ', "{s}");
    }

    // ── 위키링크 [[제목]] ──

    fn wiki_notes() -> Vec<Note> {
        let now = application::chrono::Utc::now().fixed_offset();
        vec![
            Note::new(NoteKind::Memo, d(), None, "배포 체크리스트", "본문", now),
            Note::new(NoteKind::Daily, d(), None, "", "일지 본문", now),
            Note::new(NoteKind::Memo, d(), None, "회의 뒷정리", "본문", now),
        ]
    }

    #[test]
    fn resolve_wiki는_제목이_같은_노트를_찾는다() {
        let notes = wiki_notes();
        assert_eq!(resolve_wiki("배포 체크리스트", &notes), Some(notes[0].id));
        assert_eq!(resolve_wiki("  배포 체크리스트  ", &notes), Some(notes[0].id), "앞뒤 공백 무시");
        assert_eq!(resolve_wiki("배포 체크리스트", &notes[..0]), None, "빈 목록");
    }

    #[test]
    fn resolve_wiki는_부분일치가_유일할_때만_찾는다() {
        let notes = wiki_notes();
        assert_eq!(resolve_wiki("뒷정리", &notes), Some(notes[2].id), "유일한 부분일치");
        assert_eq!(resolve_wiki("없는 제목", &notes), None);
    }

    #[test]
    fn 줄_diff는_공통과_삭제와_추가를_순서대로_말한다() {
        let d = line_diff("가\n나\n다", "가\n라\n다");
        assert_eq!(
            d,
            vec![(' ', "가".into()), ('-', "나".into()), ('+', "라".into()), (' ', "다".into())]
        );
        assert_eq!(line_diff("", "새"), vec![('+', "새".into())], "빈 과거는 전부 추가");
        assert_eq!(line_diff("옛", ""), vec![('-', "옛".into())], "빈 현재는 전부 삭제");
        assert_eq!(line_diff("같\n줄", "같\n줄"), vec![(' ', "같".into()), (' ', "줄".into())]);
        // 중간 삽입 — 위치가 유지된다.
        let ins = line_diff("a\nc", "a\nb\nc");
        assert_eq!(ins, vec![(' ', "a".into()), ('+', "b".into()), (' ', "c".into())]);
    }

    #[test]
    fn 백업_파일명은_금칙을_치환하고_빈_제목은_종류로_쓴다() {
        let now = application::chrono::Utc::now().fixed_offset();
        let memo = Note::new(NoteKind::Memo, d(), None, "회의: 정리/1", "b", now);
        assert_eq!(backup_entry_name(&memo, 1), "회의- 정리-1.md", "금칙은 -");
        let daily = Note::new(NoteKind::Daily, d(), None, "", "b", now);
        assert_eq!(backup_entry_name(&daily, 2), "업무일지 · 2026-10-01.md", "일일은 display_title이 라벨을 댄다");
        let weekly = Note::new(NoteKind::Weekly, d(), None, "", "b", now);
        assert_eq!(backup_entry_name(&weekly, 3), "주간보고 · 2026-10-01 주.md");
        let meeting = Note::new(NoteKind::Meeting, d(), None, "", "b", now);
        assert_eq!(backup_entry_name(&meeting, 4), "회의 ·.md", "회의는 display_title이 제목을 붙인다(빈 제목이면 비어 보임)");
        let anon = Note::new(NoteKind::Memo, d(), None, "", "b", now);
        assert_eq!(backup_entry_name(&anon, 5), "새 메모.md", "빈 메모는 display_title 라벨");
    }

    #[test]
    fn 보존기간_0일은_끔이고_나머지는_일수만큼_거슬러_올라간다() {
        let now = application::chrono::Utc::now().fixed_offset();
        assert_eq!(trash_cutoff(now, 0), None, "0일은 자동 비우기 끔");
        let c30 = trash_cutoff(now, 30).unwrap();
        assert_eq!(c30, now - application::chrono::Duration::days(30));
        assert_eq!(trash_cutoff(now, 1).unwrap(), now - application::chrono::Duration::days(1));
    }

    #[test]
    fn 오늘의_할_일은_미체크만_노트당_한도로_모은다() {
        let now = application::chrono::Utc::now().fixed_offset();
        let mk = |title: &str, body: &str| Note::new(NoteKind::Memo, d(), None, title, body, now);
        let a = mk("메모A", "본문\n- [ ] 첫째\n- [x] 끝남\n- [X] 끝남2\n- [ ] 둘째\n- [ ] 셋째");
        let b = mk("메모B", "- [ ] 넷째");
        let c = mk("빈 것", "체크박스 없는 본문");

        let got = open_tasks(&[a.clone(), b.clone(), c], 3);
        assert_eq!(got.len(), 4, "A에서 3개(한도), B에서 1개, C에서 0개");
        assert_eq!(got[0].0, a.id);
        assert_eq!(got[0].2, "첫째");
        // 줄 시작 UTF-16 오프셋 — "본문\n"(3+1) 다음이 첫 항목 줄.
        assert_eq!(got[0].1, "본문\n".encode_utf16().count());

        // 한도 1 — 노트당 하나씩.
        let got1 = open_tasks(&[a, b], 1);
        assert_eq!(got1.iter().map(|(_, _, t)| t.as_str()).collect::<Vec<_>>(), vec!["첫째", "넷째"]);

        // 이모지 줄 앞 — UTF-16은 겹문자 2칸.
        let e = mk("이모지", "😀 앞\n- [ ] 이모지 뒤");
        let got_e = open_tasks(&[e], 5);
        assert_eq!(got_e[0].1, "😀 앞\n".encode_utf16().count(), "겹문자는 2 코드 단위");
    }

    #[test]
    fn 할_일은_기호뿐인_자리표시를_건너뛴다() {
        let now = application::chrono::Utc::now().fixed_offset();
        let mk = |body: &str| Note::new(NoteKind::Memo, d(), None, "메모", body, now);
        let n = mk("- [ ] >\n- [ ] ...\n- [ ] 진짜 할일");
        let got = open_tasks(&[n], 5);
        assert_eq!(got.iter().map(|(_, _, t)| t.as_str()).collect::<Vec<_>>(), vec!["진짜 할일"], "기호뿐은 제외");
    }

    #[test]
    fn 오늘의_할_일은_코드_펜스와_CRLF를_건드리지_않는다() {
        let now = application::chrono::Utc::now().fixed_offset();
        let mk = |body: &str| Note::new(NoteKind::Memo, d(), None, "메모", body, now);

        // 펜스 안의 예시 줄은 할 일이 아니다.
        let fenced = mk("설명\n```\n- [ ] 예시\n```\n- [ ] 진짜");
        let got = open_tasks(&[fenced], 5);
        assert_eq!(got.iter().map(|(_, _, t)| t.as_str()).collect::<Vec<_>>(), vec!["진짜"]);

        // 물결 펜스도.
        let tilde = mk("~~~\n- [ ] 예시\n~~~\n- [ ] 진짜2");
        assert_eq!(open_tasks(&[tilde], 5)[0].2, "진짜2");

        // CRLF — \r이 텍스트에 붙지 않는다.
        let crlf = mk("- [ ] 윈도 줄\r\n- [ ] 다음");
        let got = open_tasks(&[crlf], 5);
        assert_eq!(got[0].2, "윈도 줄");
        assert_eq!(got[1].1, "- [ ] 윈도 줄\r\n".encode_utf16().count(), "오프셋은 원문 기준");
    }

    #[test]
    fn 가져오기는_마크다운_확장자만_받는다() {
        use std::path::Path;
        assert!(is_markdown_path(Path::new("회의.md")));
        assert!(is_markdown_path(Path::new("회의.MD")), "대소문자 무시");
        assert!(is_markdown_path(Path::new("/a/b/노트.markdown")));
        assert!(!is_markdown_path(Path::new("압축.zip")));
        assert!(!is_markdown_path(Path::new("db.sqlite")));
        assert!(!is_markdown_path(Path::new("확장자없음")));
    }

    #[test]
    fn 고아_노트는_링크_없는_메모만_이다() {
        let now = application::chrono::Utc::now().fixed_offset();
        let mk = |kind: NoteKind, title: &str, body: &str| Note::new(kind, d(), None, title, body, now);
        let hub = mk(NoteKind::Memo, "허브", "[[잎]]과 [[꽃]] 참고");
        let leaf = mk(NoteKind::Memo, "잎", " hub가 링크한다");
        let flower = mk(NoteKind::Memo, "꽃", "역시 링크받는다");
        let lone = mk(NoteKind::Memo, "외톨이", "아무 링크 없음");
        let daily = mk(NoteKind::Daily, "", "링크 없는 일지 — 후보 아님");
        let self_link = mk(NoteKind::Memo, "자기링크", "[[자기링크]]만 있음");
        let (leaf_id, flower_id, lone_id, self_id) = (leaf.id, flower.id, lone.id, self_link.id);
        let notes = vec![hub, leaf, flower, lone, daily, self_link];

        let got = orphan_notes(&notes);
        assert!(got.contains(&lone_id), "링크 없는 메모는 고아");
        assert!(got.contains(&self_id), "자기 링크만은 이어진 게 아니다");
        assert!(!got.contains(&leaf_id) && !got.contains(&flower_id), "링크받은 메모는 고아가 아님");
        assert_eq!(got.len(), 2, "일일 노트는 후보에서 뺀다");

        assert!(orphan_notes(&[]).is_empty());
    }

    #[test]
    fn 가져오기_제목은_확장자를_벗기고_충돌에_번호를_붙인다() {        assert_eq!(strip_md_ext("회의.md"), "회의");
        assert_eq!(strip_md_ext("회의.markdown"), "회의");
        assert_eq!(strip_md_ext("메모"), "메모");
        assert_eq!(strip_md_ext("a.b.md"), "a.b", "마지막 확장자만");

        assert_eq!(import_plan(&["회의".into()], &["회의".into()]), vec!["회의 (2)".to_string()]);
        assert_eq!(
            import_plan(&["회의".into(), "회의".into(), "새것".into()], &["회의".into()]),
            vec!["회의 (2)".to_string(), "회의 (3)".to_string(), "새것".to_string()],
            "앞서 배정한 것도 회피"
        );
        assert_eq!(import_plan(&["  ".into()], &[]), vec!["가져온 메모".to_string()], "빈 이름은 기본 제목");
        assert_eq!(import_plan(&[], &["아무거나".into()]), Vec::<String>::new());
    }

    #[test]
    fn 잠금_값은_true만_잠금이고_나머지는_열림이다() {        use serde_json::json;
        assert!(parse_lock(Some(&json!(true))));
        assert!(!parse_lock(Some(&json!(false))));
        assert!(!parse_lock(Some(&json!(1))), "숫자는 잠금이 아니다");
        assert!(!parse_lock(Some(&json!("yes"))), "문자열은 잠금이 아니다");
        assert!(!parse_lock(None), "값 없음은 열림");
    }

    #[test]
    fn 완성_후보는_빈_제목을_건너뛰고_중복_없이_순서를_유지한다() {        let notes = wiki_notes(); // 배포 체크리스트, (빈 일일), 회의 뒷정리
        assert_eq!(
            completion_titles(&notes),
            vec!["배포 체크리스트".to_string(), "회의 뒷정리".to_string()],
            "빈 제목(일일 노트)은 건너뛴다"
        );
        let now = application::chrono::Utc::now().fixed_offset();
        let dup = vec![
            Note::new(NoteKind::Memo, d(), None, "회의", "a", now),
            Note::new(NoteKind::Memo, d(), None, "회의", "b", now),
            Note::new(NoteKind::Memo, d(), None, "배포", "c", now),
        ];
        assert_eq!(completion_titles(&dup), vec!["회의".to_string(), "배포".to_string()], "중복 제거는 첫 등장 유지");
        assert_eq!(completion_titles(&[]), Vec::<String>::new());
    }

    #[test]
    fn resolve_wiki는_여러_개가_맞으면_포기한다() {
        let now = application::chrono::Utc::now().fixed_offset();
        let notes = vec![
            Note::new(NoteKind::Memo, d(), None, "회의 준비", "본문", now),
            Note::new(NoteKind::Memo, d(), None, "회의 뒷정리", "본문", now),
        ];
        assert_eq!(resolve_wiki("회의", &notes), None, "모호 — 열지 않는다");
    }

    // ── 체크리스트 진행률 ──

    #[test]
    fn checklist_progress는_완료와_전체를_센다() {
        assert_eq!(checklist_progress("본문뿐"), None, "체크박스 없음");
        assert_eq!(checklist_progress(""), None);
        assert_eq!(checklist_progress("- [ ] 하나\n- [x] 둘\n- [X] 셋\n본문"), Some((2, 3)));
        assert_eq!(checklist_progress("- [x] 하나\n- [X] 둘"), Some((2, 2)));
        assert_eq!(checklist_progress("- [x] 끝\n- [X] 끝"), Some((1, 1)), "같은 제목은 하나로 센다");
        assert_eq!(checklist_progress("- [ ] 하나\n- [ ] 하나"), Some((0, 1)), "같은 제목은 하나로 센다");
    }

    #[test]
    fn route_for_탭에_열린_노트는_탭으로() {
        let d = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let id = application::NoteId::generate();
        let mut tabs = crate::note_tabs::TabSet::default();
        tabs.open(id, |_| true);
        let daily = NoteTarget { kind: NoteKind::Daily, date: d, event_id: None, title: "업무일지".into(), when: String::new(), id: None, folder: None };
        assert_eq!(route_for(&daily, Some(id), &tabs), OpenRoute::Tab(id));
        assert_eq!(route_for(&daily, None, &tabs), OpenRoute::Modal, "아직 없는 슬롯 노트");
        let other = application::NoteId::generate();
        assert_eq!(route_for(&daily, Some(other), &tabs), OpenRoute::Modal);
        let memo = NoteTarget::new_memo(other, d, None);
        assert_eq!(route_for(&memo, Some(other), &tabs), OpenRoute::NewMemoTab(other), "memo는 항상 워크스페이스");
        assert_eq!(route_for(&NoteTarget::new_memo(id, d, None), Some(id), &tabs), OpenRoute::Tab(id));
    }

    #[test]
    fn modal_or_workspace_메모_모드의_비메모는_탭으로_캘린더는_모달() {
        let d = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let tabbed = application::NoteId::generate();
        let fresh = application::NoteId::generate();
        let mut tabs = crate::note_tabs::TabSet::default();
        tabs.open(tabbed, |_| true);
        let target = |id: Option<application::NoteId>| NoteTarget {
            kind: NoteKind::Daily,
            date: d,
            event_id: None,
            title: "업무일지".into(),
            when: String::new(),
            id,
            folder: None,
        };
        // 메모 모드 + 비메모 + 탭 아님 → 워크스페이스 탭(모달은 캘린더 분기에서만 렌더된다).
        assert_eq!(modal_or_workspace(crate::state::AppMode::Notes, &target(Some(fresh)), None, &tabs), OpenRoute::NewMemoTab(fresh));
        // 캘린더 모드 + 비메모 + 탭 아님 → 모달(기존 동작 유지).
        assert_eq!(modal_or_workspace(crate::state::AppMode::Calendar, &target(Some(fresh)), None, &tabs), OpenRoute::Modal);
        // 이미 열린 탭은 모드와 무관하게 활성화 경로.
        assert_eq!(modal_or_workspace(crate::state::AppMode::Notes, &target(Some(tabbed)), None, &tabs), OpenRoute::Tab(tabbed));
        assert_eq!(modal_or_workspace(crate::state::AppMode::Calendar, &target(Some(tabbed)), None, &tabs), OpenRoute::Tab(tabbed));
        // 메모는 캘린더 모드에서도 워크스페이스(route_for 기존 규칙).
        let memo = NoteTarget::new_memo(fresh, d, None);
        assert_eq!(modal_or_workspace(crate::state::AppMode::Calendar, &memo, None, &tabs), OpenRoute::NewMemoTab(fresh));
        // 아직 생성되지 않은 슬롯(loaded 없음)도 메모 모드에선 탭으로 — 문서 키는 open_in_workspace가 정한다.
        assert!(matches!(modal_or_workspace(crate::state::AppMode::Notes, &target(None), None, &tabs), OpenRoute::NewMemoTab(_)));
    }

    #[test]
    fn 탭_설정_값은_ids와_active() {
        let mut t = crate::note_tabs::TabSet::default();
        let a = application::NoteId::generate();
        t.open(a, |_| true);
        let v = t.to_json();
        assert_eq!(v["ids"][0], serde_json::json!(a.to_string()));
        assert_eq!(v["active"], serde_json::json!(a.to_string()));
        assert_eq!(KEY_TABS, "noteTabs");
    }

    #[test]
    fn inserts_block_before_synchash_tail_and_replaces_on_resave() {
        let desc = "운영자 교육 자료 작성\nhttps://pms.example/issues/1002\n\n[SyncHash: abc]";
        let once = merge_block(desc, d(), Some("## 결정\n- A안"), &f());
        assert_eq!(
            once,
            "운영자 교육 자료 작성\nhttps://pms.example/issues/1002\n\n──── 📝 회의 노트 · 2026-10-01\n## 결정\n- A안\n──── 📝 끝\n\n[SyncHash: abc]",
            "블록은 기존 메모 뒤·해시 줄 앞"
        );
        let twice = merge_block(&once, d(), Some("## 결정\n- B안"), &f());
        assert_eq!(twice.matches(BLOCK_START).count(), 1, "재저장은 교체(중복 없음)");
        assert!(twice.contains("- B안") && !twice.contains("- A안"));
        assert!(twice.ends_with("[SyncHash: abc]"), "해시 줄은 계속 맨 끝");
    }

    #[test]
    fn removing_block_restores_original_memo() {
        let desc = "준비물\n- 노트북\n\n[SyncHash: abc]";
        let with = merge_block(desc, d(), Some("메모"), &f());
        assert_eq!(merge_block(&with, d(), None, &f()), desc, "빈 노트 → 블록 제거, 원래 메모 그대로");
        assert_eq!(merge_block(&with, d(), Some("   "), &f()), desc);
    }

    #[test]
    fn empty_memo_and_no_tail() {
        assert_eq!(merge_block("", d(), Some("x"), &f()), "──── 📝 회의 노트 · 2026-10-01\nx\n──── 📝 끝");
        assert_eq!(merge_block("메모", d(), Some("x"), &[]), "메모\n\n──── 📝 회의 노트 · 2026-10-01\nx\n──── 📝 끝");
        assert_eq!(strip_block("메모만"), "메모만");
    }

    #[test]
    fn long_body_is_truncated() {
        let long = "가".repeat(BLOCK_MAX_CHARS + 50);
        let out = merge_block("", d(), Some(&long), &[]);
        assert!(out.contains("(전체 내용은 Calendar 앱 노트)"));
        assert!(out.chars().count() < BLOCK_MAX_CHARS + 100);
    }

    #[test]
    fn links_and_templates() {
        let links = extract_links("작업 https://pms.example/issues/1002\n참고 <https://a.b/c>, https://pms.example/issues/1002");
        assert_eq!(links, vec!["https://pms.example/issues/1002", "https://a.b/c"]);
        let m = meeting_template("10/01 14:00–15:00", &["김민경".into()], &links[..1]);
        assert!(m.starts_with("- 일시: 10/01 14:00–15:00\n- 참석: 김민경\n- 관련: https://pms.example/issues/1002\n"));
        assert!(m.contains("## 결정") && m.contains("- [ ] "));
        let dly = daily_template(d(), &[("09:00–10:00".into(), "점검".into()), ("종일".into(), "휴가".into())]);
        assert!(dly.contains("- 09:00–10:00 점검\n- 종일 휴가\n"));
        assert!(daily_template(d(), &[]).contains("## 오늘 일정\n- \n"));
    }

    #[test]
    fn checklist_parse_and_status_pull() {
        let body = "## 할 일\n- [ ] 견적 회신\n* [x] 자료 공유\n- [ ] \n- [ ] 견적 회신\n- 일반 줄\n";
        assert_eq!(parse_checklist(body), vec![(false, "견적 회신".to_string()), (true, "자료 공유".to_string())], "빈 항목·중복 제외");
        let pulled = apply_task_status(body, &[("견적 회신".into(), true), ("자료 공유".into(), false)]);
        assert_eq!(pulled, "## 할 일\n- [x] 견적 회신\n* [ ] 자료 공유\n- [ ] \n- [x] 견적 회신\n- 일반 줄\n");
        assert_eq!(apply_task_status(body, &[("견적 회신".into(), false)]), body, "변화 없으면 원문");
    }

    #[test]
    fn templates_render_placeholders() {
        let m = meeting_template_with("# {{title}}\n{{when}}\n{{attendees}}{{links}}{{unknown}}", "주간회의", "10/01 14:00", &[], &["https://x".into()]);
        assert_eq!(m, "# 주간회의\n10/01 14:00\n- 관련: https://x\n{{unknown}}");
        let d1 = daily_template_with("{{date}}|{{agenda}}", d(), &[]);
        assert_eq!(d1, "2026-10-01 (Thu)|- ");
    }

    #[test]
    fn marks_from_notes() {
        let now = application::chrono::Utc::now().fixed_offset();
        let ev = EventId::generate();
        let m = NoteMarks::from_notes(&[
            Note::new(NoteKind::Daily, d(), None, "", "a", now),
            Note::new(NoteKind::Meeting, d(), Some(ev), "", "b", now),
        ]);
        assert!(m.daily.contains(&d()));
        assert!(m.meeting.contains(&(ev, d())));
    }

    #[test]
    fn 노트_모달은_open_target으로만_연다() {
        let srcs = [
            include_str!("components/search_box.rs"),
            include_str!("components/issue_hub.rs"),
            include_str!("views.rs"),
            include_str!("components/calendar_list.rs"),
            include_str!("components/task_board.rs"),
        ];
        for s in srcs {
            assert!(!s.contains("ui.note.set(Some"), "노트를 직접 열면 '노트 1개=편집기 1개' 규칙을 우회한다 — notes::open_target 사용");
            assert!(!s.contains("note.set(None)"), "노트를 직접 닫으면 확정(할 일·Google·마지막 입력)을 건너뛴다 — ui.note_close 사용");
        }
    }

    use application::{Folder, FolderEntry, FolderFilter, FolderId, FolderTree, NoteFilter};

    fn tree3() -> (FolderTree, FolderId, FolderId, FolderId) {
        let (a, b, c) = (FolderId::generate(), FolderId::generate(), FolderId::generate());
        let e = |id, name: &str, parent, depth, n| FolderEntry { folder: Folder { id, name: name.into(), parent_id: parent }, depth, note_count: n };
        // a(5) ─ b(3) ─ c(1),  a 직속 노트 2
        let t = FolderTree { entries: vec![e(a, "a", None, 0, 5), e(b, "b", Some(a), 1, 3), e(c, "c", Some(b), 2, 1)], unfiled: 0, total: 5 };
        (t, a, b, c)
    }

    #[test]
    fn 필터_상태_전이() {
        let f = FolderId::generate();
        let base = NoteFilter::default();
        let t = toggle_tag(&base, "rust");
        assert_eq!(t.tag.as_deref(), Some("rust"));
        assert_eq!(toggle_tag(&t, "RUST").tag, None, "같은 태그(대소문자 무시) 재클릭 = 해제");
        assert_eq!(toggle_tag(&t, "go").tag.as_deref(), Some("go"), "태그 1개만");
        let s = select_folder(&t, FolderFilter::Folder(f));
        assert_eq!((s.folder, s.tag.as_deref()), (FolderFilter::Folder(f), Some("rust")), "폴더 선택은 태그 유지(교집합)");
        assert_eq!(inherit_folder(&s), Some(f));
        assert_eq!(inherit_folder(&select_folder(&s, FolderFilter::Unfiled)), None);
    }

    #[test]
    fn 내보내기_파일명_정리() {
        assert_eq!(export_filename("여행 준비물"), "여행 준비물");
        assert_eq!(export_filename("a/b\\c:d*e?\"f<g>h|i"), "a b c d e f g h i");
        assert_eq!(export_filename("   "), "메모", "빈 제목 기본값");
        assert_eq!(export_filename("제목\n다음 줄은 무시"), "제목");
        let long = "가".repeat(100);
        assert_eq!(export_filename(&long).chars().count(), 60);
    }

    #[test]
    fn 태그_색은_이름에서_결정적() {
        assert_eq!(text_hue("work"), text_hue("work"), "결정적");
        assert_ne!(text_hue("work"), text_hue("life"), "이름이 다르면 보통 다른 색");
        assert!(text_hue("한글태그") < 360);
        let id = FolderId::generate();
        assert_eq!(text_hue(&id.to_string()), folder_hue(id), "폴더 hue는 문자열 hue와 같은 알고리즘");
    }

    #[test]
    fn 칩_넘침과_색상() {
        let v: Vec<String> = ["a", "b", "c", "d", "e"].iter().map(|s| s.to_string()).collect();
        assert_eq!(chip_overflow(&v, 3), (vec!["a".into(), "b".into(), "c".into()], 2));
        assert_eq!(chip_overflow(&v[..2], 3), (vec!["a".into(), "b".into()], 0));
        let id = FolderId::generate();
        assert_eq!(folder_hue(id), folder_hue(id), "결정적");
        assert!(folder_hue(id) < 360);
    }

    #[test]
    fn 삭제_요약과_하위_집합() {
        let (t, a, b, c) = tree3();
        assert_eq!(delete_summary(&t, a), (1, 2), "직속 자식 1개, 직속 노트 5-3=2개");
        assert_eq!(delete_summary(&t, c), (0, 1));
        assert_eq!(subtree_ids(&t, b), [b, c].into_iter().collect());
        assert_eq!(subtree_ids(&t, a).len(), 3);
    }

    #[test]
    fn 최상위_조상() {
        let (t, a, b, c) = tree3();
        assert_eq!(root_of(&t, a), Some(a), "최상위는 자기 자신");
        assert_eq!(root_of(&t, b), Some(a));
        assert_eq!(root_of(&t, c), Some(a), "손자도 최상위로");
        assert_eq!(root_of(&t, FolderId::generate()), None, "트리에 없는 id");
    }

    #[test]
    fn 끊긴_부모와_순환은_조상_없음() {
        let (a, b, ghost) = (FolderId::generate(), FolderId::generate(), FolderId::generate());
        let e = |id, parent| FolderEntry { folder: Folder { id, name: "x".into(), parent_id: parent }, depth: 1, note_count: 0 };
        let orphan = FolderTree { entries: vec![e(a, Some(ghost))], unfiled: 0, total: 0 };
        assert_eq!(root_of(&orphan, a), None, "부모가 트리에 없다");
        let cyc = FolderTree { entries: vec![e(a, Some(b)), e(b, Some(a))], unfiled: 0, total: 0 };
        assert_eq!(root_of(&cyc, a), None, "순환은 무한 루프 없이 None");
    }

    #[test]
    fn 선택_폴더_삭제는_전체로() {
        let (f, g) = (FolderId::generate(), FolderId::generate());
        let sel = select_folder(&toggle_tag(&NoteFilter::default(), "rust"), FolderFilter::Folder(f));
        let after = filter_after_delete(&sel, f);
        assert_eq!((after.folder, after.tag.as_deref()), (FolderFilter::All, Some("rust")), "폴더만 풀고 태그는 유지");
        assert_eq!(filter_after_delete(&sel, g), sel, "다른 폴더 삭제는 필터 불변");
        let unfiled = select_folder(&sel, FolderFilter::Unfiled);
        assert_eq!(filter_after_delete(&unfiled, f), unfiled);
    }

    #[test]
    fn 아이콘_맵_왕복() {
        let (a, b) = (FolderId::generate(), FolderId::generate());
        let mut m = FolderIcons::new();
        m.insert(a, "plane".to_string());
        m.insert(b, "star".to_string());
        let back = parse_folder_icons(&folder_icons_to_json(&m));
        assert_eq!(back, m, "직렬화-파싱 왕복");
    }

    #[test]
    fn 깨진_아이콘_설정은_조용히_무시() {
        let a = FolderId::generate();
        assert!(parse_folder_icons(&serde_json::json!([1, 2])).is_empty(), "배열");
        assert!(parse_folder_icons(&serde_json::json!("x")).is_empty(), "문자열");
        assert!(parse_folder_icons(&serde_json::Value::Null).is_empty(), "null");
        let v = serde_json::json!({ "not-a-ulid": "star", a.to_string(): 7 });
        assert!(parse_folder_icons(&v).is_empty(), "잘못된 id·문자열 아닌 값은 건너뛴다");
        let ok = serde_json::json!({ a.to_string(): "nonexistent-key" });
        assert_eq!(parse_folder_icons(&ok).get(&a).map(String::as_str), Some("nonexistent-key"), "키 유효성은 표시 단계(resolve_icon_key)가 판단");
    }
}

#[cfg(test)]
mod code_color_tests {
    use super::*;

    #[test]
    fn hex_정규화() {
        assert_eq!(normalize_hex_color("#aB12Cd"), "#aB12Cd");
        assert_eq!(normalize_hex_color("a1b2c3"), "#a1b2c3");
        assert_eq!(normalize_hex_color("#12345"), "");
        assert_eq!(normalize_hex_color("#1234567"), "");
        assert_eq!(normalize_hex_color("red"), "");
        assert_eq!(normalize_hex_color(""), "");
        assert_eq!(normalize_hex_color("#gg0000"), "");
    }
}
