//! 표시 전용 개인정보 처리 — 메모 줄 필터 + 이름 마스킹.
//!
//! - **표시 전용**: 읽기 경로(LoadRange·검색·토스트)에서만 변환한다. 저장소·
//!   원격(Google)에는 원문이 그대로 남는다.
//! - **쓰기 무손실**: 편집·드래그 저장은 [`restore_for_write`]가 저장본(GetEvent)
//!   과 대조해 원문을 되살린다 — 숨긴 줄(예: `[SyncHash: …]`)은 다시 붙이고,
//!   마스킹된 이름(`김O경`)은 원래 이름으로 되돌린다. 외부 동기화 도구가 쓰는
//!   해시 줄이 편집 한 번에 지워지는 사고를 막는다.
//! - 내보내기(CSV·ICS)는 원문(이 모듈을 거치지 않음).
//!
//! 설정 키(settings):
//! - `noteLineFilters`: `[String]` — 이 문구가 든 **줄**을 메모에서 숨긴다.
//!   대소문자·공백 무시(`[Sync Hash`도 `[SyncHash`에 맞는다). 키 없으면 기본
//!   `["[SyncHash"]`.
//! - `piiMaskNames`: `bool` — 이름 마스킹(기본 켜짐).
//! - `piiNames`: `[String]` — 항상 가릴 이름(자동 탐지 누락 보완).
//! - `piiAllowWords`: `[String]` — 이름으로 오인된 단어(가리지 않음).

use application::{AppCommand, CommandEffect, Event, OccurrenceItem};
use serde_json::Value;

use crate::context;

pub const KEY_LINE_FILTERS: &str = "noteLineFilters";
pub const KEY_MASK_NAMES: &str = "piiMaskNames";
pub const KEY_NAMES: &str = "piiNames";
pub const KEY_ALLOW: &str = "piiAllowWords";

/// 기본 줄 필터 — 외부 동기화 도구가 메모 끝에 붙이는 해시 줄.
pub const DEFAULT_LINE_FILTERS: [&str; 1] = ["[SyncHash"];

/// 마스킹 문자 — 사용자 예시(`김O경`)대로 라틴 대문자 O.
const MASK: char = 'O';

#[derive(Debug, Clone, PartialEq)]
pub struct PrivacyConfig {
    pub line_filters: Vec<String>,
    pub mask_names: bool,
    pub names: Vec<String>,
    pub allow: Vec<String>,
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            line_filters: DEFAULT_LINE_FILTERS.iter().map(|s| s.to_string()).collect(),
            mask_names: true,
            names: Vec::new(),
            allow: Vec::new(),
        }
    }
}

impl PrivacyConfig {
    fn is_noop(&self) -> bool {
        self.line_filters.is_empty() && !self.mask_names && self.names.is_empty()
    }
}

fn str_list(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// settings 스냅샷 → 설정(키 없음 = 기본값).
pub fn from_snapshot(kv: &[(String, Option<Value>)]) -> PrivacyConfig {
    let mut c = PrivacyConfig::default();
    for (k, v) in kv {
        let Some(v) = v else { continue };
        match k.as_str() {
            KEY_LINE_FILTERS => c.line_filters = str_list(v),
            KEY_MASK_NAMES => c.mask_names = v.as_bool().unwrap_or(true),
            KEY_NAMES => c.names = str_list(v),
            KEY_ALLOW => c.allow = str_list(v),
            _ => {}
        }
    }
    c
}

/// 현재 설정을 읽는다(한 번의 ReadSettings).
pub fn load() -> PrivacyConfig {
    let keys = vec![KEY_LINE_FILTERS.into(), KEY_MASK_NAMES.into(), KEY_NAMES.into(), KEY_ALLOW.into()];
    match context::ctx().service.dispatch(AppCommand::ReadSettings(keys)) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => from_snapshot(&kv),
        _ => PrivacyConfig::default(),
    }
}

// ---------------------------------------------------------------------------
// 줄 필터
// ---------------------------------------------------------------------------

/// 비교 정규화 — 소문자 + 공백 제거(`[Sync Hash` ≡ `[SyncHash`).
fn norm(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect()
}

pub(crate) fn line_hidden(line: &str, filters: &[String]) -> bool {
    let l = norm(line);
    filters.iter().map(|f| norm(f)).any(|f| !f.is_empty() && l.contains(&f))
}

/// 필터 문구가 든 줄을 뺀 메모(끝 빈 줄 정리). 숨길 줄이 없으면 원문 그대로.
pub fn filter_note(text: &str, filters: &[String]) -> String {
    if filters.is_empty() || !text.lines().any(|l| line_hidden(l, filters)) {
        return text.to_string();
    }
    let kept: Vec<&str> = text.lines().filter(|l| !line_hidden(l, filters)).collect();
    kept.join("\n").trim_end().to_string()
}

fn hidden_lines<'a>(text: &'a str, filters: &[String]) -> Vec<&'a str> {
    text.lines().filter(|l| line_hidden(l, filters)).collect()
}

// ---------------------------------------------------------------------------
// 이름 마스킹
// ---------------------------------------------------------------------------

/// 흔한 한국 성씨(1음절).
const SURNAMES: &str = "김이박최정강조윤장임한오서신권황안송류전홍고문양손배백허유남심노하곽성차주우구민진나지엄채원천방공현함변염여추도소석선설마길연위표명기반왕금옥육인맹제모탁국어은편용예경봉사부가복태목형피두감음빈동온호범좌갈";
/// 복성(2음절) — 뒤 2음절 이름과 합쳐 4음절.
const COMPOUND_SURNAMES: [&str; 7] = ["남궁", "황보", "제갈", "선우", "독고", "사공", "서문"];
/// 이름 뒤에 붙는 호칭·직함 — 긴 것부터(본부장 → 부장 오분해 방지).
const HONORIFICS: &[&str] = &[
    "본부장", "연구원", "매니저", "선생님", "과장", "대리", "부장", "차장", "팀장", "실장", "이사",
    "상무", "전무", "대표", "사장", "주임", "사원", "선임", "책임", "수석", "프로", "교수", "박사",
    "담당", "위원", "님", "씨",
];
/// 이름 뒤 조사 — 호칭 앞에서 먼저 뗀다(`김민경님과` → `김민경님` → `김민경`).
const PARTICLES: &[&str] = &["에게", "께서", "한테", "이랑", "과", "와", "의", "은", "는", "이", "가", "을", "를", "도", "랑"];
/// 이름으로 오인하기 쉬운 3음절 일반명사(실데이터 관측 + 업무 어휘).
const STOPWORDS: &[&str] = &[
    "서비스", "사무실", "경기도", "목원대", "기록원", "사업부", "부동산", "이중화", "인프라", "가비아",
    "기념일", "인증서", "연구소", "마운트", "사업장", "도서관", "소프트", "설명회", "오라클", "이벤트",
    "사용량", "이메일", "인터넷", "모니터", "노트북", "도메인", "방화벽", "차세대", "한국어", "고도화",
    "정보화", "공휴일", "설연휴", "오전중", "오후중", "백업본", "사용자", "사업자", "관리자", "고객사",
    "기획서", "신청서", "정산서", "이력서", "제안서", "설계서", "기안서", "조직도", "전산실", "정기적",
    "기술팀", "지원팀", "인사팀", "전략팀", "경영팀", "연구팀", "신사업", "신제품", "공유기", "복합기",
    "전화기", "주차장", "강의실", "장례식",
];
/// 3음절 끝이 이러면 일반명사로 본다(이름에 드문 끝음절만).
const NOUN_ENDINGS: &str = "시청실팀과회세표료품률법물층부장";

fn is_hangul(c: char) -> bool {
    ('가'..='힣').contains(&c)
}

/// 이름 후보 분해 — 조사·호칭을 떼 가능한 이름 부분들을 돌려준다(원형 포함).
fn name_candidates(run: &str) -> Vec<String> {
    let mut bases = vec![run.to_string()];
    for p in PARTICLES {
        if let Some(b) = run.strip_suffix(p).filter(|b| !b.is_empty()) {
            bases.push(b.to_string());
        }
    }
    let mut out = Vec::new();
    for b in bases {
        out.push(b.clone());
        if let Some(n) = HONORIFICS.iter().find_map(|h| b.strip_suffix(h).filter(|n| !n.is_empty())) {
            out.push(n.to_string());
        }
    }
    out
}

/// 이름 마스킹 — 3음절 `김O경`, 2음절 `김O`, 복성 4음절 `남궁O경`, 그 외 첫·끝 유지.
pub fn mask_name(name: &str) -> String {
    let c: Vec<char> = name.chars().collect();
    match c.len() {
        0 => String::new(),
        1 => c[0].to_string(),
        2 => format!("{}{MASK}", c[0]),
        4 if COMPOUND_SURNAMES.iter().any(|s| name.starts_with(s)) => format!("{}{}{MASK}{}", c[0], c[1], c[3]),
        n => {
            let mid: String = std::iter::repeat(MASK).take(n - 2).collect();
            format!("{}{mid}{}", c[0], c[n - 1])
        }
    }
}

/// 자동 탐지 — 한글 연속 구간 하나가 이름(+호칭)인지. 반환: 이름 부분의 문자 수.
fn auto_name_len(run: &[char], cfg: &PrivacyConfig) -> Option<usize> {
    let s: String = run.iter().collect();
    // 원형 → 조사 뗀 형 → 호칭 뗀 형 순으로 처음 이름 모양인 것.
    name_candidates(&s).into_iter().find_map(|name| {
        let nc: Vec<char> = name.chars().collect();
        let shaped = match nc.len() {
            3 => SURNAMES.contains(nc[0]) && !NOUN_ENDINGS.contains(nc[2]),
            4 => COMPOUND_SURNAMES.iter().any(|p| name.starts_with(p)),
            _ => false,
        };
        let excluded = STOPWORDS.contains(&name.as_str()) || cfg.allow.iter().any(|a| *a == name);
        (shaped && !excluded).then_some(nc.len())
    })
}

/// 텍스트 안의 (원문 이름 → 마스킹) 쌍 — 표시·복원 공용.
fn name_pairs(text: &str, cfg: &PrivacyConfig) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push = |orig: String| {
        if !out.iter().any(|(o, _)| *o == orig) {
            let m = mask_name(&orig);
            out.push((orig, m));
        }
    };
    for n in &cfg.names {
        if text.contains(n.as_str()) {
            push(n.clone());
        }
    }
    if cfg.mask_names {
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if !is_hangul(chars[i]) {
                i += 1;
                continue;
            }
            let start = i;
            while i < chars.len() && is_hangul(chars[i]) {
                i += 1;
            }
            let run = &chars[start..i];
            if let Some(len) = auto_name_len(run, cfg) {
                push(run[..len].iter().collect());
            }
        }
    }
    // 긴 이름부터 치환(부분 겹침 방지).
    out.sort_by(|a, b| b.0.chars().count().cmp(&a.0.chars().count()));
    out
}

/// 이름을 가린 텍스트.
pub fn mask_text(text: &str, cfg: &PrivacyConfig) -> String {
    if !cfg.mask_names && cfg.names.is_empty() {
        return text.to_string();
    }
    let mut s = text.to_string();
    for (orig, masked) in name_pairs(text, cfg) {
        s = s.replace(&orig, &masked);
    }
    s
}

/// 표시용 메모 = 줄 필터 → 이름 마스킹.
pub fn display_note(text: &str, cfg: &PrivacyConfig) -> String {
    mask_text(&filter_note(text, &cfg.line_filters), cfg)
}

// ---------------------------------------------------------------------------
// 읽기 경로 적용
// ---------------------------------------------------------------------------

/// 이벤트 1건을 표시용으로 변환(제목·메모·참석자 이름).
pub fn apply_event(e: &mut Event, cfg: &PrivacyConfig) {
    if cfg.is_noop() {
        return;
    }
    e.title = mask_text(&e.title, cfg);
    if let Some(d) = &e.description {
        e.description = Some(display_note(d, cfg));
    }
    for a in &mut e.attendees {
        if let Some(n) = &a.name {
            a.name = Some(mask_text(n, cfg));
        }
    }
}

/// 회차 목록 변환 — LoadRange·검색 결과를 UI에 넣기 전에 거친다.
pub fn apply_items(items: &mut [OccurrenceItem]) {
    let cfg = load();
    if cfg.is_noop() {
        return;
    }
    for it in items {
        apply_event(&mut it.event, &cfg);
    }
}

/// 제목 한 줄(토스트·OS 알림).
pub fn display_title(title: &str) -> String {
    mask_text(title, &load())
}

// ---------------------------------------------------------------------------
// 쓰기 경로 복원
// ---------------------------------------------------------------------------

/// 마스킹 역치환 — raw에서 뽑은 (원문, 마스킹) 중 마스킹이 유일한 것만 되돌린다.
fn unmask(text: &str, raw: &str, cfg: &PrivacyConfig) -> String {
    let pairs = name_pairs(raw, cfg);
    let mut s = text.to_string();
    for (orig, masked) in &pairs {
        let unique = pairs.iter().filter(|(_, m)| m == masked).count() == 1;
        if unique && masked != orig {
            s = s.replace(masked.as_str(), orig);
        }
    }
    s
}

/// 제목 복원 — 표시값 그대로면 원문, 바뀌었으면 마스킹만 되돌린 새 값.
fn restore_title(incoming: &str, raw: &str, cfg: &PrivacyConfig) -> String {
    if incoming == mask_text(raw, cfg) {
        raw.to_string()
    } else {
        unmask(incoming, raw, cfg)
    }
}

/// 메모 복원 — 그대로면 원문, 바뀌었으면 이름 복원 + 숨긴 줄 재부착(끝에).
fn restore_note(incoming: Option<String>, raw: Option<&str>, cfg: &PrivacyConfig) -> Option<String> {
    let raw_s = raw.unwrap_or("");
    let shown = display_note(raw_s, cfg);
    let inc = incoming.clone().unwrap_or_default();
    if inc.trim_end() == shown.trim_end() {
        return raw.map(str::to_string).or(incoming);
    }
    let mut text = unmask(&inc, raw_s, cfg);
    let missing: Vec<&str> =
        hidden_lines(raw_s, &cfg.line_filters).into_iter().filter(|l| !text.contains(l.trim())).collect();
    if !missing.is_empty() {
        let body = text.trim_end();
        text = if body.is_empty() { missing.join("\n") } else { format!("{body}\n\n{}", missing.join("\n")) };
    }
    Some(text)
}

/// 표시용으로 변환된 이벤트를 저장 직전 원문 기준으로 복원한다(순수).
pub fn restore_event(mut incoming: Event, raw: &Event, cfg: &PrivacyConfig) -> Event {
    if cfg.is_noop() {
        return incoming;
    }
    incoming.title = restore_title(&incoming.title, &raw.title, cfg);
    incoming.description = restore_note(incoming.description.take(), raw.description.as_deref(), cfg);
    for a in &mut incoming.attendees {
        if let Some(r) = raw.attendees.iter().find(|r| r.email == a.email) {
            if let (Some(n), Some(rn)) = (&a.name, &r.name) {
                a.name = Some(restore_title(n, rn, cfg));
            }
        }
    }
    incoming
}

/// 쓰기 단일 경로(dispatch_write) 훅 — UpdateEvent만 저장본과 대조해 복원한다.
pub fn restore_for_write(cmd: AppCommand) -> AppCommand {
    match cmd {
        AppCommand::UpdateEvent(mut input) => {
            let cfg = load();
            if !cfg.is_noop() {
                if let Ok(CommandEffect::Event(raw)) =
                    context::ctx().service.dispatch(AppCommand::GetEvent(input.event.id))
                {
                    input.event = restore_event(input.event, &raw, &cfg);
                }
            }
            AppCommand::UpdateEvent(input)
        }
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> PrivacyConfig {
        PrivacyConfig::default()
    }

    #[test]
    fn filters_synchash_line_case_and_space_insensitive() {
        let raw = "운영자 교육 자료 작성\nhttps://pms.example/issues/1002\n\n[SyncHash: 9f8e7d6c5b4a]";
        assert_eq!(filter_note(raw, &cfg().line_filters), "운영자 교육 자료 작성\nhttps://pms.example/issues/1002");
        // 사용자가 적은 형태 "[Sync Hash"도 같은 줄에 맞는다.
        let f = vec!["[Sync Hash".to_string()];
        assert_eq!(filter_note("a\n[SyncHash: x]", &f), "a");
        // 해당 줄이 없으면 원문 그대로.
        assert_eq!(filter_note("a\n\nb", &f), "a\n\nb");
    }

    #[test]
    fn masks_names_bare_and_with_honorific() {
        let c = cfg();
        assert_eq!(mask_text("김민경 미팅", &c), "김O경 미팅");
        assert_eq!(mask_text("최지일님 방문", &c), "최O일님 방문");
        assert_eq!(mask_text("남궁민수 과장", &c), "남궁O수 과장");
        assert_eq!(mask_name("김철"), "김O");
    }

    #[test]
    fn does_not_mask_common_nouns() {
        let c = cfg();
        for w in ["인프라팀장 회의", "서비스 점검", "인증서 갱신", "사무실 이전", "기획서 작성", "경기도 출장"] {
            assert_eq!(mask_text(w, &c), w, "{w}");
        }
    }

    #[test]
    fn allow_list_and_explicit_names() {
        let mut c = cfg();
        c.allow = vec!["가나다".into()];
        assert_eq!(mask_text("가나다 회의", &c), "가나다 회의");
        c.names = vec!["홍길".into()];
        assert_eq!(mask_text("홍길 방문", &c), "홍O 방문");
        c.mask_names = false;
        c.names.clear();
        assert_eq!(mask_text("김민경 미팅", &c), "김민경 미팅", "끄면 그대로");
    }

    fn ev(title: &str, desc: Option<&str>) -> Event {
        let d = domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let mut e = Event::new(
            application::EventId::generate(),
            application::SourceRef::local(application::AccountId::generate()),
            application::CalendarId::generate(),
            title,
            domain::EventTime::all_day_days(d, 1).unwrap(),
        );
        e.description = desc.map(str::to_string);
        e
    }

    #[test]
    fn untouched_display_restores_raw_exactly() {
        let c = cfg();
        let raw = ev("김민경 미팅", Some("준비물\n\n[SyncHash: abc123]"));
        let mut shown = raw.clone();
        apply_event(&mut shown, &c);
        assert_eq!(shown.title, "김O경 미팅");
        assert_eq!(shown.description.as_deref(), Some("준비물"));
        // 드래그 이동처럼 시간만 바뀐 저장 — 제목·메모는 원문으로.
        let restored = restore_event(shown, &raw, &c);
        assert_eq!(restored.title, "김민경 미팅");
        assert_eq!(restored.description.as_deref(), Some("준비물\n\n[SyncHash: abc123]"));
    }

    #[test]
    fn edited_note_keeps_hash_line_and_real_names() {
        let c = cfg();
        let raw = ev("김민경 미팅", Some("김민경 준비물\n\n[SyncHash: abc123]"));
        let mut shown = raw.clone();
        apply_event(&mut shown, &c);
        assert_eq!(shown.description.as_deref(), Some("김O경 준비물"));
        // 편집기에서 메모를 고침(마스킹된 채로) + 제목도 고침.
        shown.description = Some("김O경 준비물\n노트북".into());
        shown.title = "김O경 미팅(변경)".into();
        let restored = restore_event(shown, &raw, &c);
        assert_eq!(restored.title, "김민경 미팅(변경)", "마스킹 역치환");
        assert_eq!(
            restored.description.as_deref(),
            Some("김민경 준비물\n노트북\n\n[SyncHash: abc123]"),
            "숨긴 해시 줄 재부착 + 이름 복원"
        );
    }

    #[test]
    fn snapshot_defaults_and_overrides() {
        assert_eq!(from_snapshot(&[]), PrivacyConfig::default());
        let kv = vec![
            (KEY_LINE_FILTERS.to_string(), Some(serde_json::json!([]))),
            (KEY_MASK_NAMES.to_string(), Some(serde_json::json!(false))),
        ];
        let c = from_snapshot(&kv);
        assert!(c.line_filters.is_empty() && !c.mask_names);
        assert!(c.is_noop());
    }
}
