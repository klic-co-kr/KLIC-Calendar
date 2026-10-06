//! 검색 박스 (U2 — 계획 §2 #2 · search-events · command-palette · natural-input).
//!
//! 저장소 전체 제목 검색(`AppCommand::SearchEvents`, 계획 2026-09-10
//! search-events) + 명령 팔레트 + 자연어 일정 프리뷰. 열림은 Ctrl+K(register_keyboard F8),
//! 닫힘은 Esc 체인 첫 순위 또는 오버레이 클릭. 결과 클릭은 상세
//! 팝오버(`ui.selected`)로 연다.
//!
//! 키보드 게이트: 검색 열림 중 전역 뷰 단축키(M/W/D/A·←/→)는
//! register_keyboard가 억제한다 — 쿼리 입력이 뷰를 전환하는 오작동 방지.

#![allow(non_snake_case)]

use crate::state::{UiState, ViewKind};
use crate::viewmodel::{self, PaletteCommand};
use dioxus::prelude::*;

/// 팔레트 명령 실행(계획 command-palette Task 2) — 전부 기존 UiState
/// 신호·dispatch 경로. 신그 단축키·command 없음(보존 7).
fn run_command(ui: &mut UiState, cmd: PaletteCommand) {
    match cmd {
        PaletteCommand::ViewMonth => ui.view.set(ViewKind::Month),
        PaletteCommand::ViewWeek => ui.view.set(ViewKind::Week),
        PaletteCommand::ViewDay => ui.view.set(ViewKind::Day),
        PaletteCommand::ViewAgenda => ui.view.set(ViewKind::Agenda),
        PaletteCommand::ViewYear => ui.view.set(ViewKind::Year),
        PaletteCommand::ViewQuarter => ui.view.set(ViewKind::Quarter),
        PaletteCommand::GoToday => ui.go_today(),
        PaletteCommand::WeeklyReport => {
            let d = *ui.anchor.read();
            crate::notes::open_weekly(ui, d);
        }
        PaletteCommand::DailyNote => {
            let d = *ui.anchor.read();
            crate::notes::open_daily(ui, d);
        }
        PaletteCommand::OpenSettings => ui.settings_open.set(true),
        PaletteCommand::ToggleSidebar => {
            let next = !*ui.sidebar_collapsed.read();
            ui.sidebar_collapsed.set(next);
        }
        PaletteCommand::CopyFreeTime => copy_free_time(ui),
        PaletteCommand::ExportIcs => export_ics(ui),
        PaletteCommand::ImportIcs => {
            ui.search.set(None);
            match crate::external::pick_ics_file() {
                Ok(Some(path)) => import_ics_file(ui, &path),
                Ok(None) => {} // 취소
                Err(e) => ui.error.set(Some(format!("파일 선택 실패: {e}"))),
            }
        }
        PaletteCommand::ThemeKlic | PaletteCommand::ThemeDefault | PaletteCommand::ThemeToss | PaletteCommand::ThemeNotion => {
            // 테마 탭 디자인 카드와 같은 경로(컬러 테마 해제·글꼴 테마 기본).
            let id: &str = match cmd {
                PaletteCommand::ThemeKlic => "klic",
                PaletteCommand::ThemeToss => "toss",
                PaletteCommand::ThemeNotion => "notion",
                _ => "default",
            };
            crate::views::set_design_theme(ui, id);
        }
        PaletteCommand::ToggleDark => crate::views::toggle_dark(ui),
        PaletteCommand::ExportCsv => export_csv(ui),
        PaletteCommand::ExportMonthHtml => export_month_html(ui),
        PaletteCommand::Focus25 | PaletteCommand::Focus50 => {
            let min = if matches!(cmd, PaletteCommand::Focus25) { 25 } else { 50 };
            let now = application::chrono::Utc::now();
            ui.focus.set(Some(crate::state::FocusSession {
                label: "집중".into(),
                started: now,
                ends: now + application::chrono::Duration::minutes(min),
            }));
            crate::context::log(&format!("FOCUS_START min={min}"));
        }
        PaletteCommand::FocusCurrentEvent => {
            let now = application::chrono::Utc::now();
            let items = ui.items.read().clone().map(|r| r.items).unwrap_or_default();
            let visible = viewmodel::filter_visible_calendars(items, &ui.calendars.read());
            match viewmodel::focus_for_ongoing(&visible, now) {
                Some(f) => {
                    crate::context::log(&format!("FOCUS_START event={}", f.label));
                    ui.focus.set(Some(f));
                }
                None => ui.notice.set(Some("지금 진행 중인 시간 일정이 없습니다.".into())),
            }
        }
        PaletteCommand::FocusStop => ui.focus.set(None),
        PaletteCommand::SaveSet(n) => crate::components::calendar_list::save_set(ui, n),
        PaletteCommand::ApplySet(n) => crate::components::calendar_list::apply_set(ui, n),
        PaletteCommand::CheckWeek => {
            use application::chrono::Duration;
            let tz = crate::context::ctx().view_tz.clone();
            let today = viewmodel::today(&tz);
            let week_mon = ui.settings.read().as_ref().is_none_or(|s| s.week_mon);
            let start = viewmodel::week_start_on(today, week_mon);
            if let Some(items) = visible_occurrences(ui, start, start + Duration::days(7)) {
                let from = tz.resolve_wall_clock(start.and_hms_opt(0, 0, 0).expect("자정")).with_timezone(&application::chrono::Utc);
                let checks = viewmodel::schedule_checks(&items, from, from + Duration::days(7), 5);
                crate::context::log(&format!("CHECK_WEEK overlaps={} chains={}", checks.overlaps.len(), checks.chains.len()));
                ui.notice.set(Some(viewmodel::schedule_checks_summary(&checks, &tz)));
            }
        }
    }
}

/// 보이는 캘린더의 회차(오늘 -1년 ~ +1년) — CSV·인쇄 공용 조회.
fn visible_occurrences(ui: &mut UiState, start: application::NaiveDate, end: application::NaiveDate) -> Option<Vec<application::OccurrenceItem>> {
    let ctx = crate::context::ctx();
    let tz = ctx.view_tz.clone();
    let window = application::DateRange {
        start: tz.resolve_wall_clock(start.and_hms_opt(0, 0, 0).expect("자정")),
        end: tz.resolve_wall_clock(end.and_hms_opt(0, 0, 0).expect("자정")),
    };
    match ctx.service.dispatch(application::AppCommand::LoadRange(window)) {
        Ok(application::CommandEffect::Range(r)) => {
            Some(viewmodel::filter_visible_calendars(r.items, &ui.calendars.read()))
        }
        _ => {
            ui.error.set(Some("내보내기 조회 실패".into()));
            None
        }
    }
}

fn save_export(ui: &mut UiState, name: String, body: &str, what: &str) -> Option<std::path::PathBuf> {
    let dir = export_dir();
    let path = dir.join(name);
    match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, body)) {
        Ok(()) => Some(path),
        Err(e) => {
            ui.error.set(Some(format!("{what} 저장 실패: {e}")));
            None
        }
    }
}

/// Outlook CSV 내보내기(Killendar) — 오늘 기준 ±1년 회차.
pub fn export_csv(ui: &mut UiState) {
    use application::chrono::{Duration, Local};
    let tz = crate::context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    let Some(items) = visible_occurrences(ui, today - Duration::days(366), today + Duration::days(367)) else { return };
    let csv = crate::export::to_outlook_csv(&items, &tz);
    let name = format!("calendar-{}.csv", Local::now().format("%Y%m%d-%H%M"));
    if let Some(path) = save_export(ui, name, &csv, "CSV") {
        crate::context::log(&format!("CSV_EXPORT n={} path={}", items.len(), path.display()));
        ui.notice.set(Some(format!("일정 {}건을 CSV로 저장했습니다: {}", items.len(), path.display())));
    }
}

/// 현재 앵커의 달 → 인쇄용 HTML(Killendar 인쇄 페이지) 저장 후 기본 브라우저로 연다.
pub fn export_month_html(ui: &mut UiState) {
    use application::chrono::{Datelike, Months};
    let anchor = *ui.anchor.read();
    let first = anchor.with_day(1).expect("1일");
    let next = first.checked_add_months(Months::new(1)).expect("다음 달");
    let tz = crate::context::ctx().view_tz.clone();
    let Some(items) = visible_occurrences(ui, first - application::chrono::Duration::days(7), next + application::chrono::Duration::days(7)) else { return };
    let settings = ui.settings.read().clone().unwrap_or_default();
    let holidays: Vec<(application::NaiveDate, String)> = if settings.show_holidays_kr {
        domain::holidays_kr::korean_holidays(first.year())
            .into_iter()
            .map(|h| (h.date, h.name.to_string()))
            .collect()
    } else {
        Vec::new()
    };
    let accent = crate::theme::resolve(&settings, false).accent;
    let html = crate::export::month_print_html(first, &items, &tz, settings.week_mon, &holidays, &accent);
    let name = format!("calendar-{}-{:02}.html", first.year(), first.month());
    if let Some(path) = save_export(ui, name, &html, "인쇄 페이지") {
        crate::context::log(&format!("MONTH_HTML path={}", path.display()));
        ui.notice.set(Some(format!("{}년 {}월 인쇄용 페이지를 저장했습니다: {}", first.year(), first.month(), path.display())));
        if !cfg!(feature = "uitest") {
            let _ = crate::external::open_url(&format!("file://{}", path.display()));
        }
    }
}

/// 이번 주(오늘~주말) 근무 시간 빈 칸 → 클립보드 + 알림.
pub fn copy_free_time(ui: &mut UiState) {
    use application::chrono::{Duration, Utc};
    let ctx = crate::context::ctx();
    let tz = ctx.view_tz.clone();
    let today = viewmodel::today(&tz);
    let week_mon = ui.settings.read().as_ref().is_none_or(|s| s.week_mon);
    let start = viewmodel::week_start_on(today, week_mon);
    let dates: Vec<_> = (0..7)
        .map(|i| start + Duration::days(i))
        .filter(|d| *d >= today && !matches!(application::chrono::Datelike::weekday(d), application::chrono::Weekday::Sat | application::chrono::Weekday::Sun))
        .collect();
    let (Some(first), Some(last)) = (dates.first().copied(), dates.last().copied()) else {
        ui.notice.set(Some("이번 주 남은 평일이 없습니다.".into()));
        return;
    };
    let window = application::DateRange {
        start: tz.resolve_wall_clock(first.and_hms_opt(0, 0, 0).expect("자정")),
        end: tz.resolve_wall_clock((last + Duration::days(1)).and_hms_opt(0, 0, 0).expect("자정")),
    };
    let Ok(application::CommandEffect::Range(r)) =
        ctx.service.dispatch(application::AppCommand::LoadRange(window))
    else {
        ui.error.set(Some("빈 시간 조회 실패".into()));
        return;
    };
    let calendars = ui.calendars.read().clone();
    let items = viewmodel::filter_visible_calendars(r.items, &calendars);
    let work = ui.settings.read().as_ref().map(viewmodel::work_hours).unwrap_or((9 * 60, 18 * 60));
    let slots = viewmodel::free_slots(&items, &dates, &tz, work, 30, Some(Utc::now()));
    let sec = ui
        .settings
        .read()
        .as_ref()
        .and_then(|s| viewmodel::secondary_tz(&s.secondary_tz, &tz));
    let text = viewmodel::format_free_slots(&slots, &tz, sec.as_ref());
    match crate::external::copy_text(&text) {
        Ok(()) => ui.notice.set(Some(format!("빈 시간 {}개를 클립보드에 복사했습니다.", slots.len()))),
        Err(e) => ui.error.set(Some(format!("클립보드 복사 실패: {e}"))),
    }
}

/// 보이는 캘린더의 일정(오늘 ±3년 창의 원본 이벤트) → `.ics` 파일.
/// 저장 위치: ~/Downloads(없으면 데이터 폴더). 파일명 calendar-YYYYMMDD-HHMM.ics.
pub fn export_ics(ui: &mut UiState) {
    use application::chrono::{Duration, Local};
    let ctx = crate::context::ctx();
    let tz = ctx.view_tz.clone();
    let today = viewmodel::today(&tz);
    let window = application::DateRange {
        start: tz.resolve_wall_clock((today - Duration::days(3 * 366)).and_hms_opt(0, 0, 0).expect("자정")),
        end: tz.resolve_wall_clock((today + Duration::days(3 * 366)).and_hms_opt(0, 0, 0).expect("자정")),
    };
    let Ok(application::CommandEffect::Range(r)) =
        ctx.service.dispatch(application::AppCommand::LoadRange(window))
    else {
        ui.error.set(Some("내보내기 조회 실패".into()));
        return;
    };
    let calendars = ui.calendars.read().clone();
    let events = viewmodel::unique_events(&r.items, &calendars);
    let ics = provider_ics::export::export_calendar(&events, "Calendar");
    let dir = export_dir();
    let name = format!("calendar-{}.ics", Local::now().format("%Y%m%d-%H%M"));
    let path = dir.join(name);
    match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, ics)) {
        Ok(()) => {
            crate::context::log(&format!("ICS_EXPORT n={} path={}", events.len(), path.display()));
            ui.notice.set(Some(format!("일정 {}개를 내보냈습니다 — {}", events.len(), path.display())));
        }
        Err(e) => ui.error.set(Some(format!("ICS 저장 실패: {e}"))),
    }
}

/// `.ics` 파일 → 첫 로컬 캘린더로 복사 생성. 같은 제목·시간이 이미 있으면
/// 건너뛴다(재가져오기 멱등). 결과는 알림 바.
pub fn import_ics_file(ui: &mut UiState, path: &std::path::Path) {
    use application::chrono::Duration;
    let ctx = crate::context::ctx();
    let text = match std::fs::read(path) {
        Ok(b) => String::from_utf8_lossy(&b).to_string(),
        Err(e) => {
            ui.error.set(Some(format!("파일 읽기 실패: {e}")));
            return;
        }
    };
    let calendars = match ctx.service.dispatch(application::AppCommand::ListCalendars) {
        Ok(application::CommandEffect::Calendars(c)) => crate::components::calendar_list::apply_color_overrides(c),
        _ => Vec::new(),
    };
    let Some(cal) = calendars.iter().find(|c| c.source.provider == application::ProviderKind::Local) else {
        ui.error.set(Some("가져올 로컬 캘린더가 없습니다".into()));
        return;
    };
    let tz = ctx.view_tz.clone();
    let result = provider_ics::import::import_calendar(&text, cal.source.account_id, cal.id, &tz);
    // 중복 판정 — 가져올 일정들의 전체 기간 창에서 기존 원본 이벤트 키.
    let starts: Vec<_> = result.events.iter().map(|e| e.when.wall_start().date()).collect();
    let existing: std::collections::HashSet<String> =
        match (starts.iter().min(), starts.iter().max()) {
            (Some(lo), Some(hi)) => {
                let window = application::DateRange {
                    start: tz.resolve_wall_clock((*lo - Duration::days(1)).and_hms_opt(0, 0, 0).expect("자정")),
                    end: tz.resolve_wall_clock((*hi + Duration::days(2)).and_hms_opt(0, 0, 0).expect("자정")),
                };
                match ctx.service.dispatch(application::AppCommand::LoadRange(window)) {
                    Ok(application::CommandEffect::Range(r)) => {
                        r.items.iter().map(|i| viewmodel::import_key(&i.event)).collect()
                    }
                    _ => Default::default(),
                }
            }
            _ => Default::default(),
        };
    let (mut added, mut dup, mut failed) = (0usize, 0usize, 0usize);
    for ev in result.events {
        if existing.contains(&viewmodel::import_key(&ev)) {
            dup += 1;
            continue;
        }
        match ctx.service.dispatch(application::AppCommand::CreateEvent(application::CreateEventInput { event: ev })) {
            Ok(_) => added += 1,
            Err(e) => {
                failed += 1;
                crate::context::log(&format!("ICS_IMPORT_ERR {e:?}"));
            }
        }
    }
    crate::context::log(&format!("ICS_IMPORT added={added} dup={dup} failed={failed} skipped={}", result.skipped));
    let v = *ui.version.peek();
    ui.version.set(v + 1);
    let mut msg = if added == 0 && dup > 0 {
        format!("'{}'에 이미 모두 있습니다 — 중복 {dup}개 건너뜀", cal.title)
    } else if dup > 0 {
        format!("'{}'에 일정 {added}개를 가져왔습니다 · 중복 {dup}개 건너뜀", cal.title)
    } else {
        format!("'{}'에 일정 {added}개를 가져왔습니다", cal.title)
    };
    if failed + result.skipped > 0 {
        msg.push_str(&format!(" · 해석 실패 {}개", failed + result.skipped));
    }
    ui.notice.set(Some(msg));
}

fn export_dir() -> std::path::PathBuf {
    if cfg!(feature = "uitest") {
        return std::env::temp_dir().join("calendar-uitest-exports");
    }
    std::env::var_os("HOME")
        .map(|h| std::path::PathBuf::from(h).join("Downloads"))
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| crate::context::data_dir().join("exports"))
}

/// 팔레트 명령 렌더 입력 — rsx 본문 let 금지로 사전 전개.
struct CmdRender {
    key: String,
    label: String,
    /// 묶음의 첫 명령이면 섹션 머리 텍스트.
    head: Option<&'static str>,
}

pub fn SearchBox() -> Element {
    let mut ui = use_context::<UiState>();
    // 닫힘 시 입력 포커스 게이트 해제(언마운트 입력은 blur 미발화).
    use_drop(move || {
        ui.set_input_focused(false);
        ui.set_composing(false);
    });
    let tz = crate::context::ctx().view_tz.clone();
    let query = ui.search.read().clone().unwrap_or_default();
    // 전수 검색(계획 search-events Task 3) — 로드 창 필터를 저장소 전체
    // 조회로 대체. 로컬 SQLite LIKE는 마이크로코드급 — 디바운스 없이
    // 쿼리마다 dispatch(효과는 query 신호 구독).
    let mut remote_results = use_signal(|| Vec::new());
    // 노트 검색(제목·본문) — 일정 결과 아래 "노트" 섹션.
    let mut note_results = use_signal(Vec::<application::Note>::new);
    // ↑↓ 선택 행(쿼리 입력마다 0으로).
    let mut sel = use_signal(|| 0usize);
    let search_query = query.clone();
    use_effect(
        use_reactive!(|search_query| {
            if search_query.trim().is_empty() {
                remote_results.set(Vec::new());
                note_results.set(Vec::new());
                return;
            }
            match crate::context::ctx().service.dispatch(application::AppCommand::SearchNotes {
                query: search_query.clone(),
                limit: 10,
                folder: application::FolderFilter::All,
                tag: None,
            }) {
                Ok(application::CommandEffect::Notes(n)) => note_results.set(n),
                Ok(_) => {}
                Err(e) => crate::context::log(&format!("NOTE_SEARCH_ERR {e:?}")),
            }
            match crate::context::ctx().service.dispatch(
                application::AppCommand::SearchEvents {
                    query: search_query.clone(),
                    limit: 50,
                },
            ) {
                Ok(application::CommandEffect::SearchResults(mut items)) => {
                    crate::privacy::apply_items(&mut items);
                    remote_results.set(items);
                }
                Ok(_) => {}
                Err(e) => crate::context::log(&format!("SEARCH_ERR {e:?}")),
            }
        }),
    );
    let results: Vec<(application::NaiveDate, application::OccurrenceItem)> = remote_results
        .read()
        .iter()
        .map(|item| (item.occurrence.original_date, item.clone()))
        .collect();
    // 자연어 일정 입력(계획 natural-input Task 2) — 파싱되면 최상단 프리뷰.
    let today = viewmodel::today(&tz);
    // 활성 조건은 파서 계약 그대로(날짜·시간 토큰 ≥1 → Some) — 날짜만 입력도
    // 09:00~10:00 기본 프리뷰(계획 natural-input "시각 없고 날짜만").
    // `/캘린더` 토큰(oss-insights #3) — 먼저 떼어 내고 나머지를 파싱한다.
    let (nat_text, nat_cal) = viewmodel::split_calendar_token(&query, &ui.calendars.read());
    // 반복 토큰(Fantastical "every Monday") — "매주 월요일 10시 스탠드업 12월까지".
    let (nat_text, nat_repeat, nat_until) = viewmodel::split_repeat_tokens(&nat_text, today);
    let parsed = viewmodel::parse_natural_input(&nat_text, today).or_else(|| {
        // 반복어만 있고 날짜·시각이 없으면 오늘 09:00 시작("매일 스탠드업").
        (nat_repeat != crate::state::RepeatChoice::None && !nat_text.trim().is_empty()).then(|| viewmodel::ParsedDraft {
            date: today,
            start_min: 9 * 60,
            end_min: 10 * 60,
            all_day: false,
            title: nat_text.trim().to_string(),
        })
    });
    let repeat_label = (nat_repeat != crate::state::RepeatChoice::None).then(|| {
        let base = viewmodel::repeat_label(nat_repeat).to_string();
        match nat_until {
            Some(u) => format!("{base} · {}까지", u.format("%-m월 %-d일")),
            None => base,
        }
    });
    // rsx 본문 let 금지 — 클릭 프리필 원료까지 전부 사전 조립.
    struct NatPreview {
        when: String,
        title: String,
        date: application::NaiveDate,
        start: String,
        end: String,
        all_day: bool,
        calendar: Option<(application::CalendarId, String)>,
        cal_color: String,
        repeat: crate::state::RepeatChoice,
        until: Option<application::NaiveDate>,
        repeat_label: Option<String>,
    }
    // 순수 이동 입력("g 10월 15일")이면 일정 프리뷰는 숨긴다(RSI 14 — "g" 제목 일정 방지).
    let parsed = if crate::export::is_pure_goto(&query, today) { None } else { parsed };
    let parsed_view = parsed.map(|p| {
        let (when, start, end) = if p.all_day {
            ("종일".to_string(), "09:00".to_string(), "10:00".to_string())
        } else {
            let e = p.end_min.clamp(p.start_min + 15, 1440);
            (
                format!(
                    "{} {:02}:{:02}~{:02}:{:02}",
                    p.date.format("%m/%d"),
                    p.start_min / 60,
                    p.start_min % 60,
                    e / 60,
                    e % 60
                ),
                format!("{:02}:{:02}", p.start_min / 60, p.start_min % 60),
                format!("{:02}:{:02}", e / 60, e % 60),
            )
        };
        let title = if p.title.trim().is_empty() { "(제목 없음)".to_string() } else { p.title.clone() };
        NatPreview { when, title, date: p.date, start, end, all_day: p.all_day, calendar: nat_cal.clone(), cal_color: nat_cal
            .as_ref()
            .and_then(|(id, _)| ui.calendars.read().iter().find(|c| c.id == *id).map(|c| c.color.background.clone()))
            .unwrap_or_default(), repeat: nat_repeat, until: nat_until, repeat_label: repeat_label.clone() }
    });
    // 날짜로 이동(caltui `:` 날짜 점프) — 날짜로만 해석되는 입력이면 최상단.
    let goto = crate::export::parse_goto_date(&query, today).map(|d| (d, crate::export::goto_label(d, today)));
    let mut last_group = "";
    let commands: Vec<(PaletteCommand, CmdRender)> = viewmodel::palette_commands(&query)
        .into_iter()
        .map(|cmd| {
            let (label, _) = viewmodel::palette_command_label(&cmd);
            let g = viewmodel::palette_command_group(&cmd);
            let head = (g != last_group).then_some(g);
            last_group = g;
            (
                cmd,
                CmdRender { key: format!("{cmd:?}"), label: label.to_string(), head },
            )
        })
        .collect();
    // rsx가 for에서 소유 이동시키므로 존재 판정은 미리 뺀다.
    let has_commands = !commands.is_empty();
    // 키보드 선택(Compass 키보드 동등성) — 실행 가능한 행에 순번을 매긴다:
    // [날짜 이동] [자연어 일정] [명령…] [검색 결과…]. ↑↓로 옮기고 Enter는 선택 행 클릭.
    let goto_n = usize::from(goto.is_some());
    let nat_n = usize::from(parsed_view.is_some());
    let cmd_base = goto_n + nat_n;
    let res_base = cmd_base + commands.len();
    let shown_results = results.len().min(20);
    let note_base = res_base + shown_results;
    // (행 클래스, 날짜, 종류, 제목, 일치 줄 — 화면 마스킹 적용, 열 대상)
    let pcfg = crate::privacy::load();
    let note_rows: Vec<(String, String, &'static str, String, String, crate::notes::NoteTarget)> = note_results
        .read()
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let ql = query.trim().to_lowercase();
            let line = n
                .body
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && l.to_lowercase().contains(&ql))
                .or_else(|| n.body.lines().map(str::trim).find(|l| !l.is_empty()))
                .unwrap_or("")
                .to_string();
            let line = crate::privacy::mask_text(&crate::privacy::filter_note(&line, &pcfg.line_filters), &pcfg);
            let (kind, title) = match n.kind {
                application::NoteKind::Daily => ("업무일지", n.date.format("%Y-%m-%d (%a)").to_string()),
                application::NoteKind::Meeting => ("회의 노트", crate::privacy::mask_text(&n.title, &pcfg)),
                application::NoteKind::Weekly => ("주간보고", format!("{} 주", n.date.format("%Y-%m-%d"))),
                application::NoteKind::Memo => ("메모", crate::privacy::mask_text(&n.title, &pcfg)),
            };
            let target = crate::notes::NoteTarget::from_note(n);
            let _ = i;
            (String::new(), n.date.to_string(), kind, title, line, target)
        })
        .collect();
    // 이슈 바로가기 — 쿼리가 "#1002"·"1002"·이슈 링크면 허브 행.
    let issue_q = {
        let q = query.trim();
        crate::issues::extract_issues(q).into_iter().next().or_else(|| {
            let digits = q.trim_start_matches('#');
            (digits.len() >= 3 && digits.len() <= 7 && digits.chars().all(|c| c.is_ascii_digit()))
                .then(|| crate::issues::IssueRef { id: digits.to_string(), url: None })
        })
    };
    let issue_row = note_base + note_rows.len();
    let row_count = issue_row + usize::from(issue_q.is_some());
    let sel_now = (*sel.read()).min(row_count.saturating_sub(1));
    let query_enter_empty = query.trim().is_empty();
    let row_cls = |i: usize, base: &str| if i == sel_now { format!("{base} sel") } else { base.to_string() };
    let goto_cls = row_cls(0, "cmd-hit natural-hit goto-hit");
    let nat_cls = row_cls(goto_n, "cmd-hit natural-hit");
    let cmd_cls: Vec<String> = (0..commands.len()).map(|i| row_cls(cmd_base + i, "cmd-hit")).collect();
    let res_cls: Vec<String> = (0..shown_results).map(|i| row_cls(res_base + i, "search-hit")).collect();
    let note_rows: Vec<_> = note_rows
        .into_iter()
        .enumerate()
        .map(|(i, mut r)| {
            r.0 = row_cls(note_base + i, "search-hit note-hit");
            r
        })
        .collect();
    let has_notes = !note_rows.is_empty();
    let issue_cls = row_cls(issue_row, "cmd-hit natural-hit");
    let no_result = !has_commands && goto.is_none() && parsed_view.is_none() && !query.trim().is_empty() && results.is_empty() && !has_notes && issue_q.is_none();
    rsx! {
        div { class: "search-overlay",
            // 오버레이 클릭 닫힘 — 박스 내부 클릭은 전파 차단.
            onclick: move |_| ui.search.set(None),
            div { class: "search-box",
                onclick: move |e| e.stop_propagation(),
                input { class: "search-input", r#type: "text",
                    autofocus: true,
                    onfocus: move |_| ui.set_input_focused(true),
                    onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                    placeholder: "명령·일정 검색 · \"내일 3시 회의\" · \"매주 월 10시 스탠드업\" · \"10월 15일\"로 이동",
                    value: "{query}",
                    oninput: move |e| {
                        sel.set(0);
                        ui.search.set(Some(e.value()));
                    },
                    onkeydown: move |e| {
                        let k = e.key();
                        if row_count == 0 {
                            return;
                        }
                        let cur = (*sel.peek()).min(row_count - 1);
                        let next = match k {
                            Key::ArrowDown => Some((cur + 1) % row_count),
                            Key::ArrowUp => Some((cur + row_count - 1) % row_count),
                            _ => None,
                        };
                        if let Some(n) = next {
                            e.prevent_default();
                            sel.set(n);
                            document::eval(&format!(
                                "requestAnimationFrame(() => document.querySelector('.search-box [data-row=\"{n}\"]')?.scrollIntoView({{ block: 'nearest' }}))"
                            ));
                            return;
                        }
                        // 빈 쿼리의 Enter는 무시(명령 목록 첫 줄이 실수로 실행되지 않게).
                        if k == Key::Enter && !query_enter_empty {
                            document::eval(&format!("document.querySelector('.search-box [data-row=\"{cur}\"]')?.click()"));
                        }
                    },
                }
                if let Some((date, label)) = goto {
                    div { class: "{goto_cls}", "data-testid": "goto-hit", "data-row": "0",
                        onclick: move |_| {
                            ui.search.set(None);
                            ui.anchor.set(date);
                            ui.mini_anchor.set(date);
                        },
                        span { class: "cmd-icon",
                            svg { xmlns: "http://www.w3.org/2000/svg", width: "11", height: "11", view_box: "0 0 16 16", fill: "none",
                                path { d: "M3 8h9M8.5 4.5 12 8l-3.5 3.5", stroke: "currentColor", "stroke-width": "1.75",
                                    "stroke-linecap": "round", "stroke-linejoin": "round" }
                            }
                        }
                        span { "날짜로 이동: {label}" }
                    }
                }
                // 자연어 일정 프리뷰 — 최상단(계획 natural-input).
                if let Some(pv) = parsed_view {
                    div { class: "{nat_cls}", "data-row": "{goto_n}",
                        onclick: move |_| {
                            let mut draft = crate::state::EventDraft::new_event(pv.date);
                            draft.auto_len = false; // 자연어는 파서가 길이를 정했다
                            draft.title = pv.title.clone();
                            draft.all_day = pv.all_day;
                            if let Some((id, _)) = &pv.calendar {
                                draft.calendar_id = Some(*id);
                            }
                            if !pv.all_day {
                                draft.start = pv.start.clone();
                                draft.end = pv.end.clone();
                            }
                            draft.repeat = pv.repeat;
                            draft.repeat_until = pv.until;
                            ui.search.set(None);
                            ui.selected.set(None);
                            ui.editor.set(Some(draft));
                        },
                        span { class: "cmd-icon",
                            svg {
                                xmlns: "http://www.w3.org/2000/svg",
                                width: "11", height: "11", view_box: "0 0 16 16",
                                fill: "none",
                                rect {
                                    x: "1.75", y: "3", width: "12.5", height: "11.25", rx: "2.5",
                                    stroke: "currentColor", "stroke-width": "1.75",
                                },
                                path {
                                    d: "M5 1.5v3M11 1.5v3M1.75 7h12.5",
                                    stroke: "currentColor", "stroke-width": "1.75",
                                    "stroke-linecap": "round",
                                },
                            }
                        }
                        span { "{pv.when} · {pv.title}" }
                        if let Some(r) = &pv.repeat_label {
                            span { class: "nat-cal nat-repeat", "data-testid": "nat-repeat", "{r}" }
                        }
                        if let Some((_, name)) = &pv.calendar {
                            span { class: "nat-cal", style: "--ev:{pv.cal_color}",
                                span { class: "nat-cal-dot" }
                                "{name}"
                            }
                        }
                    }
                }
                // 팔레트 명령 섹션 — 이벤트 결과 위(계획 매핑).
                if has_commands {
                    div { class: "search-commands",
                        for (i, (cmd, render)) in commands.into_iter().enumerate() {
                            if let Some(h) = render.head {
                                div { class: "cmd-group", key: "g-{render.key}", role: "presentation", "{h}" }
                            }
                            div { class: "{cmd_cls[i]}", key: "{render.key}", "data-row": "{cmd_base + i}",
                                onclick: move |_| {
                                    run_command(&mut ui, cmd);
                                    ui.search.set(None);
                                },
                                span { "{render.label}" }
                                if !viewmodel::palette_command_key(&cmd).is_empty() {
                                    span { class: "about-kbd cmd-key", "{viewmodel::palette_command_key(&cmd)}" }
                                }
                            }
                        }
                    }
                }
                if no_result {
                    div { class: "search-empty", "일치하는 일정이 없습니다." }
                }
                div { class: "search-results",
                    for (i, (d, item)) in results.into_iter().take(20).enumerate() {
                        div { class: "{res_cls[i]}",
                            key: "{item.event.id}-{d}", "data-row": "{res_base + i}",
                            onclick: move |_| {
                                let picked = item.clone();
                                ui.search.set(None);
                                crate::views::open_event(&mut ui, &picked);
                            },
                            span { class: "search-date", "{d}" }
                            span { class: "search-title", "{item.event.title}" }
                            if let Some(snip) = viewmodel::search_snippet(&item.event, &query) {
                                span { class: "search-snip", "{snip}" }
                            }
                        }
                    }
                }
                if let Some(r) = issue_q.clone() {
                    div { class: "cmd-group", role: "presentation", "이슈" }
                    div { class: "{issue_cls}", "data-row": "{issue_row}", "data-testid": "issue-hit",
                        onclick: move |_| {
                            ui.search.set(None);
                            ui.issue.set(Some(r.clone()));
                        },
                        span { "🔗 이슈 #{r.id} — 관련 일정·노트·할 일 모아 보기" }
                    }
                }
                if has_notes {
                    div { class: "cmd-group", role: "presentation", "노트" }
                    div { class: "search-results",
                        for (i, (cls, date, kind, title, line, target)) in note_rows.into_iter().enumerate() {
                            div { class: "{cls}", key: "note-{date}-{i}", "data-row": "{note_base + i}", "data-testid": "note-hit",
                                onclick: move |_| {
                                    ui.search.set(None);
                                    // 단일 진입점 — 모달 문서 등록은 open_target이(open 전에) 한다.
                                    crate::notes::open_target(&mut ui, target.clone());
                                },
                                span { class: "search-date", "{date}" }
                                span { class: "search-title", "📝 {kind} · {title}" }
                                if !line.is_empty() {
                                    span { class: "search-snip", "{line}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
