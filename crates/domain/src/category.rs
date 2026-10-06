//! 일정 카테고리 — 사용자 정의 일정 유형. 색상 필터를 대체하는
//! 로컬 전용 주석(계획 2026-10-04 — spec docs/superpowers/specs/2026-10-04-categories-design.md).
//!
//! - 카테고리는 원격 캘린더에 전파되지 않는다(로컬 배정 보존 계약).
//! - `icon`은 앱 `icons.rs` 카테고리 세트의 키. 알 수 없는 키는 렌더
//!   계층이 fallback(tag)으로 그린다.
//! - `color`는 `#RRGGBB`.

use serde::{Deserialize, Serialize};

use crate::id::CategoryId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub id: CategoryId,
    pub name: String,
    pub icon: String,
    pub color: String,
}

impl Category {
    pub fn new(
        id: CategoryId,
        name: impl Into<String>,
        icon: impl Into<String>,
        color: impl Into<String>,
    ) -> Self {
        Self { id, name: name.into(), icon: icon.into(), color: color.into() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 카테고리_직렬화_왕복() {
        let c = Category::new(
            crate::CategoryId::generate(),
            "업무",
            "briefcase",
            "#3B82F6",
        );
        let s = serde_json::to_string(&c).expect("serialize");
        let back: Category = serde_json::from_str(&s).expect("deserialize");
        assert_eq!(c, back);
    }

    #[test]
    fn event는_category_id_기본_none() {
        let ev = crate::event::Event::new(
            crate::EventId::generate(),
            crate::source::SourceRef::local(crate::AccountId::generate()),
            crate::CalendarId::generate(),
            "t",
            crate::event_time::EventTime::AllDay {
                start: crate::chrono::NaiveDate::from_ymd_opt(2026, 10, 4).unwrap(),
                end_exclusive: crate::chrono::NaiveDate::from_ymd_opt(2026, 10, 5).unwrap(),
            },
        );
        assert_eq!(ev.category_id, None);
        // 구 직렬화(필드 없음) 호환 — serde default. 위 ev의 실측 문자열
        // (serde_json::to_string)에서 `category_id` 키만 뺀 것 — 구 버전이
        // 저장한 JSON에 새 필드가 없어도 파싱된다.
        let json = r#"{"id":"01M42XSFCE84EXKE08NNZK061T","source":{"provider":"Local","account_id":"01M42XSFCEBHVM99AEHG6KHTJB","remote_id":null},"calendar_id":"01M42XSFCEPFN7V1FXYK867M2K","title":"t","when":{"AllDay":{"start":"2026-10-04","end_exclusive":"2026-10-05"}},"recurrence":null,"location":null,"description":null,"attendees":[],"reminders":[],"color":null,"revision":"Unversioned"}"#;
        let parsed: crate::event::Event = serde_json::from_str(json)
            .expect("필드 없는 구 JSON도 파싱되어야 한다");
        assert_eq!(parsed.category_id, None);
    }
}
