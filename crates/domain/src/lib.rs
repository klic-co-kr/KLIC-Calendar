//! # domain — 순수 도메인 타입 및 규칙 (PRD §6.1, Phase 1)
//!
//! 캘린더 재구축의 canonical 도메인 모델. 이 crate은 **Dioxus, HTTP client,
//! SQLite, Win32/AppKit, Provider SDK를 몰라야 한다** (PRD §4.1 금지 목록,
//! §29 Domain 체크리스트). 허용 의존은 chrono/chrono-tz/serde/ulid뿐이다.
//!
//! ## 시간 모델 (PRD §8.3)
//!
//! - 종일 end는 배타적. `end <= start` 입력은 거부한다 (EC-AD-10).
//! - Timed는 `DateTime<FixedOffset>` + IANA `TzName` 함께 저장. naive
//!   local 문자열은 canonical state가 될 수 없다.
//! - 반복 전개(expansion)는 저장 `tz`의 달력 규칙으로 lazy 수행, 결과의
//!   영속 캐시 금지 — 원본 규칙이 항상 정본 (EC-RR-11).
//! - DST 해석 정책: 봄 gap 클리핑(Google 방식), 가을 ambiguity 첫 해석
//!   (EC-DST-01/02 — edge case 문서 §8 미결정 항목의 채택 결정).
//!
//! ## EC-ID 커버리지와 이관 목록
//!
//! `docs/phase0/datetime-edge-cases.md`의 EC-ID 중 순수 domain으로 검증
//! 가능한 케이스는 전부 각 모듈 테스트(`ec_*` 함수명)로 구현했다.
//! 아래는 domain 계층에서 검증할 수 없어 상위 Phase로 이관하는 목록이다:
//!
//! | EC-ID | 내용 | 이관 |
//! |---|---|---|
//! | EC-AD-03 | Google date ↔ MS isAllDay 상호 변환(+1/−1 함정) | Phase 3 provider (도메인은 AllDay end 배타적 타입으로 구조 방어) |
//! | EC-AD-04 | CalDAV 종일 DTEND 배타적 직렬화 | Phase 3 provider-caldav |
//! | EC-AD-09 | DTEND 없는 VEVENT 폴백(종일 24h/timed 1h) | Phase 3 provider-ics |
//! | EC-RR-12 | Google 서버 확장 ↔ 로컬 확장 정합 | Phase 3 contract test |
//! | EC-RR-13 | 반복 수정 분기(이 일정만/이후/전체) | Phase 5 application (`event_exceptions` 반영 use case) |
//! | EC-TZ-03 | date↔dateTime 자동 승격 금지 | Phase 3 provider (도메인은 variant 분리로 방어) |
//! | EC-TZ-04 | floating time 폴백(VTIMEZONE→기기 존) | Phase 3 provider-ics (도메인은 TzName 필수) |
//! | EC-TZ-05 | ICS TZID 파싱 | Phase 3 provider-ics |
//! | EC-TZ-07 | CalDAV 쓰기 UTC 강제 반면교사 | Phase 3 provider-caldav |
//! | EC-LG-01/02 | 음력 변환 연도 상한·조회창 상한 | integrations |
//! | EC-LG-04 | MS Graph 오프셋 없는 로컬 응답 | Phase 3 provider-microsoft — 흡수 헬퍼는 [`event_time::EventTime::from_wall_clock`]로 제공 |
//! | EC-LG-05 | MS isAllDay + dateTime 자정 표현 | Phase 3 provider-microsoft |
//! | EC-DST-07/EC-RR-14 (스키마 부분) | `tz` 컬럼 NOT NULL 강제 | Phase 2 storage |

pub mod attendee;
pub mod bill;
pub mod calendar;
pub mod category;
pub mod event;
pub mod event_time;
pub mod folder;
pub mod gift;
pub mod holidays_kr;
pub mod id;
pub mod lunar;
mod lunar_data;
pub mod note;
pub mod occasion;
pub mod person;
pub mod recurrence;
pub mod reminder;
pub mod revision;
pub mod saving;
pub mod source;
pub mod subscription;
pub mod task;

pub use attendee::{Attendee, ResponseStatus};
pub use bill::{Bill, BillPayment};
pub use calendar::{Calendar, CalendarColor};
pub use category::Category;
pub use event::{Event, EventColor, Location};
pub use event_time::{EventTime, EventTimeError, TimeRange, TzName};
pub use folder::{
    build_tree, normalize_folder_name, normalize_tag, normalize_tags, unique_name, Folder, FolderEntry,
    FolderFilter, FolderTree, NoteFilter, NoteMeta, TagCount, FOLDER_NAME_MAX, TAG_MAX,
};
pub use gift::{Gift, GiftDirection};
pub use id::{
    AccountId, BillId, CalendarId, CategoryId, EventId, FolderId, GiftId, OccasionId, PersonDateId,
    PersonId, SavingContributionId, SavingGoalId, SubPaymentId, SubscriptionId, TaskId,
};
pub use note::{Note, NoteId, NoteKind, TrashEntry};
pub use occasion::{
    Occasion, OccasionDirection, OccasionKind, direction_from_str, direction_str, display_label,
    display_title, kind_from_str, kind_str,
};
pub use person::{Checkin, Person, PersonDate, elapsed_days, is_overdue, next_annual, next_birthday};
pub use recurrence::{
    ExpansionLimit, Frequency, Occurrence, Recurrence, RecurrenceError, RecurrenceOverride, Until,
};
pub use reminder::{Reminder, ALL_DAY_REMINDER_HOUR};
pub use revision::Revision;
pub use saving::{SavingContribution, SavingGoal, saving_eta};
pub use source::{ProviderKind, SourceRef};
pub use subscription::{
    CATEGORY_MAX_CHARS, SubCycle, SubPayment, SubStatus, Subscription, TrialState, add_months,
    monthly_equivalent, monthly_total, status_from_str, status_str, valid_category,
};
pub use task::{Task, TaskOrigin, TaskStatus};

/// PRD §10.4 기본 표시 창 폭(일) — 레거시 ±120일 준거.
pub use event_time::DEFAULT_DISPLAY_WINDOW_DAYS;

/// 시간 타입의 단일 공급원 — 하위 crate은 chrono를 직접 의존하지 않고
/// 이 재수출을 쓴다 (PRD §7: provider-api의 허용 의존은 domain 경유).
pub use chrono;

/// ULID의 단일 공급원 — 하위 crate은 ulid를 직접 의존하지 않고 이 재수출을
/// 쓴다 (PRD §7: storage 허용 의존은 domain + SQLite). ID 발급(PRD §8.1)은
/// domain이 소유하고, 문자열 왕복은 serde 계약 또는 이 타입으로 한다.
pub use ulid::Ulid;
