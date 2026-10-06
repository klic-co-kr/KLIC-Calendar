//! 노트(Note) canonical 모델 — 로컬 전용 구조화 노트(업무일지·회의 노트).
//!
//! 정본은 SQLite `notes` 테이블이다. provider로 동기화하지 않는다 — 회의 노트의
//! Google 반영은 app이 일정 메모(description)에 요약 블록을 써 넣는 방식이며,
//! 노트 자체는 기기에만 있다.
//!
//! 식별 규칙:
//! - 업무일지([`NoteKind::Daily`])는 날짜당 1개.
//! - 회의 노트([`NoteKind::Meeting`])는 (일정 id, 회차 날짜)당 1개 — 반복
//!   일정의 회차마다 따로 쓴다.
//! - 주간보고([`NoteKind::Weekly`])는 주 시작 날짜당 1개.
//! - 자유 메모([`NoteKind::Memo`])는 슬롯 없음 — id로만 식별.

use crate::id::{EventId, FolderId};
use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use ulid::Ulid;

/// 노트 식별자(ULID).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NoteId(pub Ulid);

impl NoteId {
    pub fn generate() -> Self {
        Self(Ulid::new())
    }
}

impl std::fmt::Display for NoteId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// 노트 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NoteKind {
    /// 업무일지 — 날짜당 1개.
    Daily,
    /// 회의 노트 — (일정, 회차 날짜)당 1개.
    Meeting,
    /// 주간보고 — 주 시작 날짜당 1개.
    Weekly,
    /// 자유 메모 — 슬롯 없음(개수 제한 없음). `date`=생성일, `event_id`=None.
    Memo,
}

impl NoteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NoteKind::Daily => "daily",
            NoteKind::Meeting => "meeting",
            NoteKind::Weekly => "weekly",
            NoteKind::Memo => "memo",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "daily" => Some(NoteKind::Daily),
            "meeting" => Some(NoteKind::Meeting),
            "weekly" => Some(NoteKind::Weekly),
            "memo" => Some(NoteKind::Memo),
            _ => None,
        }
    }
}

/// canonical 노트.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub id: NoteId,
    pub kind: NoteKind,
    /// 업무일지 날짜 / 회의 회차 날짜(표시 존 기준).
    pub date: NaiveDate,
    /// 회의 노트의 대상 일정. 업무일지는 `None`.
    pub event_id: Option<EventId>,
    pub title: String,
    /// 본문(마크다운 평문).
    pub body: String,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    /// 사이드바 '고정됨'. 저장소 upsert는 이 값을 갱신하지 않는다 — `set_pinned` 전용.
    #[serde(default)]
    pub pinned: bool,
    /// 소속 폴더(v7). 저장소 upsert는 **INSERT 때만** 쓰고 갱신하지 않는다 — `SetNoteFolder` 전용.
    #[serde(default)]
    pub folder_id: Option<FolderId>,
}

/// 휴지통 행 — 노트와 삭제 시각(v8 `deleted_at`). 목록·검색은 이 행을 숨긴다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrashEntry {
    pub note: Note,
    pub deleted_at: DateTime<FixedOffset>,
}

impl Note {
    /// 새 노트(id 발급, 생성·수정 시각 = now).
    pub fn new(
        kind: NoteKind,
        date: NaiveDate,
        event_id: Option<EventId>,
        title: impl Into<String>,
        body: impl Into<String>,
        now: DateTime<FixedOffset>,
    ) -> Self {
        Self {
            id: NoteId::generate(),
            kind,
            date,
            event_id,
            title: title.into(),
            body: body.into(),
            created_at: now,
            updated_at: now,
            pinned: false,
            folder_id: None,
        }
    }

    /// 본문이 비었는가(공백만 있으면 빈 것으로 본다).
    pub fn is_empty(&self) -> bool {
        self.body.trim().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_roundtrips_and_serde() {
        for k in [NoteKind::Daily, NoteKind::Meeting, NoteKind::Weekly, NoteKind::Memo] {
            assert_eq!(NoteKind::parse(k.as_str()), Some(k));
        }
        assert_eq!(NoteKind::Memo.as_str(), "memo");
        assert_eq!(NoteKind::parse("x"), None);
        let now = chrono::Utc::now().fixed_offset();
        let n = Note::new(NoteKind::Daily, NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(), None, "t", "  ", now);
        assert!(n.is_empty());
        assert!(!n.pinned, "새 노트는 고정 아님");
        let back: Note = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        assert_eq!(back, n);
    }

    #[test]
    fn pinned_없는_구버전_json도_읽는다() {
        let json = r#"{"id":"01J0000000000000000000000A","kind":"Daily","date":"2026-10-01","event_id":null,"title":"","body":"a","created_at":"2026-10-01T00:00:00+00:00","updated_at":"2026-10-01T00:00:00+00:00"}"#;
        let n: Note = serde_json::from_str(json).expect("구버전 호환");
        assert!(!n.pinned);
        assert!(n.folder_id.is_none());
    }
}
