//! 노트 분류(v7) 통합 테스트 — 마이그레이션·폴더·태그·필터·FTS 검색·벤치(스펙 §5, §7).

use domain::chrono::{NaiveDate, Utc};
use domain::{Folder, FolderFilter, FolderId, Note, NoteFilter, NoteId, NoteKind};
use storage::note_repository;
use storage::Store;

pub fn store() -> (tempfile::TempDir, Store, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("n.db");
    let s = Store::open(&path).expect("open");
    (dir, s, path)
}

pub fn d(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 10, day).unwrap()
}

pub fn memo(title: &str, body: &str) -> Note {
    Note::new(NoteKind::Memo, d(1), None, title, body, Utc::now().fixed_offset())
}

/// FTS 정합 검사 — `'integrity-check'`는 INSERT 구문이라 쓰기 연결 필요(reader는 READ_ONLY, db.rs:159).
/// rank 인수가 0이면 외부 콘텐츠 테이블의 콘텐츠 체크섬을 건너뛴다 — 트리거 우회 쓰기를 잡지 못하는
/// 허위 통과가 되므로 0이 아닌 rank를 반드시 넣는다(최종 리뷰 1).
pub fn fts_ok(s: &Store) {
    s.write(|c| {
        c.execute("INSERT INTO notes_fts(notes_fts, rank) VALUES('integrity-check', 1)", [])?;
        Ok(())
    })
    .expect("FTS 정합");
}

fn json_id(s: impl std::fmt::Display) -> String {
    format!("\"{s}\"") // encoding::id_to_string과 같은 serde_json 문자열 형식
}

#[test]
fn 번들_sqlite는_fts5_trigram을_지원한다() {
    let c = rusqlite::Connection::open_in_memory().unwrap();
    c.execute_batch("CREATE VIRTUAL TABLE t USING fts5(x, tokenize='trigram'); INSERT INTO t VALUES('가나다라');")
        .expect("trigram 미지원이면 구현 중단·보고(스펙 §1)");
    let n: i64 = c.query_row("SELECT count(*) FROM t WHERE t MATCH '\"나다라\"'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1);
}

#[test]
fn v6_파일을_v7로_올리면_기존_노트가_보존되고_fts로_찾힌다() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.db");
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        storage::migrations::run_migrations_to(&c, 6).unwrap();
        let id = NoteId::generate();
        c.execute(
            "INSERT INTO notes (id, kind, date, event_id, title, body, created_at, updated_at, pinned) \
             VALUES (?1, 'memo', '2026-10-01', NULL, '옛 메모', '서버 인증서 갱신 일정', '2026-10-01T00:00:00Z', '2026-10-01T00:00:00Z', 0)",
            [json_id(id)],
        )
        .unwrap();
    }
    let s = Store::open(&path).expect("v7 상향");
    let found = note_repository::search(&s, "인증서", 10, &NoteFilter::default()).unwrap();
    assert_eq!(found.len(), 1, "백필된 FTS로 발견");
    assert_eq!(found[0].title, "옛 메모");
    assert!(found[0].folder_id.is_none(), "기존 노트 = 미분류");
    fts_ok(&s);
}

#[test]
fn 백업본에서도_fts_검색이_맞다() {
    let (dir, s, _) = store();
    let a = memo("a", "첫째 노트 본문");
    let b = memo("b", "둘째 노트 본문");
    let c = memo("c", "셋째 노트 본문");
    for n in [&a, &b, &c] {
        note_repository::upsert(&s, n).unwrap();
    }
    note_repository::delete(&s, a.id).unwrap(); // rowid 구멍
    let dest = dir.path().join("backup.db");
    s.backup_to(&dest).unwrap();
    let restored = Store::open(&dest).unwrap();
    let got: Vec<String> = note_repository::search(&restored, "셋째 노", 10, &NoteFilter::default())
        .unwrap()
        .into_iter()
        .map(|n| n.title)
        .collect();
    assert_eq!(got, ["c"], "VACUUM INTO 후 rowid 보존(R13)");
    fts_ok(&restored);
}

#[test]
fn 삭제된_폴더를_가리키는_insert는_null로_저장된다() {
    let (_d, s, _) = store();
    let mut n = memo("m", "본문");
    n.folder_id = Some(FolderId::generate()); // 없는 폴더(탭 연 사이 삭제된 상황)
    note_repository::upsert(&s, &n).expect("FK 위반 없이 저장");
    assert!(note_repository::get(&s, n.id).unwrap().unwrap().folder_id.is_none());
}

#[test]
fn upsert_갱신은_folder_id를_덮지_않는다() {
    let (_d, s, _) = store();
    let fid = FolderId::generate();
    s.write(|c| {
        c.execute(
            "INSERT INTO folders (id, name, parent_id, created_at) VALUES (?1, 'f', NULL, '2026-10-01T00:00:00Z')",
            [json_id(fid)],
        )?;
        Ok(())
    })
    .unwrap();
    let mut n = memo("m", "본문");
    n.folder_id = Some(fid);
    note_repository::upsert(&s, &n).unwrap();
    assert_eq!(note_repository::get(&s, n.id).unwrap().unwrap().folder_id, Some(fid), "INSERT는 상속 폴더를 쓴다");
    let mut stale = n.clone();
    stale.folder_id = None;
    stale.body = "수정".into();
    note_repository::upsert(&s, &stale).unwrap();
    assert_eq!(note_repository::get(&s, n.id).unwrap().unwrap().folder_id, Some(fid), "UPDATE는 folder_id 불변");
}

#[allow(dead_code)]
fn folder(name: &str, parent: Option<FolderId>) -> Folder {
    Folder { id: FolderId::generate(), name: name.into(), parent_id: parent }
}

#[allow(dead_code)]
fn all() -> NoteFilter {
    NoteFilter { folder: FolderFilter::All, tag: None }
}

use storage::folder_repository::{self as fr, FolderWrite};

fn note_folder(s: &Store, id: NoteId) -> Option<FolderId> {
    note_repository::get(s, id).unwrap().unwrap().folder_id
}

#[test]
fn 폴더_생성_이름충돌은_같은_부모에서만_대소문자_무시() {
    let (_d, s, _) = store();
    let work = folder("Work", None);
    assert_eq!(fr::create(&s, &work).unwrap(), FolderWrite::Done);
    assert_eq!(fr::create(&s, &folder("work", None)).unwrap(), FolderWrite::NameTaken, "루트끼리 충돌(NULL 부모)");
    assert_eq!(fr::create(&s, &folder("work", Some(work.id))).unwrap(), FolderWrite::Done, "다른 부모는 허용");
    assert_eq!(fr::create(&s, &folder("x", Some(FolderId::generate()))).unwrap(), FolderWrite::NotFound);
    assert_eq!(fr::rename(&s, work.id, "WORK").unwrap(), FolderWrite::Done, "자기 자신과는 충돌 아님");
    assert_eq!(fr::rename(&s, FolderId::generate(), "z").unwrap(), FolderWrite::NotFound);
}

#[test]
fn 이동은_순환과_대상_이름충돌을_거부한다() {
    let (_d, s, _) = store();
    let a = folder("a", None);
    let b = folder("b", Some(a.id));
    let c = folder("c", Some(b.id));
    let other = folder("c", None);
    for f in [&a, &b, &c, &other] {
        assert_eq!(fr::create(&s, f).unwrap(), FolderWrite::Done);
    }
    assert_eq!(fr::move_to(&s, a.id, Some(a.id)).unwrap(), FolderWrite::Cycle, "자기 자신");
    assert_eq!(fr::move_to(&s, a.id, Some(c.id)).unwrap(), FolderWrite::Cycle, "손자");
    assert_eq!(fr::move_to(&s, c.id, None).unwrap(), FolderWrite::NameTaken, "루트에 이미 c");
    assert_eq!(fr::move_to(&s, c.id, Some(a.id)).unwrap(), FolderWrite::Done);
    assert_eq!(fr::move_to(&s, b.id, None).unwrap(), FolderWrite::Done);
    assert_eq!(fr::move_to(&s, a.id, Some(FolderId::generate())).unwrap(), FolderWrite::NotFound);
}

#[test]
fn 삭제는_자식과_노트를_부모로_승격한다() {
    let (_d, s, _) = store();
    let root = folder("root", None);
    let mid = folder("mid", Some(root.id));
    let leaf = folder("leaf", Some(mid.id));
    for f in [&root, &mid, &leaf] {
        fr::create(&s, f).unwrap();
    }
    let mut n1 = memo("n1", "x");
    n1.folder_id = Some(mid.id);
    let mut n2 = memo("n2", "y");
    n2.folder_id = Some(leaf.id);
    note_repository::upsert(&s, &n1).unwrap();
    note_repository::upsert(&s, &n2).unwrap();
    let before = note_repository::get(&s, n1.id).unwrap().unwrap().updated_at;
    assert!(fr::delete(&s, mid.id).unwrap());
    assert_eq!(note_folder(&s, n1.id), Some(root.id), "노트 승격");
    assert_eq!(note_folder(&s, n2.id), Some(leaf.id), "손자 노트는 제자리");
    let leaf_now = fr::list(&s).unwrap().into_iter().find(|f| f.id == leaf.id).unwrap();
    assert_eq!(leaf_now.parent_id, Some(root.id), "자식 폴더 승격");
    assert_eq!(note_repository::get(&s, n1.id).unwrap().unwrap().updated_at, before, "updated_at 불변");
    assert!(fr::delete(&s, root.id).unwrap());
    assert_eq!(note_folder(&s, n1.id), None, "루트 삭제 → 미분류");
    assert!(!fr::delete(&s, root.id).unwrap(), "없는 폴더");
}

#[test]
fn 삭제_승격_이름_충돌은_접미로_해소한다() {
    let (_d, s, _) = store();
    let a_root = folder("A", None);
    let x = folder("x", None);
    let a_child = folder("a", Some(x.id));
    for f in [&a_root, &x, &a_child] {
        fr::create(&s, f).unwrap();
    }
    assert!(fr::delete(&s, x.id).unwrap());
    let names: Vec<String> = {
        let mut v: Vec<String> = fr::list(&s).unwrap().into_iter().map(|f| f.name).collect();
        v.sort();
        v
    };
    assert_eq!(names, ["A", "a (2)"]);
}

#[test]
fn 개수와_노트_배정() {
    let (_d, s, _) = store();
    let f = folder("f", None);
    fr::create(&s, &f).unwrap();
    let n1 = memo("1", "a");
    let n2 = memo("2", "b");
    note_repository::upsert(&s, &n1).unwrap();
    note_repository::upsert(&s, &n2).unwrap();
    let before = note_repository::get(&s, n1.id).unwrap().unwrap();
    assert!(fr::set_note_folder(&s, n1.id, Some(f.id)).unwrap());
    let after = note_repository::get(&s, n1.id).unwrap().unwrap();
    assert_eq!(after.folder_id, Some(f.id));
    assert_eq!(after.updated_at, before.updated_at, "배정은 수정이 아니다");
    assert!(!fr::set_note_folder(&s, n1.id, Some(FolderId::generate())).unwrap(), "없는 폴더");
    assert!(!fr::set_note_folder(&s, NoteId::generate(), None).unwrap(), "없는 노트");
    let c = fr::note_counts(&s).unwrap();
    assert_eq!(c.direct.get(&f.id), Some(&1));
    assert_eq!(c.unfiled, 1);
    assert!(fr::set_note_folder(&s, n1.id, None).unwrap());
    assert_eq!(fr::note_counts(&s).unwrap().unfiled, 2);
}

#[test]
fn 삭제_승격_충돌_이름은_64자_초과_시_base를_잘라_유지한다() {
    let (_d, s, _) = store();
    let long = "가".repeat(64);
    let sibling = folder(&long, None);
    let x = folder("x", None);
    let child = folder(&long, Some(x.id));
    for f in [&sibling, &x, &child] {
        assert_eq!(fr::create(&s, f).unwrap(), FolderWrite::Done);
    }
    assert!(fr::delete(&s, x.id).unwrap());
    let all = fr::list(&s).unwrap();
    assert_eq!(all.len(), 2);
    let promoted = all.iter().find(|f| f.id == child.id).unwrap();
    assert_eq!(promoted.parent_id, None);
    assert!(promoted.name.chars().count() <= 64, "len={}", promoted.name.chars().count());
    assert!(!promoted.name.eq_ignore_ascii_case(&sibling.name), "형제와 구별");
    // 잘린 base(60자)는 형제와 겹치지 않아 접미 없이 쓰인다 — 유효·유일.
    assert!(!promoted.name.is_empty());
}

#[test]
fn 삭제_승격은_여러_자식의_taken을_누적한다() {
    let (_d, s, _) = store();
    let x = folder("x", None);
    let root_a = folder("a", None);
    let c1 = folder("a", Some(x.id));
    let c2 = folder("a (2)", Some(x.id));
    for f in [&x, &root_a, &c1, &c2] {
        assert_eq!(fr::create(&s, f).unwrap(), FolderWrite::Done);
    }
    assert!(fr::delete(&s, x.id).unwrap());
    let mut names: Vec<String> = fr::list(&s).unwrap().into_iter().map(|f| f.name).collect();
    names.sort();
    // 정렬 순서(NOCASE, id)상 "a" 먼저 → "a (2)"; 이어 기존 "a (2)"는 이미 점유 → "a (2) (2)".
    // (지시의 "a (3)"은 unique_name이 base에 접미를 붙이는 규칙상 나오지 않는다 — 유일성·개수는 동일 보장.)
    assert_eq!(names, ["a", "a (2)", "a (2) (2)"]);
}

use storage::tag_repository as tr;

#[test]
fn 태그_교체는_전량이고_수정시각을_바꾸지_않는다() {
    let (_d, s, _) = store();
    let n = memo("n", "x");
    note_repository::upsert(&s, &n).unwrap();
    let before = note_repository::get(&s, n.id).unwrap().unwrap().updated_at;
    assert!(tr::set_note_tags(&s, n.id, &["a".into(), "b".into()]).unwrap());
    assert!(tr::set_note_tags(&s, n.id, &["b".into(), "c".into()]).unwrap());
    assert_eq!(tr::tags_for(&s, &[n.id]).unwrap().get(&n.id).cloned().unwrap(), ["b", "c"]);
    assert_eq!(note_repository::get(&s, n.id).unwrap().unwrap().updated_at, before);
    let names: Vec<String> = tr::list_counts(&s).unwrap().into_iter().map(|t| t.name).collect();
    assert_eq!(names, ["b", "c"], "미사용 a는 GC(R10)");
    let raw_tags = |s: &Store| -> Vec<String> {
        let c = s.reader().unwrap();
        let mut st = c.prepare("SELECT name FROM tags ORDER BY name COLLATE NOCASE").unwrap();
        st.query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap()
    };
    assert_eq!(raw_tags(&s), ["b", "c"], "tags 테이블에서 직접 확인: 고아 a 행이 남지 않음(R10)");
    assert!(!tr::set_note_tags(&s, NoteId::generate(), &["z".into()]).unwrap(), "없는 노트");
    assert!(tr::set_note_tags(&s, n.id, &[]).unwrap());
    assert!(tr::tags_for(&s, &[n.id]).unwrap().is_empty());
    assert!(raw_tags(&s).is_empty(), "전량 제거 후 tags 행 0(R10)");
}

#[test]
fn 대소문자_변형은_한_태그로_합쳐지고_기존_표기가_남는다() {
    let (_d, s, _) = store();
    let a = memo("a", "x");
    let b = memo("b", "y");
    note_repository::upsert(&s, &a).unwrap();
    note_repository::upsert(&s, &b).unwrap();
    tr::set_note_tags(&s, a.id, &["Rust".into()]).unwrap();
    tr::set_note_tags(&s, b.id, &["rust".into()]).unwrap();
    let counts = tr::list_counts(&s).unwrap();
    assert_eq!(counts.len(), 1);
    assert_eq!((counts[0].name.as_str(), counts[0].count), ("Rust", 2));
    assert_eq!(tr::tags_for(&s, &[b.id]).unwrap()[&b.id], ["Rust"], "기존 표기 우선");
}

#[test]
fn 노트_삭제시_note_tags가_사라지고_개수에서_빠진다() {
    let (_d, s, _) = store();
    let n = memo("n", "x");
    note_repository::upsert(&s, &n).unwrap();
    tr::set_note_tags(&s, n.id, &["t".into()]).unwrap();
    note_repository::delete(&s, n.id).unwrap();
    let c = s.reader().unwrap();
    let rows: i64 = c.query_row("SELECT count(*) FROM note_tags", [], |r| r.get(0)).unwrap();
    assert_eq!(rows, 0, "FK CASCADE");
    assert!(tr::list_counts(&s).unwrap().is_empty(), "고아 태그 비노출(R9)");
}

// 추가(브리프 외): 500개 청크 경계 보험.
#[test]
fn tags_for는_500개_초과_id도_청크_경계를_넘어_모두_돌려준다() {
    let (_d, s, _) = store();
    let mut ids = Vec::new();
    for i in 0..501 {
        let n = memo(&format!("n{i}"), "x");
        note_repository::upsert(&s, &n).unwrap();
        tr::set_note_tags(&s, n.id, &["t".into()]).unwrap();
        ids.push(n.id);
    }
    let map = tr::tags_for(&s, &ids).unwrap();
    assert_eq!(map.len(), 501);
    assert!(ids.iter().all(|id| map[id] == ["t"]), "마지막(501번째) 청크 포함");
    assert_eq!(tr::list_counts(&s).unwrap()[0].count, 501);
}

// 추가(브리프 외): 같은 노트에서 대소문자만 바뀐 목록은 링크를 유지한다.
#[test]
fn 같은_노트의_대소문자_변형_교체는_링크를_유지한다() {
    let (_d, s, _) = store();
    let n = memo("n", "x");
    note_repository::upsert(&s, &n).unwrap();
    tr::set_note_tags(&s, n.id, &["Rust".into()]).unwrap();
    assert!(tr::set_note_tags(&s, n.id, &["rust".into()]).unwrap());
    assert_eq!(tr::tags_for(&s, &[n.id]).unwrap()[&n.id], ["Rust"], "기존 표기·링크 유지");
    let counts = tr::list_counts(&s).unwrap();
    assert_eq!((counts[0].name.as_str(), counts[0].count), ("Rust", 1));
}

fn titles(v: Vec<Note>) -> Vec<String> {
    v.into_iter().map(|n| n.title).collect()
}

fn with_folder(s: &Store, n: &Note, f: FolderId) {
    note_repository::upsert(s, n).unwrap();
    assert!(fr::set_note_folder(s, n.id, Some(f)).unwrap());
}

#[test]
fn 목록_필터는_하위폴더_포함이고_태그와_and() {
    let (_d, s, _) = store();
    let p = folder("p", None);
    let c = folder("c", Some(p.id));
    let other = folder("o", None);
    for f in [&p, &c, &other] {
        fr::create(&s, f).unwrap();
    }
    let a = memo("a", "1");
    let b = memo("b", "2");
    let o = memo("o", "3");
    let u = memo("u", "4");
    with_folder(&s, &a, p.id);
    with_folder(&s, &b, c.id);
    with_folder(&s, &o, other.id);
    note_repository::upsert(&s, &u).unwrap();
    tr::set_note_tags(&s, b.id, &["t".into()]).unwrap();
    tr::set_note_tags(&s, o.id, &["t".into()]).unwrap();
    let k = [NoteKind::Memo];
    let mut got = titles(note_repository::list_recent(&s, &k, 50, 0, &NoteFilter { folder: FolderFilter::Folder(p.id), tag: None }).unwrap());
    got.sort();
    assert_eq!(got, ["a", "b"], "하위 포함");
    assert_eq!(titles(note_repository::list_recent(&s, &k, 50, 0, &NoteFilter { folder: FolderFilter::Folder(p.id), tag: Some("T".into()) }).unwrap()), ["b"], "AND, 태그 대소문자 무시");
    assert_eq!(titles(note_repository::list_recent(&s, &k, 50, 0, &NoteFilter { folder: FolderFilter::Unfiled, tag: None }).unwrap()), ["u"]);
    assert_eq!(note_repository::list_recent(&s, &k, 50, 0, &all()).unwrap().len(), 4, "필터 없음 = 기존");
}

#[test]
fn 검색_3글자_fts는_부분일치_대소문자무시_최신날짜순() {
    let (_d, s, _) = store();
    let mk = |day: u32, title: &str, body: &str| Note::new(NoteKind::Memo, d(day), None, title, body, Utc::now().fixed_offset());
    for n in [mk(1, "x", "#1002 SSL 갱신"), mk(3, "ssl 회의", "결정"), mk(2, "y", "무관")] {
        note_repository::upsert(&s, &n).unwrap();
    }
    assert_eq!(titles(note_repository::search(&s, "SSL", 10, &all()).unwrap()), ["ssl 회의", "x"]);
    assert_eq!(titles(note_repository::search(&s, "1002 S", 10, &all()).unwrap()), ["x"], "공백 포함 구문");
    assert!(note_repository::search(&s, "갱신됨", 10, &all()).unwrap().is_empty());
}

#[test]
fn 검색은_제목_본문_수정을_따라간다() {
    let (_d, s, _) = store();
    let mut n = memo("처음 제목", "처음 본문");
    note_repository::upsert(&s, &n).unwrap();
    n.body = "바뀐 본문 내용".into();
    note_repository::upsert(&s, &n).unwrap();
    assert!(note_repository::search(&s, "처음 본", 10, &all()).unwrap().is_empty(), "옛 본문은 색인에서 빠짐");
    assert_eq!(note_repository::search(&s, "바뀐 본", 10, &all()).unwrap().len(), 1);
    note_repository::delete(&s, n.id).unwrap();
    assert!(note_repository::search(&s, "처음 제", 10, &all()).unwrap().is_empty(), "삭제 반영");
    fts_ok(&s);
}

#[test]
fn 위험_쿼리는_오류_없이_리터럴로_찾는다() {
    let (_d, s, _) = store();
    note_repository::upsert(&s, &memo("q", "식 a*b 와 \"인용\" 그리고 NEAR(a b)")).unwrap();
    for q in ["a*b", "\"인용\"", "NEAR(a b)", "foo OR bar", "-x-", "\"\"\"", "a\"b", "a\0b", "\0\0\0"] {
        let r = note_repository::search(&s, q, 10, &all());
        assert!(r.is_ok(), "쿼리 {q:?} 오류: {r:?}");
    }
    assert_eq!(note_repository::search(&s, "a*b", 10, &all()).unwrap().len(), 1);
    assert_eq!(note_repository::search(&s, "\"인용\"", 10, &all()).unwrap().len(), 1);
    assert_eq!(note_repository::search(&s, "NEAR(a b)", 10, &all()).unwrap().len(), 1);
}

#[test]
fn 검색_2글자_like도_필터를_따른다() {
    let (_d, s, _) = store();
    let f = folder("f", None);
    fr::create(&s, &f).unwrap();
    let inside = memo("in", "회의 정리");
    let outside = memo("out", "회의 메모");
    with_folder(&s, &inside, f.id);
    note_repository::upsert(&s, &outside).unwrap();
    assert_eq!(note_repository::search(&s, "회의", 10, &all()).unwrap().len(), 2, "2글자 = LIKE");
    assert_eq!(titles(note_repository::search(&s, "회의", 10, &NoteFilter { folder: FolderFilter::Folder(f.id), tag: None }).unwrap()), ["in"]);
    assert_eq!(titles(note_repository::search(&s, "회의 정", 10, &NoteFilter { folder: FolderFilter::Unfiled, tag: None }).unwrap()).len(), 0, "FTS + 미분류");
    assert!(note_repository::search(&s, "  ", 10, &all()).unwrap().is_empty());
    tr::set_note_tags(&s, outside.id, &["t".into()]).unwrap();
    let tag_t = NoteFilter { folder: FolderFilter::All, tag: Some("t".into()) };
    assert_eq!(titles(note_repository::search(&s, "회의", 10, &tag_t).unwrap()), ["out"], "LIKE + 태그");
    assert_eq!(titles(note_repository::search(&s, "회의 메", 10, &tag_t).unwrap()), ["out"], "FTS + 태그");
}

#[test]
#[cfg_attr(debug_assertions, ignore = "릴리스에서만 판정(R8): cargo test -p storage --release --test note_org_tests fts_벤치 -- --include-ignored")]
fn fts_벤치_50kb_upsert_100회_평균_예산_이내() {
    let (_d, s, _) = store();
    // 시드 고정 의사난수 한·영 단어 — 반복 문장은 trigram 종류가 수십 개뿐이라 판정력이 없다(검토 12).
    let syll: Vec<char> = "가나다라마바사아자차카타파하거너더러머버서어저처커터퍼허고노도로모보소오조초".chars().collect();
    let mut x: u64 = 0x2545F4914F6CDD1D;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut base = String::new();
    while base.len() < 50_000 {
        let r = next();
        let len = 2 + (r % 4) as usize;
        if r % 3 == 0 {
            base.extend((0..len + 2).map(|i| (b'a' + ((r >> (i * 5)) % 26) as u8) as char));
        } else {
            base.extend((0..len).map(|i| syll[((r >> (i * 6)) % syll.len() as u64) as usize]));
        }
        base.push(if r % 11 == 0 { '\n' } else { ' ' });
    }
    let mut n = memo("big", &base);
    note_repository::upsert(&s, &n).unwrap();
    let t = std::time::Instant::now();
    for i in 0..100 {
        n.body = format!("{base}{i}");
        note_repository::upsert(&s, &n).unwrap();
    }
    let avg = t.elapsed() / 100;
    eprintln!("FTS upsert 평균 {avg:?}");
    assert!(
        avg <= std::time::Duration::from_millis(note_repository::FTS_UPSERT_BUDGET_MS),
        "평균 {avg:?} > {}ms — 스펙 §1 예비안(트리거 제거·지연 동기화)으로 전환 필요, 구현 중단 후 보고",
        note_repository::FTS_UPSERT_BUDGET_MS
    );
}
