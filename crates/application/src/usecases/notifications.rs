//! 알림 유스케이스 — ScheduleNotifications와 FireDueNotifications
//! (PRD §32.1 schedule → fire, §19.8 발화 타이밍).
//!
//! ## 경계 분담
//!
//! - **스케줄**: 이벤트 저장·변경·삭제 시 reminder 발화 시각을 계산해 큐에
//!   반영한다(upsert·취소·재계산). 항목 id는 결정적 규약
//!   `"{event_id}|{original_date}|{kind}|{minutes}"` — 재계산이 같은
//!   항목을 만들어 중복 스케줄이 억제된다(§19.8 더블 발화 방지의 절반).
//!   나머지 절반(발화 상태 전이)은 큐의 `scheduled→fired` 전이다.
//! - **발화**: 만료 항목을 sink로 발화하고 상태를 남긴다. 15초 폴링
//!   주기는 app 루프 책임이다 — 유스케이스는 fire_due 1회다.
//!   실패 시 항목을 scheduled로 남겨 다음 폴링이 재시도한다(§19.8
//!   "발화 실패 시 OS 알림 폴백 전환"은 sink 구현 내부).
//!
//! ## 발화 시각 규칙
//!
//! - timed 회차: 절대 시작 시각 기준 `BeforeStart{minutes}` (EC-LG-07 —
//!   DST로 wall-clock이 변해도 절대 시각 기준).
//! - 종일 회차: **전날 18:00** 고정 — 레거시 패리티(EC-AD-08,
//!   `domain::reminder::all_day_reminder_base`). 분 지정은 종일에서
//!   무시한다: 레거시의 "종일 일정 = 전날 오후 6시" 규칙이 분 선택을
//!   대체하기 때문이다(판정 기록).
//! - `AtAbsolute`: 값 그대로.
//! - 반복: 규칙을 회차로 전개해 회차별로 계산한다 — 서버 확장 회차가
//!   아니라 규칙이 정본(§8.3).
//! - 과거 시각도 스케줄한다 — fire_due가 즉시 발화한다. 놓친 알림의
//!   표시/폐기 정책(§32.1 RestorePendingNotifications 설정)은 후순이다.

use domain::chrono::{DateTime, Duration, FixedOffset, NaiveDate};
use domain::{Event, Reminder, TimeRange, TzName};
use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::ports::event_repository::EventRepository;
use crate::ports::notification::{NotificationPayload, NotificationQueue, NotificationSink, ScheduledNotification};
use domain::reminder::all_day_reminder_base;

/// 발화 폴링 주기(§32.1 가칭 15초 — 레거시 실측과 일치, §19.8 허용
/// 오차와 동일). app 루프가 참조하는 상수다.
pub const NOTIFICATION_POLL_INTERVAL: Duration = Duration::seconds(15);

/// fire_due 결과 요약.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FireDueReport {
    /// 발화 성공.
    pub fired: usize,
    /// 발화 실패(sink 오류) — 다음 폴링 재시도 대상.
    pub failed: usize,
    /// 대상 이벤트 소실로 정리한 항목.
    pub cancelled_stale: usize,
    /// 게이트(alertsEnabled·DND) 억제 — 취소 처리(§32.1 알림 설정 소비).
    pub suppressed: usize,
}

/// 한 이벤트의 알림을 표시 창과 이벤트 스팬의 합집합 범위에서 재계산한다.
///
/// 저장·변경 유스케이스가 호출한다. 창을 "표시 창 ∪ 이벤트 스팬"으로
/// 넓히는 이유: 사용자가 표시 창 밖(예: 5개월 뒤) 일정을 만들어도 알림은
/// 스케줄돼야 하기 때문이다. 반복 이벤트는 규칙 전개 상한
/// (`MAX_CANDIDATES`)이 사수된다.
pub fn schedule_for_event(
    queue: &dyn NotificationQueue,
    event: &Event,
    display_window: &TimeRange,
    view_tz: &TzName,
) -> AppResult<usize> {
    if event.reminders.is_empty() {
        queue.cancel_for_event(&event.id)?;
        return Ok(0);
    }
    let span = event.when.absolute_span(view_tz);
    let window = TimeRange {
        start: display_window.start.min(span.0 - Duration::days(1)),
        end: display_window.end.max(span.1 + Duration::days(1)),
    };
    schedule_inner(queue, event, &window, view_tz)
}

/// 동기화 후 표시 창 전체의 알림을 재계산한다 — 이벤트 단위 호출의
/// 일괄 버전(coordinator가 사용).
pub fn schedule_for_window(
    events: &dyn EventRepository,
    queue: &dyn NotificationQueue,
    window: &TimeRange,
    view_tz: &TzName,
) -> AppResult<usize> {
    let mut scheduled = 0;
    for event in events.query_range(window)? {
        scheduled += schedule_inner(queue, &event, window, view_tz)?;
    }
    Ok(scheduled)
}

/// 만료 항목을 발화한다 (§32.1 FireDueNotifications — 1회 실행).
pub fn fire_due(
    events: &dyn EventRepository,
    queue: &dyn NotificationQueue,
    sink: &dyn NotificationSink,
    now: DateTime<FixedOffset>,
    gate: &NotificationGate,
) -> AppResult<FireDueReport> {
    let mut report = FireDueReport::default();
    for entry in queue.due(now)? {
        // 게이트 억제 — 발화 대신 취소(재폴링 재시도 없음: 사용자가 껐다).
        if !gate.allows() {
            queue.mark_cancelled(&entry.id)?;
            report.suppressed += 1;
            continue;
        }
        // 대상 소실 — 이벤트가 이미 삭제·GC됐다면 발화할 내용이 없다.
        let Some(event) = events.get(entry.event_id)? else {
            queue.mark_cancelled(&entry.id)?;
            report.cancelled_stale += 1;
            continue;
        };
        let payload = NotificationPayload {
            id: entry.id.clone(),
            event_id: entry.event_id,
            title: event.title,
            fire_at: entry.fire_at,
            original_date: entry.original_date,
        };
        match sink.fire(&payload) {
            Ok(()) => {
                queue.mark_fired(&entry.id, now)?;
                report.fired += 1;
            }
            Err(_) => {
                // scheduled로 남는다 — 다음 폴링이 재시도한다(모듈 문서).
                report.failed += 1;
            }
        }
    }
    Ok(report)
}

/// 이벤트 1건의 회차별 발화 시각 계산 + 큐 반영.
fn schedule_inner(
    queue: &dyn NotificationQueue,
    event: &Event,
    window: &TimeRange,
    view_tz: &TzName,
) -> AppResult<usize> {
    if event.reminders.is_empty() {
        return Ok(0);
    }
    let occurrences = event.occurrences_checked(window, view_tz).map_err(|limit| {
        crate::error::AppError::InvalidInput(format!("반복 전개 상한 도달: {limit}"))
    })?;

    let mut entries = Vec::new();
    let mut keep = std::collections::HashSet::new();
    for occurrence in occurrences {
        let (start, _) = occurrence.when.absolute_span(view_tz);
        for reminder in &event.reminders {
            let fire_at = fire_time(reminder, event, occurrence.original_date, start, view_tz);
            let (kind, minutes) = match reminder {
                Reminder::BeforeStart { minutes } => ("before-start", minutes.to_string()),
                Reminder::AtAbsolute(_) => ("absolute", String::new()),
            };
            let id = format!("{}|{}|{kind}|{minutes}", event.id, occurrence.original_date);
            keep.insert(id.clone());
            entries.push(ScheduledNotification {
                id,
                event_id: event.id,
                original_date: occurrence.original_date,
                fire_at,
            });
        }
    }

    let added = queue.upsert_many(&entries)?;
    // 재계산에서 빠진 항목은 취소한다 — reminder 제거·시간 변경의 부산물.
    let keep_list: Vec<String> = keep.into_iter().collect();
    queue.cancel_missing(&event.id, &keep_list)?;
    Ok(added)
}

/// reminder 하나의 절대 발화 시각 (모듈 문서 규칙).
fn fire_time(
    reminder: &Reminder,
    event: &Event,
    original_date: NaiveDate,
    occurrence_start: DateTime<FixedOffset>,
    view_tz: &TzName,
) -> DateTime<FixedOffset> {
    match reminder {
        Reminder::AtAbsolute(at) => *at,
        Reminder::BeforeStart { .. } if event.is_all_day() => {
            // 종일 — 전날 18:00 고정(EC-AD-08). minutes는 무시한다(판정
            // 기록: 레거시 규칙이 분 선택을 대체).
            all_day_reminder_base(original_date, view_tz)
        }
        Reminder::BeforeStart { minutes } => occurrence_start - Duration::minutes(*minutes),
    }
}


/// 알림 게이트 — 설정(alertsEnabled·DND) 반영 발화 판정 원료.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotificationGate {
    /// alertsEnabled=false — 알림 전체 끔.
    pub alerts_enabled: bool,
    /// 현재 시각이 DND 구간(표시 존 해석은 호출자).
    pub dnd_active: bool,
}

impl Default for NotificationGate {
    /// 기본은 전부 통과(설정 부재 — 놓친 알림이 더 나쁘다).
    fn default() -> Self {
        Self { alerts_enabled: true, dnd_active: false }
    }
}

impl NotificationGate {
    /// 발화 허용 여부.
    pub fn allows(&self) -> bool {
        self.alerts_enabled && !self.dnd_active
    }
}

/// "HH:MM" → 분. 불량은 None.
fn parse_hm(s: &str) -> Option<u32> {
    let (h, m) = s.trim().split_once(':')?;
    let h: u32 = h.parse().ok()?;
    let m: u32 = m.parse().ok()?;
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// DND 구간 판정(순수) — start==end은 무효(항상 거짓), 자정 넘김
/// (22:00→08:00) 지원. 파싱 실패·비활성은 거짓(알림 통과 — 억제가
/// 놓침보다 안전하다).
pub fn dnd_active(now_minute: u32, enabled: bool, start_hm: &str, end_hm: &str) -> bool {
    if !enabled {
        return false;
    }
    let (Some(s), Some(e)) = (parse_hm(start_hm), parse_hm(end_hm)) else {
        return false;
    };
    if s == e {
        return false;
    }
    if s < e {
        now_minute >= s && now_minute < e
    } else {
        now_minute >= s || now_minute < e
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::notification::QueueStatus;
    use domain::{AccountId, CalendarId, EventId, EventTime, SourceRef};

    fn kst() -> TzName {
        TzName::new("Asia/Seoul").unwrap()
    }

    fn timed_event(start_wall: NaiveDate, tz: TzName) -> Event {
        let start = tz.resolve_wall_clock(start_wall.and_hms_opt(10, 0, 0).unwrap());
        Event::new(
            EventId::generate(),
            SourceRef::local(AccountId::generate()),
            CalendarId::generate(),
            "회의",
            EventTime::timed(start, start + Duration::hours(1), tz).unwrap(),
        )
    }

    #[test]
    fn timed_발화는_절대_시작_기준_감산이다() {
        let tz = kst();
        let day = NaiveDate::from_ymd_opt(2026, 10, 2).unwrap();
        let event = timed_event(day, tz.clone());
        let start = event.when.absolute_span(&tz).0;
        let reminder = Reminder::BeforeStart { minutes: 30 };
        let at = fire_time(&reminder, &event, day, start, &tz);
        assert_eq!(at, start - Duration::minutes(30), "EC-LG-07 절대 시각 기준");
    }

    #[test]
    fn 종일_발화는_전날_18시_고정이다() {
        let tz = kst();
        let day = NaiveDate::from_ymd_opt(2026, 10, 2).unwrap();
        let event = Event::new(
            EventId::generate(),
            SourceRef::local(AccountId::generate()),
            CalendarId::generate(),
            "종일",
            EventTime::all_day(day, day + Duration::days(1)).unwrap(),
        );
        let reminder = Reminder::BeforeStart { minutes: 30 };
        let at = fire_time(&reminder, &event, day, event.when.absolute_span(&tz).0, &tz);
        let expected = all_day_reminder_base(day, &tz);
        assert_eq!(at, expected, "EC-AD-08 전날 18:00 — minutes 무시(판정 기록)");
    }

    #[test]
    fn 폴링_주기_상수는_15초다() {
        assert_eq!(NOTIFICATION_POLL_INTERVAL, Duration::seconds(15));
    }

    #[test]
    fn 큐_상태는_발화_완료를_구분한다() {
        assert_ne!(QueueStatus::Scheduled, QueueStatus::Fired);
    }

    #[test]
    fn dnd_밤구간은_자정을_넘는다() {
        assert!(dnd_active(23 * 60, true, "22:00", "08:00"), "밤 11시 — 억제");
        assert!(dnd_active(5 * 60, true, "22:00", "08:00"), "새벽 5시 — 억제");
        assert!(!dnd_active(12 * 60, true, "22:00", "08:00"), "정오 — 통과");
        assert!(!dnd_active(21 * 60, true, "22:00", "08:00"), "시작 직전 — 통과");
        assert!(dnd_active(22 * 60, true, "22:00", "08:00"), "시각 경계 포함");
        assert!(!dnd_active(8 * 60, true, "22:00", "08:00"), "끝 경계 제외");
    }

    #[test]
    fn dnd_무효값은_억제하지_않는다() {
        assert!(!dnd_active(23 * 60, false, "22:00", "08:00"), "비활성");
        assert!(!dnd_active(23 * 60, true, "25:00", "08:00"), "불량 시작");
        assert!(!dnd_active(23 * 60, true, "22:00", "가나"), "불량 끝");
        assert!(!dnd_active(23 * 60, true, "09:00", "09:00"), "start==end 무효");
        assert!(dnd_active(10 * 60, true, "09:00", "18:00"), "주간 구간 내 억제");
    }
}
