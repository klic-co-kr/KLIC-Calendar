//! provider capability 선언 (PRD §9.1 — 단일 정의).
//!
//! capability는 provider가 스스로 선언하는 정적 메타데이터다. UI는 이
//! 값을 보고 버튼·메뉴를 활성화한다 (PRD ADR-008 Capability-driven UI).
//! provider가 하지 못하는 일을 trait 기본 구현이 스텁으로 흉내내지
//! 않게 하는 장치이기도 하다 — 읽기 전용 ICS는 [`EventReader`]만
//! 구현하고 `create == false`를 선언한다 (PRD §9 서두).
//!
//! 6종 provider별 값은 계약 문서 §7 Capability 종합표가 원천이다.

use serde::{Deserialize, Serialize};

/// provider가 지원하는 동작 집합 (PRD §9.1 구조 그대로).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    /// 읽기(동기화) 가능 — 전 provider 공통 (PRD §9.2).
    pub read: bool,
    /// 이벤트 생성 가능.
    pub create: bool,
    /// 이벤트 수정 가능.
    pub update: bool,
    /// 이벤트 삭제 가능.
    pub delete: bool,
    /// 초대 응답(수락·거절·미정) 가능 — Google sendUpdates, MS
    /// accept/decline, CalDAV PARTSTAT+iTIP (계약 문서 §7).
    pub respond_invite: bool,
    /// 이벤트 단위 색 지정 가능 — Google colorId, MS 카테고리. CalDAV는
    /// 캘린더색 PROPPATCH만 가능해 이벤트 단위로는 false (계약 문서 §4.6).
    pub event_color: bool,
    /// 증분 동기화(cursor 기반) 가능 — Google syncToken, MS delta,
    /// CalDAV ctag+etag 차등. ICS는 조건부 GET도 미구현이라 false
    /// (계약 문서 §5.6, §7).
    pub delta_sync: bool,
}

impl Default for ProviderCapabilities {
    /// 기본값은 **전부 false**다 — provider가 자신이 지원하는 것만
    /// 명시적으로 켜게 강제한다. 기본값이 관대하면 미선언 동작이
    /// 지원되는 것처럼 UI에 노출된다.
    fn default() -> Self {
        Self {
            read: false,
            create: false,
            update: false,
            delete: false,
            respond_invite: false,
            event_color: false,
            delta_sync: false,
        }
    }
}

impl ProviderCapabilities {
    /// 읽기 전용 provider (ICS 구독 feed) — 계약 문서 §5.6.
    pub fn read_only() -> Self {
        Self {
            read: true,
            ..Self::default()
        }
    }

    /// 읽기·생성·수정·삭제 가능 (로컬 계정, CalDAV 등).
    pub fn read_write() -> Self {
        Self {
            read: true,
            create: true,
            update: true,
            delete: true,
            ..Self::default()
        }
    }

    /// [`Self::read_write`]에 초대 응답·이벤트 색·증분 동기화까지 가능
    /// (Google Calendar, MS Graph — 계약 문서 §1.7, §3.7; delta는 PRD §9.2
    /// 요구로 신규 구현).
    pub fn read_write_full() -> Self {
        Self {
            read: true,
            create: true,
            update: true,
            delete: true,
            respond_invite: true,
            event_color: true,
            delta_sync: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_denies_everything() {
        let c = ProviderCapabilities::default();
        assert!(!c.read);
        assert!(!c.create);
        assert!(!c.update);
        assert!(!c.delete);
        assert!(!c.respond_invite);
        assert!(!c.event_color);
        assert!(!c.delta_sync);
    }

    #[test]
    fn read_only_matches_ics_contract() {
        // 계약 문서 §5.6 — ICS는 read만 true.
        let c = ProviderCapabilities::read_only();
        assert!(c.read);
        assert!(!c.create && !c.update && !c.delete);
        assert!(!c.respond_invite && !c.event_color && !c.delta_sync);
    }

    #[test]
    fn read_write_full_matches_google_calendar_contract() {
        // 계약 문서 §1.7 / PRD §9.2 — Google Calendar 행.
        let c = ProviderCapabilities::read_write_full();
        assert!(c.read && c.create && c.update && c.delete);
        assert!(c.respond_invite && c.event_color && c.delta_sync);
    }

    #[test]
    fn capabilities_roundtrip_through_json() {
        let c = ProviderCapabilities::read_write();
        let json = serde_json::to_string(&c).expect("serialize");
        let back: ProviderCapabilities = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(c, back);
    }
}
