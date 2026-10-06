//! 하단 상태바 (22px) — VS Code 상태바 관례: 왼쪽 = 앱 전역 상태(동기화·
//! 전송 대기·위젯), 가운데 = 다음 일정 카운트다운(MinMaxCal·NextEvent 류
//! 메뉴바 앱 패턴), 오른쪽 = 문맥 정보(보이는 일정 수·배율·시간대·시계·도움말).
//!
//! 데이터 경로는 dispatch 경계만(§11.2): 다음 일정은 `LoadRange(now, now+7일)`
//! 을 30초마다(그리고 쓰기 version 변화마다) 1회 조회한다 — 표시 창과 무관하게
//! "지금 이후"를 봐야 해서 화면 로드 결과를 재사용하지 않는다.

#![allow(non_snake_case)]

use application::chrono::{Duration, Timelike, Utc};
use application::{AppCommand, CommandEffect};
use dioxus::prelude::*;

use crate::context;
use crate::state::{AppMode, UiState};
use crate::viewmodel;

/// 다음 일정 조회 창.
const NEXT_WINDOW_DAYS: i64 = 7;
/// 시계·카운트다운 갱신 주기.
const TICK: std::time::Duration = std::time::Duration::from_secs(30);

pub fn StatusBar() -> Element {
    let mut ui = use_context::<UiState>();
    let mode = *ui.app_mode.read();
    let mut quick_open = ui.quick_menu;
    let quick_templates = ui
        .settings
        .read()
        .as_ref()
        .map(viewmodel::effective_templates)
        .unwrap_or_else(viewmodel::default_templates);
    let mut tick = use_signal(|| 0u64);
    use_future(move || async move {
        loop {
            tokio::time::sleep(TICK).await;
            let n = *tick.peek() + 1;
            tick.set(n);
        }
    });
    // 다음 일정 — tick·version·캘린더 표시 변경 시 재조회.
    let mut upcoming = use_signal(Vec::<application::OccurrenceItem>::new);
    use_effect(move || {
        let _ = *tick.read();
        let _ = *ui.version.read();
        let now = Utc::now();
        let window = application::DateRange {
            start: (now - Duration::hours(12)).into(),
            end: (now + Duration::days(NEXT_WINDOW_DAYS)).into(),
        };
        if let Ok(CommandEffect::Range(mut r)) =
            context::ctx().service.dispatch(AppCommand::LoadRange(window))
        {
            crate::privacy::apply_items(&mut r.items);
            upcoming.set(r.items);
        }
    });
    let _ = *tick.read();
    let ctx = context::ctx();
    let tz = ctx.view_tz.clone();
    let now = Utc::now();
    let calendars = ui.calendars.read().clone();
    let visible = viewmodel::filter_visible_calendars(upcoming.read().clone(), &calendars);
    let next = viewmodel::next_up(&visible, now, &tz);
    let today = viewmodel::today(&tz);
    let allday_today = if next.is_none() { viewmodel::today_allday(&visible, today) } else { None };
    let next_render = next.as_ref().map(|n| {
        let color = viewmodel::event_color(&n.item.event, &calendars);
        let cls = if n.ongoing {
            "sb-next ongoing"
        } else if n.minutes <= 10 {
            "sb-next soon"
        } else {
            "sb-next"
        };
        let join = viewmodel::show_join(n).then(|| viewmodel::meeting_link(&n.item.event)).flatten();
        (viewmodel::countdown_label(n, today), n.item.event.title.clone(), color, cls, n.item.clone(), join)
    });

    // 왼쪽 — 동기화(전송 대기) 상태·위젯.
    let snap = ctx.service.snapshot();
    let (sync_cls, sync_label) = if snap.outbox.failed > 0 {
        ("sb-item warn", format!("전송 실패 {}", snap.outbox.failed))
    } else if snap.outbox.pending > 0 {
        ("sb-item", format!("전송 대기 {}", snap.outbox.pending))
    } else {
        ("sb-item ok", "저장됨".to_string())
    };
    let overlay = viewmodel::overlay_label(snap.overlay);

    // 오른쪽 — 화면 일정 수·배율·시간대·시계.
    let shown = {
        let items = ui.items.read().clone().map(|r| r.items).unwrap_or_default();
        let items = viewmodel::filter_visible_calendars(items, &calendars);
        // 회차 수(반복 일정의 각 회차 포함) — 사이드바 캘린더 개수와 같은 기준.
        items.len()
    };
    let zoom = (*ui.ui_scale.read() * 100.0).round() as i64;
    let user_zoom = ui.settings.read().as_ref().map_or(1.0, |v| v.ui_zoom);
    let zoom_title = format!("화면 배율 {zoom}% (창 크기 자동 × 사용자 {}%)", (user_zoom * 100.0).round() as i64);
    let local = now.with_timezone(&tz.tz());
    let clock = format!("{:02}:{:02}", local.hour(), local.minute());
    let tz_label = local.format("%Z").to_string();

    // 활성 메모 단어·글자 수 — read()로 구독해 키 입력·탭 전환마다 다시 센다(peek는 갱신을 놓친다).
    let memo_count = ui.note_tabs.read().active().and_then(|id| {
        ui.note_docs.read().get(&id).map(|d| {
            let words = d.latest.split_whitespace().count();
            let chars = d.latest.chars().filter(|c| !c.is_whitespace()).count();
            let mut s = format!("{words}단어 {chars}자");
            if let Some((td, tt)) = crate::notes::checklist_progress(&d.latest) {
                s.push_str(&format!(" · 할 일 {td}/{tt}"));
            }
            s
        })
    });
    rsx! {
        div { class: "statusbar", role: "status", "aria-live": "polite",
            div { class: "sb-left",
                // 화면 전환 세그먼트 — 캘린더 ↔ 메모 워크스페이스 ↔ 생활(⌘⇧M·⌘⇧L과 동일 경로).
                div { class: "sb-mode", role: "group", "aria-label": "화면 전환", "data-testid": "sb-mode",
                    button { class: if mode == AppMode::Calendar { "sb-seg active" } else { "sb-seg" },
                        title: "캘린더 (⌘⇧M)",
                        onclick: move |_| crate::notes::set_mode(&mut ui, AppMode::Calendar),
                        crate::icons::IcCalendar {}
                        "캘린더"
                    }
                    button { class: if mode == AppMode::Notes { "sb-seg active" } else { "sb-seg" },
                        title: "노트 (⌘⇧M)",
                        onclick: move |_| crate::notes::set_mode(&mut ui, AppMode::Notes),
                        crate::icons::IcMemo {}
                        "노트"
                    }
                    button { class: if mode == AppMode::Life { "sb-seg active" } else { "sb-seg" },
                        title: "생활 (⌘⇧L)",
                        "data-testid": "sb-mode-life",
                        onclick: move |_| crate::notes::set_mode(&mut ui, AppMode::Life),
                        crate::icons::IcLife {}
                        "생활"
                    }
                }
                // 빠른 추가(템플릿) — 누르면 위로 목록, 고르면 다음 30분 칸으로 편집기.
                // 메모 모드에선 새 메모 버튼으로 대체(워크스페이스 진입점).
                if mode == AppMode::Calendar {
                div { class: "sb-quick-wrap",
                    button { class: "sb-quick", "data-testid": "sb-quick", title: "템플릿으로 빠른 일정 추가",
                        // 토글 버튼 자체의 누름은 바깥 닫기에서 제외.
                        onmousedown: move |e| e.stop_propagation(),
                        onclick: move |_| {
                            let open = *quick_open.peek();
                            quick_open.set(!open);
                        },
                        crate::icons::IcPlus {}
                        "빠른 추가"
                    }
                    if *quick_open.read() {
                        div { class: "sb-quick-menu", "data-testid": "sb-quick-menu", role: "menu",
                            onmousedown: move |e| e.stop_propagation(),
                            button { class: "sbq-item", role: "menuitem",
                                onclick: move |_| {
                                    quick_open.set(false);
                                    let now = application::chrono::Utc::now().with_timezone(&context::ctx().view_tz.tz()).naive_local();
                                    ui.selected.set(None);
                                    ui.editor.set(Some(viewmodel::quick_draft(None, now)));
                                },
                                span { class: "sbq-dot", style: "background:var(--dim)" }
                                span { class: "sbq-title", "빈 일정" }
                                span { class: "sbq-meta", "1시간" }
                            }
                            for (i, t, meta) in quick_templates.into_iter().enumerate().map(|(i, t)| {
                                let meta = if t.all_day { "종일".to_string() } else if t.minutes % 60 == 0 { format!("{}시간", t.minutes / 60) } else { format!("{}분", t.minutes) };
                                (i, t, meta)
                            }) {
                                button { key: "sbq-{i}", class: "sbq-item", role: "menuitem",
                                    onclick: {
                                        let t = t.clone();
                                        move |_| {
                                            quick_open.set(false);
                                            let now = application::chrono::Utc::now().with_timezone(&context::ctx().view_tz.tz()).naive_local();
                                            ui.selected.set(None);
                                            ui.editor.set(Some(viewmodel::quick_draft(Some(&t), now)));
                                        }
                                    },
                                    span { class: "sbq-dot", style: "background:{t.color.as_deref().unwrap_or(\"var(--accent)\")}" }
                                    span { class: "sbq-title", "{t.title}" }
                                    span { class: "sbq-meta", "{meta}" }
                                }
                            }
                        }
                    }
                }
                } else if mode == AppMode::Notes {
                    button { class: "sb-quick", "data-testid": "sb-quick-memo", title: "새 메모 탭 (⌘N)",
                        onclick: move |_| { crate::notes::new_memo(&mut ui); },
                        crate::icons::IcPlus {}
                        "새 메모"
                    }
                }
                if ui.focus.read().is_some() {
                    FocusChip {}
                }
                span { class: "{sync_cls}", title: "로컬 저장·원격 전송 상태",
                    if snap.outbox.failed > 0 { crate::icons::IcAlert {} }
                    else if snap.outbox.pending > 0 { crate::icons::IcRefresh {} }
                    else { crate::icons::IcCheck {} }
                    " {sync_label}"
                }
                // 메모 저장 배지 — 자동 저장·확정 결과(저장 중/저장됨/실패).
                if mode == AppMode::Notes {
                    match ui.note_badge.read().clone() {
                        crate::state::NoteBadge::Saving => rsx! { span { class: "sb-item", "저장 중…" } },
                        crate::state::NoteBadge::Saved => rsx! { span { class: "sb-item ok", "메모 저장됨" } },
                        crate::state::NoteBadge::Failed(e) => rsx! { span { class: "sb-item warn", title: "{e}", crate::icons::IcAlert {} } },
                        crate::state::NoteBadge::Idle => rsx! {},
                    }
                }
                if mode == AppMode::Notes {
                    if let Some(c) = memo_count.clone() {
                        span { class: "sb-item sb-dim", title: "활성 메모 단어·글자 수", "{c}" }
                    }
                }
                span { class: "sb-item sb-dim", title: "데스크톱 위젯 모드", "{overlay}" }
            }
            div { class: "sb-center",
                if let Some((label, title, color, cls, item, join)) = next_render {
                    button { class: "{cls}", title: "{title} — 클릭하면 상세",
                        onclick: move |_| crate::views::open_event(&mut ui, &item),
                        span { class: "sb-dot", style: "background:{color}" }
                        span { class: "sb-when", "{label}" }
                        span { class: "sb-title", "{title}" }
                    }
                    if let Some(m) = join {
                        button { class: "sb-join", "data-testid": "sb-join",
                            title: "{m.service} 회의 참가 — {m.url}",
                            onclick: move |_| {
                                if let Err(e) = crate::external::open_url(&m.url) {
                                    ui.error.set(Some(format!("회의 링크 열기 실패: {e}")));
                                }
                            },
                            "참가"
                        }
                    }
                } else if let Some((label, item)) = allday_today {
                    button { class: "sb-next", "data-testid": "sb-allday", title: "클릭하면 상세",
                        onclick: move |_| crate::views::open_event(&mut ui, &item),
                        span { class: "sb-when", "{label}" }
                    }
                } else {
                    span { class: "sb-item sb-dim", "7일 안에 예정된 일정 없음" }
                }
            }
            div { class: "sb-right",
                span { class: "sb-item sb-dim", title: "현재 화면의 일정 수", "일정 {shown}" }
                span { class: "sb-zoom",
                    button { class: "sb-zbtn", title: "축소 (Ctrl -)", "aria-label": "축소",
                        onclick: move |_| crate::views::set_user_zoom(&mut ui, -1), "−" }
                    button { class: "sb-zval", title: "{zoom_title} — 클릭하면 사용자 배율 초기화 (Ctrl 0)",
                        onclick: move |_| crate::views::set_user_zoom(&mut ui, 0), "{zoom}%" }
                    button { class: "sb-zbtn", title: "확대 (Ctrl +)", "aria-label": "확대",
                        onclick: move |_| crate::views::set_user_zoom(&mut ui, 1), "+" }
                }
                span { class: "sb-item sb-dim", title: "표시 시간대 {tz.as_str()}", "{tz_label}" }
                span { class: "sb-item sb-clock", "{clock}" }
                button { class: "sb-help", title: "단축키 (?)", "aria-label": "단축키 도움말",
                    onclick: move |_| {
                        let next = !*ui.help_open.read();
                        ui.help_open.set(next);
                    },
                    "?"
                }
            }
        }
    }
}

/// 집중 타이머 칩(eventpomo·RustCal·Bubo) — 세션이 있을 때만 마운트되어 1초
/// 틱을 돈다(없으면 타이머 비용 0). 끝나면 알림 사운드 + 알림 바, 세션 해제.
#[component]
fn FocusChip() -> Element {
    let mut ui = use_context::<UiState>();
    let mut sec = use_signal(|| 0u64);
    use_future(move || async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            let n = *sec.peek() + 1;
            sec.set(n);
        }
    });
    let _ = *sec.read();
    let Some(session) = ui.focus.read().clone() else { return rsx! {} };
    let now = Utc::now();
    let (left, frac, done) = viewmodel::focus_remaining(&session, now);
    if done {
        let label = session.label.clone();
        let minutes = (session.ends - session.started).num_minutes().max(1);
        // 렌더 중 신호 쓰기는 다음 틱으로 미룬다(0.7 — 렌더 중 write 경고 회피). 칩이 곧
        // 언마운트되므로 루트 스코프에 걸고, 같은 세션일 때만 1회 처리(재렌더 중복 방지).
        let done_session = session.clone();
        dioxus::dioxus_core::spawn_forever(async move {
            if ui.focus.peek().as_ref() != Some(&done_session) {
                return;
            }
            ui.focus.set(None);
            record_focus(&mut ui, minutes as u32);
            crate::sound::play_current();
            context::log(&format!("FOCUS_DONE label={label} min={minutes}"));
            ui.notice.set(Some(format!("{label} {minutes}분을 마쳤습니다. 잠깐 쉬어 가세요.")));
        });
    }
    let pct = format!("{:.1}", frac * 100.0);
    let title = format!("{} · 클릭하면 멈춤", session.label);
    rsx! {
        button { class: "sb-focus", "data-testid": "sb-focus", title: "{title}", "aria-label": "집중 타이머 {left} 남음, 멈추기",
            style: "--prog:{pct}%",
            onclick: move |_| {
                // 중간에 멈춰도 한 만큼은 기록(1분 미만 제외).
                let cur = ui.focus.peek().clone();
                if let Some(f) = cur {
                    let done = (Utc::now() - f.started).num_minutes().clamp(0, (f.ends - f.started).num_minutes()) as u32;
                    record_focus(&mut ui, done);
                }
                ui.focus.set(None);
            },
            span { class: "sb-focus-ring", "aria-hidden": "true" }
            span { class: "sb-focus-label", "{session.label}" }
            span { class: "sb-focus-time", "{left}" }
        }
    }
}

/// 집중 기록 영속(settings `focusLog`) — 통계 탭 "집중 시간" 카드.
fn record_focus(ui: &mut UiState, minutes: u32) {
    if minutes == 0 {
        return;
    }
    let today = viewmodel::today(&context::ctx().view_tz);
    let cur = ui.settings.peek().as_ref().map(|s| s.focus_log.clone()).unwrap_or_default();
    let next = viewmodel::push_focus_log(&cur, today, minutes);
    let json = serde_json::to_value(&next).unwrap_or_default();
    crate::views::update_setting_pub(ui, "focusLog", json, move |s| s.focus_log = next);
}
