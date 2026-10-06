//! 이슈 허브 — 메모·노트·할 일에 적힌 이슈 번호(`…/issues/1002`, `#1002`)로
//! 일정·노트·할 일을 한 화면에 모은다.
//!
//! 이슈 식별은 번호(숫자)만 쓴다 — 한 조직의 PMS(Redmine) 하나를 가정한다.
//! `#1002`는 앞이 줄머리·공백·괄호이고 숫자 3~7자리일 때만 인정한다(`#1`
//! 같은 번호 목록·`## 제목` 오인 방지).

use application::{AppCommand, CommandEffect, NaiveDate, Note, OccurrenceItem, Task};

use crate::context;

/// 이슈 참조 — 번호 + (있으면) 원본 링크.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueRef {
    pub id: String,
    pub url: Option<String>,
}

impl IssueRef {
    pub fn label(&self) -> String {
        format!("#{}", self.id)
    }
}

fn digits_prefix(s: &str) -> &str {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    &s[..end]
}

/// 텍스트 안의 이슈 참조(등장 순, 번호 중복 제거 — 링크가 있는 쪽 우선).
pub fn extract_issues(text: &str) -> Vec<IssueRef> {
    let mut out: Vec<IssueRef> = Vec::new();
    let mut push = |id: &str, url: Option<String>| {
        if id.is_empty() {
            return;
        }
        match out.iter_mut().find(|r| r.id == id) {
            Some(r) => {
                if r.url.is_none() {
                    r.url = url;
                }
            }
            None => out.push(IssueRef { id: id.to_string(), url }),
        }
    };
    for tok in text.split_whitespace() {
        let t = tok.trim_matches(|c: char| matches!(c, '<' | '>' | '(' | ')' | '[' | ']' | ',' | '"' | '\'' | '.'));
        // 링크 — …/issues/<번호>
        if let Some(pos) = t.find("/issues/") {
            let id = digits_prefix(&t[pos + "/issues/".len()..]);
            if !id.is_empty() && (t.starts_with("http://") || t.starts_with("https://")) {
                let url = format!("{}{id}", &t[..pos + "/issues/".len()]);
                push(id, Some(url));
                continue;
            }
        }
        // #번호 — 토큰 안 어디든(예: "작업(#1002)") 단, # 앞이 영숫자면 제외.
        let chars: Vec<char> = t.chars().collect();
        for (i, c) in chars.iter().enumerate() {
            if *c != '#' || (i > 0 && chars[i - 1].is_alphanumeric()) {
                continue;
            }
            let rest: String = chars[i + 1..].iter().collect();
            let id = digits_prefix(&rest);
            if (3..=7).contains(&id.len()) {
                push(id, None);
            }
        }
    }
    out
}

/// 텍스트가 그 이슈 번호를 참조하는가(경계 확인 — 1002 ≠ 10020).
pub fn mentions(text: &str, id: &str) -> bool {
    extract_issues(text).iter().any(|r| r.id == id)
}

/// 허브 결과.
#[derive(Debug, Clone, PartialEq)]
pub struct IssueHub {
    pub issue: IssueRef,
    /// 가장 많이 쓰인 일정 제목(표시용 — 화면 마스킹 적용).
    pub title: String,
    /// 일정(원본 1회 — 반복은 한 번) 날짜순.
    pub events: Vec<OccurrenceItem>,
    pub notes: Vec<Note>,
    pub tasks: Vec<Task>,
    /// 시간형 일정 합계(분).
    pub minutes: i64,
}

/// 가장 흔한 값(동률이면 먼저 나온 것).
pub fn most_common(items: &[String]) -> Option<String> {
    let mut best: Option<(&String, usize)> = None;
    for s in items {
        let n = items.iter().filter(|x| *x == s).count();
        if best.is_none_or(|(_, b)| n > b) {
            best = Some((s, n));
        }
    }
    best.map(|(s, _)| s.clone())
}

fn event_minutes(item: &OccurrenceItem) -> i64 {
    match &item.occurrence.when {
        application::EventTime::Timed { start, end, .. } => (*end - *start).num_minutes().max(0),
        _ => 0,
    }
}

/// 이슈 허브를 모은다 — 일정(제목·메모·장소), 노트(제목·본문), 할 일(제목·메모).
pub fn gather(issue: &IssueRef) -> IssueHub {
    let svc = &context::ctx().service;
    let queries = [format!("/issues/{}", issue.id), format!("#{}", issue.id)];
    let mut events: Vec<OccurrenceItem> = Vec::new();
    for q in &queries {
        if let Ok(CommandEffect::SearchResults(items)) = svc.dispatch(AppCommand::SearchEvents { query: q.clone(), limit: 500 }) {
            for it in items {
                let hay = format!("{}\n{}\n{}", it.event.title, it.event.description.as_deref().unwrap_or(""), it.event.location.as_ref().map(|l| l.display_name.as_str()).unwrap_or(""));
                if mentions(&hay, &issue.id) && !events.iter().any(|e| e.event.id == it.event.id) {
                    events.push(it);
                }
            }
        }
    }
    events.sort_by_key(|i| i.occurrence.when.wall_start());
    let minutes = events.iter().map(event_minutes).sum();
    let mut notes: Vec<Note> = Vec::new();
    for q in &queries {
        if let Ok(CommandEffect::Notes(list)) = svc.dispatch(AppCommand::SearchNotes { query: q.clone(), limit: 200, folder: application::FolderFilter::All, tag: None }) {
            for n in list {
                if mentions(&format!("{}\n{}", n.title, n.body), &issue.id) && !notes.iter().any(|x| x.id == n.id) {
                    notes.push(n);
                }
            }
        }
    }
    notes.sort_by_key(|n| n.date);
    let tasks: Vec<Task> = match svc.dispatch(AppCommand::ListTasks) {
        Ok(CommandEffect::Tasks(list)) => list
            .into_iter()
            .filter(|t| mentions(&format!("{}\n{}", t.title, t.notes.as_deref().unwrap_or("")), &issue.id))
            .collect(),
        _ => Vec::new(),
    };
    // 표시용 마스킹 — 원본 제목은 저장소에 그대로.
    crate::privacy::apply_items(&mut events);
    let titles: Vec<String> = events.iter().map(|e| e.event.title.clone()).collect();
    let url = issue.url.clone().or_else(|| {
        events
            .iter()
            .filter_map(|e| e.event.description.as_deref())
            .chain(notes.iter().map(|n| n.body.as_str()))
            .flat_map(extract_issues)
            .find(|r| r.id == issue.id && r.url.is_some())
            .and_then(|r| r.url)
    });
    IssueHub {
        issue: IssueRef { id: issue.id.clone(), url },
        title: most_common(&titles).unwrap_or_default(),
        events,
        notes,
        tasks,
        minutes,
    }
}

/// 첫·마지막 활동 날짜(일정·노트).
pub fn span(h: &IssueHub) -> Option<(NaiveDate, NaiveDate)> {
    let dates: Vec<NaiveDate> = h
        .events
        .iter()
        .map(|e| e.occurrence.original_date)
        .chain(h.notes.iter().map(|n| n.date))
        .collect();
    Some((*dates.iter().min()?, *dates.iter().max()?))
}

/// "4.5시간"·"45분" 표기.
pub fn hours_label(minutes: i64) -> String {
    if minutes < 60 {
        format!("{minutes}분")
    } else if minutes % 60 == 0 {
        format!("{}시간", minutes / 60)
    } else {
        format!("{:.1}시간", minutes as f64 / 60.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_links_and_hash_refs_with_boundaries() {
        let t = "운영자 교육 자료 작성\nhttps://pms.klic.cloud/issues/1002\n관련 #817, 작업(#1009). 제목#999 ## 소제목 #12 [SyncHash: ab12cd]";
        let got = extract_issues(t);
        assert_eq!(
            got,
            vec![
                IssueRef { id: "1002".into(), url: Some("https://pms.klic.cloud/issues/1002".into()) },
                IssueRef { id: "817".into(), url: None },
                IssueRef { id: "1009".into(), url: None },
            ],
            "영숫자 뒤 #·두 자리·헤딩 제외"
        );
        // 같은 번호는 하나, 링크가 붙은 쪽 정보 유지.
        let got = extract_issues("#1002 먼저 https://pms.x/issues/1002?tab=1");
        assert_eq!(got, vec![IssueRef { id: "1002".into(), url: Some("https://pms.x/issues/1002".into()) }]);
    }

    #[test]
    fn mentions_respects_number_boundary() {
        assert!(mentions("https://pms.x/issues/1002", "1002"));
        assert!(!mentions("https://pms.x/issues/10020", "1002"), "10020은 다른 이슈");
        assert!(!mentions("#10021", "1002"));
    }

    #[test]
    fn most_common_and_hours() {
        let v = vec!["A".to_string(), "B".into(), "B".into(), "A".into(), "C".into()];
        assert_eq!(most_common(&v).as_deref(), Some("A"), "동률이면 먼저");
        assert_eq!(most_common(&[]), None);
        assert_eq!(hours_label(45), "45분");
        assert_eq!(hours_label(120), "2시간");
        assert_eq!(hours_label(270), "4.5시간");
    }
}
