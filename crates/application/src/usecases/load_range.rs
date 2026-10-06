//! LoadRange — 뷰포트 로드 유스케이스 (PRD §10.1 읽기 경로, §10.4 범위
//! 동기화, §25 `AppCommand::LoadRange`).
//!
//! 읽기는 **항상 SQLite 스냅샷에서 즉시** 이뤄진다(§4.6 offline-first) —
//! 네트워크를 기다리지 않는다. 시간 창 필터링은 storage의 후보 스크리닝
//! 다음에 **domain 전개 결과**로 정밀 판정한다(§10.4 "시간 창 필터링은
//! 원본 규칙의 expansion 결과에 적용").
//!
//! 표시 창 밖 뷰포트는 근접창 `SyncRequest` 제안을 반환한다(§25 주석,
//! §10.4 네비게이션 트리거). 창은 확장만 하고 trim하지 않는다. 이미
//! 확보(또는 요청)한 창을 다시 제안하지 않는다 — §10.4 디바운스(가칭
//! 500ms)는 app 루프 몫이고, application 쪽 절반은 이 "확보 창" 억제다.

use domain::chrono::Duration;
use domain::{Event, EventTime, Occurrence, TimeRange, TzName};

use crate::error::{AppError, AppResult};
use crate::ports::event_repository::EventRepository;
use crate::state::ServiceState;

/// 네비게이션 근접창 폭(일) — §10.4 가칭 ±30일을 채택(확정 전 상시
/// 기록). 레거시 실측(뷰별 ±31~42일)과 상이함은 PRD §5-6 표의 확정
/// 필요 항목이다.
pub const PROXIMITY_WINDOW_DAYS: i64 = 30;

/// 로드 결과 — 회차 전개까지 마친 읽기 모델.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadRangeResult {
    /// 요청 창.
    pub window: TimeRange,
    /// 창과 겹치는 회차(전개 결과).
    pub items: Vec<OccurrenceItem>,
    /// 표시 창 밖이면 근접창 동기화 제안(§10.4). 이미 확보한 창이면 `None`.
    pub sync_required: Option<TimeRange>,
}

/// 단일 회차 뷰 — 이벤트와 그 회차(RECURRENCE-ID 상당).
#[derive(Debug, Clone, PartialEq)]
pub struct OccurrenceItem {
    pub event: Event,
    pub occurrence: Occurrence,
}

/// 뷰포트를 로드한다. `covered_window`는 service 상태의 확보 창이다.
pub fn load_range(
    events: &dyn EventRepository,
    state: &std::sync::Mutex<ServiceState>,
    window: TimeRange,
    view_tz: &TzName,
) -> AppResult<LoadRangeResult> {
    // 창 자체의 유효성 — command 경유가 아닌 직접 호출도 같은 계약을
    // 받게 재검증한다.
    TimeRange::new(window.start, window.end)
        .map_err(|_| AppError::InvalidInput("조회 창의 끝은 시작보다 뒤여야 한다".to_string()))?;

    // 확보 창 밖이면 근접창 제안(±30일)을 만들고 확보 창을 확장한다 —
    // 같은 방향의 반복 요청은 재제안되지 않는다.
    let sync_required = propose_sync_window(state, &window);

    let candidates = events.query_range(&window)?;
    let mut items = Vec::new();
    for event in candidates {
        // 정밀 판정은 domain 전개(§10.4). 상한 도달은 조용히 잘리지
        // 않고 승격된다(EC-RR-10).
        for occurrence in event.occurrences_checked(&window, view_tz).map_err(|limit| {
            AppError::InvalidInput(format!("반복 전개 상한 도달: {limit}"))
        })? {
            items.push(OccurrenceItem { event: event.clone(), occurrence });
        }
    }
    // 절대 시작 → id 순(EC-KST-05 tie-break)으로 결정적 정렬.
    items.sort_by(|a, b| {
        let ka = a.event.sort_key(view_tz);
        let kb = b.event.sort_key(view_tz);
        ka.cmp(&kb)
    });

    Ok(LoadRangeResult { window, items, sync_required })
}

/// §10.4 네비게이션 트리거 — 뷰포트 ± 근접창이 확보 창에 들어가는지
/// 판정하고, 들어가지 않으면 제안 창을 반환하며 확보 창을 확장한다.
fn propose_sync_window(
    state: &std::sync::Mutex<ServiceState>,
    window: &TimeRange,
) -> Option<TimeRange> {
    let proximity = Duration::days(PROXIMITY_WINDOW_DAYS);
    let need = TimeRange {
        start: window.start - proximity,
        end: window.end + proximity,
    };
    let mut state = state.lock().expect("state 잠금");
    let covered = state.covered_window;
    let already_covered =
        covered.is_some_and(|c| c.start <= need.start && need.end <= c.end);
    if !already_covered {
        state.covered_window = Some(match covered {
            Some(c) => union(&c, &need),
            None => need,
        });
    }
    (!already_covered).then_some(need)
}

/// 두 창의 합집합 — 확보 창은 항상 확장 전용이다(§10.4 보존).
fn union(a: &TimeRange, b: &TimeRange) -> TimeRange {
    TimeRange { start: a.start.min(b.start), end: a.end.max(b.end) }
}

/// 종일 회차의 절대 스팬 헬퍼 — 표시 계산은 ViewModel 몫이지만 "회차가
/// timed인가" 판정은 읽기 모델 소비자가 반복해서 쓴다.
#[must_use]
pub fn occurrence_is_timed(item: &OccurrenceItem) -> bool {
    matches!(item.occurrence.when, EventTime::Timed { .. })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn 근접창_제안은_확보_창을_확장하고_재요청을_억제한다() {
        let state = Mutex::new(ServiceState::default());
        let now = domain::chrono::Utc::now().fixed_offset();
        let viewport =
            TimeRange { start: now, end: now + Duration::days(1) };

        let first = propose_sync_window(&state, &viewport);
        assert!(first.is_some(), "첫 요청은 근접창을 제안한다");
        let first = first.unwrap();
        assert_eq!(first.start, viewport.start - Duration::days(PROXIMITY_WINDOW_DAYS));
        assert_eq!(first.end, viewport.end + Duration::days(PROXIMITY_WINDOW_DAYS));

        // 같은 창 재요청 — 이미 확보 중이면 제안 없음(디바운스 절반).
        let second = propose_sync_window(&state, &viewport);
        assert!(second.is_none());

        // 확보 창 밖 뷰포트 — 새 제안이 나오고 확보 창은 확장 전용.
        let far = TimeRange {
            start: now + Duration::days(300),
            end: now + Duration::days(301),
        };
        assert!(propose_sync_window(&state, &far).is_some());
        let guard = state.lock().unwrap();
        let covered = guard.covered_window.expect("covered");
        assert!(covered.start <= first.start);
        assert!(covered.end >= TimeRange { start: far.start, end: far.end }.end);
    }
}
