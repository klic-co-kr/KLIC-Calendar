//! 알림(reminder) 모델 (PRD §32.1 schedule→fire의 도메인 표현).
//!
//! 발화 판단·중복 억제는 application이 담당하고(§32.1), 이 타입은
//! "언제 발화해야 하는가"의 계산 규칙만 갖는다.

use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};

/// 알림 발화 시각 종류.
///
/// - `BeforeStart` — 이벤트(회차)의 **절대 시작 시각** 기준 N 분 전
///   (EC-LG-07: DST로 wall-clock이 변해도 절대 시각 기준).
///   값은 분 단위다. provider 관측(레거시 reminders = 분 단일 팝업 모델,
///   계약 문서 §1.4/§3.4)과 정합한다.
/// - `AtAbsolute` — 절대 시각 발화 (CalDAV VALARM 절대 트리거 대응,
///   계약 문서 §4.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reminder {
    BeforeStart { minutes: i64 },
    AtAbsolute(DateTime<FixedOffset>),
}

/// 종일 이벤트 알림의 기준 시각 정책 — 레거시 패리티(§15 보존 규칙).
///
/// 레거시는 "종일 일정은 전날 오후 6시에 알림"(ref 레거시 코어 :51).
/// EC-AD-08의 미결정 항목에 대한 이 구현의 결정: **v1 패리티 유지**.
/// 종일 날짜는 floating(존 독립, EC-AD-05)이므로 기준 시각 계산에는
/// 해석 존(`tz`)이 필요하다 — 전날 18:00 wall-clock을 `tz`에서 절대 시각으로
/// 고정해 반환한다.
pub const ALL_DAY_REMINDER_HOUR: u32 = 18;

impl Reminder {
    /// 이벤트(회차) 절대 시작 시각에 대한 발화 시각을 계산한다.
    ///
    /// `BeforeStart`는 `event_start`에서 분을 뺀 절대 시각이다 (EC-LG-07).
    /// `AtAbsolute`는 값을 그대로 반환한다.
    pub fn fire_time(&self, event_start: DateTime<FixedOffset>) -> DateTime<FixedOffset> {
        match self {
            Reminder::BeforeStart { minutes } => event_start
                - chrono::Duration::minutes(*minutes),
            Reminder::AtAbsolute(at) => *at,
        }
    }
}

/// 종일 이벤트(start 날짜)의 알림 기준 절대 시각 — **전날 18:00** (EC-AD-08,
/// 레거시 패리티). `tz`의 달력 규칙으로 wall-clock을 고정한다.
pub fn all_day_reminder_base(
    start: NaiveDate,
    tz: &crate::event_time::TzName,
) -> DateTime<FixedOffset> {
    let base = (start - chrono::Duration::days(1))
        .and_hms_opt(ALL_DAY_REMINDER_HOUR, 0, 0)
        .expect("18:00은 항상 유효한 시각");
    tz.resolve_wall_clock(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_time::TzName;

    fn kst() -> TzName {
        TzName::new("Asia/Seoul").expect("valid tz")
    }

    fn ny() -> TzName {
        TzName::new("America/New_York").expect("valid tz")
    }

    /// EC-LG-07 — reminder 기준 시각은 해당 회차의 절대 시작 시각.
    /// DST로 wall-clock 표시가 변해도 발화 시각은 절대 시각 기준으로 이동한다.
    #[test]
    fn ec_lg_07_reminder_uses_absolute_instant() {
        let r = Reminder::BeforeStart { minutes: 30 };
        // 봄 전이 직후 회차 (절대 시각이 wall-clock 대비 1시간 앞당겨진 상태,
        // EC-DST-03 참조): 발화 = 절대 시작 - 30분.
        let start = ny().resolve_wall_clock(
            chrono::NaiveDate::from_ymd_opt(2026, 3, 8)
                .unwrap()
                .and_hms_opt(9, 0, 0)
                .unwrap(),
        );
        let fire = r.fire_time(start);
        assert_eq!(
            fire,
            start - chrono::Duration::minutes(30),
            "발화 기준은 절대 시작 시각이어야 한다"
        );
    }

    /// EC-AD-08 — 종일 이벤트 알림 기준은 전날 18:00 (레거시 패리티).
    #[test]
    fn ec_ad_08_all_day_reminder_base_previous_day_6pm() {
        let base = all_day_reminder_base(
            chrono::NaiveDate::from_ymd_opt(2026, 10, 2).unwrap(),
            &kst(),
        );
        // KST 기준 2026-10-01 18:00 +09:00.
        assert_eq!(base.to_rfc3339(), "2026-10-01T18:00:00+09:00");
    }

    #[test]
    fn absolute_reminder_returns_itself() {
        let at = kst().resolve_wall_clock(
            chrono::NaiveDate::from_ymd_opt(2026, 10, 1)
                .unwrap()
                .and_hms_opt(9, 0, 0)
                .unwrap(),
        );
        let r = Reminder::AtAbsolute(at);
        assert_eq!(r.fire_time(at), at);
    }
}
