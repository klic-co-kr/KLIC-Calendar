//! 사이드바 캘린더 목록 — 추가·표시 토글·색 변경, 카테고리 섹션(필터·편집).
//!
//! 데이터 경로는 dispatch 경계만(§11.2): `CreateCalendar`·`UpdateCalendar`
//! → 성공 시 `ListCalendars`로 `ui.calendars` 갱신 + 화면 재로딩(version).
//! 오류는 기존 errorbar(`ui.error`)로 올린다.

#![allow(non_snake_case)]

use application::{AppCommand, CommandEffect};
use dioxus::prelude::*;

use crate::context;
use crate::state::UiState;
use crate::viewmodel;
use crate::views::dispatch_write;

/// 캘린더 색 팔레트(Google 캘린더 표준 11색 근사 — viewmodel preset과 같은 계열).
pub const CALENDAR_PALETTE: [(&str, &str); 10] = [
    ("#5AB98B", "초록"),
    ("#039BE5", "하늘"),
    ("#3F51B5", "남색"),
    ("#7986CB", "라벤더"),
    ("#8E24AA", "보라"),
    ("#E67C73", "산호"),
    ("#D50000", "빨강"),
    ("#F4511E", "주황"),
    ("#F6BF26", "노랑"),
    ("#616161", "회색"),
];

/// 쓰기 후 공통 갱신 — 목록 재조회 + 일정 재로딩.
fn after_write(ui: &mut UiState, result: Result<CommandEffect, application::AppError>) -> bool {
    match result {
        Ok(_) => {
            if let Ok(CommandEffect::Calendars(list)) =
                context::ctx().service.dispatch(AppCommand::ListCalendars)
            {
                ui.calendars.set(apply_color_overrides(list));
            }
            ui.error.set(None);
            let v = *ui.version.peek() + 1;
            ui.version.set(v);
            true
        }
        Err(e) => {
            ui.error.set(Some(format!("캘린더 저장 실패 — {e:?}")));
            false
        }
    }
}

/// 색 오버라이드 settings 키 — 이 기기 한정 `{ "calendarId": "#RRGGBB" }`.
/// 동기화가 건드리지 않는 settings 영역이라 원격 캘린더 색도 재동기화에
/// 지워지지 않는다(대신 서버·타 기기에는 반영되지 않는 로컬 전용 표시색).
const COLOR_OVERRIDE_KEY: &str = "calendarColorOverrides";

/// 별칭 settings 키 — 이 기기 한정 `{ "calendarId": "별칭" }`. 동기화 캘린더 이름은
/// 서버가 정하므로(다음 동기화가 덮어씀) 표시 이름만 바꾼다. 원래 이름은 툴팁.
const ALIAS_KEY: &str = "calendarAliases";

fn read_map(key: &str) -> std::collections::HashMap<String, String> {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![key.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .first()
            .and_then(|(_, v)| v.as_ref())
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default(),
        _ => std::collections::HashMap::new(),
    }
}

fn write_map(key: &str, map: &std::collections::HashMap<String, String>) -> bool {
    context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: key.into(),
            value: serde_json::to_value(map).unwrap_or_default(),
            expected_version: None,
        }))
        .is_ok()
}

/// 저장된 별칭 맵(calendarId → 별칭).
pub fn read_aliases() -> std::collections::HashMap<String, String> {
    read_map(ALIAS_KEY)
}

/// 저장된 색 오버라이드 맵을 읽는다(calendarId → #RRGGBB).
pub fn read_color_overrides() -> std::collections::HashMap<String, String> {
    match context::ctx().service.dispatch(AppCommand::ReadSettings(vec![COLOR_OVERRIDE_KEY.into()])) {
        Ok(CommandEffect::SettingsSnapshot(kv)) => kv
            .first()
            .and_then(|(_, v)| v.as_ref())
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default(),
        _ => std::collections::HashMap::new(),
    }
}

/// `ListCalendars` 결과에 색 오버라이드를 씌운다. `ui.calendars`에 넣기 전에
/// 반드시 거쳐, 모든 뷰(사이드바·그리드·위젯)가 오버라이드 색을 본다.
pub fn apply_color_overrides(list: Vec<application::Calendar>) -> Vec<application::Calendar> {
    merge_aliases(merge_color_overrides(list, &read_color_overrides()), &read_aliases())
}

/// 순수 병합 — 비지 않은 별칭을 제목에 덮어쓴다(미매칭 id 무시).
fn merge_aliases(
    mut list: Vec<application::Calendar>,
    aliases: &std::collections::HashMap<String, String>,
) -> Vec<application::Calendar> {
    for cal in &mut list {
        if let Some(a) = aliases.get(&cal.id.to_string()).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            cal.title = a.to_string();
        }
    }
    list
}

/// 별칭 저장 — 빈 값이면 별칭 해제(원래 이름).
fn set_alias(ui: &mut UiState, id: application::CalendarId, alias: &str) {
    let mut map = read_aliases();
    let a = alias.trim();
    if a.is_empty() {
        map.remove(&id.to_string());
    } else {
        map.insert(id.to_string(), a.chars().take(60).collect());
    }
    if write_map(ALIAS_KEY, &map) {
        after_write(ui, Ok(CommandEffect::Quiet));
    } else {
        ui.error.set(Some("별칭 저장 실패".into()));
    }
}

/// 순수 병합 — 오버라이드 맵의 유효한 `#RRGGBB`만 해당 캘린더 색에 덮어쓴다.
/// 무효 색·미매칭 id는 무시한다(원본 색 유지). 테스트 가능(부수효과 없음).
fn merge_color_overrides(
    mut list: Vec<application::Calendar>,
    overrides: &std::collections::HashMap<String, String>,
) -> Vec<application::Calendar> {
    if overrides.is_empty() {
        return list;
    }
    for cal in &mut list {
        if let Some(hex) = overrides.get(&cal.id.to_string()) {
            if let Some(c) = application::CalendarColor::new(hex, cal.color.foreground.as_deref()) {
                cal.color = c;
            }
        }
    }
    list
}

/// 캘린더 색을 바꾼다 — 로컬은 `UpdateCalendar`(정본), 원격은 이 기기 한정
/// 색 오버라이드(settings)로 저장한다. 저장 후 목록을 재조회·재적용한다.
fn set_calendar_color(ui: &mut UiState, id: application::CalendarId, local: bool, hex: &str) {
    if local {
        let r = context::ctx().service.dispatch(AppCommand::UpdateCalendar(
            application::UpdateCalendarInput { id, title: None, color: Some(hex.to_string()), visible: None },
        ));
        after_write(ui, r);
        return;
    }
    // 원격 — 오버라이드 맵 갱신 후 settings 저장.
    let mut overrides = read_color_overrides();
    overrides.insert(id.to_string(), hex.to_string());
    let value = serde_json::to_value(&overrides).unwrap_or_default();
    let ok = context::ctx()
        .service
        .dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
            key: COLOR_OVERRIDE_KEY.into(),
            value,
            expected_version: None,
        }))
        .is_ok();
    if ok {
        // 목록 재조회 + 오버라이드 재적용 → 즉시 반영.
        if let Ok(CommandEffect::Calendars(list)) =
            context::ctx().service.dispatch(AppCommand::ListCalendars)
        {
            ui.calendars.set(apply_color_overrides(list));
        }
        ui.error.set(None);
        let v = *ui.version.peek() + 1;
        ui.version.set(v);
    } else {
        ui.error.set(Some("색 저장 실패".into()));
    }
}

fn update(ui: &mut UiState, id: application::CalendarId, color: Option<String>, visible: Option<bool>) {
    let r = context::ctx().service.dispatch(AppCommand::UpdateCalendar(
        application::UpdateCalendarInput { id, title: None, color, visible },
    ));
    after_write(ui, r);
}

/// 이름 저장 — 로컬은 정본 이름(1~60자), 동기화 캘린더는 별칭(비우면 원래 이름으로).
fn rename_commit(ui: &mut UiState, id: application::CalendarId, local: bool, text: &str, old: &str) {
    let t = text.trim();
    if !local {
        if t != old {
            set_alias(ui, id, t);
        }
        return;
    }
    if t.is_empty() || t == old {
        return;
    }
    let r = context::ctx().service.dispatch(AppCommand::UpdateCalendar(application::UpdateCalendarInput {
        id,
        title: Some(t.to_string()),
        color: None,
        visible: None,
    }));
    after_write(ui, r);
}

/// 사이드바 출처 칩 — (글자, CSS 변형, 툴팁 이름). CalDAV는 연결 서버가 네이버면 N.
fn provider_chip(p: &str, naver: bool) -> (&'static str, &'static str, &'static str) {
    match p {
        "google-calendar" | "google-tasks" => ("G", "g", "Google"),
        "caldav" if naver => ("N", "n", "네이버"),
        "caldav" => ("DAV", "x", "CalDAV"),
        "ics" => ("ICS", "i", "ICS 구독"),
        "microsoft-graph" => ("MS", "ms", "Microsoft"),
        "notion" => ("N", "x", "Notion"),
        _ => ("", "x", "외부"),
    }
}

/// 캘린더 삭제 — 동기화 캘린더는 연결에서 빼고(다시 동기화돼도 안 생김), 로컬은 일정째 삭제.
/// 원격(Google·네이버) 원본은 건드리지 않는다.
fn delete_calendar(ui: &mut UiState, id: application::CalendarId, title: &str) {
    let r = match crate::accounts::remove_calendar(&id.to_string()) {
        Ok(Some(msg)) => Ok(msg),
        Ok(None) => context::ctx()
            .service
            .dispatch(AppCommand::DeleteCalendar(id))
            .map(|_| format!("'{title}' 캘린더와 그 일정을 지웠습니다"))
            .map_err(|e| match e {
                application::AppError::InvalidInput(m) => m,
                other => format!("{other:?}"),
            }),
        Err(e) => Err(e),
    };
    match r {
        Ok(msg) => {
            // 이 기기 색 오버라이드 정리.
            let mut ov = read_color_overrides();
            let mut al = read_aliases();
            if al.remove(&id.to_string()).is_some() {
                let _ = write_map(ALIAS_KEY, &al);
            }
            if ov.remove(&id.to_string()).is_some() {
                let _ = context::ctx().service.dispatch(AppCommand::UpdateSettings(application::UpdateSettingsInput {
                    key: COLOR_OVERRIDE_KEY.into(),
                    value: serde_json::to_value(&ov).unwrap_or_default(),
                    expected_version: None,
                }));
            }
            after_write(ui, Ok(CommandEffect::Quiet));
            ui.notice.set(Some(msg));
        }
        Err(e) => ui.error.set(Some(format!("캘린더 삭제 실패 — {e}"))),
    }
}

/// 여러 캘린더 표시 상태를 한 번에(캘린더 세트·이것만 보기) — (순번, 표시).
pub fn set_visible_many(ui: &mut UiState, plan: &[(usize, bool)]) {
    let cals = ui.calendars.peek().clone();
    for (i, v) in plan {
        if let Some(c) = cals.get(*i) {
            update(ui, c.id, None, Some(*v));
        }
    }
}

/// 숫자 1~3 뒤 조사 — 일·삼은 받침 있음(을/이), 이(2)는 받침 없음(를/가).
fn josa(slot: u8, with_batchim: &'static str, without: &'static str) -> &'static str {
    if slot == 2 { without } else { with_batchim }
}

/// 지금 보이는 캘린더를 세트 `slot`(1~3)에 저장(settings `calendarSets`).
pub fn save_set(ui: &mut UiState, slot: u8) {
    let ids: Vec<String> = ui.calendars.peek().iter().filter(|c| c.visible).map(|c| c.id.to_string()).collect();
    let n = ids.len();
    let cur = ui.settings.peek().as_ref().map(|s| s.calendar_sets.clone()).unwrap_or_default();
    let next = viewmodel::save_calendar_set(&cur, slot.saturating_sub(1) as usize, ids);
    let json = serde_json::to_value(&next).unwrap_or_default();
    if crate::views::update_setting_pub(ui, "calendarSets", json, move |s| s.calendar_sets = next) {
        ui.notice.set(Some(format!("캘린더 세트 {slot}에 캘린더 {n}개를 저장했습니다. Ctrl+{slot}로 적용합니다.")));
    }
}

/// 세트 `slot`(1~3) 적용 — 세트에 없는 캘린더는 숨긴다. 빈 칸이면 안내.
pub fn apply_set(ui: &mut UiState, slot: u8) {
    let sets = ui.settings.peek().as_ref().map(|s| s.calendar_sets.clone()).unwrap_or_default();
    let cals = ui.calendars.peek().clone();
    let ids: Vec<String> = cals.iter().map(|c| c.id.to_string()).collect();
    let vis: Vec<bool> = cals.iter().map(|c| c.visible).collect();
    match viewmodel::apply_calendar_set(&sets, slot.saturating_sub(1) as usize, &ids, &vis) {
        Some(plan) => {
            set_visible_many(ui, &plan);
            ui.notice.set(Some(format!("캘린더 세트 {slot}{} 적용했습니다.", josa(slot, "을", "를"))));
        }
        None => ui.notice.set(Some(format!(
            "캘린더 세트 {slot}{} 비어 있습니다. Ctrl+K에서 '세트 {slot}{} 저장'을 먼저 하세요.",
            josa(slot, "이", "가"),
            if slot == 3 { "으로" } else { "로" }
        ))),
    }
}

#[derive(Clone, PartialEq)]
struct CalRow {
    id: application::CalendarId,
    key: String,
    title: String,
    provider: &'static str,
    local: bool,
    color: String,
    visible: bool,
    count: usize,
    /// 순번(단독 보기 계획용)·단독 여부(버튼 라벨).
    idx: usize,
    solo: bool,
    /// 이름 툴팁 — 별칭이면 원래 이름도.
    tip: String,
}

pub fn CalendarList() -> Element {
    let mut ui = use_context::<UiState>();
    // 색 팔레트가 열린 캘린더(행 1개만), 추가 폼 열림·초안.
    let mut palette_for = use_signal(|| None::<application::CalendarId>);
    // 네이버 CalDAV 캘린더(연결 서버로 판별) — 출처 칩 N.
    let naver_cals: std::collections::HashSet<String> = crate::accounts::list_linked()
        .into_iter()
        .filter(|a| a.server.contains("naver.com"))
        .flat_map(|a| a.calendars.into_iter().map(|c| c.local_id))
        .collect();
    // 이름 바꾸는 중인 로컬 캘린더와 초안(행 1개만).
    let mut renaming = use_signal(|| None::<application::CalendarId>);
    let mut rename_text = use_signal(String::new);
    // 삭제 확인 중인 캘린더(행 1개만).
    let mut confirm_del = use_signal(|| None::<application::CalendarId>);
    // 카테고리 행 🗑 인라인 2차 확인 대상(캘린더 confirm_del과 같은 패턴).
    let mut cat_confirm = use_signal(|| None::<application::CategoryId>);
    let mut adding = use_signal(|| false);
    let mut new_title = use_signal(String::new);
    let mut new_color = use_signal(|| CALENDAR_PALETTE[1].0.to_string());

    let calendars = ui.calendars.read().clone();
    // 별칭 툴팁용 — 저장된 별칭과 원래(서버) 이름.
    let aliases = read_aliases();
    let raw_titles: std::collections::HashMap<application::CalendarId, String> = if aliases.is_empty() {
        Default::default()
    } else {
        match context::ctx().service.dispatch(AppCommand::ListCalendars) {
            Ok(CommandEffect::Calendars(list)) => list.into_iter().map(|c| (c.id, c.title)).collect(),
            _ => Default::default(),
        }
    };
    // 카운트는 표시 필터 전 로드 창 기준(숨긴 캘린더도 개수를 보여준다).
    let all_items = ui.items.read().clone().map(|r| r.items).unwrap_or_default();
    let counts = viewmodel::calendar_counts(&all_items);
    let vis: Vec<bool> = calendars.iter().map(|c| c.visible).collect();
    let multi = calendars.len() >= 2;
    let rows: Vec<CalRow> = calendars
        .iter()
        .enumerate()
        .map(|(idx, c)| CalRow {
            idx,
            solo: vis.iter().enumerate().all(|(i, v)| *v == (i == idx)),
            id: c.id,
            key: c.id.to_string(),
            title: c.title.clone(),
            provider: c.source.provider.as_str(),
            local: c.source.provider == application::ProviderKind::Local,
            color: c.color.background.clone(),
            visible: c.visible,
            count: counts.get(&c.id.to_string()).copied().unwrap_or(0),
            tip: match aliases.get(&c.id.to_string()).filter(|a| !a.trim().is_empty()) {
                Some(_) => format!(
                    "별칭 · 원래 이름: {} — 더블클릭해 바꾸기(비우면 원래 이름)",
                    raw_titles.get(&c.id).cloned().unwrap_or_default()
                ),
                None if c.source.provider == application::ProviderKind::Local => format!("{} — 더블클릭해 이름 바꾸기", c.title),
                None => format!("{} — 더블클릭해 별칭 붙이기", c.title),
            },
        })
        .collect();
    let open_palette = *palette_for.read();
    let is_adding = *adding.read();
    let draft_color = new_color.read().clone();
    // 카테고리 섹션 입력 — 행 렌더·필터 토글·모달 게이트(signal guard는
    // 짧게 — 값은 clone으로 빼낸다).
    let cats = ui.categories.read().clone();
    let cats_empty = cats.is_empty();
    let has_filter = !ui.category_filter.read().is_empty();
    let cat_modal_open = ui.category_modal.read().is_some();

    let mut submit = move |_: ()| {
        let title = new_title.read().trim().to_string();
        if title.is_empty() {
            return;
        }
        let r = context::ctx().service.dispatch(AppCommand::CreateCalendar(
            application::CreateCalendarInput { title, color: new_color.read().clone() },
        ));
        if after_write(&mut ui, r) {
            new_title.set(String::new());
            adding.set(false);
            ui.set_input_focused(false);
        }
    };

    rsx! {
        div { class: "side-title side-title-row",
            span { "캘린더" }
            button { class: "side-add", title: "캘린더 추가", "aria-label": "캘린더 추가",
                onclick: move |_| {
                    let next = !*adding.read();
                    adding.set(next);
                    palette_for.set(None);
                },
                if is_adding { "✕" } else { "+" }
            }
        }
        if is_adding {
            div { class: "cal-add",
                input {
                    class: "cal-add-input",
                    r#type: "text",
                    placeholder: "캘린더 이름",
                    maxlength: "60",
                    autofocus: true,
                    value: "{new_title}",
                    onfocus: move |_| ui.set_input_focused(true),
                    onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                    oninput: move |e| new_title.set(e.value()),
                    onkeydown: move |e| {
                        if e.key() == Key::Enter {
                            submit(());
                        } else if e.key() == Key::Escape {
                            adding.set(false);
            ui.set_input_focused(false);
                        }
                    },
                }
                div { class: "cal-palette",
                    for (hex, name) in CALENDAR_PALETTE {
                        button {
                            key: "new-{hex}",
                            class: if draft_color == hex { "cal-color active" } else { "cal-color" },
                            style: "background:{hex}",
                            title: "{name}",
                            "aria-label": "{name}",
                            onclick: move |_| new_color.set(hex.to_string()),
                        }
                    }
                }
                div { class: "cal-add-actions",
                    button { class: "btn", onclick: move |_| { adding.set(false); ui.set_input_focused(false); }, "취소" }
                    button { class: "btn primary",
                        disabled: new_title.read().trim().is_empty(),
                        onclick: move |_| submit(()),
                        "추가"
                    }
                }
            }
        }
        if rows.is_empty() {
            div { class: "side-note", "캘린더가 없습니다. + 로 추가하세요." }
        }
        for row in rows {
            div { key: "cal-{row.key}", class: if row.visible { "side-cal" } else { "side-cal hidden" },
                input {
                    class: "side-cal-check",
                    r#type: "checkbox",
                    checked: row.visible,
                    title: if row.visible { "숨기기" } else { "표시" },
                    style: "--cal:{row.color}",
                    onchange: move |e| update(&mut ui, row.id, None, Some(e.checked())),
                }
                button {
                    class: "side-cal-swatch",
                    style: "background:{row.color}",
                    title: if row.local { "색 변경" } else { "색 변경(이 기기에서만 적용)" },
                    onclick: move |_| {
                        let next = if *palette_for.read() == Some(row.id) { None } else { Some(row.id) };
                        palette_for.set(next);
                    },
                }
                if *renaming.read() == Some(row.id) {
                    input {
                        class: "side-cal-rename",
                        r#type: "text",
                        "data-testid": "cal-rename-input",
                        "aria-label": "캘린더 이름",
                        maxlength: "60",
                        autofocus: true,
                        value: "{rename_text}",
                        onfocus: move |_| ui.set_input_focused(true),
                        oncompositionstart: move |_| ui.set_composing(true),
                        oncompositionend: move |_| ui.set_composing(false),
                        oninput: move |e| rename_text.set(e.value()),
                        onkeydown: {
                            let old = row.title.clone();
                            move |e: KeyboardEvent| {
                            if e.key() == Key::Enter {
                                rename_commit(&mut ui, row.id, row.local, &rename_text.peek(), &old);
                                renaming.set(None);
                                ui.set_input_focused(false);
                            } else if e.key() == Key::Escape {
                                e.stop_propagation();
                                renaming.set(None);
                                ui.set_input_focused(false);
                            }
                        }},
                        onblur: {
                            let old = row.title.clone();
                            move |_| {
                                if *renaming.peek() == Some(row.id) {
                                    rename_commit(&mut ui, row.id, row.local, &rename_text.peek(), &old);
                                    renaming.set(None);
                                }
                                ui.set_input_focused(false);
                                ui.set_composing(false);
                            }
                        },
                    }
                } else {
                    span { class: "side-cal-name",
                        title: "{row.tip}",
                        ondoubleclick: {
                            let t = row.title.clone();
                            move |_| {
                                rename_text.set(t.clone());
                                confirm_del.set(None);
                                renaming.set(Some(row.id));
                            }
                        },
                        "{row.title}" }
                }
                if !row.local {
                    {
                        let (txt, cls, name) = provider_chip(row.provider, naver_cals.contains(&row.key));
                        rsx! { span { class: "side-cal-provider {cls}", title: "{name}에서 동기화", "aria-label": "{name}", "{txt}" } }
                    }
                }
                if multi {
                    button { class: "side-cal-solo", "data-testid": "cal-solo",
                        title: if row.solo { "모든 캘린더 보기" } else { "이 캘린더만 보기" },
                        onclick: move |_| {
                            let vis: Vec<bool> = ui.calendars.peek().iter().map(|c| c.visible).collect();
                            set_visible_many(&mut ui, &viewmodel::solo_plan(&vis, row.idx));
                        },
                        if row.solo { "모두" } else { "이것만" }
                    }
                }
                span { class: "side-cal-count", "{row.count}" }
                if *renaming.read() != Some(row.id) {
                    button { class: "side-cal-del side-cal-edit", "data-testid": "cal-rename",
                        title: if row.local { "이름 바꾸기" } else { "별칭 붙이기(이 기기 표시 이름 · 비우면 원래 이름)" },
                        "aria-label": "{row.title} 이름 바꾸기",
                        onclick: {
                            let t = row.title.clone();
                            move |_| {
                                rename_text.set(t.clone());
                                confirm_del.set(None);
                                renaming.set(Some(row.id));
                            }
                        },
                        "✎" }
                }
                button { class: "side-cal-del", "data-testid": "cal-delete",
                    title: if row.local { "캘린더 삭제(일정 포함)" } else { "목록에서 빼기(동기화 중지 · 원본은 그대로)" },
                    "aria-label": "{row.title} 삭제",
                    onclick: move |_| {
                        palette_for.set(None);
                        let next = if *confirm_del.read() == Some(row.id) { None } else { Some(row.id) };
                        confirm_del.set(next);
                    },
                    "✕" }
            }
            if *confirm_del.read() == Some(row.id) {
                div { key: "del-{row.key}", class: "cal-del-confirm", role: "alert",
                    span { class: "cal-del-text",
                        if row.local {
                            "'{row.title}'와 그 안의 일정을 모두 지울까요? 되돌릴 수 없습니다."
                        } else {
                            "'{row.title}'를 목록에서 뺄까요? 동기화가 멈추고 이 기기 사본만 지웁니다."
                        }
                    }
                    div { class: "cal-del-actions",
                        button { class: "btn", onclick: move |_| confirm_del.set(None), "취소" }
                        button { class: "btn danger", "data-testid": "cal-delete-confirm",
                            onclick: {
                                let title = row.title.clone();
                                move |_| {
                                    confirm_del.set(None);
                                    delete_calendar(&mut ui, row.id, &title);
                                }
                            },
                            if row.local { "삭제" } else { "빼기" } }
                    }
                }
            }
            if open_palette == Some(row.id) {
                div { key: "pal-{row.key}", class: "cal-palette inline",
                    for (hex, name) in CALENDAR_PALETTE {
                        button {
                            key: "{row.key}-{hex}",
                            class: if row.color == hex { "cal-color active" } else { "cal-color" },
                            style: "background:{hex}",
                            title: "{name}",
                            "aria-label": "{name}",
                            onclick: move |_| {
                                set_calendar_color(&mut ui, row.id, row.local, hex);
                                palette_for.set(None);
                            },
                        }
                    }
                }
            }
        }
        // 카테고리 섹션 (v9 — 색상 필터 대체, 계획 2026-10-04). 행 클릭은
        // 필터 토글(다중 선택 합집합), ✎는 편집 모달, +는 신규 모달.
        div { class: "side-title side-title-row",
            span { "카테고리" }
            if has_filter {
                button { class: "side-add text",
                    title: "카테고리 필터 해제",
                    onclick: move |_| ui.category_filter.set(Default::default()),
                    "전체" }
            }
            button { class: "side-add", title: "카테고리 추가", "aria-label": "카테고리 추가",
                "data-testid": "cat-add",
                onclick: move |_| ui.category_modal.set(Some(None)),
                "+" }
        }
        div { class: "cat-list",
            for cat in cats {
                {
                    let id = cat.id;
                    let active = ui.category_filter.read().contains(&id);
                    let name = cat.name.clone();
                    let icon = cat.icon.clone();
                    let color = cat.color.clone();
                    let confirming = *cat_confirm.read() == Some(id);
                    // 삭제 확인 문구의 N — 로드 창(±120일) 기준 배정 수.
                    let assigned_n = ui
                        .items
                        .read()
                        .as_ref()
                        .map(|r| {
                            r.items
                                .iter()
                                .filter(|i| i.event.category_id == Some(id))
                                .count()
                        })
                        .unwrap_or(0);
                    rsx! {
                        div { key: "{id}",
                            class: if active { "cat-row active" } else { "cat-row" },
                            "data-testid": "cat-row",
                            onclick: move |_| {
                                let next = toggle_filter(&ui.category_filter.read(), id);
                                ui.category_filter.set(next);
                            },
                            span { class: "cat-ic", { crate::icons::CategoryIcon(&icon, &color, 14) } }
                            span { class: "cat-name", "{name}" }
                            button { class: "cat-edit", "data-testid": "cat-edit",
                                title: "{name} 편집", "aria-label": "{name} 편집",
                                onclick: move |e| {
                                    // 행 토글로 번지지 않게 전파 차단.
                                    e.stop_propagation();
                                    ui.category_modal.set(Some(Some(id)));
                                },
                                "✎" }
                            button { class: "cat-del", "data-testid": "cat-del",
                                title: "{name} 삭제", "aria-label": "{name} 삭제",
                                onclick: move |e| {
                                    e.stop_propagation();
                                    cat_confirm.set(Some(id));
                                },
                                "✕" }
                        }
                        // 🗑 2차 확인 — 캘린더 cal-del-confirm 패턴 재사용.
                        if confirming {
                            div { key: "cat-del-{id}", class: "cal-del-confirm", role: "alert",
                                span { class: "cal-del-text",
                                    "'{name}' 삭제 — 배정된 일정 {assigned_n}건의 배정이 풀립니다." }
                                div { class: "cal-del-actions",
                                    button { class: "btn",
                                        onclick: move |_| cat_confirm.set(None),
                                        "취소" }
                                    button { class: "btn danger", "data-testid": "cat-delete-confirm",
                                        onclick: move |e| {
                                            e.stop_propagation();
                                            cat_confirm.set(None);
                                            // 배정 해제는 저장소 트랜잭션이, 목록·필터
                                            // 정리는 dispatch_write_inner의 중앙 재조회가 담당.
                                            dispatch_write(&mut ui, AppCommand::DeleteCategory(id));
                                        },
                                        "삭제" }
                                }
                            }
                        }
                    }
                }
            }
            if cats_empty {
                div { class: "cat-empty", "카테고리 없음 — + 로 추가" }
            }
        }
        if cat_modal_open {
            crate::components::category_modal::CategoryModal {}
        }
    }
}

/// 카테고리 필터 토글(순수) — 행 클릭 1회의 다음 상태. 선택돼 있으면 빼고
/// 없으면 넣는다(다중 선택 합집합 — viewmodel::filter_by_category 계약).
fn toggle_filter(
    cur: &std::collections::HashSet<application::CategoryId>,
    id: application::CategoryId,
) -> std::collections::HashSet<application::CategoryId> {
    let mut next = cur.clone();
    if next.contains(&id) {
        next.remove(&id);
    } else {
        next.insert(id);
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cal(bg: &str) -> application::Calendar {
        let id = application::CalendarId::generate();
        application::Calendar {
            id,
            source: application::SourceRef::local(application::AccountId::generate()),
            title: "t".into(),
            color: application::CalendarColor::new(bg, Some("#111111")).unwrap(),
            visible: true,
        }
    }

    #[test]
    fn aliases_replace_title_and_blank_is_ignored() {
        let a = cal("#5AB98B");
        let b = cal("#039BE5");
        let mut m = HashMap::new();
        m.insert(a.id.to_string(), "  팀 일정  ".to_string());
        m.insert(b.id.to_string(), "   ".to_string());
        let out = merge_aliases(vec![a, b], &m);
        assert_eq!(out[0].title, "팀 일정", "별칭(앞뒤 공백 제거)");
        assert_eq!(out[1].title, "t", "빈 별칭은 원래 이름");
    }

    #[test]
    fn empty_overrides_returns_unchanged() {
        let list = vec![cal("#5AB98B")];
        let out = merge_color_overrides(list.clone(), &HashMap::new());
        assert_eq!(out, list, "오버라이드 없으면 원본 그대로");
    }

    #[test]
    fn valid_override_replaces_background_keeps_foreground() {
        let c = cal("#5AB98B");
        let id = c.id.to_string();
        let mut ov = HashMap::new();
        ov.insert(id, "#D50000".to_string());
        let out = merge_color_overrides(vec![c], &ov);
        assert_eq!(out[0].color.background, "#D50000", "배경 오버라이드 적용");
        assert_eq!(out[0].color.foreground.as_deref(), Some("#111111"), "전경은 유지");
    }

    #[test]
    fn invalid_hex_is_ignored() {
        let c = cal("#5AB98B");
        let id = c.id.to_string();
        let mut ov = HashMap::new();
        ov.insert(id, "not-a-color".to_string());
        let out = merge_color_overrides(vec![c], &ov);
        assert_eq!(out[0].color.background, "#5AB98B", "무효 색은 무시, 원본 유지");
    }

    #[test]
    fn unmatched_id_leaves_others_untouched() {
        let c = cal("#039BE5");
        let mut ov = HashMap::new();
        ov.insert("01OTHERIDNOTPRESENT0000000".to_string(), "#D50000".to_string());
        let out = merge_color_overrides(vec![c], &ov);
        assert_eq!(out[0].color.background, "#039BE5", "매칭 안 되는 오버라이드는 영향 없음");
    }

    #[test]
    fn toggle_filter_inserts_then_removes() {
        let id = application::CategoryId::generate();
        let other = application::CategoryId::generate();
        let empty = std::collections::HashSet::new();
        let one = toggle_filter(&empty, id);
        assert!(one.contains(&id), "빈 필터 + 행 클릭 = 선택");
        let two = toggle_filter(&one, other);
        assert!(two.contains(&id) && two.contains(&other), "다른 행 클릭 = 다중 선택(합집합)");
        let back = toggle_filter(&two, id);
        assert!(!back.contains(&id) && back.contains(&other), "다시 클릭 = 그 행만 해제");
        let none = toggle_filter(&back, other);
        assert!(none.is_empty(), "마지막 행 해제 = 빈 집합(전체 보기)");
    }
}
