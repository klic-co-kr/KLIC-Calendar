//! ULID 기반 식별자 newtype (PRD §8.1).
//!
//! - UI 내부에서 remote provider ID를 primary ID로 쓰지 않는다.
//! - 로컬 key는 ULID로 확정했다 — 시간 정렬이 가능해 로그·동기화 처리 순서
//!   확인에 유리하다 (PRD §8.1).
//! - 원격 식별자는 [`crate::source::SourceRef`]로 분리한다.
//!
//! 모든 ID newtype은 `Ord`/`Eq`를 파생한다 — ULID 자체가 시간 정렬 가능
//! (timestamp 48bit + random 80bit, ISO ULID 사양)하므로 정렬 시 생성 순서가
//! 보존된다. 이 성질이 [`crate::event::Event`]의 동률 tie-break 규칙
//! (EC-KST-05: 절대 시작 시각이 같으면 ID로 정렬)의 기반이다.

use serde::{Deserialize, Serialize};
use ulid::Ulid;

macro_rules! ulid_newtype {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        pub struct $name(pub Ulid);

        impl $name {
            /// 새 ULID를 발급한다.
            pub fn generate() -> Self {
                Self(Ulid::new())
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

ulid_newtype!(
    /// 캘린더 이벤트 식별자. 로컬 정본 키 (PRD §8.1).
    EventId
);
ulid_newtype!(
    /// 캘린더(컬렉션) 식별자.
    CalendarId
);
ulid_newtype!(
    /// 할 일 식별자 (PRD §9.0.2 — 할 일 정본은 SQLite `tasks`).
    TaskId
);
ulid_newtype!(
    /// 계정 식별자. provider 계정과 provider 없는 로컬 계정
    /// (`ProviderKind::Local`) 모두 이 타입으로 식별한다 (PRD §8.1).
    AccountId
);

ulid_newtype!(
    /// 노트 폴더 식별자(v7 `folders`).
    FolderId
);

ulid_newtype!(
    /// 일정 카테고리 식별자(v9 `categories` — 계획 2026-10-04).
    CategoryId
);
ulid_newtype!(
    /// 생활납기 식별자(v10 `bills` — 계획 2026-10-04).
    BillId
);
ulid_newtype!(
    /// 구독 식별자(v10 `subscriptions` — 계획 2026-10-04).
    SubscriptionId
);
ulid_newtype!(
    /// 인간관계 인물 식별자(v10 `people` — 계획 2026-10-04).
    PersonId
);
ulid_newtype!(
    /// 경조사 기록 식별자(v13 `occasions` — 생활 대시보드 증분).
    OccasionId
);
ulid_newtype!(
    /// 구독 결제 기록 식별자(v14 `sub_payments` — 생활 대시보드 증분).
    SubPaymentId
);
ulid_newtype!(
    /// 저축 목표 식별자(v14 `savings` — 생활 대시보드 증분).
    SavingGoalId
);
ulid_newtype!(
    /// 인물 추가 기념일 식별자(v16 `person_dates` — 생활 3차 확장).
    PersonDateId
);
ulid_newtype!(
    /// 선물 기록 식별자(v16 `gifts` — 생활 3차 확장).
    GiftId
);
ulid_newtype!(
    /// 저축 기여 로그 식별자(v16 `saving_contributions` — 생활 3차 확장).
    SavingContributionId
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ulid_ids_are_time_sortable() {
        // ULID 확정 근거 검증 (PRD §8.1): 발급 순서 = 정렬 순서.
        // ULID timestamp 해상도는 10ms이므로 동일 밀리초 내 연속 발급은
        // monotonic 보장이 없다 — 여기서는 "시간 정렬 가능" 성질(상한
        // 10ms 오차)만 검증하고 완전한 전체 순서는 Ord 파생이 담보한다.
        let a = EventId::generate();
        std::thread::sleep(std::time::Duration::from_millis(15));
        let b = EventId::generate();
        assert!(a < b, "ULID는 시간 정렬 가능해야 한다 (PRD §8.1)");
    }

    #[test]
    fn id_serializes_as_ulid_string() {
        let id = EventId::generate();
        let s = serde_json::to_string(&id).expect("serialize");
        assert_eq!(s, format!("\"{id}\""));
        let back: EventId = serde_json::from_str(&s).expect("deserialize");
        assert_eq!(id, back);
    }
}
