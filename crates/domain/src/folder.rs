//! 노트 분류 — 계층 폴더(단일 소속)·태그(다중). 순수 타입·함수만(저장은 storage v7).
//!
//! 정렬 규칙: 형제 폴더·태그는 ASCII 대소문자 무시 이름순, 동률은 id(스펙 N7).

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::id::FolderId;

/// 폴더 이름 최대 길이(chars).
pub const FOLDER_NAME_MAX: usize = 64;
/// 태그 최대 길이(chars).
pub const TAG_MAX: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub id: FolderId,
    pub name: String,
    pub parent_id: Option<FolderId>,
}

/// 목록 폴더 필터 — "전체"(필터 없음) / "미분류"(folder_id NULL) / 폴더(하위 포함).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum FolderFilter {
    #[default]
    All,
    Unfiled,
    Folder(FolderId),
}

/// 목록·검색 공용 필터 — 폴더 ∧ 태그.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct NoteFilter {
    pub folder: FolderFilter,
    pub tag: Option<String>,
}

/// 트리 한 줄 — `note_count`는 하위 포함 노트 수(R9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderEntry {
    pub folder: Folder,
    pub depth: u32,
    pub note_count: u32,
}

/// 사이드바 트리 — entries는 전위 순회 순서.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FolderTree {
    pub entries: Vec<FolderEntry>,
    /// folder_id NULL 노트 수("미분류").
    pub unfiled: u32,
    /// 전체 노트 수("전체").
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagCount {
    pub name: String,
    pub count: u32,
}

/// 편집기 머리줄용 노트 메타.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NoteMeta {
    pub folder_id: Option<FolderId>,
    pub tags: Vec<String>,
}

fn ci_key(s: &str) -> String {
    s.to_ascii_lowercase()
}

pub fn build_tree(folders: &[Folder], direct: &HashMap<FolderId, u32>, unfiled: u32) -> FolderTree {
    let ids: HashSet<FolderId> = folders.iter().map(|f| f.id).collect();
    // 부모가 없거나(고아) 자기 자신이면 루트로 취급.
    let mut kids: HashMap<Option<FolderId>, Vec<&Folder>> = HashMap::new();
    for f in folders {
        let p = f.parent_id.filter(|p| ids.contains(p) && *p != f.id);
        kids.entry(p).or_default().push(f);
    }
    for v in kids.values_mut() {
        v.sort_by(|a, b| ci_key(&a.name).cmp(&ci_key(&b.name)).then(a.id.cmp(&b.id)));
    }
    fn walk(
        parent: Option<FolderId>,
        depth: u32,
        kids: &HashMap<Option<FolderId>, Vec<&Folder>>,
        direct: &HashMap<FolderId, u32>,
        seen: &mut HashSet<FolderId>,
        out: &mut Vec<FolderEntry>,
    ) -> u32 {
        let mut sum = 0;
        for f in kids.get(&parent).map(|v| v.as_slice()).unwrap_or(&[]) {
            sum += visit(f, depth, kids, direct, seen, out);
        }
        sum
    }
    fn visit(
        f: &Folder,
        depth: u32,
        kids: &HashMap<Option<FolderId>, Vec<&Folder>>,
        direct: &HashMap<FolderId, u32>,
        seen: &mut HashSet<FolderId>,
        out: &mut Vec<FolderEntry>,
    ) -> u32 {
        if !seen.insert(f.id) {
            return 0;
        }
        let idx = out.len();
        out.push(FolderEntry { folder: f.clone(), depth, note_count: 0 });
        let c = direct.get(&f.id).copied().unwrap_or(0) + walk(Some(f.id), depth + 1, kids, direct, seen, out);
        out[idx].note_count = c;
        c
    }
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut foldered = walk(None, 0, &kids, direct, &mut seen, &mut entries);
    // 순환 고리(루트에서 닿지 않음) — 방어: 이름순으로 루트처럼 붙인다.
    let mut rest: Vec<&Folder> = folders.iter().filter(|f| !seen.contains(&f.id)).collect();
    rest.sort_by(|a, b| ci_key(&a.name).cmp(&ci_key(&b.name)).then(a.id.cmp(&b.id)));
    for f in rest {
        foldered += visit(f, 0, &kids, direct, &mut seen, &mut entries);
    }
    FolderTree { entries, unfiled, total: foldered + unfiled }
}

pub fn normalize_folder_name(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("폴더 이름이 비었습니다".into());
    }
    if s.chars().count() > FOLDER_NAME_MAX {
        return Err(format!("폴더 이름은 {FOLDER_NAME_MAX}자 이하여야 합니다"));
    }
    Ok(s.to_string())
}

pub fn normalize_tag(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.is_empty() {
        return Err("태그가 비었습니다".into());
    }
    if s.chars().any(char::is_whitespace) {
        return Err("태그에는 공백을 넣을 수 없습니다".into());
    }
    if s.chars().count() > TAG_MAX {
        return Err(format!("태그는 {TAG_MAX}자 이하여야 합니다"));
    }
    Ok(s.to_string())
}

pub fn normalize_tags(raw: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for r in raw {
        let t = normalize_tag(r)?;
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&t)) {
            out.push(t);
        }
    }
    Ok(out)
}

pub fn unique_name(base: &str, taken: &[String]) -> String {
    let used = |n: &str| taken.iter().any(|t| t.eq_ignore_ascii_case(n));
    if !used(base) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base} ({i})")).find(|n| !used(n)).expect("무한 반복자")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(name: &str, parent: Option<FolderId>) -> Folder {
        Folder { id: FolderId::generate(), name: name.into(), parent_id: parent }
    }

    #[test]
    fn build_tree는_전위순회_이름순_하위포함_개수() {
        let work = f("work", None);
        let a = f("Alpha", None);
        let sub_b = f("b", Some(work.id));
        let sub_a = f("A", Some(work.id));
        let deep = f("deep", Some(sub_a.id));
        let folders = vec![work.clone(), a.clone(), sub_b.clone(), sub_a.clone(), deep.clone()];
        let direct: HashMap<FolderId, u32> = [(work.id, 1), (sub_a.id, 2), (deep.id, 3), (a.id, 4)].into_iter().collect();
        let t = build_tree(&folders, &direct, 5);
        let got: Vec<(&str, u32, u32)> = t.entries.iter().map(|e| (e.folder.name.as_str(), e.depth, e.note_count)).collect();
        assert_eq!(got, vec![("Alpha", 0, 4), ("work", 0, 6), ("A", 1, 5), ("deep", 2, 3), ("b", 1, 0)]);
        assert_eq!(t.unfiled, 5);
        assert_eq!(t.total, 4 + 6 + 5, "전체 = 루트 합 + 미분류");
    }

    #[test]
    fn build_tree는_고아와_순환도_빠뜨리지_않는다() {
        let mut x = f("x", None);
        let mut y = f("y", None);
        x.parent_id = Some(y.id);
        y.parent_id = Some(x.id); // 순환(정상 경로에선 MoveFolder가 막지만 방어)
        let orphan = f("orphan", Some(FolderId::generate()));
        let t = build_tree(&[x, y, orphan], &HashMap::new(), 0);
        assert_eq!(t.entries.len(), 3, "모든 폴더가 한 번씩: {:?}", t.entries);
    }

    #[test]
    fn 폴더_이름_정규화() {
        assert_eq!(normalize_folder_name("  업무 ").unwrap(), "업무");
        assert!(normalize_folder_name("   ").is_err());
        assert!(normalize_folder_name(&"가".repeat(65)).is_err());
        assert!(normalize_folder_name(&"가".repeat(64)).is_ok(), "chars 기준");
    }

    #[test]
    fn 태그_정규화() {
        assert_eq!(normalize_tag(" #rust ").unwrap(), "rust");
        assert_eq!(normalize_tag("##a").unwrap(), "#a", "# 1개만 제거");
        assert!(normalize_tag("#").is_err());
        assert!(normalize_tag("a b").is_err(), "내부 공백");
        assert!(normalize_tag(&"가".repeat(33)).is_err());
        assert!(normalize_tag(&"가".repeat(32)).is_ok());
        let got = normalize_tags(&["Rust".into(), "rust".into(), "#Go".into()]).unwrap();
        assert_eq!(got, vec!["Rust".to_string(), "Go".to_string()], "첫 표기 유지");
        assert!(normalize_tags(&["ok".into(), "bad tag".into()]).is_err());
    }

    #[test]
    fn unique_name은_첫_빈_번호를_붙인다() {
        assert_eq!(unique_name("A", &[]), "A");
        assert_eq!(unique_name("A", &["a".into()]), "A (2)", "ASCII 대소문자 무시");
        assert_eq!(unique_name("A", &["A".into(), "A (2)".into()]), "A (3)");
    }
}
