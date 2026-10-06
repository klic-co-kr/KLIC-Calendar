//! 이벤트 생성·편집 팝오버 (PRD §11, §17.1 Phase 5 B-II).
//!
//! 열림 관리는 `ui.editor: Signal<Option<EventDraft>>`(§11.1 transient)다.
//! 데이터 경로는 dispatch 경계만: ListCalendars(마운트 1회) → 폼 →
//! `viewmodel::build_event` 조립 → `dispatch_write`로
//! CreateEvent/UpdateEvent/DeleteEvent. 성공 시 version bump(내장)로 목록이
//! 재로딩되고 팝오버를 닫는다 — 컴포넌트는 저장소를 모른다(§11.2).
//!
//! 판정 기록: rsx 0.6 파서 제한(views.rs:12 선례) — 렌더 입력은 rsx! 앞에서
//! 전부 전개한다. component 함수는 dioxus 관례상 파스칼 케이스.

#![allow(non_snake_case)]

use application::chrono::NaiveDate;
use application::{
    AppCommand, Calendar, CalendarId, CommandEffect, CreateEventInput, UpdateEventInput,
};
use dioxus::prelude::*;

use crate::context;
use crate::state::{EventDraft, UiState};
use crate::viewmodel;
use crate::views::dispatch_write;

/// 캘린더 옵션 렌더 입력 — select 대신 버튼열(v1은 로컬 1행 가정).
struct CalOption {
    id: CalendarId,
    label: String,
    color: String,
    active: bool,
}

/// 종료 **time 입력**의 심야 스냅 판정(B-II 재리뷰 MEDIUM A 규약 — 순수).
/// date 자체 변경(delta 동반 이동 규약)은 종료시각 편집이 아니므로 대상
/// 아니다 — 이 함수는 종료 time oninput에서만 호출된다.
///
/// - 당일 base(`end_date`가 `None`이거나 `date` 이하): 기존 동작 — 스냅 없음.
/// - 심야 base(`end_date` > `date`): 입력 시각이 시작일 당일 기준 `start`보다
///   늦으면 `end_date`를 시작일로 스냅한다(당일 축소 의도 존중 — 기존
///   +24h 연장으로 해석하지 않는다). `start` 이전·같은 시각이면 심야 의로
///   보고 base `end_date`를 유지한다.
/// - 파싱 불가(input type=time 부분 입력)는 판정 보류 — 기존 `end_date`.
fn snap_end_date_on_end_time(draft: &EventDraft, end_input: &str) -> Option<NaiveDate> {
    let base = draft.end_date?;
    if base <= draft.date {
        return draft.end_date;
    }
    let (Some(start), Some(end)) =
        (viewmodel::parse_hhmm(&draft.start), viewmodel::parse_hhmm(end_input))
    else {
        return draft.end_date;
    };
    let start_min = start.0 * 60 + start.1;
    let end_min = end.0 * 60 + end.1;
    if end_min > start_min {
        Some(draft.date)
    } else {
        draft.end_date
    }
}

/// 생성·편집 팝오버 — 제목·날짜·시각·종일·캘린더·(편집 시)삭제.
pub fn EventEditor() -> Element {
    let mut ui = use_context::<UiState>();
    let tz = context::ctx().view_tz.clone();

    // 폼 상태 — 열림 시점의 draft 복제로 두 방향 바인딩한다.
    let initial = ui.editor.read().clone().unwrap_or_else(|| {
        let tz = context::ctx().view_tz.clone();
        EventDraft::new_event(viewmodel::today(&tz))
    });
    let initial = {
        let mut d = initial;
        let dur = ui.settings.peek().as_ref().map_or(60, |v| v.default_duration);
        viewmodel::apply_default_duration(&mut d, dur);
        if let Some(t) = &d.target {
            let id = t.id.to_string();
            d.dday = ui.settings.peek().as_ref().is_some_and(|v| v.dday_events.contains(&id));
        }
        d
    };
    let mut draft = use_signal(|| initial);
    // 닫힘(언마운트) 시 입력 포커스 게이트 해제 — 포커스된 입력이 DOM에서
    // 사라지면 blur가 오지 않아 단축키가 계속 막히던 결함(s20 실측).
    use_drop(move || {
        ui.set_input_focused(false);
        ui.set_composing(false);
    });

    // 팝오버 위치 — 마운트 직전 1.5초 안의 포인터 누름이 있으면 그 옆에,
    // 없으면(키보드 C·N, 팔레트) 기존 우상단 고정. 화면 밖이면 마운트 후
    // 측정해 반대편으로 뒤집고 세로는 창 안으로 끌어온다(호버 카드와 같은 방식).
    let anchor = use_hook(|| {
        ui.last_pointer
            .peek()
            .filter(|(_, _, t)| t.elapsed() < std::time::Duration::from_millis(1500))
            .map(|(x, y, _)| (x, y))
    });
    let pos_style = match anchor {
        Some((x, y)) => format!("left:{}px;top:{}px;right:auto;", x + 16.0, (y - 40.0).max(8.0)),
        None => String::new(),
    };
    use_effect(move || {
        let Some((x, _)) = anchor else { return };
        document::eval(&format!(
            "requestAnimationFrame(() => {{ const el = document.querySelector('.editor'); if (!el) return; \
             const r = el.getBoundingClientRect(); \
             if (r.right > innerWidth - 8) el.style.left = Math.max(8, {x} - r.width - 16) + 'px'; \
             if (r.bottom > innerHeight - 30) el.style.top = Math.max(8, innerHeight - 30 - r.height) + 'px'; \
             el.classList.add('anchored'); }})"
        ));
    });

    // ListCalendars 1회 dispatch — v1은 로컬 기본 캘린더 1행 가정.
    // use_effect는 읽은 signal 추적 재실행 모델(0.6)이라 `fetched` 가드로
    // 마운트당 1회를 보장한다.
    let mut calendars: Signal<Vec<Calendar>> = use_signal(Vec::new);
    let mut fetched = use_signal(|| false);
    use_effect(move || {
        if *fetched.read() {
            return;
        }
        fetched.set(true);
        match context::ctx().service.dispatch(AppCommand::ListCalendars) {
            Ok(CommandEffect::Calendars(list)) => {
                // 빈 목록 = 부팅 시딩이 늦거나 실패한 세션(B-II 리뷰 경합) —
                // EnsureLocalCalendar 1회 dispatch 후 재조회 1회. 이 한 번이
                // 전부다(무한 재시도 금지, 부팅 차단도 아님 — 실패하면
                // "캘린더를 불러오는 중…" 표기와 저장 차단에 머른다).
                let list = if list.is_empty() {
                    let _ = context::ctx().service.dispatch(AppCommand::EnsureLocalCalendar);
                    match context::ctx().service.dispatch(AppCommand::ListCalendars) {
                        Ok(CommandEffect::Calendars(re)) => crate::components::calendar_list::apply_color_overrides(re),
                        _ => Vec::new(),
                    }
                } else {
                    crate::components::calendar_list::apply_color_overrides(list)
                };
                // 빈 draft.calendar_id는 첫 캘린더로 채운다 — 시딩된
                // "기본" 로컬 캘린더(§9.2)가 그 대상이다. `read` 임시가
                // if 문 끝까지 살아 있어 write와 충돌하지 않게 bool로
                // 먼저 뽑아낸다.
                let default_id = list.first().map(|c| c.id);
                let needs_default = draft.read().calendar_id.is_none();
                if needs_default {
                    draft.write().calendar_id = default_id;
                }
                calendars.set(list);
            }
            Ok(_) => {}
            Err(e) => context::log(&format!("LIST_CALENDARS_ERR {e:?}")),
        }
    });

    // ── 렌더 입력 준비(signal guard를 짧게 — 값은 clone으로 빼낸다) ──
    let d = draft.read().clone();
    let is_edit = d.target.is_some();
    let title_text = d.title.clone();
    let date_text = d.date.to_string();
    let start_text = d.start.clone();
    let end_text = d.end.clone();
    let all_day = d.all_day;
    // 다일 범위 표기 — base의 실제 범위를 보여 편집 시 단축·이동이
    // 보인다(B-II 리뷰 HIGH — "조용한 범위 훼손"의 인지 장치). 단일일(
    // `end_date` == `date`)은 표기하지 않는다.
    let range_note = match d.end_date {
        Some(end) if end > d.date => {
            let last = end.format("%m-%d");
            if all_day {
                format!("{} ~ {last} 종일", d.date.format("%m-%d"))
            } else {
                format!("~ {last} {}", d.end)
            }
        }
        _ => String::new(),
    };
    let target_id = d.target.as_ref().map(|e| e.id);
    // 회의 노트 대상(일정, 회차 날짜) — 반복은 연 회차, 단일은 시작 날짜.
    let note_key = target_id.map(|id| (id, d.occurrence.unwrap_or(d.date)));
    let has_meeting_note = note_key.is_some_and(|k| ui.note_marks.read().meeting.contains(&k));
    let note_when = {
        let day = d.occurrence.unwrap_or(d.date).format("%-m/%-d (%a)");
        if d.all_day { format!("{day} 종일") } else { format!("{day} {}–{}", d.start, d.end) }
    };
    let note_title = d.title.clone();
    // 반복 회차에서 열었으면 "이 날만 삭제"(EXDATE) 버튼을 따로 둔다.
    let skip_target = d.target.as_ref().zip(d.occurrence).and_then(|(t, occ)| viewmodel::skip_occurrence(t, occ).map(|e| (e, occ)));
    let skip_label = skip_target.as_ref().map(|(_, occ)| format!("{} 만 삭제", occ.format("%-m/%-d")));
    let is_series = d.target.as_ref().is_some_and(|t| t.recurrence.is_some());
    // RSI 17 — 회차에서 열면 폼은 시리즈 첫 날짜를 보여 준다. 저장 범위를 알린다.
    let series_note = d.occurrence.filter(|o| *o != d.date).map(|o| {
        format!("반복 일정: {} 회차에서 열었습니다. 저장하면 반복 전체에 적용됩니다.", o.format("%-m월 %-d일"))
    });
    let location_text = d.location.clone();
    // 템플릿 칩 — 새 일정일 때만(편집 중 덮어쓰기 방지).
    let templates: Vec<crate::state::EventTemplate> = if is_edit {
        Vec::new()
    } else {
        ui.settings.read().as_ref().map(viewmodel::effective_templates).unwrap_or_else(viewmodel::default_templates)
    };
    // 음력 병기(설정 켬) — 날짜 입력 아래 "음력 8월 20일".
    let lunar_hint = ui
        .settings
        .read()
        .as_ref()
        .filter(|v| v.show_lunar)
        .and_then(|_| domain::lunar::to_lunar(d.date))
        .map(|l| l.full_label());
    let conflicts = {
        let items = ui.items.read().as_ref().map(|r| r.items.clone()).unwrap_or_default();
        let cals = ui.calendars.read().clone();
        viewmodel::draft_conflicts(&d, &viewmodel::filter_visible_calendars(items, &cals), &tz)
    };
    let conflict_n = conflicts.len();
    let memo_text = d.description.clone();
    let meeting = viewmodel::find_meeting_link(&d.location).or_else(|| viewmodel::find_meeting_link(&d.title));
    let cal_options: Vec<CalOption> = calendars
        .read()
        .iter()
        .map(|c| CalOption {
            id: c.id,
            label: c.title.clone(),
            color: c.color.background.clone(),
            active: Some(c.id) == d.calendar_id,
        })
        .collect();
    let cal_empty = cal_options.is_empty();
    // 카테고리 드롭다운 — (id 문자열, 표시명). select 값은 문자열이라
    // 역변환은 목록 대조로 한다(CategoryId는 FromStr이 없어 ULID 표기
    // 대조가 규약 — 목록에 없는 값은 자연 폴백 None).
    let cat_selected = d.category_id.map(|c| c.to_string());
    let cat_opts: Vec<(String, String)> = ui
        .categories
        .read()
        .iter()
        .map(|c| (c.id.to_string(), c.name.clone()))
        .collect();
    let category_text = cat_selected.clone().unwrap_or_default();
    let repeat = d.repeat;
    let cur_color_hex: Option<String> = match &d.color {
        Some(domain::EventColor::Hex(h)) => Some(h.to_ascii_uppercase()),
        Some(domain::EventColor::Preset(n)) => Some(viewmodel::preset_color(*n).to_ascii_uppercase()),
        None => None,
    };
    let repeat_until_text = d.repeat_until.map(|u| u.to_string()).unwrap_or_default();
    let show_until = !matches!(repeat, crate::state::RepeatChoice::None | crate::state::RepeatChoice::Custom);
    // 음력 반복은 로컬 캘린더 전용(원격 RRULE에 대응 없음) — 선택 캘린더가
    // 원격이면 옵션을 숨긴다(이미 음력인 일정은 표시 유지).
    let selected_local = calendars
        .read()
        .iter()
        .find(|c| Some(c.id) == d.calendar_id)
        .is_none_or(|c| c.source.provider == application::ProviderKind::Local);
    let lunar_label = viewmodel::lunar_yearly_label(d.date);
    let repeat_opts: Vec<(crate::state::RepeatChoice, String)> = crate::state::RepeatChoice::PRESETS
        .into_iter()
        .filter(|c| *c != crate::state::RepeatChoice::LunarYearly || selected_local || repeat == *c)
        .chain((repeat == crate::state::RepeatChoice::Custom).then_some(crate::state::RepeatChoice::Custom))
        .map(|c| {
            let label = if c == crate::state::RepeatChoice::LunarYearly {
                lunar_label.clone()
            } else {
                viewmodel::repeat_label(c).to_string()
            };
            (c, label)
        })
        .collect();

    rsx! {
        div { class: "editor", style: "{pos_style}",
            // 편집기 안 누름은 바깥 닫기 대상이 아니다 — 기준점만 갱신(복제 등).
            onmousedown: move |e| {
                e.stop_propagation();
                let p = e.client_coordinates();
                ui.last_pointer.set(Some((p.x, p.y, std::time::Instant::now())));
            },
            div { class: "editor-head",
                strong { if is_edit { "일정 편집" } else { "새 일정" } }
                button {
                    class: "detail-close",
                    title: "닫기",
                    onclick: move |_| ui.editor.set(None),
                    "✕"
                }
            }
            if !templates.is_empty() {
                div { class: "editor-templates", "data-testid": "editor-templates",
                    span { class: "editor-dim", "템플릿" }
                    for (i, t) in templates.into_iter().enumerate() {
                        button { key: "tpl-{i}", class: "tpl-chip",
                            title: if t.all_day { format!("{} · 종일", t.title) } else { format!("{} · {}분", t.title, t.minutes) },
                            onclick: {
                                let t = t.clone();
                                move |_| {
                                    let mut w = draft.write();
                                    viewmodel::apply_template(&mut w, &t);
                                }
                            },
                            "{t.title}"
                            span { class: "tpl-del", title: "템플릿 삭제", "data-testid": "tpl-del",
                                onclick: {
                                    let name = t.title.clone();
                                    move |e: MouseEvent| {
                                        e.stop_propagation();
                                        let cur = ui.settings.peek().as_ref().map(viewmodel::effective_templates).unwrap_or_else(viewmodel::default_templates);
                                        let list: Vec<_> = cur.into_iter().filter(|x| x.title != name).collect();
                                        let json = serde_json::to_value(&list).unwrap_or_default();
                                        crate::views::update_setting_pub(&mut ui, "eventTemplates", json, move |v| { v.templates = list; v.templates_set = true; });
                                    }
                                },
                                "×"
                            }
                        }
                    }
                }
            }
            input {
                class: "editor-input",
                placeholder: "제목",
                onfocus: move |_| ui.set_input_focused(true),
                onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                value: "{title_text}",
                oninput: move |e| draft.write().title = e.value(),
            }
            div { class: "editor-row",
                input {
                    class: "editor-input",
                    placeholder: "장소 또는 회의 링크",
                    "data-testid": "editor-location",
                    onfocus: move |_| ui.set_input_focused(true),
                    onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                    value: "{location_text}",
                    oninput: move |e| draft.write().location = e.value(),
                }
                if let Some(m) = meeting.clone() {
                    button { class: "btn join", "data-testid": "editor-join",
                        title: "{m.url}",
                        onclick: move |_| {
                            if let Err(e) = crate::external::open_url(&m.url) {
                                ui.error.set(Some(format!("회의 링크 열기 실패: {e}")));
                            }
                        },
                        "{m.service} 참가"
                    }
                }
            }
            textarea {
                class: "editor-input editor-memo",
                placeholder: "메모",
                "data-testid": "editor-memo",
                rows: "3",
                onfocus: move |_| ui.set_input_focused(true),
                onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                value: "{memo_text}",
                oninput: move |e| draft.write().description = e.value(),
            }
            crate::components::issue_hub::IssueChips { text: memo_text.clone() }
            div { class: "editor-row",
                input {
                    class: "editor-input",
                    r#type: "date",
                    onfocus: move |_| ui.set_input_focused(true),
                    onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                    value: "{date_text}",
                    oninput: move |e| {
                        if let Ok(date) = NaiveDate::parse_from_str(&e.value(), "%Y-%m-%d") {
                            // 시작 날짜 변경은 `end_date`를 같은 delta만큼 함께
                            // 민다(B-II 리뷰 HIGH — 범위 보존 규약, state.rs
                            // `end_date` 문서). 그대로 두면 다일 종일 편집에서
                            // `end_exclusive <= start` 도메인 거부(또는 조용한
                            // 단축)가 된다.
                            let mut d = draft.read().clone();
                            let delta = date - d.date;
                            d.date = date;
                            if let Some(end) = d.end_date {
                                d.end_date = Some(end + delta);
                            }
                            draft.set(d);
                        }
                    },
                }
                label { class: "editor-check",
                    input {
                        r#type: "checkbox",
                        checked: all_day,
                        onchange: move |_| draft.write().all_day = !all_day,
                    }
                    "종일"
                }
                if !range_note.is_empty() {
                    span { class: "editor-dim", "{range_note}" }
                }
            }
            if !all_day {
                div { class: "editor-row",
                    input {
                        class: "editor-input",
                        r#type: "time",
                        onfocus: move |_| ui.set_input_focused(true),
                        onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                        oncompositionstart: move |_| ui.set_composing(true),
                        oncompositionend: move |_| ui.set_composing(false),
                        value: "{start_text}",
                        oninput: move |e| draft.write().start = e.value(),
                    }
                    span { class: "editor-dash", "~" }
                    input {
                        class: "editor-input",
                        r#type: "time",
                        onfocus: move |_| ui.set_input_focused(true),
                        onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                        oncompositionstart: move |_| ui.set_composing(true),
                        oncompositionend: move |_| ui.set_composing(false),
                        value: "{end_text}",
                        // 종료 time 편집의 심야 스냅 규약(B-II 재리뷰 MEDIUM A):
                        // 입력 시각이 시작일 당일 기준 start보다 늦으면
                        // end_date를 시작일로 스냅(당일 축소 의도 존중),
                        // start 이전·같은 시각이면 심야 유지(base end_date).
                        // date 자체 변경(delta 이동)은 이 축이 아니므로
                        // 종료 time oninput에서만 적용한다.
                        oninput: move |e| {
                            let value = e.value();
                            let mut d = draft.read().clone();
                            d.end = value.clone();
                            d.end_date = snap_end_date_on_end_time(&d, &value);
                            draft.set(d);
                        },
                    }
                }
            }
            div { class: "editor-row",
                select {
                    class: "editor-input editor-repeat",
                    "data-testid": "editor-repeat",
                    value: "{repeat.id()}",
                    onchange: move |e| {
                        let c = crate::state::RepeatChoice::from_id(&e.value());
                        let mut w = draft.write();
                        w.repeat = c;
                        if c == crate::state::RepeatChoice::None {
                            w.repeat_until = None;
                        }
                    },
                    for (c, label) in repeat_opts {
                        option { key: "rp-{c.id()}", value: "{c.id()}", selected: c == repeat, "{label}" }
                    }
                }
                if show_until {
                    input {
                        class: "editor-input",
                        r#type: "date",
                        title: "반복 종료일(비우면 계속)",
                        "data-testid": "editor-repeat-until",
                        onfocus: move |_| ui.set_input_focused(true),
                        onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                        oncompositionstart: move |_| ui.set_composing(true),
                        oncompositionend: move |_| ui.set_composing(false),
                        value: "{repeat_until_text}",
                        oninput: move |e| {
                            draft.write().repeat_until = NaiveDate::parse_from_str(&e.value(), "%Y-%m-%d").ok();
                        },
                    }
                }
            }
            div { class: "editor-row",
                if cal_empty {
                    span { class: "editor-dim", "캘린더를 불러오는 중…" }
                }
                for opt in cal_options {
                    button {
                        key: "{opt.id}",
                        class: if opt.active { "cal-opt active" } else { "cal-opt" },
                        onclick: move |_| draft.write().calendar_id = Some(opt.id),
                        span { class: "cal-opt-dot", style: "background:{opt.color}" }
                        "{opt.label}"
                    }
                }
            }
            // 카테고리 — 저장은 별도 SetEventCategory(UpdateEvent·CreateEvent는
            // category를 건드리지 않는다 — 보존 계약). 배정 전용 경로(로컬 전용).
            div { class: "editor-row",
                span { class: "editor-dim", "카테고리" }
                select {
                    class: "editor-input editor-repeat",
                    "data-testid": "editor-category",
                    value: "{category_text}",
                    onchange: move |e| {
                        let v = e.value();
                        draft.write().category_id = ui
                            .categories
                            .read()
                            .iter()
                            .find(|c| c.id.to_string() == v)
                            .map(|c| c.id);
                    },
                    option { value: "", "없음" }
                    for (cid, name) in cat_opts {
                        option {
                            key: "cg-{cid}",
                            value: "{cid}",
                            selected: cat_selected.as_deref() == Some(cid.as_str()),
                            "{name}"
                        }
                    }
                }
            }
            // 일정 색 — 첫 칸 = 캘린더 색(개별 색 해제), 이후 팔레트(calendar-widget 관례).
            div { class: "editor-row editor-colors", "data-testid": "editor-colors",
                span { class: "editor-dim", "색" }
                button {
                    class: if cur_color_hex.is_none() { "cal-color cal-color-auto active" } else { "cal-color cal-color-auto" },
                    title: "캘린더 색",
                    onclick: move |_| draft.write().color = None,
                    "∅"
                }
                for (hex, name) in crate::components::calendar_list::CALENDAR_PALETTE {
                    button {
                        key: "ec-{hex}",
                        class: if cur_color_hex.as_deref() == Some(&hex.to_ascii_uppercase()) { "cal-color active" } else { "cal-color" },
                        title: "{name}",
                        style: "background:{hex}",
                        onclick: move |_| draft.write().color = Some(domain::EventColor::Hex(hex.to_string())),
                    }
                }
            }
            label { class: "editor-check editor-dday", "data-testid": "editor-dday",
                title: "사이드바에 D-day 카운트다운(D-12 · D-Day · D+100)으로 표시",
                input {
                    r#type: "checkbox",
                    checked: d.dday,
                    onchange: move |e| draft.write().dday = e.checked(),
                }
                "D-day로 표시"
            }
            if let Some(n) = &series_note {
                div { class: "editor-dim editor-series-note", "data-testid": "editor-series-note", role: "note", "{n}" }
            }
            if let Some(h) = &lunar_hint {
                div { class: "editor-dim editor-lunar", "data-testid": "editor-lunar", "{h}" }
            }
            if conflict_n > 0 {
                div { class: "editor-conflict", "data-testid": "editor-conflict", role: "status",
                    span { class: "ec-head", "⚠ 겹치는 일정 {conflict_n}개" }
                    for (t, r) in conflicts.iter().take(3) {
                        span { class: "ec-item", "{r} {t}" }
                    }
                }
            }
            div { class: "editor-actions",
                button {
                    class: "btn primary",
                    onclick: move |_| {
                        let d = draft.read().clone();
                        let cal = calendars
                            .read()
                            .iter()
                            .find(|c| Some(c.id) == d.calendar_id)
                            .cloned();
                        match viewmodel::build_event(&d, cal.as_ref(), &tz) {
                            Ok(event) => {
                                let event_id = event.id.to_string();
                                // 저장된 이벤트 id — 편집은 base id 보존(build_event가
                                // id를 건드리지 않는다), 생성은 조립서 발급 id가
                                // CreateEvent로 그대로 적재된다(create_event 계약).
                                let saved_id = event.id;
                                let cmd = match d.target {
                                    Some(_) => AppCommand::UpdateEvent(UpdateEventInput { event }),
                                    None => AppCommand::CreateEvent(CreateEventInput { event }),
                                };
                                if dispatch_write(&mut ui, cmd) {
                                    // 카테고리 배정 — 위 쓰기는 category를 건드리지
                                    // 않는다(보존 계약). 드롭다운에서 바뀐 경우만
                                    // 별도 배정을 발행한다(신규 생성 직후 배정 포함 —
                                    // `original_category_id`가 None이라 첫 배정도
                                    // 여기서 나간다).
                                    if d.category_id != d.original_category_id {
                                        let _ = dispatch_write(
                                            &mut ui,
                                            AppCommand::SetEventCategory {
                                                event_id: saved_id,
                                                category_id: d.category_id,
                                            },
                                        );
                                    }
                                    // D-day 태그 동기화(settings `ddayEvents`) — 바뀐 경우만 쓴다.
                                    let mut list = ui.settings.peek().as_ref().map(|v| v.dday_events.clone()).unwrap_or_default();
                                    let had = list.contains(&event_id);
                                    if d.dday != had {
                                        if d.dday {
                                            list.push(event_id);
                                        } else {
                                            list.retain(|x| *x != event_id);
                                        }
                                        crate::views::update_setting_pub(&mut ui, "ddayEvents", serde_json::json!(list.clone()), move |v| v.dday_events = list);
                                    }
                                    // 할 일에서 끌어 만든 일정 — 그 할 일의 마감을 이 날로(타임블로킹).
                                    if let Some(tid) = d.from_task {
                                        let task = ui.tasks.peek().iter().find(|t| t.id == tid).cloned();
                                        if let Some(mut task) = task {
                                            if task.due != Some(d.date) {
                                                task.due = Some(d.date);
                                                let _ = dispatch_write(&mut ui, AppCommand::UpdateTask(application::UpdateTaskInput { task }));
                                            }
                                            crate::components::task_panel::reload_tasks(&mut ui);
                                            ui.notice.set(Some(format!("할 일 '{}'을 {} {}에 배치했습니다.", d.title.trim(), d.date.format("%-m월 %-d일"), d.start)));
                                        }
                                    }
                                    ui.editor.set(None);
                                    // 저장한 날 잠깐 강조(timeless) — 1.2초 뒤 해제.
                                    let day = d.date;
                                    ui.flash_date.set(Some(day));
                                    let mut flash = ui.flash_date;
                                    // 편집기는 곧 언마운트되므로 루트 스코프에 건다(스코프 취소 방지).
                                    dioxus::dioxus_core::spawn_forever(async move {
                                        tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                                        if *flash.peek() == Some(day) {
                                            flash.set(None);
                                        }
                                    });
                                }
                            }
                            Err(msg) => {
                                context::log(&format!("EDITOR_INVALID {msg}"));
                                ui.error.set(Some(msg));
                            }
                        }
                    },
                    "저장"
                }
                button {
                    class: "btn",
                    "data-testid": "editor-save-template",
                    title: "제목·길이·장소·메모·색을 템플릿으로 저장",
                    onclick: move |_| {
                        let d = draft.read().clone();
                        match viewmodel::template_from_draft(&d) {
                            Some(t) => {
                                let name = t.title.clone();
                                let cur = ui.settings.peek().as_ref().map(viewmodel::effective_templates).unwrap_or_else(viewmodel::default_templates);
                                let list = viewmodel::upsert_template(&cur, t);
                                let json = serde_json::to_value(&list).unwrap_or_default();
                                if crate::views::update_setting_pub(&mut ui, "eventTemplates", json, move |v| { v.templates = list; v.templates_set = true; }) {
                                    ui.notice.set(Some(format!("템플릿 '{name}'을 저장했습니다 — 새 일정에서 고를 수 있습니다")));
                                }
                            }
                            None => ui.error.set(Some("템플릿으로 저장하려면 제목을 입력해 주세요".into())),
                        }
                    },
                    "템플릿 저장"
                }
                if is_edit {
                    button {
                        class: "btn",
                        title: "같은 시각·캘린더로 새 일정",
                        onclick: move |_| {
                            // 에디터는 마운트 유지 — 로컬 폼 signal도 함께 교체한다.
                            let copy = draft.read().duplicate();
                            draft.set(copy.clone());
                            ui.selected.set(None);
                            ui.editor.set(Some(copy));
                        },
                        "복제"
                    }
                    if let Some((nid, ndate)) = note_key {
                        button {
                            class: "btn",
                            "data-testid": "editor-meeting-note",
                            title: "이 일정의 회의 노트(로컬 저장, Google 메모 반영 선택)",
                            onclick: move |_| {
                                ui.editor.set(None);
                                crate::notes::open_meeting(&mut ui, nid, ndate, note_title.clone(), note_when.clone());
                            },
                            crate::icons::IcMemo {}
                            "{crate::components::note_panel::meeting_button_label(has_meeting_note)}"
                        }
                    }
                    if let (Some((ev, _)), Some(label)) = (skip_target.clone(), skip_label.clone()) {
                        button {
                            class: "btn danger",
                            "data-testid": "editor-skip-occurrence",
                            title: "반복 중 이 날짜만 빼고 나머지는 유지",
                            onclick: move |_| {
                                if dispatch_write(&mut ui, AppCommand::UpdateEvent(UpdateEventInput { event: ev.clone() })) {
                                    ui.selected.set(None);
                                    ui.editor.set(None);
                                }
                            },
                            "{label}"
                        }
                    }
                    button {
                        class: "btn danger",
                        title: if is_series { "반복 일정 전체 삭제" } else { "삭제" },
                        onclick: move |_| {
                            if let Some(id) = target_id {
                                if dispatch_write(&mut ui, AppCommand::DeleteEvent(id)) {
                                    ui.selected.set(None);
                                    ui.editor.set(None);
                                }
                            }
                        },
                        if is_series { "모두 삭제" } else { "삭제" }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod snap_tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("날짜")
    }

    /// 심야 base(10-01 23:00 → 10-02 01:00)에서 종료를 23:30로 편집 —
    /// start보다 늦으므로 10-01 당일로 스냅한다(기존 +24h30m 연장 금지).
    #[test]
    fn overnight_end_time_after_start_snaps_to_start_day() {
        let mut d = EventDraft::new_event(date(2026, 10, 1));
        d.start = "23:00".to_string();
        d.end = "01:00".to_string();
        d.end_date = Some(date(2026, 10, 2));
        assert_eq!(snap_end_date_on_end_time(&d, "23:30"), Some(date(2026, 10, 1)));
    }

    /// 같은 base에서 종료를 00:30(당일 기준 start 이전)·23:00(같은 시각)로
    /// 편집 — 심야 의도로 base end_date를 유지한다.
    #[test]
    fn overnight_end_time_at_or_before_start_keeps_overnight() {
        let mut d = EventDraft::new_event(date(2026, 10, 1));
        d.start = "23:00".to_string();
        d.end = "01:00".to_string();
        d.end_date = Some(date(2026, 10, 2));
        assert_eq!(snap_end_date_on_end_time(&d, "00:30"), Some(date(2026, 10, 2)));
        assert_eq!(
            snap_end_date_on_end_time(&d, "23:00"),
            Some(date(2026, 10, 2)),
            "start와 같은 시각은 심야 유지"
        );
    }

    /// 당일 base(end_date None·당일)는 기존 동작 — 스냅 판정 자체를 하지
    /// 않는다. 파싱 불가 부분 입력도 판정 보류로 기존 end_date를 유지한다.
    #[test]
    fn same_day_base_and_partial_input_are_untouched() {
        let mut d = EventDraft::new_event(date(2026, 10, 1));
        d.start = "09:00".to_string();
        d.end = "10:00".to_string();
        assert_eq!(snap_end_date_on_end_time(&d, "22:00"), None, "end_date None");
        d.end_date = Some(date(2026, 10, 1));
        assert_eq!(snap_end_date_on_end_time(&d, "22:00"), Some(date(2026, 10, 1)), "당일 base");
        d.end_date = Some(date(2026, 10, 2));
        assert_eq!(
            snap_end_date_on_end_time(&d, "2"),
            Some(date(2026, 10, 2)),
            "부분 입력은 판정 보류"
        );
    }
}
