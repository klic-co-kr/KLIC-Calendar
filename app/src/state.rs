//! 화면 일시 상태 (PRD §11.1 "Transient app state — 소유자 Dioxus").
//!
//! SQLite(영속 도메인)·settings(영속 preferences)·service(동기 상태)와
//! 달리 이 모듈의 상태는 프로세스 수명의 UI 상태다. 데이터 자체는
//! application의 [`LoadRangeResult`](application::LoadRangeResult) 읽기
//! 모델을 그대로 들고 있고, UI는 재가공(배치·라벨)만 한다(§11.2 —
//! recurrence 전개 등 금지 목록 준수).

use application::{
    Calendar, CalendarId, CategoryId, Event, EventTime, LoadRangeResult, NaiveDate,
    OccurrenceItem, Task,
};
use application::chrono::{Duration, Timelike};
// `read`/`set`은 trait 메서드라 trait을 스코프에 가져와야 한다(dioxus 0.6).
use dioxus::prelude::{ReadableExt, Signal, WritableExt};

/// 보기 종류 — §11 AppShell RouterOutlet의 뼈대 라우팅.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewKind {
    Month,
    Week,
    Day,
    Agenda,
    /// 연 뷰(oss-insights #5 — Fossify·Etar 연 뷰, rust-calendar 분기 뷰).
    Year,
    /// 분기(3개월) 뷰 — rust-calendar Quarter·Fantastical quarter view.
    Quarter,
    /// 할 일 보드(칸반 3칸: 할 일·진행 중·완료) — 일정 조회 창과 무관.
    Board,
}

impl ViewKind {
    /// 탭 표기 — 레거시 parity(§3.2): M/W/D 단축키, 아젠다는 신규(§11).
    pub fn label(self) -> &'static str {
        match self {
            ViewKind::Month => "월",
            ViewKind::Week => "주",
            ViewKind::Day => "일",
            ViewKind::Agenda => "아젠다",
            ViewKind::Year => "연",
            ViewKind::Quarter => "분기",
            ViewKind::Board => "보드",
        }
    }

    /// 탭 순서 — 월/주/일/아젠다.
    pub const TABS: [ViewKind; 7] = [
        ViewKind::Year,
        ViewKind::Quarter,
        ViewKind::Month,
        ViewKind::Week,
        ViewKind::Day,
        ViewKind::Agenda,
        ViewKind::Board,
    ];
}

/// 이벤트 생성·편집 팝오버의 폼 값(B-II). `target`은 편집 대상 원본 —
/// `None`이면 신규 생성이다. 시각 문자열은 `HH:MM`(input type=time 값)이며
/// 해석(조립)은 [`crate::viewmodel`] 순수 함수가 domain 생성자로 한다 —
/// 상태는 표기만 담는다(§11.2).
#[derive(Debug, Clone, PartialEq)]
pub struct EventDraft {
    /// 편집 대상 이벤트 — `None`이면 신규 생성.
    pub target: Option<Event>,
    pub title: String,
    /// 대표 날짜(종일의 시작일, timed의 시작 날짜).
    pub date: NaiveDate,
    /// 종일 범위의 마지막 날(포함) — 빈 셀 범위 드래그(B5) 프리필과 편집 시
    /// base 범위 보존(B-II 리뷰 HIGH)에 쓴다. `None`이면 단일일(B-II 기존
    /// 규약). timed에서는 종료 날짜(심야는 시작과 다른 날)를 담는다 —
    /// 재조립 시 `end < start` 도메인 거부를 막는 축이다. 폼에서 `date`를
    /// 바꾸면 같은 delta만큼 함께 밀어 길이를 보존한다(event_editor 규약).
    pub end_date: Option<NaiveDate>,
    pub start: String,
    pub end: String,
    pub all_day: bool,
    /// 선택 캘린더 — `None`이면 에디터가 ListCalendars 결과의 첫 행으로
    /// 채운다(v1은 로컬 기본 캘린더 1행 가정).
    pub calendar_id: Option<CalendarId>,
    /// 장소·회의 링크(자유 텍스트) — Event.location 매핑. 빈 값 = 없음.
    pub location: String,
    /// 메모(여러 줄) — Event.description 매핑. 빈 값 = 없음.
    pub description: String,
    /// 반복 선택(편집기 드롭다운). `Custom`은 편집기 프리셋으로 표현 못 하는
    /// 기존 규칙(격주·BYMONTHDAY 등) — 건드리지 않고 보존한다.
    pub repeat: RepeatChoice,
    /// 반복 종료일(포함) — None = 계속.
    pub repeat_until: Option<NaiveDate>,
    /// 일정 개별 색 — None = 캘린더 색. 원본 Preset은 고르지 않으면 그대로.
    pub color: Option<domain::EventColor>,
    /// 카테고리 배정(에디터 드롭다운). 저장은 UpdateEvent·CreateEvent에
    /// 담지 않고 별도 `SetEventCategory`로 발행한다 — 배정 전용 경로
    /// (보존 계약: 쓰기 조립이 category를 건드리지 않는다).
    pub category_id: Option<CategoryId>,
    /// 저장 대상 이벤트의 원본 배정(열릴 때 스냅샷) — 신규 생성은 None.
    /// 저장 성공 후 [`Self::category_id`]와 다를 때만 `SetEventCategory`를
    /// 발행한다(무차별 재발행 방지).
    pub original_category_id: Option<CategoryId>,
    /// D-day로 표시(사이드바 카운트다운) — 저장 시 settings `ddayEvents` 갱신.
    pub dday: bool,
    /// 끝 시각이 암묵 기본(빈 칸 클릭·C 키)이라 설정 `defaultDuration`으로
    /// 바꿔도 되는가. 끌어서 범위·자연어·편집은 false.
    pub auto_len: bool,
    /// 반복 일정의 어느 회차에서 열었는가(원본 회차 날짜) — "이 날만 삭제"(EXDATE).
    pub occurrence: Option<NaiveDate>,
    /// 할 일에서 끌어 만든 일정(타임블로킹) — 저장되면 그 할 일의 마감을 이 날로 옮긴다.
    pub from_task: Option<domain::TaskId>,
}

/// 일정 템플릿(rust-calendar·Fantastical) — 제목·길이·장소·메모·색·종일.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EventTemplate {
    pub title: String,
    #[serde(default)]
    pub minutes: u32,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub color: Option<String>,
}

/// 편집기 반복 프리셋(calendar-widget·Google 관례).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatChoice {
    None,
    Daily,
    Weekdays,
    Weekly,
    Monthly,
    Yearly,
    /// 매년 음력(생일·제사) — 로컬 캘린더 전용.
    LunarYearly,
    Custom,
}

impl RepeatChoice {
    pub const PRESETS: [RepeatChoice; 7] = [
        RepeatChoice::None,
        RepeatChoice::Daily,
        RepeatChoice::Weekdays,
        RepeatChoice::Weekly,
        RepeatChoice::Monthly,
        RepeatChoice::Yearly,
        RepeatChoice::LunarYearly,
    ];
    pub fn id(self) -> &'static str {
        match self {
            RepeatChoice::None => "none",
            RepeatChoice::Daily => "daily",
            RepeatChoice::Weekdays => "weekdays",
            RepeatChoice::Weekly => "weekly",
            RepeatChoice::Monthly => "monthly",
            RepeatChoice::Yearly => "yearly",
            RepeatChoice::LunarYearly => "lunar-yearly",
            RepeatChoice::Custom => "custom",
        }
    }
    pub fn from_id(id: &str) -> Self {
        Self::PRESETS.into_iter().chain([RepeatChoice::Custom]).find(|c| c.id() == id).unwrap_or(RepeatChoice::None)
    }
}

impl EventDraft {
    /// 빈 칸 클릭 — 해당 날짜 프리필(기본 09:00~10:00, 캘린더 미정).
    pub fn new_event(date: NaiveDate) -> Self {
        Self {
            target: None,
            title: String::new(),
            date,
            end_date: None,
            start: "09:00".to_string(),
            end: "10:00".to_string(),
            all_day: false,
            calendar_id: None,
            location: String::new(),
            description: String::new(),
            repeat: RepeatChoice::None,
            repeat_until: None,
            color: None,
            category_id: None,
            original_category_id: None,
            dday: false,
            auto_len: true,
            occurrence: None,
            from_task: None,
        }
    }

    /// 기존 이벤트 프리필 — 값의 표기(wall-clock)만 펼친다. 재해석·전개는
    /// 하지 않는다(§11.2). base의 실제 범위를 `end_date`로 반영한다(B-II 리뷰
    /// HIGH — 다일 종일의 조용한 단축·심야 timed의 `end < start` 거부 방지):
    /// 종일은 배타적 `end_exclusive`를 포함형 마지막 날로, timed는 종료의
    /// local 날짜로 채운다.
    pub fn from_event(event: &Event) -> Self {
        let (start, end, all_day, end_date) = match &event.when {
            EventTime::AllDay { start: _, end_exclusive } => (
                "09:00".to_string(),
                "10:00".to_string(),
                true,
                Some(*end_exclusive - Duration::days(1)),
            ),
            EventTime::Timed { start, end, .. } => {
                let s = start.naive_local();
                let e = end.naive_local();
                (
                    format!("{:02}:{:02}", s.hour(), s.minute()),
                    format!("{:02}:{:02}", e.hour(), e.minute()),
                    false,
                    Some(e.date()),
                )
            }
        };
        Self {
            target: Some(event.clone()),
            title: event.title.clone(),
            date: event.when.wall_start().date(),
            end_date,
            start,
            end,
            all_day,
            calendar_id: Some(event.calendar_id),
            location: event.location.as_ref().map(|l| l.display_name.clone()).unwrap_or_default(),
            description: event.description.clone().unwrap_or_default(),
            repeat: crate::viewmodel::repeat_choice_of(event.recurrence.as_ref()),
            color: event.color.clone(),
            category_id: event.category_id,
            original_category_id: event.category_id,
            dday: false, // 편집기가 열릴 때 settings로 채운다
            auto_len: false,
            occurrence: None,
            from_task: None,
            repeat_until: event.recurrence.as_ref().and_then(|r| match r.until {
                Some(domain::Until::Date(d)) => Some(d),
                Some(domain::Until::DateTime(t)) => Some(t.date_naive()),
                None => None,
            }),
        }
    }

    /// 복제(oss-insights #6 — Fantastical 템플릿·rust-calendar 템플릿 관례) —
    /// 같은 제목·시각·캘린더의 **새 일정** 초안. 원본(`target`)을 떼어
    /// 저장이 CreateEvent가 되게 하고, 제목 끝에 "(사본)"을 붙인다(이미
    /// 붙어 있으면 그대로).
    pub fn duplicate(&self) -> Self {
        let mut d = self.clone();
        d.target = None;
        d.occurrence = None;
        // 복제는 새 일정이다 — 원본 배정 스냅샷을 떼어 저장이 CreateEvent
        // 뒤 `SetEventCategory` 발행이 되게 한다(선택한 배정이 사본에 이어짐).
        d.original_category_id = None;
        if !d.title.ends_with("(사본)") {
            d.title = format!("{} (사본)", d.title.trim_end());
        }
        d
    }

    /// 빈 셀 범위 드래그(B5) — 시작~끝 종일 범위 프리필. `start`≤`end`로
    /// 정규화된 호출 계약(월 그리드 상태머신이 보장). 시각은 [`Self::new_event`]
    /// 규약을 따르되 all_day로 연다.
    pub fn new_range(start: NaiveDate, end: NaiveDate) -> Self {
        Self {
            target: None,
            title: String::new(),
            date: start,
            end_date: Some(end),
            start: "09:00".to_string(),
            end: "10:00".to_string(),
            all_day: true,
            calendar_id: None,
            location: String::new(),
            description: String::new(),
            repeat: RepeatChoice::None,
            repeat_until: None,
            color: None,
            category_id: None,
            original_category_id: None,
            dday: false,
            auto_len: false,
            occurrence: None,
            from_task: None,
        }
    }
}

/// 월 그리드 드래그 상태(B5) — 날짜 단위만(15분 스냅은 C 이후 범위 밖).
/// 운용은 [`crate::components::drag`] 상태머신이 하고, 상태는 표기만 담는다
/// (§11.2).
#[derive(Clone)]
pub enum DragState {
    /// 칩 드래그 중 — `hover_date`가 드롭 후보 날짜.
    ChipDrag { event: Event, from_date: NaiveDate, hover_date: NaiveDate },
    /// 칩 드롭 직후 — 확인 다이얼로그(§3.3 "기존→변경"). 확정 시
    /// `UpdateEvent`, 취소 시 원본 유지.
    ChipDropConfirm { event: Event, from_date: NaiveDate, to_date: NaiveDate },
    /// 빈 셀 범위 선택 중 — `anchor_date`가 시작 셀.
    RangeSelect { anchor_date: NaiveDate, hover_date: NaiveDate },
    /// 범위 드래그 종료 직후 — 이어지는 합성 클릭이 소비하는 표식.
    Consumed,
}

/// UI 설정 표기(C-1) — 레거시 29키 화이트리스트 중 C 단계가 소비하는 키만
/// 담는다(C-3에서 확장). 키 명칭은 레거시 그대로(신규 키 금지)이고, 파싱은
/// [`crate::viewmodel`] 순수 함수(`settings_from_snapshot`)가 한다 — 상태는
/// 표기만 담는다(§11.2). 기본값은 레거시 기본(`overlapThreshold` 84)과 현행
/// shell 렌더(월요일 시작·24시간 표기·light)를 보존하되, accent 기본값은
/// U0에서 #2E6BFF(KLIC 정본)로 전환했다. C-3 신규
/// 필드의 기본값은 패널 표기용이며(알림·위젯은 저장 골격 — 렌더 소비처는
/// 후속 트랙), 일반 탭 토글 3종(`showWeekend`·`showDeclined`·`showWeekNum`)
/// 도 패널 재오픈 시 값 유지(C-3 ④ 리뷰 MEDIUM)를 위해 표기 필드로 담는다 —
/// 렌더 소비처 자체는 후속 트랙이다.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsValues {
    /// 주 시작이 월요일(false면 일요일) — 레거시 `weekMon`.
    pub week_mon: bool,
    /// 24시간 표기 — 레거시 `t24`.
    pub t24: bool,
    /// 겹침 자동 전환 역치(px) — 레거시 `overlapThreshold`, 기본 84.
    pub overlap_threshold: u32,
    /// 레거시 `theme` — light | dark | system(KLIC-Todak ThemeMode). 알 수 없는
    /// 값은 theme::mode가 light로 해석한다.
    pub theme: String,
    /// 레거시 `accent` — `theme`(디자인 테마 고유색, 기본) | 프리셋 id(blue·violet…)
    /// | `#RRGGBB`(사용자 지정·구버전 저장값).
    pub accent: String,
    /// 컬러 테마 id(settings `colorTheme`, 빈 값=끔) — 전체 팔레트 덮어쓰기.
    pub color_theme: String,
    /// 글꼴 id(settings `font`, 빈 값=디자인 테마 기본 글꼴).
    pub font: String,
    /// 모서리 둥글기 px(settings `radius`, 빈 값=디자인 테마 기본) — theme::RADIUS_STEPS.
    pub radius: String,
    /// 월 보기 주 수(settings `monthWeeks`) — 6 = 달력 월, 2~5 = 앵커 주부터 N주.
    pub month_weeks: u32,
    /// 주·일 시간 칸 높이(px/시간, settings `hourHeight`) — viewmodel::HOUR_HEIGHTS.
    pub hour_height: u32,
    /// 디자인 테마(U0) — 신규 settings 키 `designTheme` **유일 신규 키**
    /// (레거시 19키 불변 — 계획 §0·보존 제약 3). 값은 `theme::DESIGN_THEMES`
    /// id("klic"·"default" 노출, "toss"·"notion"은 코드 보존·UI 숨김).
    /// 기본 "klic", 알 수 없는 값은 theme::root_css가 klic으로 폴백한다.
    pub design_theme: String,
    /// Day side-by-side 열 순서(C-2) — 캘린더 id 문자열 배열(레거시
    /// `sbsOrder`). `None`은 미설정(파싱 실패·스냅샷 부재 포함)이며 열 순서는
    /// ListCalendars 순서로 폴백한다.
    pub sbs_order: Option<Vec<String>>,
    /// 알림 사용(C-3) — 레거시 `alertsEnabled`. 발화 연결은 D 트랙 완료분과의
    /// 결합 UI로 후속이며, 패널은 저장까지만 한다.
    pub alerts_enabled: bool,
    /// 알림 사운드 식별자 — 레거시 `alertSound`.
    pub alert_sound: String,
    /// 기본 알림 시각(일정 N분 전) — 레거시 `defaultAlertMin`.
    pub default_alert_min: u32,
    /// 방해 금지 사용 — 레거시 `dndEnabled`.
    pub dnd_enabled: bool,
    /// 방해 금지 시작(`HH:MM`) — 레거시 `dndStart`.
    pub dnd_start: String,
    /// 방해 금지 종료(`HH:MM`) — 레거시 `dndEnd`.
    pub dnd_end: String,
    /// 종일 이벤트 알림 — 레거시 `allDayAlert`.
    pub all_day_alert: bool,
    /// 위젯 표기 순서 — 레거시 `widgetOrder`(위젯 창 자체는 Phase 6).
    pub widget_order: String,
    /// 위젯 접힘 — 레거시 `widgetCollapsed`.
    pub widget_collapsed: bool,
    /// 위젯 숨김 — 레거시 `widgetHidden`.
    pub widget_hidden: bool,
    /// 주말 표시 — 레거시 `showWeekend`. 월 그리드가 소비(토·일 열 제외 —
    /// 계획 legacy-migration-wiring Task 2). 주 뷰 소비는 계획상 제외 판정.
    pub show_weekend: bool,
    /// 거부됨 표시 — 레거시 `showDeclined`. 렌더 소비는 계획상 제외 판정
    /// (RSVP 상태 port 후속) — 패널 토글 값 유지만 한다.
    pub show_declined: bool,
    /// 주 번호 표시 — 레거시 `showWeekNum`. 월 그리드 좌측 ISO 주번호 열.
    pub show_week_num: bool,
    /// 스냅샷 버전 — 현재 SettingsSnapshot에는 버전 필드가 없어(C-2 판정)
    /// 항상 `None`(마지막-쓰기-승리, UpdateSettingsInput 계약)을 유지한다.
    /// 스냅샷 버전 경로가 생기면 Some 전환한다.
    pub expected_version: Option<i64>,
    /// 커맨드 팔레트 모듈(계획 command-palette — 모듈 토글). false면
    /// Ctrl+K·검색 박스 전체 비활성. settings 키 `modulePalette`.
    pub palette_enabled: bool,
    /// 타임블로킹 모듈(계획 time-blocking). false면 할 일 드래그 비활성.
    /// settings 키 `moduleBlocking`.
    pub blocking_enabled: bool,
    /// 시간 통계 모듈(계획 time-insights). false면 통계 탭 숨김.
    /// settings 키 `moduleInsights`.
    pub insights_enabled: bool,
    /// 사용자 배율(창 크기 자동 배율에 곱한다) — settings 키 `uiZoom`, 기본 1.0.
    pub ui_zoom: f64,
    /// 음력 표시 — settings 키 `showLunar`, 기본 false(옵션).
    pub show_lunar: bool,
    /// 24절기 표시 — settings 키 `showSolarTerms`, 기본 false(옵션).
    pub show_solar_terms: bool,
    /// 한국 공휴일(대체공휴일 포함) 표시 — settings 키 `showHolidaysKr`, 기본 true.
    pub show_holidays_kr: bool,
    /// 위젯 평소 불투명도(0.2~1.0) — settings 키 `widgetOpacity`, 기본 0.9.
    pub widget_opacity: f64,
    /// 위젯 호버 시 불투명도 — settings 키 `widgetHoverOpacity`, 기본 1.0.
    pub widget_hover_opacity: f64,
    /// 위젯 항상 위 — settings 키 `widgetOnTop`, 기본 false.
    pub widget_on_top: bool,
    /// 위젯 클릭 통과(고스트) — settings 키 `widgetClickThrough`, 기본 false.
    pub widget_click_through: bool,
    /// 배경만 투명(글자 선명, Deskcal 관례) — settings 키 `widgetBgOnly`, 기본 true.
    /// macOS 전용(투명 창). Windows는 창 알파 경로 유지.
    pub widget_bg_only: bool,
    /// 본체 창 불투명도(0.2~1.0) — settings 키 `appOpacity`, 기본 1.0.
    pub app_opacity: f64,
    /// 본체 배경만 투명(글자·팝오버 선명) — `appBgOnly`, 기본 true(mac).
    pub app_bg_only: bool,
    /// 본체 마우스 올리면 선명하게 — `appHoverReveal`, 기본 true.
    pub app_hover_reveal: bool,
    /// D-day로 표시할 일정 id 목록 — settings 키 `ddayEvents`(문자열 배열).
    pub dday_events: Vec<String>,
    /// 집중 기록(settings `focusLog`) — (날짜 "YYYY-MM-DD", 분). 최근 200건.
    pub focus_log: Vec<(String, u32)>,
    /// 캘린더 세트 3칸(settings `calendarSets`) — 각 칸 = 보이게 할 캘린더 id 목록(빈 칸 = 미저장).
    pub calendar_sets: Vec<Vec<String>>,
    /// 전역 빠른 추가(settings `globalQuickAdd`, 기본 켬) — 어느 앱에서든 Ctrl+Alt+Space.
    pub global_quick_add: bool,
    /// 위젯에 보일 캘린더 id(settings `widgetCalendars`) — 빈 값 = 본체 표시 상태를 따름.
    pub widget_calendars: Vec<String>,
    /// 새 일정 기본 길이(분) — `defaultDuration`, 기본 60.
    pub default_duration: u32,
    /// 일정 템플릿 — settings 키 `eventTemplates`(JSON 배열).
    pub templates: Vec<EventTemplate>,
    /// `eventTemplates` 키가 저장돼 있는가 — 없으면 예시 템플릿을 보여 준다.
    pub templates_set: bool,
    /// 빈 칸에서 새 일정 여는 방식 — `newEventOn`: "double"(기본) | "single".
    pub new_event_single: bool,
    /// 근무 시간(`HH:MM`) — `workStart`·`workEnd`, 기본 09:00–18:00. 빈 시간
    /// 복사·시간 그리드 음영이 쓴다.
    pub work_start: String,
    pub work_end: String,
    /// 근무 외 시간 음영(shady·gcal-work-hours) — `workShade`, 기본 true.
    pub work_shade: bool,
    /// 보조 시간대(IANA, 빈 값=끔) — settings 키 `secondaryTz`. 주·일 거터 2열.
    pub secondary_tz: String,
    /// 생활 캘린더 오버레이 — 납기 칩 표시 — settings 키 `lifeCalBills`, 기본 true.
    pub life_cal_bills: bool,
    /// 생활 캘린더 오버레이 — 구독 칩 표시 — settings 키 `lifeCalSubs`, 기본 true.
    pub life_cal_subs: bool,
    /// 생활 캘린더 오버레이 — 생일 칩 표시 — settings 키 `lifeCalBirthdays`, 기본 true.
    pub life_cal_birthdays: bool,
}

impl Default for SettingsValues {
    fn default() -> Self {
        Self {
            week_mon: true,
            t24: true,
            overlap_threshold: 84,
            theme: "light".to_string(),
            // 단일 출처(적대검토 #9) — 리터럴 재입력 금지, theme 상수 참조.
            accent: crate::theme::DEFAULT_ACCENT.to_string(),
            color_theme: String::new(),
            font: String::new(),
            radius: String::new(),
            month_weeks: 6,
            hour_height: crate::viewmodel::DEFAULT_HOUR_PX,
            design_theme: crate::theme::DEFAULT_DESIGN_THEME.to_string(),
            sbs_order: None,
            alerts_enabled: true,
            alert_sound: "default".to_string(),
            default_alert_min: 10,
            dnd_enabled: false,
            dnd_start: "22:00".to_string(),
            dnd_end: "08:00".to_string(),
            all_day_alert: true,
            widget_order: String::new(),
            widget_collapsed: false,
            widget_hidden: false,
            show_weekend: true,
            show_declined: false,
            show_week_num: false,
            expected_version: None,
            palette_enabled: true,
            blocking_enabled: true,
            insights_enabled: true,
            ui_zoom: 1.0,
            show_lunar: false,
            show_solar_terms: false,
            show_holidays_kr: true,
            widget_opacity: 0.9,
            widget_hover_opacity: 1.0,
            widget_on_top: false,
            widget_click_through: false,
            widget_bg_only: true,
            app_opacity: 1.0,
            app_bg_only: true,
            app_hover_reveal: true,
            dday_events: Vec::new(),
            focus_log: Vec::new(),
            calendar_sets: Vec::new(),
            global_quick_add: true,
            widget_calendars: Vec::new(),
            default_duration: 60,
            templates: Vec::new(),
            templates_set: false,
            new_event_single: false,
            work_start: "09:00".to_string(),
            work_end: "18:00".to_string(),
            work_shade: true,
            secondary_tz: String::new(),
            life_cal_bills: true,
            life_cal_subs: true,
            life_cal_birthdays: true,
        }
    }
}

/// 타임블로킹 드래그 상태(계획 time-blocking) — B5 칩 드래그
/// (`DragState`/drag.rs)와 **독립**이다: drag.rs 공개 6함수·전이는
/// 불변(보존 1 — 파일 무접촉), 할 일 드래그는 이 신호만으로 다룬다.
#[derive(Debug, Clone, PartialEq)]
pub enum TaskDrag {
    /// 할 일 행을 붙잡는 중. `hover`는 시간 그리드 위 미리보기 자리(날짜, 시작 분) —
    /// 30분 스냅이 바뀔 때만 갱신한다. 월 칸 위는 CSS `:hover`가 강조한다.
    Active { id: domain::TaskId, title: String, hover: Option<(NaiveDate, u32)> },
}

/// 생활 캘린더 오버레이 토글(스펙 §7) — 캘린더 그리드에 납기·구독·생일 합성
/// 칩을 얹을지. settings `lifeCalBills`/`lifeCalSubs`/`lifeCalBirthdays`
/// (기본 true)의 메모리 캐시 — 하이드레이트(`views::register_settings_hydrate`)
/// 가 초기값을 넣고 토글은 이 신호를 즉시 반영해 캘린더가 곧장 다시 그려지게
/// 한다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LifeCalToggles {
    pub bills: bool,
    pub subs: bool,
    pub birthdays: bool,
}

impl Default for LifeCalToggles {
    fn default() -> Self {
        Self { bills: true, subs: true, birthdays: true }
    }
}

/// 생활 대시보드 앵커 팝오버가 열린 대상 — 추가 4종(섹션 + 버튼)과 행 편집
/// 2종(구독·경조사). `ui.editor`와 같은 transient 계약: 바깥 누름(views app
/// 루트 onmousedown)·Esc 체인·제출 성공이 `None`으로 닫는다. 위치는 마운트
/// 시점 `last_pointer`(editor·drag-confirm와 같은 앵커 관례)로 잡는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifePop {
    /// 납기 추가 폼.
    Bill,
    /// 구독 추가 흐름(프리셋 2단 / 직접 입력).
    Sub,
    /// 인물 추가 폼.
    Person,
    /// 경조사 기록 폼.
    Occasion,
    /// 구독 행 편집(금액·주기·기준일) — 앵커는 해당 행.
    EditSub(domain::SubscriptionId),
    /// 경조사 행 편집(금액·종류·날짜·메모) — 앵커는 해당 행.
    EditOcc(domain::OccasionId),
    /// 구독 결제 기록 폼(실결제액 입력) — 앵커는 결제 버튼.
    PaySub(domain::SubscriptionId),
    /// 구독 결제 이력 목록(읽기 전용) — 앵커는 이력 버튼.
    SubHistory(domain::SubscriptionId),
    /// 납기 완납 실납부액 입력 — 앵커는 완납 체크박스. 건너뛰기는 None.
    PayBill(domain::BillId),
    /// 체크인 메모 폼(프리셋 통화·만남·문자 + 자유 텍스트) — 앵커는 체크인 버튼.
    Checkin(domain::PersonId),
    /// 인물 생일 편집(날짜 입력, 비우면 None) — 앵커는 생일 배지·생일 버튼.
    EditPerson(domain::PersonId),
    /// 인물 상세(v16) — 추가 기념일·선물 기록·메모. 앵커는 행의 상세 버튼.
    PersonDetail(domain::PersonId),
    /// 저축 목표 추가 폼(이름·목표액).
    Saving,
    /// 저축 입출금 폼 — `neg`가 참이면 출금(음수 델타). 앵커는 +/− 버튼.
    SavingAmount { id: domain::SavingGoalId, neg: bool },
    /// 저축 납입 폼(v16 기여 로그 — 입금/출금 세그·기여일 선택). 앵커는 납입 버튼.
    SavingContrib(domain::SavingGoalId),
    /// 구독 일시중지 폼(재개 예정일 입력 — Some 필수) — 앵커는 일시중지 버튼.
    PauseSub(domain::SubscriptionId),
    /// 사람별 체크인 로그(읽기 전용, 최신순) — 앵커는 행의 기록 버튼.
    CheckinLog(domain::PersonId),
    /// 생활 가져오기 확정(v15) — payload는 `ui.life_import`에 있다(열거형은
    /// Copy라 String을 못 담는다). 앵커는 가져오기 버튼.
    ImportConfirm,
    /// 생활 CSV 가져오기 확정(3차 3b) — 역파싱 산출은 `ui.life_import_csv`에
    /// 있다. 앵커는 CSV 가져오기 버튼.
    ImportCsvConfirm,
}

/// 생활 가져오기 확정 대기 — 선택한 파일의 JSON 원문. `name`은 확인 문구
/// 표시용 파일명(경로 없이).
#[derive(Debug, Clone, PartialEq)]
pub struct LifeImportPending {
    pub name: String,
    pub payload: String,
}

/// 생활 CSV 가져오기 확정 대기(3차 3b) — 선택한 파일명과 역파싱 산출
/// ([`crate::life_import::parse_life_csv`]). CSV는 파일 선택 시점에 파싱해
/// 요약(적용 예정·건너뜀·수식 의심·기록 구역)을 확인 팝오버에 보여준다 —
/// 원문은 여기에 담지 않는다(파일이 아니라 커맨드 계획이 곧 입력이다 —
/// CLAUDE.md 규칙 6).
#[derive(Debug, Clone, PartialEq)]
pub struct LifeImportCsvPending {
    pub name: String,
    pub plan: crate::life_import::CsvImportPlan,
}

/// UI 신호 묶음 — component 간 공유는 dioxus context로 한다.
/// `Signal`이 Copy이므로 이 구조체도 Copy — 여러 onclick 클로저가 각자
/// 복사본을 capture한다(0.6 `Writable::set`은 `&mut self`라 capture
/// 원본 바인딩은 `let mut`로 선언해야 한다).
#[derive(Clone, Copy)]
pub struct UiState {
    pub view: Signal<ViewKind>,
    pub anchor: Signal<NaiveDate>,
    /// 현재 뷰포트의 읽기 모델 — `None`은 아직 로드 전.
    pub items: Signal<Option<LoadRangeResult>>,
    /// 상세 팝오버에 열린 회차(읽기 전용, 편집은 Phase 5).
    pub selected: Signal<Option<OccurrenceItem>>,
    /// 생성·편집 팝오버(B-II) — `None`은 닫힘.
    pub editor: Signal<Option<EventDraft>>,
    /// 할 일 패널(B-II) — ListTasks 결과(port 계약 순, 재정렬 금지).
    pub tasks: Signal<Vec<Task>>,
    /// dispatch 실패 배너(§27 AppError — UI가 받는 유일한 오류 타입).
    pub error: Signal<Option<String>>,
    /// 쓰기 성공 톤 — dispatch_write가 성공마다 올리는 단조 카운터.
    /// 쓰기 후 재로드 판정(B-II 이후 effect 구독)의 근거다.
    pub version: Signal<u64>,
    /// 월 그리드 드래그(B5) — `None`은 드래그 없음.
    pub drag: Signal<Option<DragState>>,
    /// 설정 스냅샷(C-1) — `None`은 하이드레이트 전(기본값 렌더). 읽기 전용
    /// 표기이며 쓰기는 hydrate effect(`crate::views::register_settings_hydrate`)
    /// 의 `ReadSettings` dispatch 결과뿐이다. 예외는 Day sbs 열 이동(C-2)의
    /// `sbsOrder` 쓰기 성공 시의 로컬 반영이다.
    pub settings: Signal<Option<SettingsValues>>,
    /// 캘린더 목록(C-2) — ListCalendars 결과(port 계약 순, 재정렬 금지).
    /// Day sbs 열 순서 폴백·열 헤더(캘린더명·색·provider)의 근거다.
    pub calendars: Signal<Vec<Calendar>>,
    /// 설정 패널 개폐(C-3) — `true`면 모달 오버레이를 렌더한다. 닫기는
    /// 패널 버튼·Esc 체인(말단)이 담당한다.
    pub settings_open: Signal<bool>,
    /// 검색 박스(U2) — `None`은 닫힘, `Some(query)`는 열림+현재 쿼리.
    /// 열림은 Ctrl+K(register_keyboard), 닫힘은 Esc 체인 첫 순위·오버레이
    /// 클릭이다. v1은 로드 창 클라이언트 필터(계획 §2 #2).
    pub search: Signal<Option<String>>,
    /// 사이드바 접기(U2 부록 — 토글러). `true`면 Sidebar를 렌더하지
    /// 않는다(렌더 게이트 — 상태는 세션 한정, 영속 키 아님).
    pub sidebar_collapsed: Signal<bool>,
    /// 창 크기 적응(리사이즈) — 좁은 창(CSS 폭 < NARROW_CSS_WIDTH)이면
    /// 사이드바는 서랍(오버레이)이 되고 `drawer_open`이 표시를 정한다.
    pub narrow: Signal<bool>,
    pub drawer_open: Signal<bool>,
    /// 월 셀당 보이는 lane 수 — 창 높이에 맞춰 산출(viewmodel::month_lanes_for).
    pub month_lanes: Signal<usize>,
    /// 현재 웹뷰 배율(1.0 = 100%) — 상태바 표시.
    pub ui_scale: Signal<f64>,
    /// 단축키 도움말 오버레이(? 키·상태바 ? 버튼).
    pub help_open: Signal<bool>,
    /// AI 패널(우측) 열림.
    pub ai_open: Signal<bool>,
    /// 노트 집중 모드 — 방해 요소(레일·사이드바·AI 패널) 숨김(V14).
    pub focus_mode: Signal<bool>,
    /// 설정 열 때 초기 탭(설정→AI 등 외부 열기). None이면 첫 탭.
    pub settings_tab: Signal<Option<usize>>,
    /// 일정 호버 상세 카드 — (회차, 포인터 CSS 좌표). 클릭은 편집기로 간다.
    pub hover: Signal<Option<(OccurrenceItem, f64, f64)>>,
    /// 미니 월력 앵커(U3) — 본 그리드 앵커와 **독립**(무간섭 계약 — 계획
    /// §3 U3 "미니 이동이 본 그리드와 무간섭"). 미니 셀 클릭만 본 앵커를
    /// 옮긴다. 데이터는 ui.items 스냅샷 재사용 — 별도 LoadRange 발행 없음
    /// (LOAD_GENERATION 무접촉).
    pub mini_anchor: Signal<NaiveDate>,
    /// 카테고리 목록(v9 — 시작 시 ListCategories로 로드, CRUD 후 갱신).
    pub categories: Signal<Vec<application::Category>>,
    /// 카테고리 필터(렌더 게이트·세션 한정) — 빈 집합 전체.
    pub category_filter: Signal<std::collections::HashSet<application::CategoryId>>,
    /// 카테고리 편집 모달 — None=닫힘, Some(None)=신규, Some(Some(id))=기존 편집.
    pub category_modal: Signal<Option<Option<application::CategoryId>>>,
    /// 텍스트 입력 포커스 여부(폴리싱 큐 §8.7 — C-3 리뷰 MEDIUM 2).
    /// `true` 동안 전역 뷰 단축키(M/W/D/A·T·←/→)를 억제한다 — 입력
    /// 도중 뷰가 전환되는 오작동 방지. Esc 체인은 유지(패널 닫기 허용).
    pub input_focused: Signal<bool>,
    /// 타임블로킹 드래그(계획 time-blocking) — `None`은 드래그 없음.
    /// drag.rs와 무관한 독립 상태(위 enum 문서).
    pub task_drag: Signal<Option<TaskDrag>>,
    /// 주·일 시간 그리드 드래그(계획 oss-calendar-insights #1·#2) — 범위 생성·
    /// 블록 이동·하단 리사이즈. `None`은 드래그 없음.
    pub grid_drag: Signal<Option<GridDrag>>,
    /// 정보 알림 한 줄(빈 시간 복사 완료 등) — 닫기 전까지 유지.
    pub notice: Signal<Option<String>>,
    /// 마지막 포인터 누름 위치(client 좌표)와 시각 — 편집기 팝오버를 클릭
    /// 지점 옆에 띄우는 기준. 키보드로 연 편집기는 오래된 값이라 무시한다.
    pub last_pointer: Signal<Option<(f64, f64, std::time::Instant)>>,
    /// 본체 창 위 커서 여부(hover-reveal).
    pub app_hovered: Signal<bool>,
    /// 상태바 빠른 추가 메뉴 열림.
    pub quick_menu: Signal<bool>,
    /// 직전 빈 칸 클릭(날짜·분·시각) — 더블클릭 판정용.
    pub last_blank_click: Signal<Option<(NaiveDate, u32, std::time::Instant)>>,
    /// 집중 타이머(eventpomo·RustCal·Bubo 포모도로) — 세션 한정, 영속 없음.
    pub focus: Signal<Option<FocusSession>>,
    /// 방금 저장한 일정의 날짜(timeless "clicked-day" 강조) — 셀/열이 잠깐 빛난다.
    pub flash_date: Signal<Option<NaiveDate>>,
    /// 창 CSS 높이(배율 반영) — N주 월 보기의 lane 수 산출.
    pub css_height: Signal<f64>,
    /// 열린 노트(업무일지·회의 노트) 패널 — `None`은 닫힘.
    pub note: Signal<Option<crate::notes::NoteTarget>>,
    /// 보이는 범위의 노트 존재 표시(점·📝).
    pub note_marks: Signal<crate::notes::NoteMarks>,
    /// 열린 이슈 허브 — `None`은 닫힘.
    pub issue: Signal<Option<crate::issues::IssueRef>>,
    /// 창 전체 모드.
    pub app_mode: Signal<AppMode>,
    /// 생활 대시보드 데이터 — LoadLife 결과 스냅샷(`None` = 미로드). 진입·쓰기 후
    /// `notes::reload_life`가 직접 재조회해 채운다(version bump와 무관).
    pub life: Signal<Option<application::LoadLifeResult>>,
    /// 생활 캘린더 오버레이 토글 캐시 — settings 하이드레이트가 초기값을 넣고
    /// 토글(`views::set_life_cal_toggles`)이 즉시 반영한다([`LifeCalToggles`]).
    pub life_cal: Signal<LifeCalToggles>,
    /// 생활 대시보드 앵커 팝오버 — `None`은 닫힘([`LifePop`]).
    pub life_pop: Signal<Option<LifePop>>,
    /// 생활 가져오기 확정 대기(v15) — 파일 선택 후 확인 팝오버
    /// ([`LifePop::ImportConfirm`])가 열려 있는 동안만 `Some`. 확인·취소가
    /// 되돌린다.
    pub life_import: Signal<Option<LifeImportPending>>,
    /// 생활 CSV 가져오기 확정 대기(3차 3b) — CSV는 선택 시점에 역파싱해 두고
    /// 확인 팝오버([`LifePop::ImportCsvConfirm`])의 요약·발행이 쓴다. JSON과
    /// 같은 transient 계약 — 확인·취소가 되돌린다.
    pub life_import_csv: Signal<Option<LifeImportCsvPending>>,
    /// 인물 아바타 리비전 — 사진 저장·삭제 성공 시에만 +1. 아바타 행이 구독해
    /// img src의 `?v=`가 바뀌며 재렌더·캐시 무효화가 함께 일어난다.
    pub life_avatar_ver: Signal<u64>,
    /// Life에서 ⌘⇧M으로 돌아갈 직전 캘린더/노트 모드(기본 Calendar) — 마지막으로
    /// 머문 비(非)Life 모드를 기록한다.
    pub last_cal_note: Signal<AppMode>,
    /// IME 조합 중(편집기 브리지·입력 요소의 composition 이벤트) — 네이티브 키 라우팅이 전부 무시.
    pub composing: Signal<bool>,
    /// CodeMirror 편집기 포커스 — Esc는 브리지 `escape`로만 처리.
    pub rich_focused: Signal<bool>,
    /// 메모 워크스페이스 탭.
    pub note_tabs: Signal<crate::note_tabs::TabSet>,
    /// 열린 노트 문서(탭 + 모달) — 자동 저장·종료 확정의 단일 출처.
    pub note_docs: Signal<std::collections::HashMap<application::NoteId, crate::note_tabs::TabDoc>>,
    /// 워크스페이스로 보내는 키 명령(일련번호, 동작).
    pub note_cmd: Signal<Option<(u64, crate::key_route::NoteAction)>>,
    /// 상태바 메모 저장 표시.
    pub note_badge: Signal<NoteBadge>,
    /// 노트 목록 리비전 — 저장·고정·삭제 성공 시에만 +1. 사이드바 목록 memo가 구독(Q9).
    pub note_rev: Signal<u64>,
    /// 워크스페이스 분류 필터(폴더 1 + 태그 1, 교집합) — 세션 한정, 영속 안 함(스펙 §3).
    pub note_filter: Signal<application::NoteFilter>,
    /// 분류 리비전 — 폴더·태그 명령 성공 시에만 +1. 편집기 머리줄 memo가 구독.
    pub note_org_rev: Signal<u64>,
    /// 노트 모달 확정·닫기 요청.
    pub note_close: Signal<Option<AfterClose>>,
    /// 닫은 탭 스택(최근 순) — ⌘⇧T 복원용. 세션 한정.
    pub closed_tabs: Signal<Vec<application::NoteId>>,
}

/// 창 전체 모드 — 캘린더 / 메모 워크스페이스 / 생활. 영속하지 않음(항상 캘린더로 부팅).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppMode {
    #[default]
    Calendar,
    Notes,
    Life,
}

/// 상태바 메모 저장 표시.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum NoteBadge {
    #[default]
    Idle,
    Saving,
    Saved,
    Failed(String),
}

/// 노트 모달 닫기 요청 후 할 일.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterClose {
    Nothing,
    /// 메모 모드로 전환하고(있으면) 이 노트를 탭으로 연다.
    SwitchToNotes(Option<application::NoteId>),
}

/// 집중 세션 — 끝나는 절대 시각을 들고 있어 창이 잠들었다 깨도 남은 시간이 맞다.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusSession {
    /// 표시 라벨("집중" 또는 일정 제목).
    pub label: String,
    pub started: application::chrono::DateTime<application::chrono::Utc>,
    pub ends: application::chrono::DateTime<application::chrono::Utc>,
}

/// 시간 그리드 드래그 — 분은 열 자정 기준(0..=1440), 15분 스냅.
#[derive(Clone, PartialEq)]
pub enum GridDrag {
    /// 빈 시간 누름 → 끌어서 범위 지정. `anchor_min`=누른 지점.
    Create { date: NaiveDate, anchor_min: u32, cur_min: u32 },
    /// 블록 잡고 이동. `grab_min`=블록 시작에서 잡은 지점까지 분.
    /// `moved`=실제로 움직였는지(아니면 놓아도 클릭 → 상세).
    Move {
        item: OccurrenceItem,
        from_date: NaiveDate,
        from_start_min: u32,
        duration_min: u32,
        grab_min: u32,
        cur_date: NaiveDate,
        cur_start_min: u32,
        moved: bool,
    },
    /// 블록 하단 손잡이 → 끝 시각 조정.
    Resize { item: OccurrenceItem, date: NaiveDate, start_min: u32, cur_end_min: u32 },
}

impl UiState {
    /// 오늘 앵커로 시작한다(§11.1 — selected date는 transient).
    pub fn new(today: NaiveDate) -> Self {
        Self {
            view: Signal::new(ViewKind::Month),
            anchor: Signal::new(today),
            items: Signal::new(None),
            selected: Signal::new(None),
            editor: Signal::new(None),
            tasks: Signal::new(Vec::new()),
            error: Signal::new(None),
            version: Signal::new(0u64),
            drag: Signal::new(None),
            settings: Signal::new(None),
            calendars: Signal::new(Vec::new()),
            settings_open: Signal::new(false),
            search: Signal::new(None),
            sidebar_collapsed: Signal::new(false),
            narrow: Signal::new(false),
            drawer_open: Signal::new(false),
            month_lanes: Signal::new(crate::viewmodel::MONTH_VISIBLE_LANES),
            ui_scale: Signal::new(1.0),
            help_open: Signal::new(false),
            ai_open: Signal::new(false),
            focus_mode: Signal::new(false),
            settings_tab: Signal::new(None),
            hover: Signal::new(None),
            mini_anchor: Signal::new(today),
            categories: Signal::new(Vec::new()),
            category_filter: Signal::new(std::collections::HashSet::new()),
            category_modal: Signal::new(None),
            input_focused: Signal::new(false),
            task_drag: Signal::new(None),
            grid_drag: Signal::new(None),
            notice: Signal::new(None),
            last_pointer: Signal::new(None),
            app_hovered: Signal::new(true),
            quick_menu: Signal::new(false),
            last_blank_click: Signal::new(None),
            focus: Signal::new(None),
            flash_date: Signal::new(None),
            css_height: Signal::new(820.0),
            note: Signal::new(None),
            note_marks: Signal::new(Default::default()),
            issue: Signal::new(None),
            app_mode: Signal::new(AppMode::default()),
            life: Signal::new(None),
            life_cal: Signal::new(LifeCalToggles::default()),
            life_pop: Signal::new(None),
            life_import: Signal::new(None),
            life_import_csv: Signal::new(None),
            life_avatar_ver: Signal::new(0u64),
            last_cal_note: Signal::new(AppMode::Calendar),
            composing: Signal::new(false),
            rich_focused: Signal::new(false),
            note_tabs: Signal::new(Default::default()),
            note_docs: Signal::new(Default::default()),
            note_cmd: Signal::new(None),
            note_badge: Signal::new(Default::default()),
            note_rev: Signal::new(0u64),
            note_filter: Signal::new(Default::default()),
            note_org_rev: Signal::new(0u64),
            note_close: Signal::new(None),
            closed_tabs: Signal::new(Vec::new()),
        }
    }

    /// IME 조합 신호 갱신 — 값이 같으면 쓰지 않는다(불필요한 재렌더 방지).
    pub fn set_composing(&self, v: bool) {
        // 언마운트 경합(blur·drop)에서 드롭된 시그널이면 조용히 무시 — set_input_focused와 같은 이유.
        let mut sig = self.composing;
        if sig.try_peek().is_ok_and(|cur| *cur != v) {
            let _ = sig.try_write().map(|mut guard| *guard = v);
        }
    }

    /// 분류 리비전 +1.
    pub fn bump_org_rev(&self) {
        let mut sig = self.note_org_rev;
        let n = *sig.peek() + 1;
        sig.set(n);
    }

    /// 노트 목록 리비전 +1.
    pub fn bump_note_rev(&self) {
        let mut sig = self.note_rev;
        let n = *sig.peek() + 1;
        sig.set(n);
    }

    /// 포커스 게이트 갱신 — 언마운트 경합(창 닫힘 직후 blur 등)에서 시그널이
    /// 이미 드롭됐으면 조용히 무시한다. `Signal::set`은 드롭된 값에 패닉하고
    /// 패닉이 중첩되면 프로세스가 abort된다(실측 2026-09-10 — event_editor
    /// onfocus ValueDropped → fatal error 5). 이벤트 핸들러 경유 갱신은
    /// 전부 이 안전 경로를 쓴다.
    pub fn set_input_focused(&self, v: bool) {
        let mut sig = self.input_focused;
        let _ = sig.try_write().map(|mut guard| *guard = v);
        // IME 조합은 입력 포커스보다 오래 살 수 없다 — 포커스를 해제하면 조합 신호도 함께 내린다
        // (입력이 자기 키 핸들러 안에서 언마운트돼 blur·compositionend가 오지 않는 경로 대비).
        if !v {
            self.set_composing(false);
        }
    }

    /// ←/→ — 보기 단위 이동(월=1개월, 주=7일, 일=1일, 아젠다=1개월).
    pub fn shift(&mut self, dir: i64) {
        let view = *self.view.read();
        let anchor = *self.anchor.read();
        let weeks = self.settings.read().as_ref().map_or(6, |s| crate::viewmodel::clamp_month_weeks(s.month_weeks));
        if view == ViewKind::Month && weeks < 6 {
            // N주 보기 — N주씩 이동(Killendar 월 확대).
            self.anchor.set(anchor + application::chrono::Duration::days(7 * weeks as i64 * dir));
            return;
        }
        self.anchor.set(crate::viewmodel::shift_anchor(view, anchor, dir));
    }

    /// T — 오늘로 이동.
    pub fn go_today(&mut self) {
        let tz = crate::context::ctx().view_tz.clone();
        self.anchor.set(crate::viewmodel::today(&tz));
    }
}

#[cfg(test)]
mod duplicate_tests {
    use super::*;

    #[test]
    fn duplicate_detaches_target_and_marks_title() {
        let mut d = EventDraft::new_event(NaiveDate::from_ymd_opt(2026, 9, 16).unwrap());
        d.title = "회의".into();
        d.start = "10:00".into();
        let c = d.duplicate();
        assert!(c.target.is_none());
        assert_eq!((c.title.as_str(), c.start.as_str(), c.date), ("회의 (사본)", "10:00", d.date));
        assert_eq!(c.duplicate().title, "회의 (사본)", "두 번 복제해도 접미 1개");
    }
}
