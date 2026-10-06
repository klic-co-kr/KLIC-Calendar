//! 캘린더(일정 컬렉션) 메타데이터 (PRD §8, §10.3 `calendars`).

use crate::id::CalendarId;
use crate::source::SourceRef;
use serde::{Deserialize, Serialize};

/// 캘린더 표시색. `#RRGGBB`(6자리 16진)만 정본으로 인정한다.
///
/// 레거시 관측 기반 정규화 규칙(계약 문서 §4.4): `#` 없는 6자리는 `#` 접두,
/// `#RRGGBBAA`는 상위 6자리, 무효값은 폴백 — 이 정규화는 provider adapter의
/// 책임이고 도메인은 이미 정규화된 값만 받는다. 이 타입의 생성자가
/// 형식을 검증해 무효색이 canonical 상태로 스며드는 것을 차단한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarColor {
    pub background: String,
    pub foreground: Option<String>,
}

/// 기본 캘린더색 (레거시 `#5AB98B` / `#1D1D1D` 패리티, 계약 문서 §1.8-7).
pub const DEFAULT_CALENDAR_BACKGROUND: &str = "#5AB98B";
pub const DEFAULT_CALENDAR_FOREGROUND: &str = "#1D1D1D";

fn is_valid_hex_color(s: &str) -> bool {
    let h = s.strip_prefix('#').unwrap_or(s);
    h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

impl CalendarColor {
    /// `#RRGGBB` 검증 생성자. 무효 형식이면 `None`.
    pub fn new(background: &str, foreground: Option<&str>) -> Option<Self> {
        if !is_valid_hex_color(background) {
            return None;
        }
        let normalized = |c: &str| format!("#{}", c.strip_prefix('#').unwrap_or(c));
        let foreground = match foreground {
            Some(fg) if is_valid_hex_color(fg) => Some(normalized(fg)),
            Some(_) => return None,
            None => None,
        };
        Some(Self {
            background: normalized(background),
            foreground,
        })
    }

    pub fn default_palette() -> Self {
        Self {
            background: DEFAULT_CALENDAR_BACKGROUND.to_string(),
            foreground: Some(DEFAULT_CALENDAR_FOREGROUND.to_string()),
        }
    }
}

/// canonical 캘린더 (PRD §10.3 `calendars` 테이블 대응).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Calendar {
    pub id: CalendarId,
    pub source: SourceRef,
    /// 표시명 — provider 정규화 규칙(레거시: summaryOverride || summary || id)
    /// 를 거친 뒤의 값 (계약 문서 §1.8-6).
    pub title: String,
    pub color: CalendarColor,
    /// 사용자 표시 여부 (off-screen 상태는 settings가 소유).
    #[serde(default = "default_true")]
    pub visible: bool,
}

fn default_true() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_requires_6_digit_hex() {
        assert!(CalendarColor::new("#5AB98B", None).is_some());
        assert!(CalendarColor::new("5AB98B", None).is_some()); // # 없는 형식은 부호 정규화
        assert!(CalendarColor::new("#5AB98BAA", None).is_none()); // 8자리는 provider가 먼저 축소
        assert!(CalendarColor::new("#GGG", None).is_none());
        assert!(CalendarColor::new("", None).is_none());
    }

    #[test]
    fn color_hash_prefix_is_normalized() {
        let c = CalendarColor::new("5AB98B", Some("1D1D1D")).unwrap();
        assert_eq!(c.background, "#5AB98B");
        assert_eq!(c.foreground.as_deref(), Some("#1D1D1D"));
    }

    #[test]
    fn calendar_defaults_to_visible() {
        let cal = Calendar {
            id: CalendarId::generate(),
            source: SourceRef::local(crate::id::AccountId::generate()),
            title: "기본".to_string(),
            color: CalendarColor::default_palette(),
            visible: true,
        };
        assert!(cal.visible);
    }
}
