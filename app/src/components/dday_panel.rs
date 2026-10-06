//! D-day 패널 — 편집기에서 "D-day로 표시"한 일정의 카운트다운(사이드바).
//!
//! 한국 D-Day 앱 관례(GitHub oneoneoneoneoneoneone/D-Day·yujaehui/DearDay·
//! hololee/d-day): 남은 날 D-N, 당일 D-Day, 지난 날 D+N(사귄 날·전역일 카운트업).
//! 반복 일정(생일·음력 기념일)은 다음 회차로 센다.

#![allow(non_snake_case)]

use application::chrono::Duration;
use application::{AppCommand, CommandEffect};
use dioxus::prelude::*;

use crate::context;
use crate::state::UiState;
use crate::viewmodel;

pub fn DdayPanel() -> Element {
    let mut ui = use_context::<UiState>();
    let tagged = ui.settings.read().as_ref().map(|v| v.dday_events.clone()).unwrap_or_default();
    let mut items = use_signal(Vec::<viewmodel::DdayItem>::new);
    {
        let tagged = tagged.clone();
        use_effect(use_reactive!(|tagged| {
            let _ = *ui.version.read();
            if tagged.is_empty() {
                items.set(Vec::new());
                return;
            }
            let tz = context::ctx().view_tz.clone();
            let today = viewmodel::today(&tz);
            let window = application::DateRange {
                start: tz.resolve_wall_clock((today - Duration::days(400)).and_hms_opt(0, 0, 0).expect("자정")),
                end: tz.resolve_wall_clock((today + Duration::days(400)).and_hms_opt(0, 0, 0).expect("자정")),
            };
            if let Ok(CommandEffect::Range(mut r)) = context::ctx().service.dispatch(AppCommand::LoadRange(window)) {
                crate::privacy::apply_items(&mut r.items);
                items.set(viewmodel::dday_items(&tagged, &r.items, today, &tz));
            }
        }));
    }
    let list = items.read().clone();
    if list.is_empty() {
        return rsx! {};
    }
    rsx! {
        div { class: "ddaypanel", "data-testid": "dday-panel",
            div { class: "side-title", "D-day" }
            for x in list {
                button { key: "dd-{x.id}", class: "dday-row",
                    title: "{x.date}",
                    onclick: move |_| crate::views::open_event(&mut ui, &x.item),
                    span { class: if x.label == "D-Day" { "dday-badge today" } else if x.label.starts_with("D+") { "dday-badge past" } else { "dday-badge" }, "{x.label}" }
                    span { class: "dday-title", "{x.title}" }
                    span { class: "dday-date", "{x.date.format(\"%m/%d\")}" }
                }
            }
        }
    }
}
