//! 미니 월력 (U3 — 계획 §2 #4 · §1 Sidebar).
//!
//! 계약: `mini_anchor`는 본 그리드 앵커와 독립이다(무간섭 — ‹› 이동이 본
//! 그리드를 건드리지 않는다). 셀 클릭만 본 앵커를 옮긴다. 데이터 밀도는
//! `ui.items` 스냅샷 재사용 — **별도 LoadRange 발행 없음, LOAD_GENERATION
//! 무접촉**(계획 §3 U3 명시). 그리드 산출은 [`viewmodel::month_grid`]
//! (U1 일요일 시작 42셀)을 그대로 재사용한다.

#![allow(non_snake_case)]

use crate::state::UiState;
use crate::viewmodel;
use application::chrono::Datelike;
use dioxus::prelude::*;

/// 미니 셀 렌더 입력 — rsx 본문 let 회피(사전 전개).
struct MiniCell {
    key: String,
    cls: String,
    daynum: String,
    dot: bool,
    date: application::chrono::NaiveDate,
}

pub fn MiniCalendar() -> Element {
    let mut ui = use_context::<UiState>();
    let tz = crate::context::ctx().view_tz.clone();
    let mini = *ui.mini_anchor.read();
    let raw_items = ui
        .items
        .read()
        .clone()
        .map(|r| r.items)
        .unwrap_or_default();
    let density = viewmodel::density_counts(&raw_items, &tz);
    // 주 시작은 설정(weekMon)을 따른다 — 본 그리드·주 뷰와 같은 기준.
    let week_mon = ui.settings.read().as_ref().is_none_or(|v| v.week_mon);
    let grid = viewmodel::month_grid(mini, &tz, week_mon);
    let dows = viewmodel::dow_headers(week_mon);
    let title = format!("{}년 {}월", mini.year(), mini.month());
    let show_hol = ui.settings.read().as_ref().is_none_or(|v| v.show_holidays_kr);
    // 앞뒤 달 칸(12월 말·1월 초)도 맞게 — 앵커 전후 연도 공휴일 모두.
    let holidays: Vec<domain::holidays_kr::Holiday> = if show_hol {
        (mini.year() - 1..=mini.year() + 1).flat_map(domain::holidays_kr::korean_holidays).collect()
    } else {
        Vec::new()
    };
    // 본 화면 범위(RSI 16) — 주·일·N주 월 보기일 때 미니 칸에 옅게 칠한다.
    let span = {
        let weeks = ui.settings.read().as_ref().map_or(6, |v| viewmodel::clamp_month_weeks(v.month_weeks));
        viewmodel::visible_span(*ui.view.read(), *ui.anchor.read(), week_mon, weeks)
    };
    // 주 음영 밴드(RSI 16 교정) — 본 화면 범위가 월 전체일 때는 칸 전체가
    // 칠해져 의미가 없다. 밴드는 앵커 날짜가 속한 주(그리드 행)로 잡고,
    // 앵커가 표시 달 밖이면 오늘 주(있을 때만)가 대신한다. 주 보기처럼
    // 범위가 한 주면 앵커 주와 같아 기존 모습과 동일하다.
    let band_basis = {
        let a = *ui.anchor.read();
        if grid.iter().any(|c| c.date == a) {
            a
        } else {
            let t = viewmodel::today(&tz);
            if grid.iter().any(|c| c.date == t) { t } else { a }
        }
    };
    let band_row: Option<usize> = grid.iter().position(|c| c.date == band_basis).map(|i| i / 7);
    let cells: Vec<MiniCell> = grid
        .iter()
        .enumerate()
        .map(|(idx, cell)| {
            let mut cls = String::from("mini-cell");
            match viewmodel::day_tone(cell.date, &holidays) {
                "red" => cls.push_str(" red"),
                "sat" => cls.push_str(" sat"),
                _ => {}
            }
            if !cell.in_month {
                cls.push_str(" out");
            }
            if cell.is_today {
                cls.push_str(" today");
            }
            let _ = span; // 범위 밴드는 주 음영으로 대체(위 주석) — 향후 범위 표시 복원 시 사용.
            if let Some(row) = band_row {
                if idx / 7 == row {
                    cls.push_str(" inview");
                    // 주 단위 띠 — 행의 처음·끝 칸만 둥글게.
                    if idx % 7 == 0 {
                        cls.push_str(" inview-s");
                    }
                    if idx % 7 == 6 {
                        cls.push_str(" inview-e");
                    }
                }
            }
            MiniCell {
                key: cell.date.to_string(),
                cls,
                daynum: cell.date.day().to_string(),
                dot: density.get(&cell.date).is_some_and(|n| *n > 0),
                date: cell.date,
            }
        })
        .collect();
    rsx! {
        div { class: "mini",
            div { class: "mini-head",
                button { class: "mini-nav", title: "이전 달",
                    onclick: move |_| {
                        let prev = viewmodel::shift_anchor(crate::state::ViewKind::Month, mini, -1);
                        ui.mini_anchor.set(prev);
                    },
                    "‹" }
                span { class: "mini-title",
                    crate::views::MonthPicker { label: title, anchor: *ui.anchor.read() }
                }
                button { class: "mini-nav", title: "다음 달",
                    onclick: move |_| {
                        let next = viewmodel::shift_anchor(crate::state::ViewKind::Month, mini, 1);
                        ui.mini_anchor.set(next);
                    },
                    "›" }
            }
            div { class: "mini-grid",
                for (i, d) in dows.iter().enumerate() {
                    span { key: "dow-{i}",
                        class: if *d == "일" { "mini-dow red" } else if *d == "토" { "mini-dow sat" } else { "mini-dow" },
                        "{d}" }
                }
                for cell in cells {
                    div { key: "{cell.key}", class: "{cell.cls}",
                        // 셀 클릭 → 본 그리드 앵커 이동(뷰는 유지).
                        onclick: move |_| {
                            ui.anchor.set(cell.date);
                        },
                        span { class: "mini-num", "{cell.daynum}" }
                        if cell.dot {
                            span { class: "mini-dot" }
                        }
                    }
                }
            }
        }
    }
}
