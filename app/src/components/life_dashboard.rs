//! 생활 대시보드 — 납기·구독·인간관계·경조사 + D-day 레일 (스펙 §6, 순서:
//! 납기→구독→인간관계→경조사). 경조사(v13)는 축의금·부의금 장부로
//! 인간관계(연락 체크인)와는 별개 섹션이다 — 상대는 자유 텍스트 이름.
//!
//! 데이터는 `ui.life`(`LoadLifeResult` 스냅샷)로만 받는다 — 진입·쓰기 후 재조회는
//! `crate::notes::reload_life`가 단일 담당하고(`dispatch_write`가 생활 쓰기 성공에
//! 호출한다), 카드 파생(롤오버·누적 미납)은 [`crate::viewmodel`] 순수 함수다.
//! 모든 쓰기는 `crate::views::dispatch_write` 경유(§11.2)다.

#![allow(non_snake_case)]

use application::chrono::Datelike;
use application::{AppCommand, NaiveDate};
use dioxus::prelude::*;

use crate::context;
use crate::life_icons::LifeBrandIcon;
use crate::life_presets::{self, SubPlan, SubPreset};
use crate::state::{LifePop, UiState};
use crate::viewmodel::{self, BillCard, PersonCard, SubCard};
use crate::views::dispatch_write;
use domain::bill::period_key;
use domain::{
    kind_from_str, kind_str, Bill, BillId, Checkin, Gift, GiftDirection, GiftId, Occasion,
    OccasionId, OccasionKind, Person, PersonDateId, PersonId, SavingGoal, SavingGoalId, SubCycle,
    SubPayment, SubStatus, Subscription, SubscriptionId,
};

/// 천 단위 콤마 — 예상 금액 표시용.
fn won(v: i64) -> String {
    let digits = v.abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if v < 0 { format!("-{out}") } else { out }
}

/// 금액 입력 라이브 포맷 — 숫자만 남겨 3자리 콤마. 빈 입력은 빈 문자열.
/// 콤마·공백은 입력 중 자연 섞이므로 제거 후 재그룹하고, 숫자 아닌 문자(붙여넣기
/// 방어)·음수 기호도 전부 벗겨 숫자열만 그룹한다(금액 필드는 0 이상 전제).
/// 표시는 입력 자릿수를 존중(선행 0 유지)하며 i64 초과도 그대로 둔다 — 거절은
/// 파싱([`parse_won_input`]) 몫이다. 상태(signal)는 이 포맷값을 저장하고,
/// `value:` 표시는 무손·재파싱 없이 그대로 쓴다.
pub fn format_won_input(raw: &str) -> String {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 포맷된 금액 문자열 파싱 — 콤마·공백 등 숫자 아닌 문자를 벗긴 뒤 i64.
/// 빈 입력·비숫자뿐인 입력·i64 초과는 None. 금액 입력의 단일 파서다 — 상태가
/// 이미 [`format_won_input`] 포맷값이라 콤마 제거가 유일한 정규화다.
pub fn parse_won_input(raw: &str) -> Option<i64> {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    digits.parse::<i64>().ok()
}

pub fn LifeDashboard() -> Element {
    let ui = use_context::<UiState>();
    let life = ui.life.read().clone();
    let tz = context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    // 카드 파생 — 정렬 규약(미납 우선·due asc) 덕에 첫 미납 카드가 다음 납기다.
    let cards = life.as_ref().map(|l| viewmodel::bill_cards(l, today)).unwrap_or_default();
    let unpaid_n = cards.iter().filter(|c| !c.paid_this_month).count();
    let next_label = cards
        .iter()
        .find(|c| !c.paid_this_month)
        .map(|c| viewmodel::dday_label(c.due, today));
    let month_sum: i64 = cards.iter().filter_map(|c| c.bill.amount_hint).sum();
    let sum_fmt = won(month_sum);
    // 구독 카드 — 월 환산 합계(도메인 monthly_total, Active만) + Active 중 최솟값 next_due.
    let sub_cards = life.as_ref().map(|l| viewmodel::sub_cards(l, today)).unwrap_or_default();
    let sub_total = life.as_ref().map(|l| domain::monthly_total(&l.subs)).unwrap_or(0);
    let sub_total_fmt = won(sub_total);
    // 해지 절약(v14) — Cancelled 구독의 월환산 합. 0이면 줄 자체를 숨긴다.
    let saved = life.as_ref().map(|l| viewmodel::saved_monthly(&l.subs)).unwrap_or(0);
    let saved_fmt = won(saved);
    let next_sub_label = sub_cards
        .iter()
        .filter_map(|c| c.next_due)
        .min()
        .map(|d| viewmodel::dday_label(d, today));
    // 인간관계 카드 — 연체 인원 + 가장 오래된 사람 한 줄(스펙 §6 [인간관계]).
    let person_all = life.as_ref().map(|l| viewmodel::person_cards(l, today)).unwrap_or_default();
    let overdue_person_n = person_all.iter().filter(|c| c.overdue).count();
    let worst_person = person_all.iter().find(|c| c.overdue).map(|c| match c.elapsed {
        Some(e) => format!("{} {}일", c.person.name, e),
        None => format!("{} 기록 없음", c.person.name),
    });
    // 경조사 카드 — 올해 합계 + 건수(amount None은 합계 제외·건수 포함,
    // viewmodel::occasion_year_total 규약). 중립 카드 — 새 --life-* 없음.
    let (occ_sum, occ_n) =
        life.as_ref().map(|l| viewmodel::occasion_year_total(l, today)).unwrap_or((0, 0));
    let occ_sum_fmt = won(occ_sum);
    // ── 요약 미니 그래프 파생(2×2 그래프화) — 뷰모델 순수 함수 재사용, 표시 전용. ──
    // 납기: 이번 달 완납 게이지(완납/전체 비율).
    let bill_total = cards.len();
    let bill_paid = bill_total - unpaid_n;
    let bill_pct = if bill_total > 0 { bill_paid * 100 / bill_total } else { 0 };
    // 구독: 카테고리 상위 3 + 잔여 묶음(기타) — 막대 폭은 flex 비율=금액으로.
    let breakdown =
        life.as_ref().map(|l| viewmodel::category_breakdown(&l.subs)).unwrap_or_default();
    let mut cat_segs: Vec<(String, String, i64, u8)> = breakdown
        .iter()
        .take(3)
        .enumerate()
        .map(|(i, (c, a))| (c.clone(), format!("{c} ₩{}", won(*a)), *a, i as u8))
        .collect();
    let cat_rest: i64 = breakdown.iter().skip(3).map(|(_, a)| *a).sum();
    if cat_rest > 0 {
        // 키는 "__rest"로 — 나머지 묶음과 프리셋 카테고리 "기타"가 형제로
        // 있을 때의 key 충돌을 막는다(표기는 tooltip "기타 ₩…" 그대로).
        cat_segs.push(("__rest".to_string(), format!("기타 ₩{}", won(cat_rest)), cat_rest, 3));
    }
    // 인간관계: 온도 바 — 채움 폭=최근 연락 비율, 색=연체 비율만큼 --danger 혼합.
    let person_total = person_all.len();
    let person_ok = person_total - overdue_person_n;
    let (warm_pct, heat_pct) = if person_total > 0 {
        (person_ok * 100 / person_total, overdue_person_n * 100 / person_total)
    } else {
        (0, 0)
    };
    // 최소 표시 폭 8% — 전원 연체여도 잔적은 보이게(추세 막대 최소 4%와 같은 취지).
    let warm_show = if person_total > 0 { warm_pct.max(8) } else { 0 };
    let temp_title = if person_total > 0 {
        format!("최근 연락 {person_ok}/{person_total} · 연체 {overdue_person_n}명")
    } else {
        "등록된 사람이 없습니다".to_string()
    };
    // 경조사: 올해 보냄·받음 듀오 바 — 높이 px(최대 22, 0이면 0, 최소 2 흔적).
    let (occ_sent, occ_recv, _) = life
        .as_ref()
        .map(|l| viewmodel::occasion_net(&l.occasions, today.year()))
        .unwrap_or((0, 0, 0));
    let occ_max = occ_sent.max(occ_recv);
    let duo_h = |v: i64| if v <= 0 || occ_max <= 0 { 0 } else { ((v * 22) / occ_max).max(2) };
    let (sent_h, recv_h) = (duo_h(occ_sent), duo_h(occ_recv));
    let (occ_sent_fmt, occ_recv_fmt) = (won(occ_sent), won(occ_recv));
    // 납기 스파크라인(참고 디자인) — 납기 완납 실납부액만(life.payments, 구독
    // 결제 제외) 6개월 칸. 오래된 → 이번 달 순서, 높이 %는 칸 최댓값 대비
    // (0원 칸은 0, 나머지 최소 8% — 틱 흔적).
    let bill_spark: Vec<(u32, String)> = match life.as_ref() {
        None => Vec::new(),
        Some(l) => {
            let month_pos = |d: NaiveDate| d.year() as i64 * 12 + d.month0() as i64;
            let this = month_pos(today);
            let mut totals: Vec<(String, i64)> = Vec::with_capacity(6);
            for back in (0..6).rev() {
                let pos = this - back;
                let first = NaiveDate::from_ymd_opt(
                    pos.div_euclid(12) as i32,
                    pos.rem_euclid(12) as u32 + 1,
                    1,
                )
                .expect("월 초는 항상 유효");
                let total: i64 = l
                    .payments
                    .iter()
                    .filter(|p| month_pos(p.paid_on) == pos)
                    .map(|p| p.amount.unwrap_or(0))
                    .sum();
                totals.push((domain::bill::period_key(first), total));
            }
            let spark_max = totals.iter().map(|(_, t)| *t).max().unwrap_or(0);
            totals
                .into_iter()
                .map(|(mon, t)| {
                    let pct = if t <= 0 {
                        0
                    } else {
                        ((t as f64 / spark_max as f64) * 100.0).clamp(8.0, 100.0).round() as u32
                    };
                    (pct, format!("{mon} ₩{}", won(t)))
                })
                .collect()
        }
    };
    rsx! {
        div { class: "life-dashboard", "data-testid": "life-root",
            div { class: "life-content",
                div { class: "life-summary",
                    // [요약 카드: 납기] — 미납 N건·다음 D-x·월 예상 합(스펙 §6)
                    // + 이번 달 완납 게이지(2×2 그래프화).
                    if life.is_some() {
                        div { class: "life-card bill", "data-testid": "life-sum-bill",
                            div { class: "lc-info",
                                div { class: "lc-line",
                                    span { class: "lc-label",
                                        span { class: "lc-ico", crate::icons::IcCalendar {} }
                                        "생활납기"
                                    }
                                    span { class: "lc-value", "{unpaid_n}건 미납" }
                                }
                                div { class: "lc-sub",
                                    if let Some(lbl) = next_label {
                                        "다음 {lbl} · 월 예상 {sum_fmt}원"
                                    } else {
                                        "모두 완납 · 월 예상 {sum_fmt}원"
                                    }
                                }
                            }
                            div { class: "lc-graph",
                                div { class: "lc-spark", title: "납기 완납 실납부액 6개월(오래된 순)",
                                    for (pct, tip) in &bill_spark {
                                        div { class: "lc-spark-t", key: "{tip}", style: "height:{pct}%", title: "{tip}" }
                                    }
                                }
                                div { class: "lc-gtrack", title: "이번 달 완납 비율",
                                    div { class: "lc-gfill", style: "width:{bill_pct}%" }
                                }
                                div { class: "lc-gcap",
                                    if bill_total > 0 {
                                        "이번 달 {bill_paid}/{bill_total} 완납"
                                    } else {
                                        "등록된 납기 없음"
                                    }
                                }
                            }
                        }
                        // [요약 카드: 구독] — 월 환산 합계 + 다음 결제 D-x(Active만)
                        // + 카테고리 스택 바(상위 3 + 기타, 범례 대신 title 힌트).
                        div { class: "life-card sub", "data-testid": "life-sum-sub",
                            div { class: "lc-info",
                                div { class: "lc-line",
                                    span { class: "lc-label",
                                        span { class: "lc-ico", crate::icons::IcCard {} }
                                        "구독"
                                    }
                                    span { class: "lc-value", "₩{sub_total_fmt}" }
                                }
                                div { class: "lc-sub",
                                    if let Some(lbl) = next_sub_label {
                                        "월 합계 · 다음 결제 {lbl}"
                                    } else {
                                        "월 합계 · 활성 구독 없음"
                                    }
                                }
                                if saved > 0 {
                                    div { class: "lc-sub saved", title: "해지한 구독의 월 환산 합",
                                        "해지 절약 ₩{saved_fmt}/월"
                                    }
                                }
                            }
                            div { class: "lc-graph",
                                div { class: "lc-gstack", title: "카테고리별 월 환산(왼쪽부터 많은 순)",
                                    for (cat, tip, amt, step) in cat_segs {
                                        div { class: "lc-seg s{step}", key: "{cat}",
                                              style: "flex:{amt}", title: "{tip}" }
                                    }
                                }
                            }
                        }
                        // [요약 카드: 인간관계] — 연체 N명 + 가장 오래된 사람 +
                        // 온도 바(폭=최근 연락 비율, 색=연체 비율만큼 붉게).
                        div { class: "life-card person", "data-testid": "life-sum-person",
                            div { class: "lc-info",
                                div { class: "lc-line",
                                    span { class: "lc-label",
                                        span { class: "lc-ico", crate::icons::IcLeaf {} }
                                        "안부의 온도"
                                    }
                                    span { class: "lc-value", "연체 {overdue_person_n}명" }
                                }
                                div { class: "lc-sub",
                                    if person_all.is_empty() {
                                        "등록된 사람이 없습니다"
                                    } else if let Some(w) = worst_person {
                                        "가장 오래됨 · {w}"
                                    } else {
                                        "모두 최근 연락"
                                    }
                                }
                            }
                            div { class: "lc-graph",
                                div { class: "lc-gtemp", title: "{temp_title}",
                                    div { class: "lc-gfill",
                                        style: "width:{warm_show}%; background: color-mix(in srgb, var(--danger) {heat_pct}%, var(--life-person))"
                                    }
                                }
                            }
                        }
                        // [요약 카드: 경조사(v13)] — 올해 합계 + 건수 + 보냄/받음
                        // 듀오 바. 중립 잉크(tint 클래스 없음 — 색 규약: 새 --life-* 없음).
                        div { class: "life-card occ", "data-testid": "life-sum-occasion",
                            div { class: "lc-info",
                                div { class: "lc-line",
                                    span { class: "lc-label",
                                        span { class: "lc-ico", crate::icons::IcCake {} }
                                        "경조사"
                                    }
                                    span { class: "lc-value", "₩{occ_sum_fmt}" }
                                }
                                div { class: "lc-sub", "올해 합계 · {occ_n}건" }
                            }
                            div { class: "lc-graph",
                                div { class: "lc-gduo",
                                    title: "올해 보냄 ₩{occ_sent_fmt} · 받음 ₩{occ_recv_fmt}",
                                    div { class: "lc-duo-col",
                                        div { class: "lc-duo-bar sent", style: "height:{sent_h}px" }
                                        span { class: "lc-duo-lab", "보냄" }
                                    }
                                    div { class: "lc-duo-col",
                                        div { class: "lc-duo-bar recv", style: "height:{recv_h}px" }
                                        span { class: "lc-duo-lab", "받음" }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "life-sections",
                    BillSection {}
                    SubSection {}
                    PersonSection {}
                    OccasionSection {}
                    SavingSection {}
                    LifeTrendCard {}
                }
            }
            LifeRail {}
        }
    }
}

/// 미니 셀 렌더 입력 — rsx 본문 let 회피(사전 전개, mini_calendar 선례).
struct LifeMiniCell {
    key: String,
    cls: String,
    daynum: String,
    /// 종류 도트 클래스(bill/sub/bday/anniv) — 납기>구독>생일>기념일 우선,
    /// 한 종류 1점(최대 4).
    dots: Vec<&'static str>,
    date: NaiveDate,
}

/// 좌측 레일 최상단 미니 달력 — mini_calendar의 그리드 언어를 그대로 재사용한다
/// (`.mini-grid`·`.mini-cell`·`.mini-num`·요일 행·오늘 강조 — 컴포넌트 자체는
/// 수정 없이 신설). 월 앵커는 세션 신호(기본 = view_tz 오늘의 달, 비영속 —
/// 캘린더 미니의 `mini_anchor`와 무간섭). 도트는 표시 달 1개월 창을
/// [`viewmodel::life_chips`]로 전개해 날짜별 종류 유무로 얹는다 — 레일의
/// 납기·구독·생일 토글(`ui.life_cal`)을 그대로 통과시킨다(이중 필터 없음 —
/// 칩 함수 내부에서 1회 적용). 셀 클릭은 캘린더 모드 그 날짜로 점프한다
/// (anchor 설정 + set_mode — 캘린더 미니 셀 클릭의 본 앵커 이동과 LifeChipNode
/// 역방향 점프의 조합).
fn LifeMiniCal() -> Element {
    let mut ui = use_context::<UiState>();
    let life = ui.life.read().clone();
    let tz = context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    // 세션 월 앵커 — month_grid가 month_first부터 그리니 일자는 무해.
    let mut month = use_signal(move || today);
    let cur = *month.read();
    // 주 시작은 설정(weekMon)을 따른다 — 캘린더 미니·본 그리드와 같은 기준.
    let week_mon = ui.settings.read().as_ref().is_none_or(|v| v.week_mon);
    let grid = viewmodel::month_grid(cur, &tz, week_mon);
    let dows = viewmodel::dow_headers(week_mon);
    let title = format!("{}.{:02}", cur.year(), cur.month());
    // 표시 달 1개월 창의 생활 칩 — 렌더당 1회 전개해 날짜 맵으로(월 그리드
    // 오버레이와 같은 계약. 셀마다 재전개 없음).
    let life_map: std::collections::BTreeMap<NaiveDate, Vec<viewmodel::LifeChip>> = match life
        .as_ref()
    {
        Some(l) => {
            let toggles = *ui.life_cal.read();
            viewmodel::chips_by_date(viewmodel::life_chips(
                l,
                today,
                (cur.year(), cur.month(), cur.year(), cur.month()),
                toggles.bills,
                toggles.subs,
                toggles.birthdays,
            ))
        }
        None => std::collections::BTreeMap::new(),
    };
    // 기념일 도트(v16) — 생일 도트 옆 네 번째 점. 레일 토글(`ui.life_cal`)의
    // 대상이 아니다(생일에 포함되지 않는 별개 표기 — 토글 3종은 설정 영속값이라
    // 늘리면 스키마가 바뀐다). 생일 도트와 같은 "다음 회차가 표시 달에 들어올
    // 때만" 규약이라 뷰당 1회 전개한다.
    let anniv: std::collections::BTreeSet<NaiveDate> = match life.as_ref() {
        Some(l) => viewmodel::anniversary_dot_dates(l, today, cur.year(), cur.month())
            .into_iter()
            .collect(),
        None => std::collections::BTreeSet::new(),
    };
    // 오늘 주 음영 밴드 — 오늘이 보이는 그리드 행(주) 전체에 .inview,
    // 행의 첫·끝 칸에 -s/-e(사이드바 미니와 같은 밴드 규약, 기준은 오늘).
    let today_row: Option<usize> = grid
        .iter()
        .position(|c| c.is_today)
        .map(|i| i / 7);
    // 셀 사전 전개 — 종류 도트·주말 톤(요일 기준, 공휴일 조회는 미니와 달리 생략)
    // ·이웃 달 흐림(.out)·오늘(.today — 강조는 .mini-cell.today 토큰 몫).
    let cells: Vec<LifeMiniCell> = grid
        .iter()
        .enumerate()
        .map(|(idx, cell)| {
            let mut cls = String::from("mini-cell");
            let wd = cell.date.weekday();
            if wd == application::chrono::Weekday::Sun {
                cls.push_str(" red");
            } else if wd == application::chrono::Weekday::Sat {
                cls.push_str(" sat");
            }
            if !cell.in_month {
                cls.push_str(" out");
            }
            if cell.is_today {
                cls.push_str(" today");
            }
            if let Some(row) = today_row {
                if idx / 7 == row {
                    cls.push_str(" inview");
                    if idx % 7 == 0 {
                        cls.push_str(" inview-s");
                    }
                    if idx % 7 == 6 {
                        cls.push_str(" inview-e");
                    }
                }
            }
            let chips = life_map.get(&cell.date);
            let mut dots: Vec<&'static str> = Vec::with_capacity(3);
            let has = |k: viewmodel::LifeChipKind| {
                chips.is_some_and(|cs| cs.iter().any(|c| c.kind == k))
            };
            if has(viewmodel::LifeChipKind::Bill) {
                dots.push("bill");
            }
            if has(viewmodel::LifeChipKind::Subscription) {
                dots.push("sub");
            }
            if has(viewmodel::LifeChipKind::Birthday) {
                dots.push("bday");
            }
            if anniv.contains(&cell.date) {
                dots.push("anniv");
            }
            LifeMiniCell {
                key: cell.date.to_string(),
                cls,
                daynum: cell.date.day().to_string(),
                dots,
                date: cell.date,
            }
        })
        .collect();
    rsx! {
        div { class: "life-rail-block life-minical", "data-testid": "life-minical",
            div { class: "life-minical-head",
                button {
                    class: "life-year-btn",
                    title: "이전 달",
                    "aria-label": "이전 달",
                    "data-testid": "life-minical-prev",
                    onclick: move |_| month.set(viewmodel::shift_anchor(crate::state::ViewKind::Month, cur, -1)),
                    "◀"
                }
                span { class: "life-minical-title", title: "생활 날짜 달력", "{title}" }
                button {
                    class: "life-year-btn",
                    title: "다음 달",
                    "aria-label": "다음 달",
                    "data-testid": "life-minical-next",
                    onclick: move |_| month.set(viewmodel::shift_anchor(crate::state::ViewKind::Month, cur, 1)),
                    "▶"
                }
            }
            div { class: "mini-grid",
                for (i, d) in dows.iter().enumerate() {
                    span { key: "dow-{i}",
                        class: if *d == "일" { "mini-dow red" } else if *d == "토" { "mini-dow sat" } else { "mini-dow" },
                        "{d}" }
                }
                for cell in cells {
                    div {
                        key: "{cell.key}",
                        class: "{cell.cls}",
                        "data-testid": "life-minical-day",
                        // 셀 클릭 → 캘린더 모드 그 날짜(anchor 이동 + 모드 전환).
                        onclick: move |_| {
                            ui.anchor.set(cell.date);
                            crate::notes::set_mode(&mut ui, crate::state::AppMode::Calendar);
                        },
                        span { class: "mini-num", "{cell.daynum}" }
                        if !cell.dots.is_empty() {
                            span { class: "life-mcal-dots",
                                for dk in cell.dots {
                                    span { class: "life-mcal-dot {dk}", key: "{dk}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// 좌측 레일(스펙 §6) — 캘린더 D-day 패널을 그대로 재마운트한다(데이터 원본이
/// 같은 `ddayEvents` 설정이라 변형 없이 재사용) + 7일 타임라인·월 비용 차트
/// (v14 증분 — 렌더당 순수 전개) + 캘린더 동기화 토글(납기·구독 회차의
/// 캘린더 오버레이 on/off — 스펙 §7, Task 12 파이프 `views::set_life_cal_toggles`
/// 를 소비. 현재값은 `ui.life_cal` 캐시에서).
/// v15 증분 — 타임라인 지평선 토글(7일 | 이번 달, 세션 신호). 6개월 지출
/// 추이는 하단 와이드 카드([`LifeTrendCard`])로 이동했다.
/// 미니 달력은 최상단([`LifeMiniCal`]) — 납기·구독·생일 날짜 도트판.
fn LifeRail() -> Element {
    let mut ui = use_context::<UiState>();
    let toggles = *ui.life_cal.read();
    let life = ui.life.read().clone();
    let tz = context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    // 7일 타임라인·월 비용 — 렌더당 전개(순수 함수). 빈 블록은 숨긴다.
    let upcoming = life.as_ref().map(|l| viewmodel::upcoming_7d(l, today)).unwrap_or_default();
    // 당월 확장(v15) — 지평선 토글(세션 신호)이 고른 쪽을 그린다. 어느
    // 한쪽이라도 있으면 블록을 남긴다(빈 쪽을 골라도 토글이 보이게).
    let upcoming_month =
        life.as_ref().map(|l| viewmodel::upcoming_this_month(l, today)).unwrap_or_default();
    let mut up_month = use_signal(|| false);
    let month_mode = *up_month.read();
    let shown_up: &Vec<viewmodel::UpcomingItem> =
        if month_mode { &upcoming_month } else { &upcoming };
    let up_any = !upcoming.is_empty() || !upcoming_month.is_empty();
    let cost_items = life.as_ref().map(|l| viewmodel::monthly_cost_items(l, today)).unwrap_or_default();
    let cost_total = viewmodel::monthly_cost_total(&cost_items);
    let cost_total_fmt = won(cost_total);
    // 막대 폭 % — 합계 대비 비율, 최소 4%(0원 조각도 흔적은 보이게).
    let bar_pct = |amount: i64| {
        if cost_total > 0 {
            ((amount as f64 / cost_total as f64) * 100.0).clamp(4.0, 100.0)
        } else {
            0.0
        }
    };
    let bars: Vec<(f64, String, String, &'static str)> = cost_items
        .iter()
        .map(|i| {
            let cls = match i.kind {
                viewmodel::LifeChipKind::Bill => "bill",
                _ => "sub",
            };
            (bar_pct(i.amount), i.label.to_string(), format!("₩{}", won(i.amount)), cls)
        })
        .collect();
    // 타임라인 행 — 날짜 표기·금액(천 단위 콤마, 차트·이력과 같은 won)·종류
    // 점 클래스를 미리 계산(rsx 안 match 최소화).
    let up_rows: Vec<(String, String, Option<String>, &'static str)> = shown_up
        .iter()
        .map(|it| {
            let cls = match it.kind {
                viewmodel::LifeChipKind::Bill => "bill",
                _ => "sub",
            };
            (
                it.date.format("%m/%d").to_string(),
                it.label.clone(),
                it.amount.map(|v| format!("₩{}", won(v))),
                cls,
            )
        })
        .collect();
    let up_n = up_rows.len();

    rsx! {
        div { class: "life-rail",
            LifeMiniCal {}
            crate::components::dday_panel::DdayPanel {}
            if up_any {
                div { class: "life-rail-block", "data-testid": "life-upcoming",
                    div { class: "life-rail-head row",
                        // 지평선 토글(v15) — 세그먼트 2단(7일 | 이번 달).
                        div { class: "life-seg", "data-testid": "life-upcoming-toggle",
                            button {
                                class: if month_mode { "life-seg-btn" } else { "life-seg-btn on" },
                                title: "앞으로 7일 마감",
                                onclick: move |_| up_month.set(false),
                                "7일"
                            }
                            button {
                                class: if month_mode { "life-seg-btn on" } else { "life-seg-btn" },
                                title: "이번 달 마감 전부",
                                onclick: move |_| up_month.set(true),
                                "이번 달"
                            }
                        }
                    }
                    if up_n > 0 {
                        for (date_txt, label, amount, cls) in up_rows {
                            div { class: "life-up-row", key: "{date_txt}-{label}",
                                span { class: "life-up-date", "{date_txt}" }
                                span { class: "life-up-dot {cls}" }
                                span { class: "life-up-label", title: "{label}", "{label}" }
                                if let Some(amt) = amount {
                                    span { class: "life-up-amt", "{amt}" }
                                }
                            }
                        }
                    } else {
                        div { class: "life-empty", "이 기간 마감 없음" }
                    }
                }
            }
            if !bars.is_empty() {
                div { class: "life-rail-block", "data-testid": "life-cost-chart",
                    div { class: "life-rail-head row",
                        "이번 달"
                        span { class: "life-cost-total", "₩{cost_total_fmt}" }
                    }
                    for (pct, label, amt, cls) in bars {
                        div { class: "life-cost-item", key: "{label}",
                            div { class: "life-cost-line",
                                span { class: "life-cost-label", "{label}" }
                                span { class: "life-cost-amt", "{amt}" }
                            }
                            div { class: "life-cost-track",
                                div { class: "life-cost-fill {cls}", style: "width:{pct:.0}%" }
                            }
                        }
                    }
                }
            }
            // 6개월 추이는 레일 밖 하단 와이드 카드(LifeTrendCard)로 이동했다.
            div { class: "life-rail-sync", "data-testid": "life-rail-sync",
                div { class: "life-rail-head", "캘린더 동기화" }
                label { class: "life-sync-row",
                    title: "납기 회차를 캘린더에 겹쳐 보기, 저장 없는 합성 칩",
                    input {
                        r#type: "checkbox",
                        class: "life-check",
                        checked: toggles.bills,
                        "data-testid": "life-cal-bills",
                        onchange: move |_| {
                            crate::views::set_life_cal_toggles(&mut ui, !toggles.bills, toggles.subs, toggles.birthdays);
                        },
                    }
                    span { class: "life-sync-dot" }
                    span { class: "life-sync-label", "생활납기" }
                }
                label { class: "life-sync-row",
                    title: "구독 결제일을 캘린더에 겹쳐 보기, 저장 없는 합성 칩",
                    input {
                        r#type: "checkbox",
                        class: "life-check",
                        checked: toggles.subs,
                        "data-testid": "life-cal-subs",
                        onchange: move |_| {
                            crate::views::set_life_cal_toggles(&mut ui, toggles.bills, !toggles.subs, toggles.birthdays);
                        },
                    }
                    span { class: "life-sync-dot sub" }
                    span { class: "life-sync-label", "구독" }
                }
                label { class: "life-sync-row",
                    title: "다음 생일을 캘린더에 겹쳐 보기, 저장 없는 합성 칩",
                    input {
                        r#type: "checkbox",
                        class: "life-check",
                        checked: toggles.birthdays,
                        "data-testid": "life-cal-birthdays",
                        onchange: move |_| {
                            crate::views::set_life_cal_toggles(&mut ui, toggles.bills, toggles.subs, !toggles.birthdays);
                        },
                    }
                    span { class: "life-sync-dot person" }
                    span { class: "life-sync-label", "생일" }
                }
            }
            // 데이터 블록(v15) — CSV 내보내기·JSON 백업·가져오기. 저장은 노트
            // 내보내기와 같은 exports/ 폴더, 가져오기는 확인 팝오버를 거친다.
            div { class: "life-rail-block", "data-testid": "life-io",
                div { class: "life-rail-head", "데이터" }
                button {
                    class: "life-io-btn",
                    "data-testid": "life-export-csv",
                    title: "생활 데이터를 CSV로 내보냅니다(데이터 폴더 exports)",
                    onclick: move |_| crate::life_export::export_csv(&mut ui),
                    "CSV 내보내기"
                }
                button {
                    class: "life-io-btn",
                    "data-testid": "life-export-json",
                    title: "생활 전체 백업(JSON · 가져오기로 복원)",
                    onclick: move |_| crate::life_export::export_json(&mut ui),
                    "JSON 백업"
                }
                button {
                    class: "life-io-btn",
                    "data-testid": "life-import",
                    title: "생활 백업 JSON 가져오기(기존 데이터는 유지)",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        match crate::external::pick_life_json() {
                            Ok(Some(path)) => match crate::life_export::read_import_payload(&path) {
                                Ok((name, payload)) => {
                                    ui.life_import.set(Some(crate::state::LifeImportPending {
                                        name,
                                        payload,
                                    }));
                                    ui.life_pop.set(Some(LifePop::ImportConfirm));
                                }
                                Err(msg) => ui.error.set(Some(msg)),
                            },
                            Ok(None) => {}
                            Err(msg) => ui.error.set(Some(msg)),
                        }
                    },
                    "가져오기"
                }
                // CSV 가져오기(3차 3b) — 내보낸 CSV의 역파싱. JSON과 같은 파일
                // 선택·확인 팝오버 패턴이지만 원문 대신 역파싱 계획을 들고 간다.
                button {
                    class: "life-io-btn",
                    "data-testid": "life-import-csv",
                    title: "생활 CSV 가져오기(정본 구역 — 기록 구역 복원은 JSON 백업)",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        match crate::external::pick_life_csv() {
                            Ok(Some(path)) => match crate::life_export::read_import_payload(&path) {
                                Ok((name, text)) => {
                                    // 내용은 신뢰할 수 없는 외부 텍스트 — 여기서
                                    // 커맨드 계획으로만 바꿔 둔다(규칙 6).
                                    let plan = crate::life_import::parse_life_csv(&text);
                                    ui.life_import_csv.set(Some(crate::state::LifeImportCsvPending {
                                        name,
                                        plan,
                                    }));
                                    ui.life_pop.set(Some(LifePop::ImportCsvConfirm));
                                }
                                Err(msg) => ui.error.set(Some(msg)),
                            },
                            Ok(None) => {}
                            Err(msg) => ui.error.set(Some(msg)),
                        }
                    },
                    "CSV 가져오기"
                }
            }
            if *ui.life_pop.read() == Some(LifePop::ImportConfirm) {
                LifeImportConfirm {}
            }
            if *ui.life_pop.read() == Some(LifePop::ImportCsvConfirm) {
                CsvImportConfirm {}
            }
        }
    }
}

/// 6개월 지출 추이 하단 와이드 카드(참고 디자인 — 레일 미니 막대에서 이동) —
/// 플롯 56px에 옅은 보조선 3줄 + y축 최댓값 라벨, 이번 달(마지막) 막대만
/// --accent 강조에 값 라벨을 얹는다. 월 리포트 한 줄은 머리줄 오른쪽. 실납부
/// 기록이 전혀 없으면 빈 상태 한 줄(카드 껍데기는 레이아웃 anchor로 유지).
/// 하단 연간 전망 줄(v16) — Active 구독의 연 환산 총액·월평균 스탯 + 카테고리별
/// 연간 분포 미니 수평 막대(viewmodel::annual_report·annual_category_breakdown).
fn LifeTrendCard() -> Element {
    let ui = use_context::<UiState>();
    let life = ui.life.read().clone();
    let tz = context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    let Some(life) = life else { return rsx! {} };
    let trend = viewmodel::monthly_spend_6m(&life, today);
    let trend_max = trend.iter().map(|m| m.total).max().unwrap_or(0);
    let trend_any = trend.iter().any(|m| m.total > 0);
    let report = viewmodel::month_report(&life, today);
    let (mr_last, mr_this) = (format!("₩{}", won(report.last)), format!("₩{}", won(report.this)));
    let mr_delta: Option<(String, &'static str)> = report.delta_pct.map(|p| {
        let (txt, cls) = if p >= 0 {
            (format!("(+{p}%)"), "life-mr-delta up")
        } else {
            (format!("({p}%)"), "life-mr-delta down")
        };
        (txt, cls)
    });
    // 막대 — 라벨 %m·높이는 최댓값 대비 %(0원 칸은 0, 나머지 최소 4%).
    // 마지막 칸이 이번 달(강조 + 값 라벨).
    let last_idx = trend.len().saturating_sub(1);
    let bars: Vec<(String, u32, String, bool)> = trend
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let pct = if m.total <= 0 {
                0
            } else {
                ((m.total as f64 / trend_max as f64) * 100.0).clamp(4.0, 100.0).round() as u32
            };
            (
                m.month.get(5..7).unwrap_or_default().to_string(),
                pct,
                format!("{} ₩{}", m.month, won(m.total)),
                i == last_idx,
            )
        })
        .collect();
    let mons: Vec<String> = bars.iter().map(|(mon, _, _, _)| mon.clone()).collect();
    // 이번 달 값 라벨 — 0원이면 막대가 없으니 라벨도 없다.
    let cur_val = trend.last().filter(|m| m.total > 0).map(|m| format!("₩{}", won(m.total)));
    let ymax_txt = won(trend_max);
    // 연간 전망(v16) — Active만의 연 환산 총액·월평균 + 카테고리별 연 분포
    // 미니 수평 막대(상위 3 + 기타 묶음 — 요약 카드의 카테고리 스택과 같은
    // 언어·톤). Active 구독이 없으면(전망 0) 줄째 숨긴다.
    let annual = viewmodel::annual_report(&life.subs);
    let (annual_fmt, annual_avg_fmt) =
        (won(annual.total), won(annual.monthly_normalized));
    let annual_bd = viewmodel::annual_category_breakdown(&life.subs);
    let mut annual_segs: Vec<(String, String, i64, u8)> = annual_bd
        .iter()
        .take(3)
        .enumerate()
        .map(|(i, (c, a))| (c.clone(), format!("{c} ₩{}", won(*a)), *a, i as u8))
        .collect();
    let annual_rest: i64 = annual_bd.iter().skip(3).map(|(_, a)| *a).sum();
    if annual_rest > 0 {
        // 월 요약의 cat_segs와 같은 key 충돌 방지 — 키 "__rest", 표기는 "기타".
        annual_segs
            .push(("__rest".to_string(), format!("기타 ₩{}", won(annual_rest)), annual_rest, 3));
    }

    rsx! {
        div { class: "life-sec sec-trend", "data-testid": "life-trend-card",
            div { class: "life-sec-head",
                span { class: "life-sec-dot" }
                span { class: "life-sec-title", "6개월 지출" }
                div { class: "life-month-report", "data-testid": "life-month-report",
                    title: "지난달 대비 이번 달 실납부액",
                    "지난달 {mr_last} → 이번달 {mr_this}"
                    if let Some((d_txt, d_cls)) = mr_delta {
                        span { class: "{d_cls}", "{d_txt}" }
                    }
                }
            }
            if trend_any {
                div { class: "life-trend-body",
                    span { class: "life-trend-ymax", title: "세로축 최댓값", "₩{ymax_txt}" }
                    div { class: "life-trend-plot",
                        div { class: "life-trend-hint", style: "bottom:25%" }
                        div { class: "life-trend-hint", style: "bottom:50%" }
                        div { class: "life-trend-hint", style: "bottom:75%" }
                        div { class: "life-trend",
                            for (_, pct, tip, cur) in bars {
                                div { class: "life-trend-track", key: "{tip}",
                                    div {
                                        class: if cur { "life-trend-bar cur" } else { "life-trend-bar" },
                                        style: "height:{pct}%",
                                        title: "{tip}",
                                        if cur {
                                            if let Some(v) = &cur_val {
                                                span { class: "life-trend-val", title: "이번 달 실납부액", "{v}" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    div { class: "life-trend-mons",
                        for mon in mons {
                            span { class: "life-trend-mon", key: "mon-{mon}", "{mon}" }
                        }
                    }
                }
            } else {
                div { class: "life-empty", "실납부 기록이 없습니다. 완납·결제 기록이 쌓이면 그려집니다." }
            }
            // 연간 전망 한 줄(v16) — Active 구독의 연 환산 전망. 월 합계·
            // 다음 결제 제외 규약은 도메인 파생(Active만)이 나른다.
            if annual.total > 0 {
                div { class: "life-annual-row", "data-testid": "life-annual",
                    span {
                        class: "life-annual-title",
                        title: "Active 구독의 연 환산 총액(월간 ×12 · 연간 그대로, Paused·Cancelled 제외)",
                        "연간 전망 ₩{annual_fmt}"
                    }
                    span {
                        class: "life-annual-sub",
                        title: "연간 총액 ÷ 12의 월평균",
                        "월평균 ₩{annual_avg_fmt}"
                    }
                    div { class: "lc-gstack life-annual-bar", title: "카테고리별 연간 분포(왼쪽부터 많은 순)",
                        for (cat, tip, amt, step) in annual_segs {
                            div { class: "lc-seg s{step}", key: "{cat}",
                                  style: "flex:{amt}", title: "{tip}" }
                        }
                    }
                }
            }
        }
    }
}

/// 생활 가져오기 확정 팝오버(v15, 앵커 = 가져오기 버튼) — 파일을 이미 읽었
/// 들고 있다(ui.life_import). 확인이 LifeImportLife 발행 → 보고 noticebar는
/// views의 LifeImported 처리가 낸다. 실패(10MB 초과 등)는 errorbar로
/// 남고 팝오버는 유지(재시도 경로).
#[component]
fn LifeImportConfirm() -> Element {
    let mut ui = use_context::<UiState>();
    let pending = ui.life_import.read().clone();
    let Some(p) = pending else { return rsx! {} };
    let name = p.name.clone();
    rsx! {
        LifePopCard { title: "생활 가져오기", dot: "life-sec-dot", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-import-confirm",
            div { class: "life-pop-note", "가져옵니다. 기존 데이터는 유지됩니다." }
            div { class: "life-pop-note", title: "선택한 파일",
                "파일 · {name}"
            }
            div { class: "life-pop-foot",
                button {
                    class: "btn",
                    onclick: move |_| {
                        ui.life_import.set(None);
                        ui.life_pop.set(None);
                    },
                    "취소"
                }
                button {
                    class: "btn primary",
                    title: "병합 가져오기 — 같은 id는 덮어쓰고 없는 행은 추가",
                    onclick: move |_| {
                        // payload는 발행 성공 뒤에 비운다 — 실패(10MB 초과 등
                        // errorbar) 때 팝오버·payload를 남겨 재시도 경로를 유지
                        // (선제 take면 빈 팝오버가 남는다).
                        let payload = ui
                            .life_import
                            .read()
                            .as_ref()
                            .map(|p| p.payload.clone());
                        if let Some(payload) = payload {
                            if dispatch_write(
                                &mut ui,
                                AppCommand::LifeImportLife { payload },
                            ) {
                                ui.life_import.set(None);
                                ui.life_pop.set(None);
                            }
                        }
                    },
                    "가져오기"
                }
            }
        }
        }
    }
}

/// CSV 가져오기 확정 팝오버(3차 3b, 앵커 = CSV 가져오기 버튼) — 파일 선택 시점에
/// 역파싱해 둔 계획의 요약(적용 예정·건너뜀·수식 의심·기록 구역)을 보여주고,
/// 확인이 커맨드를 구역 순서대로 발행한다(개별 발행 — 행마다 실패가 나도
/// 나머지를 계속한다는 스킵+카운트 계약). 성공 건수·건너뜀 합계는 noticebar
/// 요약으로 알린다(JSON 가져오기 보고와 같은 형태). 적용 예정이 0이면
/// 확인이 막힌다(빈 파일·전 실패 파일의 무음 성공 방지).
#[component]
fn CsvImportConfirm() -> Element {
    let mut ui = use_context::<UiState>();
    let pending = ui.life_import_csv.read().clone();
    let Some(p) = pending else { return rsx! {} };
    let plan = p.plan;
    let name = p.name.clone();
    let n = plan.pending();
    let skipped = plan.skipped;
    let formula = plan.formula_rows;
    let logs = plan.log_rows;
    let summary = format!(
        "{n}건 적용 예정 · 건너뜀 {skipped}건(수식 의심 {formula}건 포함) · 기록 구역 {logs}건은 JSON 백업만 복원"
    );
    rsx! {
        LifePopCard { title: "CSV 가져오기", dot: "life-sec-dot", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-import-csv-confirm",
            div { class: "life-pop-note", "CSV 정본 구역(납기·구독·인물·경조사·저축)을 새 행으로 더합니다. 기존 데이터는 유지됩니다." }
            div { class: "life-pop-note", title: "선택한 파일",
                "파일 · {name}"
            }
            div { class: "life-pop-note", title: "역파싱 결과 요약", "{summary}" }
            div { class: "life-pop-foot",
                button {
                    class: "btn",
                    onclick: move |_| {
                        ui.life_import_csv.set(None);
                        ui.life_pop.set(None);
                    },
                    "취소"
                }
                button {
                    class: "btn primary",
                    disabled: n == 0,
                    title: "적용 예정 행을 커맨드로 발행 — 실패 행은 건너뛰고 센다",
                    onclick: move |_| {
                        // 발행은 take로 — 재확인 이중 발행을 막는다. 행마다
                        // 실패(storage 오류 등)는 카운트해 마지막 요약에 합친다.
                        let Some(pending) = ui.life_import_csv.take() else { return };
                        let plan = pending.plan;
                        let mut applied = 0usize;
                        let mut failed = 0usize;
                        for cmd in plan.commands {
                            if dispatch_write(&mut ui, cmd) {
                                applied += 1;
                            } else {
                                failed += 1;
                            }
                        }
                        let msg = if failed > 0 {
                            format!("CSV 가져오기: {applied}건 적용, {}건 건너뜀(발행 실패 {failed}건 포함)", plan.skipped + failed)
                        } else if plan.skipped > 0 {
                            format!("CSV 가져오기: {applied}건 적용, {}건 건너뜀", plan.skipped)
                        } else {
                            format!("CSV 가져오기: {applied}건 적용")
                        };
                        ui.notice.set(Some(msg));
                        ui.life_import_csv.set(None);
                        ui.life_pop.set(None);
                    },
                    "가져오기"
                }
            }
        }
        }
    }
}

/// 팝오버 앵커 후보 기록 — 키보드 활성화(합성 click 포함)는 client 좌표가
/// (0,0)으로 와서 그대로 기록하면 폴백 앵커(우상단 고정)을 무력화하고 팝오버를
/// 좌상단에 핀한다. (0,0)은 건너뛴다(마운트 시점 1.5초 필터와 같은 취지).
fn record_pop_anchor(ui: &mut UiState, x: f64, y: f64) {
    if x == 0.0 && y == 0.0 {
        return;
    }
    ui.last_pointer.set(Some((x, y, std::time::Instant::now())));
}

/// 생활 앵커 팝오버 껍데기 — 이벤트 편집기(.editor)·drag-confirm와 같은
/// 앵커 관례: 마운트 시점 `last_pointer`(1.5초 필터) 오른쪽·아래에 fixed
/// 배치, 화면 밖이면 rAF로 측정해 가두고, 안쪽 mousedown은 전파를 끊어
/// app 루트의 바깥 닫기(views)에 닿지 않게 한다. 닫기 경로: 머리줄 ✕·
/// footer 취소·Esc(입력 onkeydown·전역 체인)·제출 성공.
/// `wide`는 구독 프리셋 플로우처럼 넓은 카드(스크롤 영역 포함).
#[component]
fn LifePopCard(title: String, dot: String, wide: bool, children: Element) -> Element {
    let mut ui = use_context::<UiState>();
    let anchor = use_hook(|| {
        ui.last_pointer
            .peek()
            .filter(|(_, _, t)| t.elapsed() < std::time::Duration::from_millis(1500))
            .map(|(x, y, _)| (x, y))
    });
    let pos_style = match anchor {
        Some((x, y)) => format!("left:{}px;top:{}px;right:auto;", x + 12.0, (y + 14.0).max(8.0)),
        None => String::new(),
    };
    use_effect(move || {
        let Some((x, _)) = anchor else { return };
        document::eval(&format!(
            "requestAnimationFrame(() => {{ const el = document.querySelector('.life-pop'); if (!el) return; \
             const r = el.getBoundingClientRect(); \
             if (r.right > innerWidth - 10) el.style.left = Math.max(10, {x} - r.width - 12) + 'px'; \
             if (r.bottom > innerHeight - 10) el.style.top = Math.max(10, innerHeight - 10 - r.height) + 'px'; }})"
        ));
    });
    let close_label = format!("{title} 닫기");
    rsx! {
        div {
            class: format!("life-pop{}", if wide { " wide" } else { "" }),
            style: "{pos_style}",
            // 팝오버 안 누름은 바깥 닫기 대상이 아니다(editor와 같은 계약).
            onmousedown: move |e| e.stop_propagation(),
            div { class: "life-pop-head",
                span { class: "{dot}" }
                strong { class: "life-pop-title", "{title}" }
                button {
                    class: "life-pop-close",
                    title: "닫기",
                    "aria-label": "{close_label}",
                    onclick: move |_| ui.life_pop.set(None),
                    "✕"
                }
            }
            {children}
        }
    }
}

/// 납기 추가 제출 — 이름·납기일(1~31) 검증은 유스케이스와 한 번 더(방어).
/// 성공 시 dispatch_write가 reload_life로 스냅샷을 갱신한다.
fn submit_bill(ui: &mut UiState, name: &str, day: Option<u8>, hint: Option<i64>) -> bool {
    let Some(day) = day else { return false };
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    let bill = Bill {
        id: BillId::generate(),
        name: name.to_string(),
        due_day: day,
        amount_hint: hint,
        memo: None,
        archived: false,
        // 추적 시작일은 유스케이스가 신규 생성 시 스탬프한다(스펙 §6).
        tracked_on: None,
    };
    if dispatch_write(ui, AppCommand::LifeUpsertBill(bill)) {
        ui.notice.set(Some("납기를 추가했습니다.".to_string()));
        true
    } else {
        false
    }
}

#[derive(Props, Clone, PartialEq)]
struct BillPayFormProps {
    bill: Bill,
    today: NaiveDate,
    period: String,
}

/// 완납 실납부액 팝오버(앵커 = 완납 체크박스) — 금액 입력(프리필 = 예상
/// 금액) + 확인(Some)·건너뛰기(None). 체크만 하면 금액 없이 완납되는 기존
/// 경로를 건너뛰기가 잇는다. 완납 해제(체크 해제)는 이 폼과 무관하다.
fn BillPayForm(props: BillPayFormProps) -> Element {
    let mut ui = use_context::<UiState>();
    let BillPayFormProps { bill, today: _, period } = props;
    let mut amount =
        use_signal(move || bill.amount_hint.map(|a| format_won_input(&a.to_string())).unwrap_or_default());
    let amount_v = amount.read().clone();
    let parsed = parse_won_input(&amount_v).filter(|a| *a >= 0);
    let bill_id = bill.id;
    // 경로별 기간 사본(Enter·건너뛰기·확인) — move 클로저가 각자 소유한다.
    let period_enter = period.clone();
    let period_skip = period.clone();
    let period_ok = period;
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };
    // 완납 제출 — 클로저 경합 없이 모듈 함수로(Enter·건너뛰기·확인 3경로).
    let pay = move |ui: &mut UiState, amount: Option<i64>, period: &str| {
        if dispatch_write(
            ui,
            AppCommand::LifePayBill { bill_id, period: period.to_string(), amount },
        ) {
            ui.life_pop.set(None);
        }
    };

    rsx! {
        LifePopCard { title: "완납 · 실납부액", dot: "life-sec-dot", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-pay-pop",
            input {
                class: "life-input narrow",
                r#type: "text",
                inputmode: "numeric",
                autofocus: true,
                placeholder: "금액",
                aria_label: "실납부액",
                title: "실제 납부한 금액(원), 선택",
                "data-testid": "life-pay-amount",
                value: "{amount_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| amount.set(format_won_input(&e.value())),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter {
                        pay(&mut ui, parsed, &period_enter);
                    }
                },
            }
            }
            div { class: "life-pop-foot",
                button {
                    class: "btn",
                    title: "금액 없이 완납으로만 기록",
                    onclick: move |_| pay(&mut ui, None, &period_skip),
                    "건너뛰기"
                }
                button {
                    class: "btn primary",
                    disabled: parsed.is_none(),
                    onclick: move |_| pay(&mut ui, parsed, &period_ok),
                    "확인"
                }
            }
        }
    }
}

/// 섹션 1 생활납기 — 행(완납 체크·이름·D-day 배지·누적 배지·삭제) + 앵커
/// 팝오버 추가 폼(`ui.life_pop` — 바깥 누름·Esc·제출이 닫는다).
fn BillSection() -> Element {
    let mut ui = use_context::<UiState>();
    let life = ui.life.read().clone();
    let tz = context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    let cards = life.as_ref().map(|l| viewmodel::bill_cards(l, today)).unwrap_or_default();
    let count = cards.len();
    // 이번달 생활비 합계 — 활성 납기의 회차 예상과 당월 완납 실납액 분해
    // (viewmodel::monthly_bill_summary). 항목이 없으면 숫자 대신 빈 상태만 낸다.
    let summary = match life.as_ref() {
        Some(l) if !cards.is_empty() => {
            Some(viewmodel::monthly_bill_summary(&l.bills, &l.payments, today))
        }
        _ => None,
    };
    // 인라인 2차 확인·이름 편집 상태 — 행당 하나(calendar_list 선례).
    let mut del_confirm = use_signal(|| None::<BillId>);
    let mut renaming = use_signal(|| None::<BillId>);
    let rename_text = use_signal(String::new);
    let is_adding = *ui.life_pop.read() == Some(LifePop::Bill);

    rsx! {
        div { class: "life-sec sec-bill", "data-testid": "life-sec-bill",
            div { class: "life-sec-head",
                span { class: "life-sec-dot" }
                span { class: "life-sec-title", "생활납기" }
                span { class: "life-count", "{count}건" }
                // 이번달 생활비 — 예상 합 + 완납 실납액·남음 분해. 남음 0 이하
                // (초과납부 포함)는 "남음" 대신 완료 배지로 표시한다.
                if let Some(s) = summary {
                    span {
                        class: "life-count",
                        title: "이번달 납기 예상 합계(힌트 없는 항목은 0)",
                        "이번달 생활비 ₩{won(s.total)}"
                    }
                    span {
                        class: "life-amount",
                        title: "이번달 완납 실납부액 · 예상 대비 남음",
                        if s.remaining > 0 {
                            "납부 ₩{won(s.paid)} · 남음 ₩{won(s.remaining)}"
                        } else {
                            "납부 ₩{won(s.paid)}"
                        }
                    }
                    if s.remaining <= 0 {
                        span { class: "life-badge", title: "이번달 납기 전부 완납", "완료" }
                    }
                }
                button { class: "life-add-btn",
                    title: if is_adding { "추가 닫기" } else { "납기 추가" },
                    "aria-label": "납기 추가",
                    // 토글 보존 — mousedown 전파를 끊어 app 루트의 바깥 닫기가
                    // 먼저 팝오버를 닫지 않게 한다(앵커는 click 좌표로 기록).
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        renaming.set(None);
                        del_confirm.set(None);
                        ui.life_pop.set(if is_adding { None } else { Some(LifePop::Bill) });
                    },
                    if is_adding { "✕" } else { "+" }
                }
            }
            if cards.is_empty() && !is_adding {
                div { class: "life-empty", "납기 항목이 없습니다. + 로 추가하세요." }
            }
            div { class: "life-grid bill", "data-testid": "life-bill-grid",
                for card in cards {
                    BillRow { key: "{card.bill.id}", card, today, renaming, rename_text, del_confirm }
                }
            }
            if is_adding {
                BillAddForm {}
            }
        }
    }
}

/// 납기 추가 인라인 폼 — 이름·due_day(1~31)·예상금액. task_panel quick-add와 같은
/// composition 가드 패턴(전역 단축키 충돌만 막는다 — CJK 확정은 입력기 몫).
#[component]
fn BillAddForm() -> Element {
    let mut ui = use_context::<UiState>();
    let mut name = use_signal(String::new);
    let mut due_day = use_signal(String::new);
    let mut amount = use_signal(String::new);
    let name_v = name.read().clone();
    let due_v = due_day.read().clone();
    let amount_v = amount.read().clone();
    let day = due_v.trim().parse::<u8>().ok().filter(|d| (1..=31).contains(d));
    let hint = parse_won_input(&amount_v);
    let valid = !name_v.trim().is_empty() && day.is_some();

    rsx! {
        LifePopCard { title: "납기 추가", dot: "life-sec-dot", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-bill-add",
            input {
                class: "life-input",
                r#type: "text",
                placeholder: "납기 이름 · Enter",
                maxlength: "40",
                autofocus: true,
                value: "{name_v}",
                onfocus: move |_| ui.set_input_focused(true),
                onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                oninput: move |e| name.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        let day = due_day.read().trim().parse::<u8>().ok().filter(|d| (1..=31).contains(d));
                        let hint = parse_won_input(&amount.read());
                        if submit_bill(&mut ui, &name.read(), day, hint) {
                            name.set(String::new());
                            due_day.set(String::new());
                            amount.set(String::new());
                            ui.life_pop.set(None);
                        }
                    }
                },
            }
            input {
                class: "life-input narrow",
                r#type: "number",
                min: "1",
                max: "31",
                placeholder: "25",
                title: "매달 며칠에 내는지(1~31). 짧은 달은 월말로 밉니다",
                aria_label: "납기일",
                value: "{due_v}",
                onfocus: move |_| ui.set_input_focused(true),
                onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                oninput: move |e| due_day.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        let day = due_day.read().trim().parse::<u8>().ok().filter(|d| (1..=31).contains(d));
                        let hint = parse_won_input(&amount.read());
                        if submit_bill(&mut ui, &name.read(), day, hint) {
                            name.set(String::new());
                            due_day.set(String::new());
                            amount.set(String::new());
                            ui.life_pop.set(None);
                        }
                    }
                },
            }
            input {
                class: "life-input narrow",
                r#type: "text",
                inputmode: "numeric",
                placeholder: "금액",
                title: "예상 금액(원), 선택",
                aria_label: "예상 금액",
                value: "{amount_v}",
                onfocus: move |_| ui.set_input_focused(true),
                onblur: move |_| { ui.set_input_focused(false); ui.set_composing(false); },
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                oninput: move |e| amount.set(format_won_input(&e.value())),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        let day = due_day.read().trim().parse::<u8>().ok().filter(|d| (1..=31).contains(d));
                        let hint = parse_won_input(&amount.read());
                        if submit_bill(&mut ui, &name.read(), day, hint) {
                            name.set(String::new());
                            due_day.set(String::new());
                            amount.set(String::new());
                            ui.life_pop.set(None);
                        }
                    }
                },
            }
            }
            div { class: "life-pop-foot",
                button { class: "btn", onclick: move |_| ui.life_pop.set(None), "취소" }
                button {
                    class: "btn primary",
                    disabled: !valid,
                    onclick: move |_| {
                        if submit_bill(&mut ui, &name_v.as_str(), day, hint) {
                            name.set(String::new());
                            due_day.set(String::new());
                            amount.set(String::new());
                            ui.life_pop.set(None);
                        }
                    },
                    "추가"
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct BillRowProps {
    card: BillCard,
    today: NaiveDate,
    renaming: Signal<Option<BillId>>,
    rename_text: Signal<String>,
    del_confirm: Signal<Option<BillId>>,
}

/// 납기 행 — 체크박스(완납 토글, 당월 기간)·이름(클릭 인라인 편집)·D-day 배지
/// (미납 경과 = 빨강)·누적 미납 배지·hover 삭제(인라인 2차 확인).
fn BillRow(props: BillRowProps) -> Element {
    let mut ui = use_context::<UiState>();
    let BillRowProps { card, today, mut renaming, mut rename_text, mut del_confirm } = props;
    let bill = card.bill.clone();
    let id = bill.id;
    let paid = card.paid_this_month;
    let name = bill.name.clone();
    let dlabel = viewmodel::dday_label(card.due, today);
    // 미납 경과 — 당월 due가 지났는데 아직 미완납(스펙 §5 "지났으면 미납 경과").
    let overdue = !paid
        && bill
            .due_in(today.year(), today.month())
            .is_some_and(|d| d < today);
    let period = period_key(today);
    // 클로저·rsx별 소유 사본 — move 경합 없이.
    let bill_key = bill.clone();
    let bill_blur = bill.clone();
    let bill_pay = bill.clone();
    let del_label = format!("{name} 삭제");
    let name_title = format!("{name} — 클릭해서 이름 바꾸기");
    let confirm_text =
        format!("'{name}'를 삭제할까요? 기록은 남고 언제든 다시 만들 수 있습니다.");

    rsx! {
        div { class: "life-item",
            // 열 계약(.life-grid.bill) — [선택][항목명][금액][납기·상태][누적][삭제].
            // 칸은 언제나 있고 값이 없으면(금액 미기입·누적 0) 칸만 비운다.
            div { class: "life-row", "data-testid": "life-bill-row",
                span { class: "lg-cell center",
                input {
                    r#type: "checkbox",
                    class: "life-check",
                    checked: paid,
                    title: if paid { "완납 해제" } else { "완납, 실납부액 입력" },
                    "data-testid": "life-pay-toggle",
                    onchange: move |_| {
                        if paid {
                            // 완납 해제는 그대로(즉시).
                            dispatch_write(
                                &mut ui,
                                AppCommand::LifeUnpayBill { bill_id: id, period: period.clone() },
                            );
                        } else {
                            // 완납 체크 — 실납부액 입력 팝오버(건너뛰기 = None).
                            del_confirm.set(None);
                            renaming.set(None);
                            ui.life_pop.set(Some(LifePop::PayBill(id)));
                        }
                    },
                }
                }
                span { class: "lg-cell lg-name",
                if *renaming.read() == Some(id) {
                    input {
                        class: "life-rename",
                        r#type: "text",
                        "data-testid": "life-rename-input",
                        "aria-label": "납기 이름",
                        maxlength: "40",
                        autofocus: true,
                        value: "{rename_text}",
                        onfocus: move |_| ui.set_input_focused(true),
                        oncompositionstart: move |_| ui.set_composing(true),
                        oncompositionend: move |_| ui.set_composing(false),
                        oninput: move |e| rename_text.set(e.value()),
                        onkeydown: move |e| {
                            if e.key() == Key::Escape {
                                e.stop_propagation();
                                renaming.set(None);
                                ui.set_input_focused(false);
                            } else if e.key() == Key::Enter {
                                let t = rename_text.read().trim().to_string();
                                if !t.is_empty() {
                                    let mut b = bill_key.clone();
                                    b.name = t;
                                    dispatch_write(&mut ui, AppCommand::LifeUpsertBill(b));
                                }
                                renaming.set(None);
                                ui.set_input_focused(false);
                            }
                        },
                        onblur: move |_| {
                            // Enter 경로가 renaming을 이미 비웠으면 저장 없음(취소·저장 충돌 방지).
                            if *renaming.peek() == Some(id) {
                                let t = rename_text.read().trim().to_string();
                                if !t.is_empty() && t != bill_blur.name {
                                    let mut b = bill_blur.clone();
                                    b.name = t;
                                    dispatch_write(&mut ui, AppCommand::LifeUpsertBill(b));
                                }
                                renaming.set(None);
                            }
                            ui.set_input_focused(false);
                        },
                    }
                } else {
                    span {
                        class: "life-name",
                        title: "{name_title}",
                        onclick: move |_| {
                            rename_text.set(name.clone());
                            del_confirm.set(None);
                            renaming.set(Some(id));
                        },
                        "{name}"
                    }
                }
                }
                // [금액] 0원도 유효 값 — None(미기입)만 빈 칸.
                span { class: "lg-cell end",
                    if let Some(v) = card.bill.amount_hint {
                        span { class: "life-amount", "{won(v)}원" }
                    }
                }
                span { class: "lg-cell",
                    span {
                        class: if overdue { "life-badge overdue" } else { "life-badge" },
                        title: "납기일 {card.due.format(\"%m/%d\")}",
                        if overdue { "미납 경과" } else { "{dlabel}" }
                    }
                }
                span { class: "lg-cell",
                    if card.missed > 0 {
                        span {
                            class: "life-badge missed",
                            title: "최근 12개월 중 완납 없이 지난 달",
                            "누적 {card.missed}"
                        }
                    }
                }
                span { class: "lg-cell center",
                button {
                    class: "life-del",
                    "data-testid": "life-bill-del",
                    title: "삭제(복구 가능)",
                    "aria-label": "{del_label}",
                    onclick: move |_| {
                        renaming.set(None);
                        let next = if *del_confirm.read() == Some(id) { None } else { Some(id) };
                        del_confirm.set(next);
                    },
                    "✕"
                }
                }
            }
            if *del_confirm.read() == Some(id) {
                div { class: "life-del-confirm", role: "alert",
                    div { class: "life-del-text",
                        "{confirm_text}"
                    }
                    div { class: "life-del-actions",
                        button { class: "btn", onclick: move |_| del_confirm.set(None), "취소" }
                        button { class: "btn danger", "data-testid": "life-delete-confirm",
                            onclick: move |_| {
                                del_confirm.set(None);
                                dispatch_write(&mut ui, AppCommand::LifeDeleteBill(id));
                            },
                            "삭제"
                        }
                    }
                }
            }
            if *ui.life_pop.read() == Some(LifePop::PayBill(id)) {
                BillPayForm { bill: bill_pay, today, period: period.clone() }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 섹션 2 구독 — 월 환산 합계·상태 관리(스펙 §3·§6). '삭제'는 해지 전환으로
// 통일한다(archived 개념 없음 — 데이터 보존·기간 기록, 스펙 §1).
// ---------------------------------------------------------------------------

/// 카테고리 프리셋 6종(v15) — 추가·편집 폼 select 옵션. 빈값은 "없음"(None).
const SUB_CATEGORIES: [&str; 6] = ["스트리밍", "AI", "클라우드", "쇼핑", "게임", "기타"];

/// 카테고리 폼 값 정규화 — 앞뒤 공백을 걷고 빈 칸은 None(도메인
/// `valid_category`와 같은 계약 — 저장 계층 이중 방어).
fn parse_category(v: &str) -> Option<String> {
    let t = v.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// 구독 추가 제출 — 이름 검증은 유스케이스와 한 번 더(방어). 새 구독은 항상
/// Active·해지일 없음으로 시작한다. `icon`은 프리셋 기업 키(직접 입력은 None).
/// `trial_end`·`category`는 폼 선택값(빈 칸 = None). 성공 시 dispatch_write가
/// reload_life로 스냅샷을 갱신한다.
fn submit_sub(ui: &mut UiState, name: &str, amount: i64, cycle: SubCycle, anchor: NaiveDate,
    icon: Option<String>, trial_end: Option<NaiveDate>, category: Option<String>) -> bool {
    let name = name.trim();
    let category = category.filter(|c| domain::valid_category(Some(c)));
    if name.is_empty() {
        return false;
    }
    let sub = Subscription {
        id: SubscriptionId::generate(),
        name: name.to_string(),
        amount,
        cycle,
        anchor_on: anchor,
        status: SubStatus::Active,
        started_on: None,
        cancelled_on: None,
        memo: None,
        icon,
        trial_end,
        category,
        paused_until: None,
        sort_order: 0,
    };
    if dispatch_write(ui, AppCommand::LifeUpsertSubscription(sub)) {
        ui.notice.set(Some("구독을 추가했습니다.".to_string()));
        true
    } else {
        false
    }
}

/// 추가 폼 값 파싱·제출 — 금액(≥0)·기준일(YYYY-MM-DD)이 모두 유효할 때만.
/// 성공 시 폼을 비우고 기준일을 오늘로 되돌린다. `icon`은 프리셋 기업 키.
/// 체험 종료일·카테고리는 선택(빈 칸 = None).
fn submit_sub_form(
    ui: &mut UiState,
    mut name: Signal<String>,
    mut amount: Signal<String>,
    yearly: bool,
    mut anchor: Signal<String>,
    today: NaiveDate,
    icon: Option<String>,
    mut trial: Signal<String>,
    mut category: Signal<String>,
) -> bool {
    let Some(amt) = parse_won_input(&amount.read()).filter(|a| *a >= 0) else { return false };
    let Some(anchor_d) = NaiveDate::parse_from_str(anchor.read().trim(), "%Y-%m-%d").ok() else { return false };
    let trial_end = NaiveDate::parse_from_str(trial.read().trim(), "%Y-%m-%d").ok();
    let cat = parse_category(&category.read());
    let cycle = if yearly { SubCycle::Yearly } else { SubCycle::Monthly };
    if submit_sub(ui, name.read().trim(), amt, cycle, anchor_d, icon, trial_end, cat) {
        name.set(String::new());
        amount.set(String::new());
        anchor.set(today.format("%Y-%m-%d").to_string());
        trial.set(String::new());
        category.set(String::new());
        true
    } else {
        false
    }
}

/// 구독 정렬 토글 4종 — (모드, 표기, 테스트 키). 순서가 곧 토글 순서다.
const SUB_SORTS: [(viewmodel::SubSort, &str, &str); 4] = [
    (viewmodel::SubSort::DueSoon, "결제임박순", "due"),
    (viewmodel::SubSort::CostDesc, "금액순", "cost"),
    (viewmodel::SubSort::NameAsc, "이름순", "name"),
    (viewmodel::SubSort::Manual, "사용자 지정", "manual"),
];

/// 섹션 2 구독 — 행(아이콘·이름·금액/주기·D-day 배지·상태 배지·상태 전환) +
/// 추가 흐름(2탭: 서비스 추천 기업→요금제 2단 / 직접 입력). 정렬·제외 규약은
/// [`viewmodel::sub_cards`]가 나른다(Active→Paused→Cancelled, 해지 행 최하단 회색).
/// 정렬·필터 도구 행(v16) — 4종 정렬 토글 + 카테고리 필터 칩. 둘 다 메모리
/// 뷰 상태(세션 신호, 비영속 — 재시작 시 기본값 복귀). 사용자 지정 모드에서만
/// 행에 위·아래 이동 버튼이 나오고, 이동은 **표시 순서 전체 목록**을
/// `LifeReorderSubscriptions`로 보낸다(카테고리 필터 중에는 목록이 부분 집합이라
/// 이동 버튼을 숨긴다 — 전체 순서 섞임 방지).
fn SubSection() -> Element {
    let mut ui = use_context::<UiState>();
    let life = ui.life.read().clone();
    let tz = context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    // 정렬·필터(메모리 뷰 상태) — OccasionSection의 연도 필터와 같은 세션 신호.
    let mut sort_mode = use_signal(viewmodel::SubSort::default);
    let mut cat_filter = use_signal(|| None::<String>);
    let mode_v = *sort_mode.read();
    let filter_v = cat_filter.read().clone();
    // 표시 목록 — 모드별 파생 관문(sub_cards_in — Manual은 저장 스냅샷 순서
    // 그대로, 나머지는 모드 키) → 카테고리 필터.
    let cards = life
        .as_ref()
        .map(|l| viewmodel::sub_cards_in(l, today, mode_v))
        .unwrap_or_default();
    let cards = viewmodel::filter_sub_cards(cards, filter_v.as_deref());
    let total = cards.len();
    let shown_ids: Vec<SubscriptionId> = cards.iter().map(|c| c.sub.id).collect();
    // 카테고리별 월 환산 합계 칩(v15) — Active + 카테고리 기입 구독만
    // (breakdown 규약). 섹션 하단 한 줄, 빈 값이면 줄째 숨긴다. 문구는
    // rsx 밖에서 미리 접는다(포매팅 표현식 인자 제약).
    let cat_breakdown =
        life.as_ref().map(|l| viewmodel::category_breakdown(&l.subs)).unwrap_or_default();
    let cat_total = viewmodel::category_total(&cat_breakdown);
    let cat_chips: Vec<(String, String)> =
        cat_breakdown.into_iter().map(|(c, a)| (c, format!("₩{}", won(a)))).collect();
    let cat_total_txt = format!("합계 ₩{}", won(cat_total));
    // 필터 칩 후보 — 전체 + 스냅샷 고유 카테고리(NULL 제외).
    let filter_cats = life
        .as_ref()
        .map(|l| viewmodel::subscription_categories(&l.subs))
        .unwrap_or_default();
    // 사용자 지정 이동 — 표시 순서 전체 목록의 i를 dir칸 옮겨 통째로 보낸다.
    // 필터가 있으면 목록이 부분 집합이라 이동 자체를 막는다(버튼 숨김).
    let manual_move = mode_v == viewmodel::SubSort::Manual && filter_v.is_none();
    let n = total as isize;
    let on_move: EventHandler<(usize, isize)> = EventHandler::new(move |evt: (usize, isize)| {
        let (i, dir) = evt;
        let j = i as isize + dir;
        if j < 0 || j >= n {
            return;
        }
        let mut ids = shown_ids.clone();
        ids.swap(i, j as usize);
        dispatch_write(&mut ui, AppCommand::LifeReorderSubscriptions { ordered_ids: ids });
    });
    let sub_payments = life.clone().map(|l| l.sub_payments).unwrap_or_default();
    let count = total;
    let any_subs = life.as_ref().is_some_and(|l| !l.subs.is_empty());
    // 행당 인라인 상태 — 이름 바꾸기·해지 2차 확인(금액·주기 편집은 life_pop 팝오버).
    let mut renaming = use_signal(|| None::<SubscriptionId>);
    let rename_text = use_signal(String::new);
    let mut cancel_confirm = use_signal(|| None::<SubscriptionId>);
    let is_adding = *ui.life_pop.read() == Some(LifePop::Sub);

    rsx! {
        div { class: "life-sec sec-sub", "data-testid": "life-sec-sub",
            div { class: "life-sec-head",
                span { class: "life-sec-dot sub" }
                span { class: "life-sec-title", "구독" }
                span { class: "life-count", "{count}건" }
                button { class: "life-add-btn",
                    title: if is_adding { "추가 닫기" } else { "구독 추가" },
                    "aria-label": "구독 추가",
                    // 토글 보존 — BillSection + 버튼과 같은 계약.
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        renaming.set(None);
                        cancel_confirm.set(None);
                        ui.life_pop.set(if is_adding { None } else { Some(LifePop::Sub) });
                    },
                    if is_adding { "✕" } else { "+" }
                }
            }
            // 정렬·필터 도구 행(v16) — 구독이 있을 때만(빈 섹션엔 불필요).
            if any_subs {
                div { class: "life-sub-tools", "data-testid": "life-sub-tools",
                    div { class: "life-sort-row",
                        for (mode, label, key) in SUB_SORTS {
                            button {
                                key: "{key}",
                                class: if mode_v == mode { "life-sort-btn on" } else { "life-sort-btn" },
                                "data-testid": "life-sub-sort-{key}",
                                title: match mode {
                                    viewmodel::SubSort::DueSoon => "다음 결제가 임박한 순(기본, 미결제 회차가 최상단)",
                                    viewmodel::SubSort::CostDesc => "월 환산 금액 많은 순",
                                    viewmodel::SubSort::NameAsc => "이름 가나다순",
                                    viewmodel::SubSort::Manual => "내가 정한 순서(↑↓로 바꾸기)",
                                },
                                onclick: move |_| sort_mode.set(mode),
                                "{label}"
                            }
                        }
                    }
                    div { class: "life-cat-filter", "data-testid": "life-sub-filter",
                        button {
                            key: "all",
                            class: if filter_v.is_none() { "life-cat-chip on" } else { "life-cat-chip" },
                            title: "모든 구독 표시",
                            onclick: move |_| cat_filter.set(None),
                            "전체"
                        }
                        for c in filter_cats {
                            button {
                                key: "{c}",
                                class: if filter_v.as_deref() == Some(c.as_str()) { "life-cat-chip on" } else { "life-cat-chip" },
                                title: "{c} 구독만 표시",
                                onclick: move |_| cat_filter.set(Some(c.clone())),
                                "{c}"
                            }
                        }
                    }
                    if mode_v == viewmodel::SubSort::Manual && filter_v.is_some() {
                        span { class: "life-sort-hint", title: "카테고리 필터를 풀면 순서를 바꿀 수 있습니다",
                            "필터 중에는 순서를 바꿀 수 없습니다" }
                    }
                }
            }
            if cards.is_empty() && !is_adding {
                if any_subs {
                    div { class: "life-empty", "선택한 카테고리의 구독이 없습니다." }
                } else {
                    div { class: "life-empty", "구독 항목이 없습니다. + 로 추가하세요." }
                }
            }
            // 열 계약 컨테이너 — 모든 행이 같은 열 트랙을 공유한다(styles.rs
            // .life-grid.sub). 사용자 지정 정렬은 카드 단위로 ↑↓ 열을 더한다.
            div { class: if manual_move { "life-grid sub manual" } else { "life-grid sub" },
                "data-testid": "life-sub-grid",
                for (i, card) in cards.into_iter().enumerate() {
                    SubRow {
                        key: "{card.sub.id}",
                        card,
                        today,
                        renaming,
                        rename_text,
                        cancel_confirm,
                        payments: sub_payments.clone(),
                        manual: manual_move,
                        idx: i,
                        count: total,
                        on_move: on_move.clone(),
                    }
                }
            }
            if !cat_chips.is_empty() {
                div { class: "life-filter-row life-cat-row", "data-testid": "life-cat-chips",
                    for (cat, amt_txt) in cat_chips {
                        span {
                            class: "life-cat-chip",
                            key: "{cat}",
                            title: "{cat} 월 환산 합계",
                            "{cat} {amt_txt}"
                        }
                    }
                    span {
                        class: "life-cat-chip total",
                        title: "카테고리 기입 구독의 월 환산 합계",
                        "{cat_total_txt}"
                    }
                }
            }
            if is_adding {
                SubAddFlow {}
            }
        }
    }
}

/// 프리셋 플랜 프리필 — 이름은 "기업 · 플랜"으로 고정, 아이콘은 프리셋 키.
/// 금액은 **KRW로 환산한 값**(USD 플랜은 근사 환율 곱)이며 기준일과 함께
/// [`SubAddForm`]에서 저장 전 편집 가능(스펙: 프리필은 기본값).
#[derive(Clone, Debug, PartialEq)]
struct SubPrefill {
    name: String,
    amount: i64,
    icon: Option<String>,
}

impl SubPrefill {
    /// 프리셋 플랜 → 프리필. 이름 접기("유튜브 프리미엄 · 패밀리") + 프리셋 키 +
    /// KRW 환산 금액(`rate`는 USD 플랜에만 쓰인다).
    fn of(p: &SubPreset, plan: &SubPlan, rate: u32) -> SubPrefill {
        SubPrefill {
            name: life_presets::sub_name(p, plan),
            amount: life_presets::krw(plan.amount, plan.cur, rate),
            icon: Some(p.key.clone()),
        }
    }
}

/// 구독 추가 흐름 — 2탭(서비스 추천 / 직접 입력) + 추천 탭의 기업→요금제 2단.
/// 탭·선택 기업·프리필 상태를 여기서만 소유해 SubSection은 얇게 유지한다.
/// 요금제 1개 기업은 그리드 클릭이 곧 프리필이다(스펙).
fn SubAddFlow() -> Element {
    let mut tab_preset = use_signal(|| true);
    let mut picked = use_signal(|| None::<String>);
    let mut prefill = use_signal(|| None::<SubPrefill>);
    let is_preset_tab = *tab_preset.read();
    let picked_v = picked.read().clone();
    let prefill_v = prefill.read().clone();
    // 그리드 클릭 — 플랜 1개 기업은 즉시 프리필(세션 환율로 KRW 환산), 나머지는 요금제 단으로.
    let on_pick = move |key: String| {
        if let Some(p) = life_presets::presets().iter().find(|x| x.key == key) {
            if p.plans.len() == 1 {
                prefill.set(Some(SubPrefill::of(p, &p.plans[0], life_presets::usd_rate())));
            } else {
                picked.set(Some(key));
            }
        }
    };
    // 폼 저장 성공 — 프리셋 흐름을 그리드로 되돌린다(같은 플랜 재제출 방지).
    let on_done = move |_| {
        picked.set(None);
        prefill.set(None);
    };

    rsx! {
        LifePopCard { title: "구독 추가", dot: "life-sec-dot sub", wide: true,
        div { class: "life-pop-scroll",
        div { class: "life-add-tabs",
            button {
                class: if is_preset_tab { "life-tab on" } else { "life-tab" },
                "data-testid": "life-tab-preset",
                onclick: move |_| {
                    picked.set(None);
                    prefill.set(None);
                    tab_preset.set(true);
                },
                "서비스 추천"
            }
            button {
                class: if is_preset_tab { "life-tab" } else { "life-tab on" },
                "data-testid": "life-tab-custom",
                onclick: move |_| tab_preset.set(false),
                "직접 입력"
            }
        }
        if is_preset_tab {
            div { class: "life-add-pane", "data-testid": "life-sub-add-preset",
                if let Some(p) = prefill_v {
                    // 키 = 프리필 이름 — 플랜을 바꾸면 폼이 새로 열린다(신호 초기값 반영).
                    SubAddForm { key: "{p.name}", preset: Some(p), on_done }
                } else if let Some(k) = picked_v {
                    PresetPlans { key: "{k}", preset_key: k, on_pick_plan: prefill, on_back: move |_| picked.set(None) }
                } else {
                    PresetGrid { on_pick }
                }
            }
        } else {
            div { class: "life-add-pane", "data-testid": "life-sub-add-custom",
                SubAddForm { key: "custom", preset: None, on_done }
            }
        }
        }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct PresetGridProps {
    on_pick: EventHandler<String>,
}

/// 기업 그리드 — 브랜드 아이콘 + 라벨 타일(72px, 스펙).
fn PresetGrid(props: PresetGridProps) -> Element {
    rsx! {
        div { class: "life-preset-grid", "data-testid": "life-preset-grid",
            for p in life_presets::presets() {
                button {
                    key: "{p.key}",
                    class: "life-preset-tile",
                    title: "{p.label}",
                    onclick: move |_| props.on_pick.call(p.key.clone()),
                    LifeBrandIcon { brand: p.key.clone() }
                    span { class: "lp-label", "{p.label}" }
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct PresetPlansProps {
    preset_key: String,
    on_pick_plan: Signal<Option<SubPrefill>>,
    on_back: EventHandler<()>,
}

/// 플랜 금액 표기 — 항상 KRW 우선. USD 플랜은 근사 환율로 환산한 원액을
/// 주 표기로, 달러 원액은 보조 힌트로 남긴다("₩29,000/월 · $20").
fn plan_amount_txt(plan: &SubPlan, rate: u32) -> String {
    let k = life_presets::krw(plan.amount, plan.cur, rate);
    match plan.cur {
        life_presets::Cur::Krw => format!("₩{}/월", won(k)),
        life_presets::Cur::Usd => format!("₩{}/월 · ${}", won(k), plan.amount),
    }
}

/// 요금제 리스트 — 라디오 행(KRW 표기 금액/월) + [추가]. USD 플랜 기업은
/// 근사 환율(원/달러) 입력이 함께 나오고, 편집 즉시 행 표기·프리필 금액에
/// 반영된다(세션 내내 유지 — 저장 정본은 KRW다). 선택한 [추가]는 프리필 폼으로
/// 전환한다(직접 입력 폼 재사용 — 저장 전 금액·기준일 편집).
fn PresetPlans(props: PresetPlansProps) -> Element {
    let PresetPlansProps { preset_key, mut on_pick_plan, on_back } = props;
    let preset = life_presets::presets().iter().find(|p| p.key == preset_key);
    let Some(preset) = preset else { return rsx! {} };
    let mut sel = use_signal(|| None::<usize>);
    // 근사 환율(원/USD) — 세션 상태(life_presets)를 초기값으로 삼고 편집은 되돌려 쓴다.
    // 입력도 금액과 같은 3자리 콤마 라이브 포맷(원액 수치라 규약 공유).
    let mut rate = use_signal(|| format_won_input(&life_presets::usd_rate().to_string()));
    let rate_v = rate.read().clone();
    let rate_n = parse_won_input(&rate_v)
        .filter(|r| (100..=100_000).contains(r))
        .map(|r| r as u32)
        .unwrap_or_else(life_presets::usd_rate);
    let has_usd = preset.plans.iter().any(|p| p.cur == life_presets::Cur::Usd);
    let sel_v = *sel.read();
    let can_add = sel_v.is_some();
    rsx! {
        div { class: "life-plan-list", "data-testid": "life-plan-list",
            div { class: "life-plan-head",
                LifeBrandIcon { brand: preset.key.clone() }
                span { class: "life-plan-title", "{preset.label}" }
                button {
                    class: "life-plan-back",
                    title: "기업 목록으로",
                    onclick: move |_| on_back.call(()),
                    "← 기업 목록"
                }
            }
            if has_usd {
                div { class: "life-rate-row",
                    input {
                        class: "life-input narrow life-rate",
                        r#type: "text",
                        inputmode: "numeric",
                        aria_label: "근사 환율(원/달러)",
                        title: "USD 플랜을 원으로 바꿀 근사 환율. 저장 금액은 KRW입니다",
                        value: "{rate_v}",
                        oninput: move |e| {
                            let v = format_won_input(&e.value());
                            rate.set(v.clone());
                            if let Some(r) = parse_won_input(&v)
                                .filter(|r| (100..=100_000).contains(r))
                            {
                                life_presets::set_usd_rate(r as u32);
                            }
                        },
                    }
                    span { class: "life-rate-unit", "원/달러 · 근사 환율" }
                }
            }
            for (i, plan) in preset.plans.iter().enumerate() {
                button {
                    key: "{plan.name}",
                    class: if sel_v == Some(i) { "life-plan-row on" } else { "life-plan-row" },
                    onclick: move |_| sel.set(Some(i)),
                    span { class: "life-plan-name", "{plan.name}" }
                    span { class: "life-plan-amount", "{plan_amount_txt(plan, rate_n)}" }
                }
            }
            button {
                class: "btn primary",
                disabled: !can_add,
                "data-testid": "life-plan-add",
                title: if can_add { "선택한 요금제 추가" } else { "요금제를 먼저 선택하세요" },
                onclick: move |_| {
                    if let Some(i) = *sel.read() {
                        on_pick_plan.set(Some(SubPrefill::of(preset, &preset.plans[i], rate_n)));
                    }
                },
                "추가"
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct SubAddFormProps {
    /// Some — 프리셋 프리필 폼(이름 고정 표시·아이콘 프리셋 키 저장).
    /// None — 직접 입력 폼(이름 자유 입력, 아이콘 없음).
    preset: Option<SubPrefill>,
    /// 저장 성공 통지 — 프리셋 흐름 상태를 그리드로 되돌리는 데 쓴다.
    on_done: EventHandler<()>,
}

/// 구독 추가 인라인 폼 — 직접 입력은 이름·금액·주기(매월/매년 셀렉트)·기준일
/// (date, 기본 오늘). 프리셋 프리필은 이름이 고정 표시로 바뀌고 금액·기준일만
/// 편집한다. 기준일이 next_due 파생의 씨앗이라(스펙 §3) 오늘이 기본값.
fn SubAddForm(props: SubAddFormProps) -> Element {
    let SubAddFormProps { preset, on_done } = props;
    let mut ui = use_context::<UiState>();
    let tz = context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    let today_s = today.format("%Y-%m-%d").to_string();
    // 프리필은 키 remount로 반영한다 — 신호 초기값이 곧 값(컴포넌트당 1회 초기화).
    // 초기값을 먼저 뽑아 두는 것은 신호 클로저가 String을 소유하게 하기 위함(복사 경합 없음).
    let pf = preset.clone();
    let init_name = preset.as_ref().map(|p| p.name.clone()).unwrap_or_default();
    let init_amt =
        preset.as_ref().map(|p| format_won_input(&p.amount.to_string())).unwrap_or_default();
    let init_icon = preset.as_ref().and_then(|p| p.icon.clone());
    let mut name = use_signal(move || init_name.clone());
    let mut amount = use_signal(move || init_amt.clone());
    let mut icon = use_signal(move || init_icon.clone());
    let mut yearly = use_signal(|| false);
    let mut anchor = use_signal(move || today_s.clone());
    let mut trial = use_signal(String::new);
    let mut category = use_signal(String::new);
    let name_v = name.read().clone();
    let amount_v = amount.read().clone();
    let anchor_v = anchor.read().clone();
    let trial_v = trial.read().clone();
    let category_v = category.read().clone();
    let is_yearly = *yearly.read();
    let is_prefill = preset.is_some();
    let valid = !name_v.trim().is_empty()
        && parse_won_input(&amount_v).is_some_and(|a| a >= 0)
        && NaiveDate::parse_from_str(anchor_v.trim(), "%Y-%m-%d").is_ok();
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };
    // Enter·버튼 공통 제출 — 성공 시 프리셋 흐름은 그리드로 되돌아가고
    // 팝오버도 닫는다(제출 닫기 계약). 체험 종료일·카테고리는 선택 — 프리셋
    // 프리필은 둘 다 빈 칸(None)에서 시작한다.
    let mut submit = move |ui: &mut UiState| {
        if submit_sub_form(
            ui,
            name,
            amount,
            *yearly.read(),
            anchor,
            today,
            icon.read().clone(),
            trial,
            category,
        ) {
            ui.life_pop.set(None);
            on_done.call(());
        }
    };

    rsx! {
        div { class: "life-add-form pop", "data-testid": "life-sub-add",
            if let Some(pf) = pf.as_ref() {
                // 프리셋 — 이름 고정 표시(아이콘 + "기업 · 플랜").
                div {
                    class: "life-name-fixed",
                    title: "프리셋 구독, 이름은 고정입니다",
                    LifeBrandIcon { brand: pf.icon.clone().unwrap_or_default() }
                    span { class: "life-name-fixed-text", "{pf.name}" }
                }
            } else {
                input {
                    class: "life-input",
                    r#type: "text",
                    placeholder: "구독 이름 · Enter",
                    maxlength: "40",
                    autofocus: true,
                    value: "{name_v}",
                    onfocus: move |_| guard(&mut ui),
                    onblur: move |_| blur(&mut ui),
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                    oninput: move |e| name.set(e.value()),
                    onkeydown: move |e| {
                        if e.key() == Key::Escape {
                            e.stop_propagation();
                            ui.life_pop.set(None);
                        }
                        if e.key() == Key::Enter {
                            submit(&mut ui);
                        }
                    },
                }
            }
            input {
                class: "life-input narrow",
                r#type: "text",
                inputmode: "numeric",
                placeholder: "금액",
                title: "결제 금액(원). 월 합계는 연간을 12로 나눠 환산합니다",
                aria_label: "결제 금액",
                autofocus: is_prefill,
                value: "{amount_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                oninput: move |e| amount.set(format_won_input(&e.value())),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            // 프리셋 프리필은 카탈로그가 월간만이라 주기 선택을 숨긴다 — 매년을
            // 골라 월액을 연액으로 저장하는 사고를 막는다(직접 입력은 그대로 노출).
            if !is_prefill {
                select {
                    class: "life-input life-cycle",
                    value: if is_yearly { "yearly" } else { "monthly" },
                    "aria-label": "결제 주기",
                    onchange: move |e| yearly.set(e.value() == "yearly"),
                    option { value: "monthly", selected: !is_yearly, "매월" }
                    option { value: "yearly", selected: is_yearly, "매년" }
                }
            }
            input {
                class: "life-input life-date",
                r#type: "date",
                "aria-label": "기준일",
                title: "결제 기준일. 다음 결제일은 이 날짜에서 주기만큼 파생됩니다",
                value: "{anchor_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| anchor.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            // 체험 종료일(v15) — 선택. 임박하면 행에 체험 배지가 붙는다.
            input {
                class: "life-input life-date",
                r#type: "date",
                "aria-label": "체험 종료일",
                title: "무료 체험 종료일, 선택 · 종료 임박이면 체험 배지가 붙습니다",
                "data-testid": "life-sub-trial-input",
                value: "{trial_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| trial.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            // 카테고리(v15) — 프리셋 6종 + 없음(빈값). 합계 칩의 근거.
            select {
                class: "life-input life-cycle life-cat",
                "aria-label": "카테고리",
                title: "카테고리, 선택 · 섹션 하단 합계 칩의 근거",
                "data-testid": "life-sub-cat",
                value: "{category_v}",
                onchange: move |e| category.set(e.value()),
                option { value: "", selected: category_v.is_empty(), "없음" }
                for c in SUB_CATEGORIES {
                    option { value: c, selected: category_v == c, "{c}" }
                }
            }
            div { class: "life-pop-foot",
                button { class: "btn", onclick: move |_| ui.life_pop.set(None), "취소" }
                button {
                    class: "btn primary",
                    disabled: !valid,
                    onclick: move |_| submit(&mut ui),
                    "추가"
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct SubRowProps {
    card: SubCard,
    today: NaiveDate,
    renaming: Signal<Option<SubscriptionId>>,
    rename_text: Signal<String>,
    cancel_confirm: Signal<Option<SubscriptionId>>,
    /// 구독 결제 이력 로그 전체(append-only) — 행에서 sub_id로 걸러 쓴다.
    payments: Vec<SubPayment>,
    /// 사용자 지정 모드(전체 표시) — 이 모드에서만 위·아래 이동 버튼이 나온다.
    manual: bool,
    /// 표시 목록에서의 이 행 위치·목록 길이 — 경계(맨 위·맨 아래) 판정용.
    idx: usize,
    count: usize,
    /// 이동 요청 — (현재 위치, 방향 −1|+1). 섹션이 표시 순서 **전체 목록**을
    /// swap해 `LifeReorderSubscriptions`로 보낸다(W3 계약: 항상 전체 목록).
    on_move: EventHandler<(usize, isize)>,
}

/// 구독 행 — 이름(클릭 인라인 편집)·금액/주기(클릭 인라인 편집)·D-day 배지
/// (Active만, --life-sub)·상태 배지·상태 전환(활성↔일시정지, 해지는 2차
/// 확인)·가격 변동 배지(마지막 실납부액 ≠ 정기금액)·결제 기록(팝오버)·
/// 이력(팝오버, 최신순). 해지 행엔 복귀만 남긴다 — 재해지가 해지일을 오늘로
/// 덮어쓰는 것을 UI에서 막는다(T7 리뷰 결정). 일시중지(v16)는 Active 행에만
/// 「일시중지」 항목(재개 예정일 팝오버 — LifeSetSubPaused), Paused 행엔
/// 재개 예정 배지 + 「재개」 버튼(paused_until None 복귀)이다.
fn SubRow(props: SubRowProps) -> Element {
    let mut ui = use_context::<UiState>();
    let SubRowProps {
        card,
        today,
        mut renaming,
        mut rename_text,
        mut cancel_confirm,
        payments,
        manual,
        idx,
        count,
        on_move,
    } = props;
    let sub = card.sub.clone();
    let id = sub.id;
    let name = sub.name.clone();
    let status = sub.status;
    let cancelled = status == SubStatus::Cancelled;
    let per = match sub.cycle { SubCycle::Monthly => "/월", SubCycle::Yearly => "/년" };
    let amount_txt = format!("₩{}{per}", won(sub.amount));
    let (st_label, st_class) = match status {
        SubStatus::Active => ("활성", "life-st"),
        SubStatus::Paused => ("일시정지", "life-st paused"),
        SubStatus::Cancelled => ("해지", "life-st cancelled"),
    };
    let active = status == SubStatus::Active;
    // 일시중지 상태 칩(v16) — Paused 행만. 재개 예정일이 있으면 「일시중지 ·
    // MM월 DD일 재개」, 없으면(토글로 든 무기한 정지) 「일시중지」뿐이다.
    let paused_chip: Option<String> = match status {
        SubStatus::Paused => Some(match sub.paused_until {
            Some(d) => format!("일시중지 · {} 재개", d.format("%m월 %d일")),
            None => "일시중지".to_string(),
        }),
        _ => None,
    };
    // 가격 변동 — 마지막 실납부액이 정기금액과 다르면 (마지막, 현재).
    let price_badge = viewmodel::payment_price_changed(&sub, &payments)
        .map(|(l, c)| format!("₩{}→₩{}", won(l), won(c)));
    // 체험 배지(v15) — trial_state 판정(viewmodel::trial_badge 단일 출처)을
    // 톤 클래스(warn/info/muted)로. 해지 행엔 없다(복귀만 남기는 규칙).
    let trial_badge_v = (!cancelled)
        .then(|| viewmodel::trial_badge(&sub, today))
        .flatten();
    // 결제일 배지 — 납기(Bill) 행과 같은 납기 언어(viewmodel::sub_due_badge
    // 단일 출처). 미결제 과거 D+N·당일~D-3 임박은 미납 경과의 빨강 토큰을
    // 그대로, 나머지는 중립 배지. 날짜는 MM/DD 병기. Paused·Cancelled는
    // None — 배지 대신 상태 칩이 대신한다.
    let sub_badge_v = viewmodel::sub_due_badge(&sub, &payments, today).map(|b| {
        let (txt, class) = viewmodel::sub_due_badge_label(&b, today);
        let title = if b.unpaid_past {
            format!("미결제 회차 {} — 이 회차의 결제 기록이 없습니다", b.date.format("%m/%d"))
        } else {
            format!("다음 결제일 {}", b.date.format("%m/%d"))
        };
        (txt, class.to_string(), title)
    });
    // 이력 — 이 구독의 결제 로그, 최신순(전개는 날짜 오래된순이라 뒤집는다).
    let my_pays: Vec<SubPayment> =
        payments.iter().filter(|p| p.sub_id == id).cloned().collect();
    let has_history = !my_pays.is_empty();
    // 클로저·rsx별 소유 사본 — move 경합 없이.
    let sub_key = sub.clone();
    let sub_blur = sub.clone();
    let sub_edit = sub.clone();
    let sub_pay = sub.clone();
    let sub_pause = sub.clone();
    let hist_pays = my_pays.clone();
    let hist_name = name.clone();
    let del_label = format!("{name} 해지");
    let name_title = format!("{name} — 클릭해서 이름 바꾸기");
    let confirm_text =
        format!("'{name}' 구독을 해지할까요? 해지일이 기록되고 언제든 다시 활성화할 수 있습니다.");

    rsx! {
        div { class: "life-item",
            // 열 계약(styles.rs .life-grid.sub) — 행마다 같은 개수·순서의 칸을
            // 항상 렌더하고 값이 없으면 칸만 비운다. 칸을 빼면 뒤 칸이 당겨진다.
            div { class: if cancelled { "life-row sub cancelled" } else { "life-row sub" }, "data-testid": "life-sub-row",
                // [이동] 사용자 지정 정렬(v16) — 카드 단위 모드(.manual)라 모든 행에
                // 같이 생긴다. 맨 위는 ↑가, 맨 아래는 ↓가 비지만 칸 안 위치는 고정.
                if manual {
                    span { class: "lg-cell lg-move",
                        if idx > 0 {
                            button {
                                class: "life-move-btn up",
                                "data-testid": "life-sub-move-up",
                                title: "한 칸 위로",
                                "aria-label": "{name} 위로 이동",
                                onclick: move |_| on_move.call((idx, -1)),
                                "↑"
                            }
                        }
                        if idx + 1 < count {
                            button {
                                class: "life-move-btn down",
                                "data-testid": "life-sub-move-down",
                                title: "한 칸 아래로",
                                "aria-label": "{name} 아래로 이동",
                                onclick: move |_| on_move.call((idx, 1)),
                                "↓"
                            }
                        }
                    }
                }
                // [아이콘] 프리셋 구독은 브랜드 SVG, 직접 입력은 이름 첫 글자 타일.
                span { class: "lg-cell lg-icon",
                    LifeBrandIcon { brand: sub.icon.clone().unwrap_or_else(|| name.clone()) }
                }
                // [이름·요금제] 남는 폭을 받고 줄어들면 말줄임(title로 전체 확인).
                span { class: "lg-cell lg-name",
                    if *renaming.read() == Some(id) {
                        input {
                            class: "life-rename",
                            r#type: "text",
                            "data-testid": "life-sub-rename-input",
                            "aria-label": "구독 이름",
                            maxlength: "40",
                            autofocus: true,
                            value: "{rename_text}",
                            onfocus: move |_| ui.set_input_focused(true),
                            oncompositionstart: move |_| ui.set_composing(true),
                            oncompositionend: move |_| ui.set_composing(false),
                            oninput: move |e| rename_text.set(e.value()),
                            onkeydown: move |e| {
                                if e.key() == Key::Escape {
                                    e.stop_propagation();
                                    renaming.set(None);
                                    ui.set_input_focused(false);
                                } else if e.key() == Key::Enter {
                                    let t = rename_text.read().trim().to_string();
                                    if !t.is_empty() {
                                        let mut s = sub_key.clone();
                                        s.name = t;
                                        dispatch_write(&mut ui, AppCommand::LifeUpsertSubscription(s));
                                    }
                                    renaming.set(None);
                                    ui.set_input_focused(false);
                                }
                            },
                            onblur: move |_| {
                                // Enter 경로가 renaming을 이미 비웠으면 저장 없음(취소·저장 충돌 방지).
                                if *renaming.peek() == Some(id) {
                                    let t = rename_text.read().trim().to_string();
                                    if !t.is_empty() && t != sub_blur.name {
                                        let mut s = sub_blur.clone();
                                        s.name = t;
                                        dispatch_write(&mut ui, AppCommand::LifeUpsertSubscription(s));
                                    }
                                    renaming.set(None);
                                }
                                ui.set_input_focused(false);
                            },
                        }
                    } else {
                        span {
                            class: "life-name",
                            title: "{name_title}",
                            onclick: move |_| {
                                rename_text.set(name.clone());
                                ui.life_pop.set(None);
                                cancel_confirm.set(None);
                                renaming.set(Some(id));
                            },
                            "{name}"
                        }
                    }
                }
                // [금액·주기] 같은 열에서 오른쪽 정렬.
                span { class: "lg-cell end",
                    span {
                        class: "life-amount clickable",
                        title: "클릭해서 금액·주기·기준일 바꾸기",
                        onclick: move |_| {
                            renaming.set(None);
                            cancel_confirm.set(None);
                            ui.life_pop.set(Some(LifePop::EditSub(id)));
                        },
                        "{amount_txt}"
                    }
                }
                // [결제 상태·날짜] 결제일 배지, 또는 그 자리를 대신하는 상태 칩
                // (해지·일시중지 — sub_due_badge가 None인 상태들). 활성은 토글이 상태다.
                span { class: "lg-cell",
                    if let Some((txt, class, title)) = sub_badge_v {
                        span {
                            class: "{class}",
                            title: "{title}",
                            "{txt}"
                        }
                    }
                    if cancelled {
                        span {
                            class: "{st_class}",
                            title: "해지, 월 합계에서 제외",
                            "{st_label}"
                        }
                    } else if let Some(txt) = paused_chip {
                        span {
                            class: "{st_class}",
                            "data-testid": "life-sub-paused-badge",
                            title: "일시중지 — D-day·월 합계·연간 전망에서 제외",
                            "{txt}"
                        }
                    }
                }
                // [체험 상태] 모든 행에 있는 칸 — 체험 정보가 있는 행만 배지를 채운다.
                span { class: "lg-cell lg-trial",
                    if let Some((txt, tone)) = trial_badge_v {
                        span {
                            class: "life-badge trial-{tone}",
                            "data-testid": "life-sub-trial",
                            title: "무료 체험 · 종료일 기준 상태",
                            "{txt}"
                        }
                    }
                }
                // [가격 변동] 마지막 실납부액 ≠ 정기금액인 행만 채운다.
                span { class: "lg-cell",
                    if let Some(txt) = price_badge {
                        span {
                            class: "life-badge price",
                            title: "마지막 결제 금액이 정기금액과 다릅니다",
                            "{txt}"
                        }
                    }
                }
                // [결제 동작] 해지 행은 비운다(복귀만 남기는 규칙).
                span { class: "lg-cell lg-pay",
                    if !cancelled {
                        button {
                            class: "life-sub-btn",
                            "data-testid": "life-sub-pay",
                            title: "오늘 결제 기록, 실납부액 입력",
                            onmousedown: move |e| e.stop_propagation(),
                            onclick: move |e| {
                                let p = e.client_coordinates();
                                record_pop_anchor(&mut ui, p.x, p.y);
                                renaming.set(None);
                                cancel_confirm.set(None);
                                let open = *ui.life_pop.read() == Some(LifePop::PaySub(id));
                                ui.life_pop.set(if open { None } else { Some(LifePop::PaySub(id)) });
                            },
                            "결제"
                        }
                    }
                }
                // [이력 동작] 결제 기록이 있을 때만 버튼 — 칸은 언제나 있다.
                span { class: "lg-cell lg-hist",
                    if has_history {
                        button {
                            class: "life-sub-btn",
                            "data-testid": "life-sub-history",
                            title: "결제 이력 보기",
                            onmousedown: move |e| e.stop_propagation(),
                            onclick: move |e| {
                                let p = e.client_coordinates();
                                record_pop_anchor(&mut ui, p.x, p.y);
                                renaming.set(None);
                                cancel_confirm.set(None);
                                let open = *ui.life_pop.read() == Some(LifePop::SubHistory(id));
                                ui.life_pop.set(if open { None } else { Some(LifePop::SubHistory(id)) });
                            },
                            "이력"
                        }
                    }
                }
                // [상태 변경 동작] Active=일시중지(재개 예정일 팝오버) · Paused=재개
                // (paused_until None 복귀) · Cancelled=복귀(해지일 지움).
                span { class: "lg-cell lg-state",
                    if active {
                        button {
                            class: "life-sub-btn",
                            "data-testid": "life-sub-pause",
                            title: "일시중지 — 재개 예정일을 정해 D-day·월 합계에서 제외",
                            onmousedown: move |e| e.stop_propagation(),
                            onclick: move |e| {
                                let p = e.client_coordinates();
                                record_pop_anchor(&mut ui, p.x, p.y);
                                renaming.set(None);
                                cancel_confirm.set(None);
                                let open = *ui.life_pop.read() == Some(LifePop::PauseSub(id));
                                ui.life_pop.set(if open { None } else { Some(LifePop::PauseSub(id)) });
                            },
                            "일시중지"
                        }
                    } else if status == SubStatus::Paused {
                        button {
                            class: "life-sub-btn",
                            "data-testid": "life-sub-resume",
                            title: "재개 — 다시 활성으로 돌아갑니다",
                            onclick: move |_| {
                                cancel_confirm.set(None);
                                dispatch_write(
                                    &mut ui,
                                    AppCommand::LifeSetSubPaused { sub_id: id, paused_until: None },
                                );
                            },
                            "재개"
                        }
                    } else if cancelled {
                        button {
                            class: "life-sub-btn",
                            "data-testid": "life-sub-revive",
                            title: "다시 활성화, 해지일이 지워집니다",
                            onclick: move |_| {
                                cancel_confirm.set(None);
                                dispatch_write(&mut ui, AppCommand::LifeSetSubscriptionStatus { id, status: SubStatus::Active });
                            },
                            "복귀"
                        }
                    }
                }
                // [활성 토글] 모든 행의 같은 오른쪽 칸. 해지 행은 칸만 비운다.
                // on=활성(accent 채움) · off=일시정지. **재개(켜기)는
                // LifeSetSubPaused None 경로다** — 재개일의 기록·제거는
                // set_sub_paused 단일 출처라 재개는 언제나 이쪽 경로로 보낸다.
                span { class: "lg-cell center lg-toggle",
                    if !cancelled {
                        button {
                            class: if status == SubStatus::Active { "life-switch on" } else { "life-switch" },
                            role: "switch",
                            aria_checked: "{active}",
                            "data-testid": "life-sub-toggle",
                            title: if status == SubStatus::Active {
                                "활성 — 끄면 일시정지(D-day·월 합계에서 제외)"
                            } else {
                                "일시정지 — 켜면 다시 활성(재개 예정일도 지워진다)"
                            },
                            onclick: move |_| {
                                cancel_confirm.set(None);
                                if status == SubStatus::Paused {
                                    dispatch_write(
                                        &mut ui,
                                        AppCommand::LifeSetSubPaused { sub_id: id, paused_until: None },
                                    );
                                } else {
                                    dispatch_write(
                                        &mut ui,
                                        AppCommand::LifeSetSubscriptionStatus { id, status: SubStatus::Paused },
                                    );
                                }
                            },
                            span { class: "life-switch-knob" }
                        }
                    }
                }
                // [해지 ✕] 호버 노출. 해지 행은 칸만 비운다.
                span { class: "lg-cell center",
                    if !cancelled {
                        button {
                            class: "life-del",
                            "data-testid": "life-sub-cancel",
                            title: "해지(기록 남음·복귀 가능)",
                            "aria-label": "{del_label}",
                            onclick: move |_| {
                                renaming.set(None);
                                let next = if *cancel_confirm.read() == Some(id) { None } else { Some(id) };
                                cancel_confirm.set(next);
                            },
                            "✕"
                        }
                    }
                }
            }
            if *cancel_confirm.read() == Some(id) {
                div { class: "life-del-confirm", role: "alert",
                    div { class: "life-del-text",
                        "{confirm_text}"
                    }
                    div { class: "life-del-actions",
                        button { class: "btn", onclick: move |_| cancel_confirm.set(None), "취소" }
                        button { class: "btn danger", "data-testid": "life-sub-cancel-confirm",
                            onclick: move |_| {
                                cancel_confirm.set(None);
                                dispatch_write(&mut ui, AppCommand::LifeDeleteSubscription(id));
                            },
                            "해지"
                        }
                    }
                }
            }
            if *ui.life_pop.read() == Some(LifePop::EditSub(id)) {
                SubEditForm { sub: sub_edit }
            }
            if *ui.life_pop.read() == Some(LifePop::PaySub(id)) {
                SubPayForm { sub: sub_pay, today }
            }
            if *ui.life_pop.read() == Some(LifePop::SubHistory(id)) {
                SubHistoryCard { name: hist_name, payments: hist_pays }
            }
            if *ui.life_pop.read() == Some(LifePop::PauseSub(id)) {
                SubPauseForm { sub: sub_pause, today }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct SubEditFormProps {
    sub: Subscription,
}

/// 구독 편집 팝오버(앵커 = 금액 클릭 지점) — 금액·주기·기준일·체험 종료일·
/// 카테고리(이름은 행 인라인 편집). 저장은 전체 upsert라 나머지 필드는
/// 원본 그대로 둔다.
fn SubEditForm(props: SubEditFormProps) -> Element {
    let mut ui = use_context::<UiState>();
    let SubEditFormProps { sub } = props;
    let anchor0 = sub.anchor_on.format("%Y-%m-%d").to_string();
    let trial0 = sub.trial_end.map(|t| t.format("%Y-%m-%d").to_string()).unwrap_or_default();
    let cat0 = sub.category.clone().unwrap_or_default();
    let mut amount = use_signal(move || format_won_input(&sub.amount.to_string()));
    let mut yearly = use_signal(move || sub.cycle == SubCycle::Yearly);
    let mut anchor = use_signal(move || anchor0.clone());
    let mut trial = use_signal(move || trial0.clone());
    let mut category = use_signal(move || cat0.clone());
    let amount_v = amount.read().clone();
    let anchor_v = anchor.read().clone();
    let trial_v = trial.read().clone();
    let category_v = category.read().clone();
    let is_yearly = *yearly.read();
    let valid = parse_won_input(&amount_v).is_some_and(|a| a >= 0)
        && NaiveDate::parse_from_str(anchor_v.trim(), "%Y-%m-%d").is_ok();
    // 클로저·rsx별 소유 사본 — Subscription은 Copy가 아니다(Enter 3경로 + 버튼).
    let sub_amt = sub.clone();
    let sub_date = sub.clone();
    let sub_trial = sub.clone();
    let sub_btn = sub.clone();
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };

    rsx! {
        LifePopCard { title: "구독 편집", dot: "life-sec-dot sub", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-sub-edit",
            input {
                class: "life-input narrow",
                r#type: "text",
                inputmode: "numeric",
                aria_label: "결제 금액",
                value: "{amount_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| amount.set(format_won_input(&e.value())),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter
                        && save_sub_edit(&mut ui, &sub_amt, amount, *yearly.read(), anchor, trial, category)
                    {
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    }
                },
            }
            select {
                class: "life-input life-cycle",
                value: if is_yearly { "yearly" } else { "monthly" },
                "aria-label": "결제 주기",
                onchange: move |e| yearly.set(e.value() == "yearly"),
                option { value: "monthly", selected: !is_yearly, "매월" }
                option { value: "yearly", selected: is_yearly, "매년" }
            }
            input {
                class: "life-input life-date",
                r#type: "date",
                "aria-label": "기준일",
                title: "결제 기준일. 다음 결제일은 이 날짜에서 주기만큼 파생됩니다",
                value: "{anchor_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| anchor.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter
                        && save_sub_edit(&mut ui, &sub_date, amount, *yearly.read(), anchor, trial, category)
                    {
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    }
                },
            }
            // 체험 종료일(v15) — 비우면 지워진다(None).
            input {
                class: "life-input life-date",
                r#type: "date",
                "aria-label": "체험 종료일",
                title: "무료 체험 종료일, 선택 · 비우면 지워집니다",
                "data-testid": "life-sub-trial-input",
                value: "{trial_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| trial.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter
                        && save_sub_edit(&mut ui, &sub_trial, amount, *yearly.read(), anchor, trial, category)
                    {
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    }
                },
            }
            // 카테고리(v15) — 없음(빈값) 선택으로 해제한다.
            select {
                class: "life-input life-cycle life-cat",
                "aria-label": "카테고리",
                title: "카테고리 · 없음으로 해제",
                "data-testid": "life-sub-cat",
                value: "{category_v}",
                onchange: move |e| category.set(e.value()),
                option { value: "", selected: category_v.is_empty(), "없음" }
                for c in SUB_CATEGORIES {
                    option { value: c, selected: category_v == c, "{c}" }
                }
            }
            }
            div { class: "life-pop-foot",
                button {
                    class: "btn",
                    onclick: move |_| ui.life_pop.set(None),
                    "취소"
                }
                button {
                    class: "btn primary",
                    disabled: !valid,
                    onclick: move |_| {
                        if save_sub_edit(&mut ui, &sub_btn, amount, *yearly.read(), anchor, trial, category) {
                            ui.life_pop.set(None);
                        }
                    },
                    "저장"
                }
            }
        }
    }
}

/// 편집 저장 — 금액·주기·기준일·체험 종료일·카테고리만 원본에 덮어 쓰고 전체
/// upsert. 유효하지 않은 입력은 조용히 무시(버튼이 이미 disabled). 체험
/// 종료일·카테고리는 빈 칸이면 None(지우기)이다.
fn save_sub_edit(
    ui: &mut UiState,
    sub: &Subscription,
    amount: Signal<String>,
    yearly: bool,
    anchor: Signal<String>,
    trial: Signal<String>,
    category: Signal<String>,
) -> bool {
    let (Some(amt), Some(anchor_d)) = (
        parse_won_input(&amount.read()).filter(|a| *a >= 0),
        NaiveDate::parse_from_str(anchor.read().trim(), "%Y-%m-%d").ok(),
    ) else { return false };
    let trial_end = NaiveDate::parse_from_str(trial.read().trim(), "%Y-%m-%d").ok();
    let cat = parse_category(&category.read());
    let mut s = sub.clone();
    s.amount = amt;
    s.cycle = if yearly { SubCycle::Yearly } else { SubCycle::Monthly };
    s.anchor_on = anchor_d;
    s.trial_end = trial_end;
    s.category = cat.filter(|c| domain::valid_category(Some(c)));
    dispatch_write(ui, AppCommand::LifeUpsertSubscription(s))
}

#[derive(Props, Clone, PartialEq)]
struct SubPayFormProps {
    sub: Subscription,
    today: NaiveDate,
}

/// 구독 결제 기록 팝오버(앵커 = 결제 버튼) — 실납부액 입력(프리필 = 정기금액)
/// ·결제일은 오늘로 고정. 유스케이스 검증(금액 ≥ 1)과 한 번 더 방어한다.
/// 기록하면 가격 변동 배지가 다음 렌더에 반영된다(dispatch_write → Life 효과).
fn SubPayForm(props: SubPayFormProps) -> Element {
    let mut ui = use_context::<UiState>();
    let SubPayFormProps { sub, today } = props;
    let date_txt = today.format("%m/%d").to_string();
    let mut amount = use_signal(move || format_won_input(&sub.amount.to_string()));
    let amount_v = amount.read().clone();
    let valid = parse_won_input(&amount_v).is_some_and(|a| a >= 1);
    let sub_btn = sub.clone();
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };
    let mut submit = move |ui: &mut UiState| {
        let Some(amt) = parse_won_input(&amount.read()).filter(|a| *a >= 1) else {
            return;
        };
        if dispatch_write(
            ui,
            AppCommand::LifePaySubscription { sub_id: sub_btn.id, paid_on: today, amount: amt },
        ) {
            ui.notice.set(Some("결제를 기록했습니다.".to_string()));
            ui.life_pop.set(None);
        }
    };

    rsx! {
        LifePopCard { title: "결제 기록", dot: "life-sec-dot sub", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-sub-pay-form",
            input {
                class: "life-input narrow",
                r#type: "text",
                inputmode: "numeric",
                autofocus: true,
                aria_label: "실납부액",
                title: "실제 결제한 금액(원). 정기금액과 다르면 가격 변동 배지가 붙습니다",
                value: "{amount_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| amount.set(format_won_input(&e.value())),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            span { class: "life-pay-date", title: "결제일은 오늘로 기록됩니다", "결제일 {date_txt}" }
            }
            div { class: "life-pop-foot",
                button { class: "btn", onclick: move |_| ui.life_pop.set(None), "취소" }
                button {
                    class: "btn primary",
                    disabled: !valid,
                    onclick: move |_| submit(&mut ui),
                    "기록"
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct SubPauseFormProps {
    sub: Subscription,
    today: NaiveDate,
}

/// 구독 일시중지 팝오버(앵커 = 일시중지 버튼) — 재개 예정일 날짜 입력(기본
/// 오늘+30일, **필수** — `paused_until`은 Some이어야 정지다). 확인은
/// `LifeSetSubPaused { paused_until: Some(date) }`(Cancelled 행은 저장소
/// 가드·유스케이스 NotFound가 거부한다). 재개 자체는 행의 재개 버튼이다.
fn SubPauseForm(props: SubPauseFormProps) -> Element {
    let mut ui = use_context::<UiState>();
    let SubPauseFormProps { sub, today } = props;
    let until0 = (today + application::chrono::Duration::days(30))
        .format("%Y-%m-%d")
        .to_string();
    let mut until = use_signal(move || until0.clone());
    let until_v = until.read().clone();
    let parsed = NaiveDate::parse_from_str(until_v.trim(), "%Y-%m-%d").ok();
    let sub_btn = sub.id;
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };
    // 제출 — 클로저가 상태를 소유하지 않게 모듈 경유(Enter·버튼 2경로).
    // 캡처는 Copy 값(parsed·sub_btn)뿐이라 두 경로가 함께 쓴다(공지 문구는
    // 고정 — SubPayForm과 같은 규약). 캡처 변경이 없어 mut 불요.
    let submit = move |ui: &mut UiState| {
        let Some(d) = parsed else { return };
        if dispatch_write(
            ui,
            AppCommand::LifeSetSubPaused { sub_id: sub_btn, paused_until: Some(d) },
        ) {
            ui.notice.set(Some("구독을 일시중지했습니다.".to_string()));
            ui.life_pop.set(None);
        }
    };

    rsx! {
        LifePopCard { title: "일시중지 · 재개일", dot: "life-sec-dot sub", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-sub-pause-form",
            input {
                class: "life-input life-date",
                r#type: "date",
                autofocus: true,
                // 표시 수준 하한 — 과거 날짜를 달력에서 못 고르게(의미 규약은
                // 아래 기록 문구 그대로, 저장 검증은 유스케이스 몫).
                min: "{today}",
                aria_label: "재개 예정일",
                title: "이 날짜에 다시 활성 구독으로 돌아옵니다. D-day·월 합계·연간 전망에서는 그때까지 제외됩니다",
                "data-testid": "life-sub-pause-until",
                value: "{until_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| until.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            span {
                class: "life-pay-date",
                title: "재개 예정일은 기록용 표시다 — 그날 자동으로 활성화되지는 않는다",
                "재개 예정일은 기록입니다 · 재개 버튼으로 돌아옵니다"
            }
            }
            div { class: "life-pop-foot",
                button { class: "btn", onclick: move |_| ui.life_pop.set(None), "취소" }
                button {
                    class: "btn primary",
                    disabled: parsed.is_none(),
                    title: "재개 예정일이 필요합니다 — 빈 칸은 일시중지할 수 없습니다",
                    onclick: move |_| submit(&mut ui),
                    "일시중지"
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct SubHistoryCardProps {
    name: String,
    payments: Vec<SubPayment>,
}

/// 구독 결제 이력 팝오버(앵커 = 이력 버튼) — 최신순(날짜 내림차순) 목록.
/// 읽기 전용이라 제출 없음 — 닫기는 머리줄 ✕·바깥 누름·Esc 계약 그대로.
fn SubHistoryCard(props: SubHistoryCardProps) -> Element {
    let SubHistoryCardProps { name, payments } = props;
    // 최신순(paid_on 내림차순, 같은 날 id 내림차순) — 저장소 전개는 오래된순.
    let mut pays = payments;
    pays.sort_by(|a, b| b.paid_on.cmp(&a.paid_on).then(b.id.cmp(&a.id)));
    let rows: Vec<(String, String, String)> = pays
        .iter()
        .map(|p| (p.id.to_string(), p.paid_on.format("%y.%m.%d").to_string(), format!("₩{}", won(p.amount))))
        .collect();
    let n = rows.len();
    rsx! {
        LifePopCard { title: "결제 이력", dot: "life-sec-dot sub", wide: false,
        div { class: "life-hist", "data-testid": "life-sub-hist",
            if rows.is_empty() {
                div { class: "life-empty", "기록이 없습니다. 결제 버튼으로 남기세요." }
            }
            for (id, date_txt, amt_txt) in rows {
                div { class: "life-hist-row", key: "{id}",
                    span { class: "life-date-txt", "{date_txt}" }
                    span { class: "life-hist-amt", "{amt_txt}" }
                }
            }
            div { class: "life-hist-foot", "{name} · {n}건" }
        }
        }
    }
}

// ---------------------------------------------------------------------------
// 섹션 3 인간관계 — 체크인 로그(스펙 §3·§6). '삭제'는 소프트삭제(기록 남음).
// 체크인은 memo 없이 즉시 기록 — 서버가 오늘을 찍고, 되돌리기는 마지막
// 1건 취소(LifeUndoCheckin) 하나다. 행 파생(경과·연체·정렬)은
// [`viewmodel::person_cards`] 몫이다.
// ---------------------------------------------------------------------------

/// 인물 추가 제출 — 이름·주기(≥1일) 검증은 유스케이스와 한 번 더(방어).
/// 생일(v14)은 선택 — 빈 입력은 None. 성공 시 dispatch_write가 reload_life로
/// 스냅샷을 갱신한다.
fn submit_person(
    ui: &mut UiState,
    name: &str,
    relation: &str,
    cycle_days: u32,
    birthday: Option<NaiveDate>,
) -> bool {
    let name = name.trim();
    if name.is_empty() || cycle_days < 1 {
        return false;
    }
    let person = Person {
        id: PersonId::generate(),
        name: name.to_string(),
        relation: relation.trim().to_string(),
        cycle_days,
        memo: None,
        archived: false,
        birthday,
        favorite: false,
    };
    if dispatch_write(ui, AppCommand::LifeUpsertPerson(person)) {
        ui.notice.set(Some("인물을 추가했습니다.".to_string()));
        true
    } else {
        false
    }
}

/// 섹션 3 인간관계 — 행(이름·관계 배지·생일 배지·경과일 배지·체크인·취소·삭제)
/// + 관계 필터 칩(세션 한정) + 추가 폼. 정렬 규약(연체 먼저·경과 큰 순)은
/// [`viewmodel::person_cards`]가 나른다 — 필터는 그 결과에서 거르기만 한다.
fn PersonSection() -> Element {
    let mut ui = use_context::<UiState>();
    let life = ui.life.read().clone();
    let tz = context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    let cards = life.as_ref().map(|l| viewmodel::person_cards(l, today)).unwrap_or_default();
    // 체크인 로그 전체(append-only) — 행 기록 버튼·히스토리 팝오버가 person_id로
    // 걸러 쓴다(v15).
    let checkins = life.as_ref().map(|l| l.checkins.clone()).unwrap_or_default();
    // 추가 기념일(다음 회차 파생)·선물 기록 전체(v16) — 행 상세 팝오버가
    // person_id로 걸러 쓴다(checkins와 같은 하달 규약).
    let pdates = life.as_ref().map(|l| viewmodel::person_date_items(l, today)).unwrap_or_default();
    let gifts = life.as_ref().map(|l| l.gifts.clone()).unwrap_or_default();
    // 관계 필터(세션 한정, 비영속) — Some(관계)는 그 관계만, None은 전체.
    let mut rel_filter = use_signal(|| None::<String>);
    // 관계별 인원수 — 빈 관계(미입력)는 칩을 만들지 않는다.
    let mut relations: Vec<(String, usize)> = Vec::new();
    for card in cards.iter() {
        let r = card.person.relation.trim();
        if r.is_empty() {
            continue;
        }
        match relations.iter_mut().find(|(k, _)| k == r) {
            Some((_, n)) => *n += 1,
            None => relations.push((r.to_string(), 1)),
        }
    }
    // 칩이 1종이면 필터의미가 없다 — 2종 이상일 때만 칩 줄을 보인다. 이때
    // 남아 있던 필터를 되돌린다(칩 줄이 숨은 채 Some이 남으면 해제 경로가
    // 없어 빈 목록에 교착한다 — 삭제·편집으로 관계 종이 줄어드는 경로).
    // 되돌리기는 Some일 때 한 번만 쓴다 — 매 렌더 무조건 쓰면 재렌더가
    // 무한 반복된다(쓰기는 값 동일 여부와 무관하게 dirty로 표시).
    let show_chips = relations.len() > 1;
    let filter_v = if show_chips {
        rel_filter.read().clone()
    } else if rel_filter.peek().is_some() {
        rel_filter.take();
        None
    } else {
        None
    };
    let shown: Vec<PersonCard> = cards
        .iter()
        .filter(|c| filter_v.as_deref().is_none_or(|r| c.person.relation.trim() == r))
        .cloned()
        .collect();
    let count = shown.len();
    // 행당 인라인 상태 — ✕(추가 토글)는 이 패널 신호를 전부 비운다(재진입
    // 잔상 방지).
    let mut renaming = use_signal(|| None::<PersonId>);
    let rename_text = use_signal(String::new);
    let mut del_confirm = use_signal(|| None::<PersonId>);
    let is_adding = *ui.life_pop.read() == Some(LifePop::Person);

    rsx! {
        div { class: "life-sec sec-person", "data-testid": "life-sec-person",
            div { class: "life-sec-head",
                span { class: "life-sec-dot person" }
                span { class: "life-sec-title", "안부의 온도" }
                span { class: "life-count", "{count}건" }
                button { class: "life-add-btn",
                    title: if is_adding { "추가 닫기" } else { "사람 추가" },
                    "aria-label": "사람 추가",
                    // 토글 보존 — BillSection + 버튼과 같은 계약.
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        renaming.set(None);
                        del_confirm.set(None);
                        ui.life_pop.set(if is_adding { None } else { Some(LifePop::Person) });
                    },
                    if is_adding { "✕" } else { "+" }
                }
            }
            if show_chips {
                div { class: "life-filter-row", "data-testid": "life-relation-filter",
                    button {
                        class: if filter_v.is_none() { "life-filter-chip on" } else { "life-filter-chip" },
                        title: "모든 관계 보기",
                        onclick: move |_| rel_filter.set(None),
                        "전체 {cards.len()}"
                    }
                    for (rel, n) in relations {
                        button {
                            key: "{rel}",
                            class: if filter_v.as_deref() == Some(rel.as_str()) { "life-filter-chip on" } else { "life-filter-chip" },
                            title: "{rel}만 보기",
                            onclick: move |_| {
                                let next = if rel_filter.read().as_deref() == Some(rel.as_str()) { None } else { Some(rel.clone()) };
                                rel_filter.set(next);
                            },
                            "{rel} {n}"
                        }
                    }
                }
            }
            if shown.is_empty() && !is_adding {
                div { class: "life-empty",
                    if cards.is_empty() {
                        "인물이 없습니다. + 로 추가하세요."
                    } else {
                        "이 관계의 인물이 없습니다."
                    }
                }
            }
            div { class: "life-grid person", "data-testid": "life-person-grid",
                for card in shown {
                    PersonRow {
                        key: "{card.person.id}",
                        card,
                        today,
                        renaming,
                        rename_text,
                        del_confirm,
                        checkins: checkins.clone(),
                        pdates: pdates.clone(),
                        gifts: gifts.clone(),
                    }
                }
            }
            if is_adding {
                PersonAddForm {}
            }
        }
    }
}

/// 인물 추가 인라인 폼 — 이름·관계(자유 텍스트)·주기 프리셋 7/14/30/90일 +
/// 직접 입력·생일(date, 선택). 프리셋은 같은 신호(cycle 텍스트)를 채운다 —
/// 직접 입력이 프리셋을 덮고, 프리셋 클릭이 직접 입력을 덮는다.
#[component]
fn PersonAddForm() -> Element {
    let mut ui = use_context::<UiState>();
    let mut name = use_signal(String::new);
    let mut relation = use_signal(String::new);
    let mut cycle = use_signal(|| "30".to_string());
    let mut birthday = use_signal(String::new);
    let name_v = name.read().clone();
    let relation_v = relation.read().clone();
    let cycle_v = cycle.read().clone();
    let bday_v = birthday.read().clone();
    let days = cycle_v.trim().parse::<u32>().ok().filter(|d| (1..=365).contains(d));
    let valid = !name_v.trim().is_empty() && days.is_some();
    let presets = [7u32, 14, 30, 90];
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };
    let mut submit = move |ui: &mut UiState| {
        let bday = NaiveDate::parse_from_str(birthday.read().trim(), "%Y-%m-%d").ok();
        if submit_person(ui, &name.read(), &relation.read(), cycle.read().trim().parse().unwrap_or(0), bday) {
            name.set(String::new());
            relation.set(String::new());
            cycle.set("30".to_string());
            birthday.set(String::new());
            ui.life_pop.set(None);
        }
    };

    rsx! {
        LifePopCard { title: "사람 추가", dot: "life-sec-dot person", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-person-add",
            input {
                class: "life-input",
                r#type: "text",
                placeholder: "이름 · Enter",
                maxlength: "40",
                autofocus: true,
                value: "{name_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                oninput: move |e| name.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            input {
                class: "life-input life-relation",
                r#type: "text",
                placeholder: "가족/친구/직장",
                maxlength: "20",
                title: "관계, 자유 텍스트",
                aria_label: "관계",
                value: "{relation_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                oninput: move |e| relation.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            for p in presets {
                button {
                    class: if cycle_v == p.to_string() { "life-preset on" } else { "life-preset" },
                    "data-testid": "life-person-preset",
                    title: "{p}일마다 연락",
                    onclick: move |_| cycle.set(p.to_string()),
                    "{p}일"
                }
            }
            input {
                class: "life-input narrow",
                r#type: "number",
                min: "1",
                max: "365",
                placeholder: "직접",
                title: "연락 주기(일), 직접 입력",
                aria_label: "연락 주기",
                value: "{cycle_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| cycle.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            input {
                class: "life-input life-date",
                r#type: "date",
                aria_label: "생일",
                title: "생일, 선택 · D-day 배지와 캘린더 칩의 근거",
                value: "{bday_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| birthday.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            }
            div { class: "life-pop-foot",
                button { class: "btn", onclick: move |_| ui.life_pop.set(None), "취소" }
                button {
                    class: "btn primary",
                    disabled: !valid,
                    onclick: move |_| submit(&mut ui),
                    "추가"
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct PersonRowProps {
    card: PersonCard,
    today: NaiveDate,
    renaming: Signal<Option<PersonId>>,
    rename_text: Signal<String>,
    del_confirm: Signal<Option<PersonId>>,
    /// 체크인 로그 전체(append-only) — 행에서 person_id로 걸러 히스토리를
    /// 연다(v15).
    checkins: Vec<Checkin>,
    /// 추가 기념일 전체(다음 회차 파생, v16) — 행에서 person_id로 걸러 상세
    /// 팝오버를 연다.
    pdates: Vec<viewmodel::PersonDateItem>,
    /// 선물 기록 전체(v16) — 행에서 person_id로 걸러 상세 팝오버를 연다.
    gifts: Vec<domain::Gift>,
}

/// 인물 행 — 이름(클릭 인라인 편집)·관계 배지·생일 D-day 배지(클릭 편집,
/// --life-person)·경과일 배지(연체 = 빨강, 기록 없음 포함)·체크인 버튼(메모
/// 팝오버 — 프리셋은 즉시 기록)·취소 버튼(마지막 체크인이 오늘일 때만)·hover
/// 삭제(인라인 2차 확인 — 소프트삭제).
fn PersonRow(props: PersonRowProps) -> Element {
    let mut ui = use_context::<UiState>();
    let PersonRowProps {
        card,
        today,
        mut renaming,
        mut rename_text,
        mut del_confirm,
        checkins,
        pdates,
        gifts,
    } = props;
    let person = card.person.clone();
    let id = person.id;
    let name = person.name.clone();
    let relation = person.relation.clone();
    // 생일 D-day(v14) — 다음 생일(연 반복)의 라벨. 미기입은 None.
    let bday_next = person
        .birthday
        .map(|b| domain::person::next_birthday(b, today));
    let bday_label = bday_next.map(|d| viewmodel::dday_label(d, today));
    let bday_title = bday_next
        .map(|d| format!("생일 {} · 클릭해서 고치기", d.format("%m/%d")))
        .unwrap_or_else(|| "생일 넣기".to_string());
    // 경과 배지 — 기록 없음도 연체라 빨간 배지로 같이 간다(스펙 §6 연체 강조).
    let overdue = card.overdue;
    let elapsed_txt = match card.elapsed {
        Some(e) => format!("{e}일"),
        None => "기록 없음".to_string(),
    };
    // 연락 주기 배지(v16) — 「D-n 임박」(warn 톤)·「지연」(연체 빨강). 기록 없음은
    // 배지가 없다(경과 배지의 "기록 없음"이 담당 — W2 규칙). 클래스는 사전
    // 전개(rsx 안 문자열 match 회피 — 배지 tooltip과 같은 관례).
    let cycle_badge = viewmodel::contact_badge(&card);
    let cycle_badge_cls = cycle_badge.as_ref().map(|(_, tone)| match *tone {
        "overdue" => "life-badge overdue",
        _ => "life-badge due",
    });
    // 취소 버튼 — 마지막 체크인이 오늘일 때만(마지막 1건 되돌리기).
    let undoable = card.last == Some(today);
    // 배지 tooltip — match 식 안의 문자열 리터럴은 rsx 포매팅이 아니라서 미리 만든다.
    let last_title = card
        .last
        .map_or_else(|| "안부 기록 없음".to_string(), |d| format!("마지막 안부 확인 {}", d.format("%m/%d")));
    // 클로저·rsx별 소유 사본 — Person은 Copy가 아니다.
    let person_key = person.clone();
    let person_blur = person.clone();
    let person_bday = person.clone();
    let person_checkin = name.clone();
    // 체크인 히스토리(v15) — 이 사람의 로그(최신순, checkins_for). 기록이
    // 있을 때만 기록 버튼이 나온다.
    let my_logs: Vec<Checkin> =
        viewmodel::checkins_for(&checkins, id).into_iter().cloned().collect();
    let has_logs = !my_logs.is_empty();
    // 인물 상세(v16) — 이 사람의 추가 기념일(다음 회차 파생 포함)과 선물
    // 기록(최신순, gifts_for). 상세 팝오버가 목록·추가 폼을 그린다.
    let my_dates: Vec<viewmodel::PersonDateItem> = pdates
        .iter()
        .filter(|i| i.person_date.person_id == id)
        .cloned()
        .collect();
    let my_gifts: Vec<domain::Gift> =
        viewmodel::gifts_for(&gifts, id).into_iter().cloned().collect();
    let log_name = name.clone();
    let del_label = format!("{name} 삭제");
    let name_title = format!("{name} — 클릭해서 이름 바꾸기");
    let confirm_text =
        format!("'{name}'를 목록에서 지울까요? 기록은 남고 언제든 다시 만들 수 있습니다.");
    // 아바타 — 파일 존재 = 사진, 없으면 첫글자 타일. 버전 신호(life_avatar_ver)를
    // 읽어 저장·삭제(파일 연산) 뒤 재렌더가 일어나고 src의 ?v=가 캐시를 갱신한다.
    let avatar_ver = *ui.life_avatar_ver.read();
    let id_txt = id.to_string();
    let avatar_ext = crate::life_avatars::find(&id_txt);
    let avatar_src =
        avatar_ext.as_ref().map(|e| crate::life_avatars::url(&id_txt, e, avatar_ver));
    let initial = name.chars().next().unwrap_or('?').to_string();
    let id_photo = id_txt.clone();
    // 즐겨찾기 별(v16) — 상태·라벨은 사전 전개(person은 마지막 상세 팝오버
    // props로 이동한다).
    let fav = person.favorite;
    let fav_label = format!("{name} 즐겨찾기");

    rsx! {
        div { class: "life-item",
            // 열 계약(.life-grid.person) — [아바타][즐겨찾기][이름][관계][생일 D-day]
            // [안부 경과][연락 주기][안부 확인][취소][기록][상세][사진][삭제].
            // 칸은 언제나 있고, 없는 값·동작은 칸만 비운다.
            div { class: "life-row", "data-testid": "life-person-row",
                // 아바타 슬롯 — 사진(object-fit cover) 또는 첫글자 타일(person 톤).
                span { class: "lg-cell center",
                if let Some(src) = &avatar_src {
                    img {
                        class: "life-avatar",
                        src: "{src}",
                        alt: "{name} 사진",
                        "data-testid": "life-avatar-img",
                        draggable: "false",
                    }
                } else {
                    span { class: "life-avatar letter", title: "사진 없음 · 행 편집에서 넣기", "{initial}" }
                }
                }
                // 즐겨찾기 별(v16) — 켜면 목록 맨 위(person_cards favorite DESC).
                // 반전 커맨드 하나라 상태 계산이 없다.
                span { class: "lg-cell center",
                button {
                    class: if fav { "life-fav on" } else { "life-fav" },
                    "data-testid": "life-person-fav",
                    title: if fav { "즐겨찾기 해제" } else { "즐겨찾기 — 목록 맨 위에 고정" },
                    "aria-label": "{fav_label}",
                    onclick: move |_| {
                        dispatch_write(&mut ui, AppCommand::LifeTogglePersonFavorite(id));
                    },
                    if fav { "★" } else { "☆" }
                }
                }
                span { class: "lg-cell lg-name",
                if *renaming.read() == Some(id) {
                    input {
                        class: "life-rename",
                        r#type: "text",
                        "data-testid": "life-person-rename-input",
                        "aria-label": "사람 이름",
                        maxlength: "40",
                        autofocus: true,
                        value: "{rename_text}",
                        onfocus: move |_| ui.set_input_focused(true),
                        oncompositionstart: move |_| ui.set_composing(true),
                        oncompositionend: move |_| ui.set_composing(false),
                        oninput: move |e| rename_text.set(e.value()),
                        onkeydown: move |e| {
                            if e.key() == Key::Escape {
                                e.stop_propagation();
                                renaming.set(None);
                                ui.set_input_focused(false);
                            } else if e.key() == Key::Enter {
                                let t = rename_text.read().trim().to_string();
                                if !t.is_empty() {
                                    let mut p = person_key.clone();
                                    p.name = t;
                                    dispatch_write(&mut ui, AppCommand::LifeUpsertPerson(p));
                                }
                                renaming.set(None);
                                ui.set_input_focused(false);
                            }
                        },
                        onblur: move |_| {
                            // Enter 경로가 renaming을 이미 비웠으면 저장 없음(취소·저장 충돌 방지).
                            if *renaming.peek() == Some(id) {
                                let t = rename_text.read().trim().to_string();
                                if !t.is_empty() && t != person_blur.name {
                                    let mut p = person_blur.clone();
                                    p.name = t;
                                    dispatch_write(&mut ui, AppCommand::LifeUpsertPerson(p));
                                }
                                renaming.set(None);
                            }
                            ui.set_input_focused(false);
                        },
                    }
                } else {
                    span {
                        class: "life-name",
                        title: "{name_title}",
                        onclick: move |_| {
                            rename_text.set(name.clone());
                            del_confirm.set(None);
                            renaming.set(Some(id));
                        },
                        "{name}"
                    }
                }
                }
                span { class: "lg-cell",
                    if !relation.is_empty() {
                        span { class: "life-rel", title: "관계", "{relation}" }
                    }
                }
                // 생일(v14) — 기입했으면 D-day 배지(클릭 편집), 아니면 생일 넣기
                // 버튼. 같은 편집 팝오버(EditPerson)로 간다.
                span { class: "lg-cell",
                if let Some(lbl) = bday_label {
                    span {
                        class: "life-badge person bday clickable",
                        "data-testid": "life-person-bday",
                        title: "{bday_title}",
                        onmousedown: move |e| e.stop_propagation(),
                        onclick: move |e| {
                            let p = e.client_coordinates();
                            record_pop_anchor(&mut ui, p.x, p.y);
                            renaming.set(None);
                            del_confirm.set(None);
                            let open = *ui.life_pop.read() == Some(LifePop::EditPerson(id));
                            ui.life_pop.set(if open { None } else { Some(LifePop::EditPerson(id)) });
                        },
                        "{lbl}"
                    }
                } else {
                    button {
                        class: "life-act",
                        "data-testid": "life-person-bday-add",
                        title: "{bday_title}",
                        onmousedown: move |e| e.stop_propagation(),
                        onclick: move |e| {
                            let p = e.client_coordinates();
                            record_pop_anchor(&mut ui, p.x, p.y);
                            renaming.set(None);
                            del_confirm.set(None);
                            ui.life_pop.set(Some(LifePop::EditPerson(id)));
                        },
                        "생일"
                    }
                }
                }
                span { class: "lg-cell",
                    span {
                        class: if overdue { "life-badge overdue" } else { "life-badge person" },
                        title: "{last_title}",
                        "{elapsed_txt}"
                    }
                }
                // 연락 주기 배지(v16) — 임박·연체 행만(여유·기록 없음은 칸만 빈다).
                span { class: "lg-cell",
                    if let (Some((lbl, tone)), Some(cls)) = (&cycle_badge, cycle_badge_cls) {
                        span {
                            class: "{cls}",
                            "data-testid": "life-person-cycle-badge",
                            title: if *tone == "overdue" { "연락 주기 지남" } else { "연락 주기 임박" },
                            "{lbl}"
                        }
                    }
                }
                span { class: "lg-cell",
                button {
                    class: "life-act checkin",
                    "data-testid": "life-checkin",
                    title: "오늘 안부 확인, 메모와 함께 기록",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        renaming.set(None);
                        del_confirm.set(None);
                        let open = *ui.life_pop.read() == Some(LifePop::Checkin(id));
                        ui.life_pop.set(if open { None } else { Some(LifePop::Checkin(id)) });
                    },
                    "안부 확인"
                }
                }
                span { class: "lg-cell",
                if undoable {
                    button {
                        class: "life-act",
                        "data-testid": "life-checkin-undo",
                        title: "마지막 안부 확인 1건 취소",
                        onclick: move |_| {
                            dispatch_write(&mut ui, AppCommand::LifeUndoCheckin(id));
                        },
                        "취소"
                    }
                }
                }
                // 체크인 히스토리(v15) — 기록이 있는 사람만 버튼(빈 팝오버를 열지
                // 않는다). 칸은 언제나 있다.
                span { class: "lg-cell lg-log",
                if has_logs {
                    button {
                        class: "life-act",
                        "data-testid": "life-checkin-log-btn",
                        title: "지난 안부 기록 보기",
                        onmousedown: move |e| e.stop_propagation(),
                        onclick: move |e| {
                            let p = e.client_coordinates();
                            record_pop_anchor(&mut ui, p.x, p.y);
                            renaming.set(None);
                            del_confirm.set(None);
                            let open = *ui.life_pop.read() == Some(LifePop::CheckinLog(id));
                            ui.life_pop.set(if open { None } else { Some(LifePop::CheckinLog(id)) });
                        },
                        "기록"
                    }
                }
                }
                // 인물 상세(v16) — 추가 기념일·선물 기록·메모 팝오버. 행에 언제나
                // 있다(기록 없어도 추가 경로가 필요하다 — 기록 버튼과 다르게).
                span { class: "lg-cell lg-detail",
                button {
                    class: "life-act",
                    "data-testid": "life-person-detail",
                    title: "기념일·선물·메모 보기",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        renaming.set(None);
                        del_confirm.set(None);
                        let open = *ui.life_pop.read() == Some(LifePop::PersonDetail(id));
                        ui.life_pop
                            .set(if open { None } else { Some(LifePop::PersonDetail(id)) });
                    },
                    "상세"
                }
                }
                // 사진 바꾸기 — 행 호버 시에만(파일 선택 → 아바타 저장 → 버전 bump).
                span { class: "lg-cell",
                button {
                    class: "life-act life-avatar-btn",
                    "data-testid": "life-avatar-btn",
                    title: "사진 선택(png · jpg · webp · gif, 최대 5MB)",
                    onclick: move |_| {
                        match crate::external::pick_life_photo() {
                            Ok(Some(path)) => match crate::life_avatars::save(&id_photo, &path) {
                                Ok(_) => {
                                    let next = *ui.life_avatar_ver.read() + 1;
                                    ui.life_avatar_ver.set(next);
                                    ui.notice.set(Some("사진을 저장했습니다.".to_string()));
                                }
                                Err(msg) => ui.error.set(Some(msg)),
                            },
                            Ok(None) => {}
                            Err(msg) => ui.error.set(Some(msg)),
                        }
                    },
                    "사진"
                }
                }
                span { class: "lg-cell center",
                button {
                    class: "life-del",
                    "data-testid": "life-person-del",
                    title: "삭제(복구 가능)",
                    "aria-label": "{del_label}",
                    onclick: move |_| {
                        renaming.set(None);
                        let next = if *del_confirm.read() == Some(id) { None } else { Some(id) };
                        del_confirm.set(next);
                    },
                    "✕"
                }
                }
            }
            if *del_confirm.read() == Some(id) {
                div { class: "life-del-confirm", role: "alert",
                    div { class: "life-del-text",
                        "{confirm_text}"
                    }
                    div { class: "life-del-actions",
                        button { class: "btn", onclick: move |_| del_confirm.set(None), "취소" }
                        button { class: "btn danger", "data-testid": "life-person-del-confirm",
                            onclick: move |_| {
                                del_confirm.set(None);
                                dispatch_write(&mut ui, AppCommand::LifeDeletePerson(id));
                            },
                            "삭제"
                        }
                    }
                }
            }
            if *ui.life_pop.read() == Some(LifePop::Checkin(id)) {
                CheckinForm { person_id: id, name: person_checkin }
            }
            if *ui.life_pop.read() == Some(LifePop::CheckinLog(id)) {
                CheckinLogCard { name: log_name, logs: my_logs }
            }
            if *ui.life_pop.read() == Some(LifePop::EditPerson(id)) {
                PersonBdayForm { person: person_bday }
            }
            if *ui.life_pop.read() == Some(LifePop::PersonDetail(id)) {
                PersonDetailForm { person, today, dates: my_dates, gifts: my_gifts }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct CheckinFormProps {
    person_id: PersonId,
    name: String,
}

/// 체크인 메모 팝오버(앵커 = 체크인 버튼) — 프리셋 통화·만남·문자는 누르는
/// 즉시 그 메모로 기록된다(원탭 경로 유지). 자유 텍스트는 확인 버튼과 함께
/// (빈 칸은 메모 없음 = None).
fn CheckinForm(props: CheckinFormProps) -> Element {
    let mut ui = use_context::<UiState>();
    let CheckinFormProps { person_id, name } = props;
    let mut memo = use_signal(String::new);
    let memo_v = memo.read().clone();
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };
    // 제출 — memo Some(프리셋·입력문) / None(빈 칸 확인). 성공 시 팝오버 닫기.
    let mut checkin = move |ui: &mut UiState, m: Option<String>| {
        if dispatch_write(ui, AppCommand::LifeCheckin { person_id, memo: m }) {
            ui.life_pop.set(None);
        }
    };

    rsx! {
        LifePopCard { title: "안부 확인", dot: "life-sec-dot person", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-checkin-pop",
            div { class: "life-pop-note", "{name} 오늘 연락" }
            div { class: "life-preset-row",
                button {
                    class: "life-preset",
                    "data-testid": "life-checkin-preset",
                    title: "통화로 기록",
                    onclick: move |_| checkin(&mut ui, Some("통화".to_string())),
                    "통화"
                }
                button {
                    class: "life-preset",
                    "data-testid": "life-checkin-preset",
                    title: "만남으로 기록",
                    onclick: move |_| checkin(&mut ui, Some("만남".to_string())),
                    "만남"
                }
                button {
                    class: "life-preset",
                    "data-testid": "life-checkin-preset",
                    title: "문자로 기록",
                    onclick: move |_| checkin(&mut ui, Some("문자".to_string())),
                    "문자"
                }
            }
            input {
                class: "life-input",
                r#type: "text",
                placeholder: "메모(선택) · Enter",
                maxlength: "40",
                aria_label: "안부 메모",
                value: "{memo_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                oninput: move |e| memo.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter {
                        let t = memo.read().trim().to_string();
                        let m = if t.is_empty() { None } else { Some(t) };
                        checkin(&mut ui, m);
                    }
                },
            }
            }
            div { class: "life-pop-foot",
                button { class: "btn", onclick: move |_| ui.life_pop.set(None), "취소" }
                button {
                    class: "btn primary",
                    title: "메모 없이 안부 확인",
                    onclick: move |_| {
                        let t = memo.read().trim().to_string();
                        let m = if t.is_empty() { None } else { Some(t) };
                        checkin(&mut ui, m);
                    },
                    "확인"
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct CheckinLogCardProps {
    name: String,
    /// 최신순으로 정렬된 이 사람의 로그(`viewmodel::checkins_for`).
    logs: Vec<Checkin>,
}

/// 체크인 히스토리 팝오버(v15, 앵커 = 기록 버튼) — 날짜 · 메모(없으면
/// "기록") 최신순 목록. 읽기 전용이라 제출 없음 — 닫기는 머리줄 ✕·바깥
/// 누름·Esc 계약 그대로(구독 결제 이력과 같은 형태).
fn CheckinLogCard(props: CheckinLogCardProps) -> Element {
    let CheckinLogCardProps { name, logs } = props;
    // 행 문구 — 메모 빈 칸은 "기록"(로그가 있다는 사실 자체가 정보).
    let rows: Vec<(String, String, String)> = logs
        .iter()
        .map(|c| {
            (
                c.id.clone(),
                c.checked_on.format("%y.%m.%d").to_string(),
                c.memo
                    .as_deref()
                    .map(str::trim)
                    .filter(|m| !m.is_empty())
                    .unwrap_or("기록")
                    .to_string(),
            )
        })
        .collect();
    let n = rows.len();
    rsx! {
        LifePopCard { title: "안부 기록", dot: "life-sec-dot person", wide: false,
        div { class: "life-hist log", "data-testid": "life-checkin-log",
            if rows.is_empty() {
                div { class: "life-empty", "기록이 없습니다." }
            }
            for (log_id, date_txt, memo_txt) in rows {
                div { class: "life-hist-row", key: "{log_id}",
                    span { class: "life-date-txt", "{date_txt}" }
                    span { class: "life-hist-memo", title: "{memo_txt}", "{memo_txt}" }
                }
            }
            div { class: "life-hist-foot", "{name} · {n}건" }
        }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct PersonBdayFormProps {
    person: Person,
}

/// 생일 편집 팝오버(앵커 = 생일 배지·생일 버튼) — 날짜 입력(선택). 비우고
/// 저장하면 생일이 지워진다(None). 저장은 전체 upsert이라 나머지 필드는
/// 원본 그대로 둔다.
fn PersonBdayForm(props: PersonBdayFormProps) -> Element {
    let mut ui = use_context::<UiState>();
    let PersonBdayFormProps { person } = props;
    let bday0 = person.birthday.map(|b| b.format("%Y-%m-%d").to_string()).unwrap_or_default();
    let mut birthday = use_signal(move || bday0.clone());
    let bday_v = birthday.read().clone();
    // 빈 칸은 유효(생일 지우기) — 형식만 맞으면 된다.
    let parsed = if bday_v.trim().is_empty() {
        Some(None)
    } else {
        NaiveDate::parse_from_str(bday_v.trim(), "%Y-%m-%d").ok().map(Some)
    };
    let person_enter = person.clone();
    let person_btn = person;
    // 사진 삭제 — 아바타 파일이 있을 때만(제거 + 버전 bump + 팝오버 닫기).
    let id_photo_del = person_enter.id.to_string();
    let has_avatar = crate::life_avatars::find(&id_photo_del).is_some();
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };

    rsx! {
        LifePopCard { title: "생일", dot: "life-sec-dot person", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-person-bday-form",
            input {
                class: "life-input life-date",
                r#type: "date",
                autofocus: true,
                aria_label: "생일",
                title: "생일, 선택 · 비우면 지워집니다",
                value: "{bday_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| birthday.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter {
                        if let Some(bday) = parsed {
                            if save_person_bday(&mut ui, &person_enter, bday) {
                                ui.life_pop.set(None);
                            }
                        }
                    }
                },
            }
            }
            div { class: "life-pop-foot",
                if has_avatar {
                    button {
                        class: "btn life-photo-del",
                        "data-testid": "life-photo-del",
                        title: "아바타 사진 파일 삭제(첫글자 타일로 돌아감)",
                        onclick: move |_| {
                            match crate::life_avatars::remove(&id_photo_del) {
                                Ok(()) => {
                                    let next = *ui.life_avatar_ver.read() + 1;
                                    ui.life_avatar_ver.set(next);
                                    ui.notice.set(Some("사진을 지웠습니다.".to_string()));
                                    ui.life_pop.set(None);
                                }
                                Err(msg) => ui.error.set(Some(msg)),
                            }
                        },
                        "사진 삭제"
                    }
                }
                button { class: "btn", onclick: move |_| ui.life_pop.set(None), "취소" }
                button {
                    class: "btn primary",
                    disabled: parsed.is_none(),
                    onclick: move |_| {
                        if let Some(bday) = parsed {
                            if save_person_bday(&mut ui, &person_btn, bday) {
                                ui.life_pop.set(None);
                            }
                        }
                    },
                    "저장"
                }
            }
        }
    }
}

/// 생일 편집 저장 — 생일만 원본에 덮어 쓰고 전체 upsert(나머지 필드 불변).
/// 비우면 None(생일 지우기). 유효하지 않은 입력은 버튼 disabled으로 도달 안 한다.
fn save_person_bday(ui: &mut UiState, person: &Person, birthday: Option<NaiveDate>) -> bool {
    let mut p = person.clone();
    p.birthday = birthday;
    dispatch_write(ui, AppCommand::LifeUpsertPerson(p))
}

// ---------------------------------------------------------------------------
// 섹션 3 인물 상세(v16) — 추가 기념일·선물 기록(person_dates·gifts 2테이블 UI).
// 목록은 행이 걸러 내려준 파생(person_date_items·gifts_for), 추가·삭제는
// 커맨드 경유다. 삭제는 하드 삭제(LifeDeletePersonDate·LifeDeleteGift 계약)라
// 경조사 행과 같은 2차 확인을 거친다.
// ---------------------------------------------------------------------------

/// 추가 기념일 제출 — 종류 빈 칸은 폼이 막고 여기서 한 번 더(방어). 성공은
/// notice로 알리고 팝오버는 열어 둔다 — 목록 화면에서 여러 건 연속 입력하는
/// 경로라 닫으면 매번 상세를 다시 열어야 한다(체크인 팝오버의 단발 기록과
/// 다른 계약. 닫기는 머리줄 ✕·바깥 누름·Esc 그대로).
fn submit_person_date(ui: &mut UiState, person_id: PersonId, kind: &str, date: NaiveDate) -> bool {
    let kind = kind.trim();
    if kind.is_empty() {
        return false;
    }
    if dispatch_write(
        ui,
        AppCommand::LifeAddPersonDate { person_id, kind: kind.to_string(), date },
    ) {
        ui.notice.set(Some("기념일을 추가했습니다.".to_string()));
        true
    } else {
        false
    }
}

/// 선물 기록 제출 — 품목 빈 칸·음수 금액은 폼이 막고 여기서 한 번 더(방어).
/// id는 dispatch 경계에서 발급된다(호출부가 채운 값은 덮어써진다 — 커맨드
/// 계약). 아이디어(`is_idea`)는 같은 폼의 체크로 등록한다 — 실현 전환은
/// 편집이 없어 삭제 후 재등록이다(브리프 §2 계약).
fn submit_gift(
    ui: &mut UiState,
    person_id: PersonId,
    direction: GiftDirection,
    item: &str,
    amount: Option<i64>,
    on_date: NaiveDate,
    is_idea: bool,
) -> bool {
    let item = item.trim();
    if item.is_empty() || amount.is_some_and(|a| a < 0) {
        return false;
    }
    let gift = Gift {
        id: GiftId::generate(), // dispatch 경계에서 재발급된다
        person_id,
        direction,
        item: item.to_string(),
        amount,
        on_date,
        is_idea,
    };
    if dispatch_write(ui, AppCommand::LifeAddGift(gift)) {
        let msg = if is_idea { "선물 아이디어를 저장했습니다." } else { "선물 기록을 추가했습니다." };
        ui.notice.set(Some(msg.to_string()));
        true
    } else {
        false
    }
}

/// 인물 메모 저장 — memo만 원본에 덮어 쓰고 전체 upsert(생일 편집과 같은
/// 계약). 빈 칸 제출은 None(메모 지우기). 유효성은 형식이 없어 검증도 없다 —
/// 마크다운 원문 그대로 저장한다.
fn save_person_memo(ui: &mut UiState, person: &Person, memo: Option<String>) -> bool {
    let mut p = person.clone();
    p.memo = memo;
    dispatch_write(ui, AppCommand::LifeUpsertPerson(p))
}

/// 메모를 노트로 복사(v16, 선택 경로) — 노트 생성의 기존 경로(`SaveNote`
/// 커맨드 + [`domain::Note::new`] — create_wiki_note와 같은 조립)를 그대로
/// 쓴다. 제목은 「{이름} 메모」, 본문 첫 줄은 노트 관례대로 제목이다. 워크스페이스
/// 띄우지 않고 notice로만 알린다(생활 화면 이탈 없음). 노트 목록 갱신은
/// create_wiki_note와 같은 rev bump.
fn copy_memo_to_note(ui: &mut UiState, person: &Person, memo: &str) -> bool {
    let title = format!("{} 메모", person.name.trim());
    let now = application::chrono::Utc::now().fixed_offset();
    let n = domain::Note::new(
        domain::NoteKind::Memo,
        viewmodel::today(&context::ctx().view_tz),
        None,
        title.clone(),
        format!("{title}\n{memo}"),
        now,
    );
    if dispatch_write(ui, AppCommand::SaveNote(n)) {
        ui.bump_note_rev();
        ui.bump_org_rev();
        ui.notice.set(Some(format!("노트로 저장했습니다: {title}")));
        true
    } else {
        false
    }
}

#[derive(Props, Clone, PartialEq)]
struct PersonDetailFormProps {
    person: Person,
    today: NaiveDate,
    /// 이 인물의 추가 기념일(다음 회차 파생 — [`viewmodel::person_date_items`]에서
    /// 행이 걸러 내려온다).
    dates: Vec<viewmodel::PersonDateItem>,
    /// 이 인물의 선물 기록(최신순 — [`viewmodel::gifts_for`]).
    gifts: Vec<domain::Gift>,
}

/// 인물 상세 팝오버(v16, 앵커 = 상세 버튼, wide) — 추가 기념일·선물 기록 두
/// 블록. 목록 행은 읽기 전용 + ✕ 삭제(2차 확인), 추가는 블록마다 한 줄 폼.
/// 선물 방향 칩은 경조사 수수 칩 쌍(준=보냄 중립·받은=받음 info 톤)을 같은
/// 어휘로 재사용한다. 아이디어 행은 구분 배지(--warning 톤)로 읽는다.
fn PersonDetailForm(props: PersonDetailFormProps) -> Element {
    let mut ui = use_context::<UiState>();
    let PersonDetailFormProps { person, today, dates, gifts } = props;
    let id = person.id;
    let name = person.name.clone();
    // 기념일 폼 신호.
    let mut pd_kind = use_signal(String::new);
    let mut pd_date = use_signal(String::new);
    let pd_kind_v = pd_kind.read().clone();
    let pd_date_v = pd_date.read().clone();
    let pd_parsed = NaiveDate::parse_from_str(pd_date_v.trim(), "%Y-%m-%d").ok();
    let pd_valid = !pd_kind_v.trim().is_empty() && pd_parsed.is_some();
    // 선물 폼 신호 — 날짜 기본은 오늘, 방향 기본은 준.
    let mut gift_given = use_signal(|| true);
    let mut gift_item = use_signal(String::new);
    let mut gift_amount = use_signal(String::new);
    let mut gift_date = use_signal(move || today.format("%Y-%m-%d").to_string());
    let mut gift_idea = use_signal(|| false);
    let gift_given_v = *gift_given.read();
    let gift_item_v = gift_item.read().clone();
    let gift_amount_v = gift_amount.read().clone();
    let gift_date_v = gift_date.read().clone();
    let gift_idea_v = *gift_idea.read();
    // 금액은 선택 — 빈 칸 None, 0 이상 정수만 유효(음수는 출금이 아니라 입력
    // 오류라 disabled으로 막는다).
    let gift_amt_parsed = if gift_amount_v.trim().is_empty() {
        Some(None)
    } else {
        parse_won_input(&gift_amount_v).filter(|a| *a >= 0).map(Some)
    };
    let gift_date_parsed = NaiveDate::parse_from_str(gift_date_v.trim(), "%Y-%m-%d").ok();
    let gift_valid =
        !gift_item_v.trim().is_empty() && gift_amt_parsed.is_some() && gift_date_parsed.is_some();
    // 하드 삭제 2차 확인 — 블록별 신호(기념일·선물이 같이 열리지 않게).
    let mut pd_del = use_signal(|| None::<PersonDateId>);
    let mut gift_del = use_signal(|| None::<GiftId>);
    // 메모 블록(v16) — 보기(마크다운 렌더)와 편집(원문 textarea) 토글. 편집에
    // 들어갈 때 원문을 신호에 채운다(저장 뒤 person 프롭이 갱신돼도 남는
    // 편집 중 값을 덮지 않게 — 다시 열 때만 원본을 읽는다).
    let memo_view = viewmodel::memo_html(person.memo.as_deref());
    let memo_raw = person.memo.clone().unwrap_or_default();
    let mut memo_editing = use_signal(|| false);
    let mut memo_text = use_signal(String::new);
    let memo_text_v = memo_text.read().clone();
    // 클로저별 소유 사본 — Person은 Copy가 아니다(저장·노트 복사가 각자 캡처).
    let person_memo_save = person.clone();
    let person_memo_note = person.clone();
    // 메모 본문 소유 사전 전개 — person 마지막 사용 뒤 이동 문제와 'static 캡처를
    // 함께 피한다(빈 메모는 버튼째 없다).
    let memo_body =
        person.memo.as_deref().map(str::trim).filter(|m| !m.is_empty()).map(str::to_string);
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };

    rsx! {
        LifePopCard { title: "{name} 상세", dot: "life-sec-dot person", wide: true,
        div { class: "life-detail", "data-testid": "life-person-detail-pop",
            // ── 추가 기념일 ──
            div { class: "life-pop-sub", "추가 기념일" }
            if dates.is_empty() {
                div { class: "life-empty", "생일 외 기념일이 없습니다." }
            }
            for item in dates {
                div { class: "life-hist-row", key: "{item.person_date.id}",
                    span { class: "life-name static", title: "종류", "{item.person_date.kind}" }
                    span {
                        class: "life-badge person",
                        "data-testid": "life-person-date-dday",
                        title: "다음 회차 {item.date.format(\"%Y-%m-%d\")}",
                        "{item.dday_label}"
                    }
                    span { class: "life-date-txt", title: "원일", "{item.person_date.date.format(\"%Y-%m-%d\")}" }
                    button {
                        class: "life-del on",
                        "data-testid": "life-person-date-del",
                        title: "삭제(복구 없음)",
                        "aria-label": "{item.person_date.kind} 삭제",
                        onclick: move |_| {
                            let next = if *pd_del.read() == Some(item.person_date.id) { None } else { Some(item.person_date.id) };
                            pd_del.set(next);
                        },
                        "✕"
                    }
                }
                if *pd_del.read() == Some(item.person_date.id) {
                    div { class: "life-del-confirm", role: "alert",
                        div { class: "life-del-text", "'{item.person_date.kind}' 기념일을 삭제할까요? 완전히 지워집니다." }
                        div { class: "life-del-actions",
                            button { class: "btn", onclick: move |_| pd_del.set(None), "취소" }
                            button {
                                class: "btn danger",
                                "data-testid": "life-person-date-del-confirm",
                                onclick: move |_| {
                                    pd_del.set(None);
                                    dispatch_write(&mut ui, AppCommand::LifeDeletePersonDate(item.person_date.id));
                                },
                                "삭제"
                            }
                        }
                    }
                }
            }
            div { class: "life-detail-form",
                input {
                    class: "life-input",
                    r#type: "text",
                    "data-testid": "life-person-date-kind",
                    placeholder: "결혼기념일 · 자유 입력",
                    maxlength: "20",
                    aria_label: "기념일 종류",
                    title: "기념일 종류, 자유 텍스트",
                    value: "{pd_kind_v}",
                    onfocus: move |_| guard(&mut ui),
                    onblur: move |_| blur(&mut ui),
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                    oninput: move |e| pd_kind.set(e.value()),
                    onkeydown: move |e| {
                        // IME 확정 Enter 무시 — 한글 조합 중("결혼" 미리보기)
                        // 제출로 입력이 지워지지 않게(note_org·task_panel 선례).
                        if e.is_composing() {
                            return;
                        }
                        if e.key() == Key::Escape {
                            e.stop_propagation();
                            ui.life_pop.set(None);
                            ui.set_input_focused(false);
                        } else if e.key() == Key::Enter {
                            if let Some(date) = pd_parsed {
                                if submit_person_date(&mut ui, id, &pd_kind.read(), date) {
                                    pd_kind.set(String::new());
                                    pd_date.set(String::new());
                                }
                            }
                        }
                    },
                }
                input {
                    class: "life-input life-date",
                    r#type: "date",
                    "data-testid": "life-person-date-date",
                    aria_label: "기념일 날짜",
                    title: "기념일 날짜 — 매년 같은 날로 D-day가 계산됩니다",
                    value: "{pd_date_v}",
                    onfocus: move |_| guard(&mut ui),
                    onblur: move |_| blur(&mut ui),
                    oninput: move |e| pd_date.set(e.value()),
                    onkeydown: move |e| {
                        if e.key() == Key::Escape {
                            e.stop_propagation();
                            ui.life_pop.set(None);
                            ui.set_input_focused(false);
                        } else if e.key() == Key::Enter {
                            if let Some(date) = pd_parsed {
                                if submit_person_date(&mut ui, id, &pd_kind.read(), date) {
                                    pd_kind.set(String::new());
                                    pd_date.set(String::new());
                                }
                            }
                        }
                    },
                }
                button {
                    class: "btn primary",
                    "data-testid": "life-person-date-add",
                    disabled: !pd_valid,
                    title: "기념일 추가",
                    onclick: move |_| {
                        if let Some(date) = pd_parsed {
                            if submit_person_date(&mut ui, id, &pd_kind.read(), date) {
                                pd_kind.set(String::new());
                                pd_date.set(String::new());
                            }
                        }
                    },
                    "추가"
                }
            }
            // ── 선물 기록 ──
            div { class: "life-pop-sub", "선물 기록" }
            if gifts.is_empty() {
                div { class: "life-empty", "선물 기록이 없습니다." }
            }
            for g in gifts {
                div { class: "life-hist-row", key: "{g.id}",
                    span { class: "life-date-txt", title: "날짜", "{g.on_date.format(\"%y.%m.%d\")}" }
                    if g.is_idea {
                        span {
                            class: "life-st idea",
                            "data-testid": "life-gift-idea-badge",
                            title: "아직 주고받지 않은 계획 — 실현하면 삭제 후 다시 기록",
                            "아이디어"
                        }
                    }
                    span {
                        class: if g.direction == GiftDirection::Received { "life-badge dir-received" } else { "life-badge dir-sent" },
                        title: if g.direction == GiftDirection::Received { "받은 선물" } else { "준 선물" },
                        if g.direction == GiftDirection::Received { "받은" } else { "준" }
                    }
                    span { class: "life-hist-memo", title: "{g.item}", "{g.item}" }
                    if let Some(a) = g.amount {
                        span { class: "life-hist-amt", title: "금액", "₩{won(a)}" }
                    }
                    button {
                        class: "life-del on",
                        "data-testid": "life-gift-del",
                        title: "삭제(복구 없음)",
                        "aria-label": "{g.item} 삭제",
                        onclick: move |_| {
                            let next = if *gift_del.read() == Some(g.id) { None } else { Some(g.id) };
                            gift_del.set(next);
                        },
                        "✕"
                    }
                }
                if *gift_del.read() == Some(g.id) {
                    div { class: "life-del-confirm", role: "alert",
                        div { class: "life-del-text", "'{g.item}' 기록을 삭제할까요? 완전히 지워집니다." }
                        div { class: "life-del-actions",
                            button { class: "btn", onclick: move |_| gift_del.set(None), "취소" }
                            button {
                                class: "btn danger",
                                "data-testid": "life-gift-del-confirm",
                                onclick: move |_| {
                                    gift_del.set(None);
                                    dispatch_write(&mut ui, AppCommand::LifeDeleteGift(g.id));
                                },
                                "삭제"
                            }
                        }
                    }
                }
            }
            div { class: "life-detail-form",
                div { class: "life-seg", "data-testid": "life-gift-dir",
                    button {
                        class: if gift_given_v { "life-seg-btn on" } else { "life-seg-btn" },
                        title: "준 선물",
                        onclick: move |_| gift_given.set(true),
                        "준"
                    }
                    button {
                        class: if gift_given_v { "life-seg-btn" } else { "life-seg-btn on" },
                        title: "받은 선물",
                        onclick: move |_| gift_given.set(false),
                        "받은"
                    }
                }
                input {
                    class: "life-input",
                    r#type: "text",
                    "data-testid": "life-gift-item",
                    placeholder: "품목 · 예: 커피 원두",
                    maxlength: "40",
                    aria_label: "선물 품목",
                    title: "선물 품목, 자유 텍스트",
                    value: "{gift_item_v}",
                    onfocus: move |_| guard(&mut ui),
                    onblur: move |_| blur(&mut ui),
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                    oninput: move |e| gift_item.set(e.value()),
                    onkeydown: move |e| {
                        // IME 확정 Enter 무시 — 한글 조합 중 제출로 품목이
                        // 지워지지 않게(note_org·task_panel 선례).
                        if e.is_composing() {
                            return;
                        }
                        if e.key() == Key::Escape {
                            e.stop_propagation();
                            ui.life_pop.set(None);
                            ui.set_input_focused(false);
                        } else if e.key() == Key::Enter {
                            if let (Some(amount), Some(date)) = (gift_amt_parsed, gift_date_parsed) {
                                let dir = if *gift_given.read() { GiftDirection::Given } else { GiftDirection::Received };
                                if submit_gift(&mut ui, id, dir, &gift_item.read(), amount, date, *gift_idea.read()) {
                                    gift_item.set(String::new());
                                    gift_amount.set(String::new());
                                    gift_idea.set(false);
                                }
                            }
                        }
                    },
                }
                input {
                    class: "life-input narrow",
                    r#type: "text",
                    inputmode: "numeric",
                    "data-testid": "life-gift-amount",
                    placeholder: "금액",
                    aria_label: "선물 금액(선택)",
                    title: "금액, 선택 · 비우면 미정",
                    value: "{gift_amount_v}",
                    onfocus: move |_| guard(&mut ui),
                    onblur: move |_| blur(&mut ui),
                    oninput: move |e| gift_amount.set(format_won_input(&e.value())),
                    onkeydown: move |e| {
                        if e.key() == Key::Escape {
                            e.stop_propagation();
                            ui.life_pop.set(None);
                            ui.set_input_focused(false);
                        } else if e.key() == Key::Enter {
                            if let (Some(amount), Some(date)) = (gift_amt_parsed, gift_date_parsed) {
                                let dir = if *gift_given.read() { GiftDirection::Given } else { GiftDirection::Received };
                                if submit_gift(&mut ui, id, dir, &gift_item.read(), amount, date, *gift_idea.read()) {
                                    gift_item.set(String::new());
                                    gift_amount.set(String::new());
                                    gift_idea.set(false);
                                }
                            }
                        }
                    },
                }
                input {
                    class: "life-input life-date",
                    r#type: "date",
                    "data-testid": "life-gift-date",
                    aria_label: "선물 날짜",
                    title: "주고받은 날짜 · 아이디어는 등록일",
                    value: "{gift_date_v}",
                    onfocus: move |_| guard(&mut ui),
                    onblur: move |_| blur(&mut ui),
                    oninput: move |e| gift_date.set(e.value()),
                    onkeydown: move |e| {
                        if e.key() == Key::Escape {
                            e.stop_propagation();
                            ui.life_pop.set(None);
                            ui.set_input_focused(false);
                        } else if e.key() == Key::Enter {
                            if let (Some(amount), Some(date)) = (gift_amt_parsed, gift_date_parsed) {
                                let dir = if *gift_given.read() { GiftDirection::Given } else { GiftDirection::Received };
                                if submit_gift(&mut ui, id, dir, &gift_item.read(), amount, date, *gift_idea.read()) {
                                    gift_item.set(String::new());
                                    gift_amount.set(String::new());
                                    gift_idea.set(false);
                                }
                            }
                        }
                    },
                }
                label { class: "life-form-check",
                    title: "아직 주고받지 않은 계획으로 기록",
                    input {
                        r#type: "checkbox",
                        class: "life-check",
                        "data-testid": "life-gift-idea",
                        checked: gift_idea_v,
                        onchange: move |_| gift_idea.toggle(),
                    }
                    "아이디어"
                }
                button {
                    class: "btn primary",
                    "data-testid": "life-gift-add",
                    disabled: !gift_valid,
                    title: "선물 기록 추가",
                    onclick: move |_| {
                        if let (Some(amount), Some(date)) = (gift_amt_parsed, gift_date_parsed) {
                            let dir = if *gift_given.read() { GiftDirection::Given } else { GiftDirection::Received };
                            if submit_gift(&mut ui, id, dir, &gift_item.read(), amount, date, *gift_idea.read()) {
                                gift_item.set(String::new());
                                gift_amount.set(String::new());
                                gift_idea.set(false);
                            }
                        }
                    },
                    "추가"
                }
            }
            // ── 메모(v16) — 보기는 마크다운 렌더(노트 파이프라인 재사용), 편집은
            // 원문 textarea. 빈 메모는 빈 상태 문구. 노트로 복사는 기존 SaveNote
            // 경로(선택 경로 — 워크스페이스 띄우지 않는다).
            div { class: "life-pop-sub", "메모" }
            if *memo_editing.read() {
                textarea {
                    class: "life-memo-edit",
                    "data-testid": "life-person-memo-edit",
                    rows: "5",
                    placeholder: "메모 · 마크다운(굵게 **x**, - 목록)을 쓸 수 있습니다",
                    aria_label: "인물 메모",
                    value: "{memo_text_v}",
                    onfocus: move |_| guard(&mut ui),
                    onblur: move |_| blur(&mut ui),
                    oncompositionstart: move |_| ui.set_composing(true),
                    oncompositionend: move |_| ui.set_composing(false),
                    oninput: move |e| memo_text.set(e.value()),
                }
                div { class: "life-detail-form",
                    button {
                        class: "btn",
                        "data-testid": "life-person-memo-cancel",
                        onclick: move |_| memo_editing.set(false),
                        "취소"
                    }
                    button {
                        class: "btn primary",
                        "data-testid": "life-person-memo-save",
                        title: "메모 저장 — 빈 칸이면 지워집니다",
                        onclick: move |_| {
                            let t = memo_text.read().trim().to_string();
                            let m = if t.is_empty() { None } else { Some(t) };
                            if save_person_memo(&mut ui, &person_memo_save, m) {
                                memo_editing.set(false);
                                ui.notice.set(Some("메모를 저장했습니다.".to_string()));
                            }
                        },
                        "저장"
                    }
                }
            } else {
                if let Some(html) = memo_view {
                    div {
                        class: "life-memo-view",
                        "data-testid": "life-person-memo-view",
                        dangerous_inner_html: "{html}",
                    }
                } else {
                    div { class: "life-empty", "메모가 없습니다." }
                }
                div { class: "life-detail-form",
                    button {
                        class: "life-act",
                        "data-testid": "life-person-memo-edit-btn",
                        title: "메모 편집(마크다운 원문)",
                        onclick: move |_| {
                            memo_text.set(memo_raw.clone());
                            memo_editing.set(true);
                        },
                        "편집"
                    }
                    if let Some(m) = memo_body {
                        button {
                            class: "life-act",
                            "data-testid": "life-person-memo-note",
                            title: "메모 내용으로 새 노트를 만듭니다",
                            onclick: move |_| {
                                copy_memo_to_note(&mut ui, &person_memo_note, &m);
                            },
                            "노트로 복사"
                        }
                    }
                }
            }
        }
        }
    }
}

// ---------------------------------------------------------------------------
// 섹션 4 경조사(v13) — 축의금·부의금 장부. 인간관계와 연동하지 않는다(상대는
// 자유 텍스트). 삭제는 하드 삭제라 2차 확인 문구가 이를 명시한다. 행 정렬은
// 저장소 규약(날짜 내림차순, 같은 날짜 id 내림차순)을 그대로 쓴다 — 파생
// 카드 목록이 필요 없는 섹션이다. 종류 배지는 중립 잉크(.life-st) — 결혼=
// 장례 색 구분 없이 텍스트로만.
// ---------------------------------------------------------------------------

/// 종류 6종 — 추가·편집 폼 select 옵션 공용(표기는 kind_str 단일 출처).
const OCCASION_KINDS: [OccasionKind; 6] = [
    OccasionKind::Wedding,
    OccasionKind::Funeral,
    OccasionKind::FirstBirthday,
    OccasionKind::Business,
    OccasionKind::Promotion,
    OccasionKind::Other,
];

/// 사전 알림 선택지(v16) — (선택 키, 표기) 쌍. 키는
/// [`viewmodel::remind_days_from_key`]로 remind_days(None/1/3/7/30)에
/// 직렬화된다. 추가·편집 폼이 같은 표를 쓴다(단일 출처).
const OCCASION_REMINDS: [(&str, &str); 5] =
    [("0", "없음(기본)"), ("1", "전날"), ("3", "3일 전"), ("7", "7일 전"), ("30", "30일 전")];

/// 조사 관계 프리셋(v17) — (선택 키, 표기) 쌍. 키 = 도메인에 저장할 관계어
/// 그대로("부모")이고 ""(없음)만 [`viewmodel::relation_from_key`]가 None으로
/// 접는다(미기입 = 기존 표기). 장례는 "부모"→"부모상"처럼 조사 결합 표기가
/// 도메인 display_label 몫이라 프리셋은 관계어만 나른다. 추가·편집 폼이 같은
/// 표를 쓰며(단일 출처) 셀렉트라 자유 텍스트 유입이 없다(IME 해당 없음).
const OCCASION_RELATIONS: [(&str, &str); 14] = [
    ("", "없음(기본)"),
    ("본인", "본인"),
    ("부모", "부모"),
    ("조부", "조부"),
    ("조모", "조모"),
    ("외조부", "외조부"),
    ("외조모", "외조모"),
    ("배우자", "배우자"),
    ("형제", "형제"),
    ("자매", "자매"),
    ("자녀", "자녀"),
    ("친척", "친척"),
    ("친구", "친구"),
    ("기타", "기타"),
];

/// 경조사 기록 제출 — 상대 이름 검증은 유스케이스와 한 번 더(방어). 날짜·종류는
/// 도메인 타입이 이미 보장(`NaiveDate`·`OccasionKind` 열거형). 금액·메모는
/// 기록 선택 — 빈 입력은 None으로 저장한다. 수수 구분(v15)은 폼 세그가 고른
/// 값. 사전 알림(v16)은 폼 셀렉트의 remind_days(Some(n)=D-n일 전, None=끔) —
/// 발화 자체는 life_alerts 기존(W2)이고 여기선 설정만 옮긴다. 조사 관계(v17)는
/// 폼 셀렉트의 relation(Some(관계어), None=없음) — 표기 결합은 도메인
/// display_label 몫이다. 성공 시 dispatch_write가 효과 스냅샷으로 ui.life를
/// 갱신한다(F2).
fn submit_occasion(
    ui: &mut UiState,
    name: &str,
    kind: OccasionKind,
    date: NaiveDate,
    amount: Option<i64>,
    memo: Option<String>,
    direction: domain::OccasionDirection,
    remind_days: Option<i32>,
    relation: Option<String>,
) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    let o = Occasion {
        id: OccasionId::generate(),
        kind,
        name: name.to_string(),
        date,
        amount,
        memo,
        direction,
        remind_days,
        relation,
    };
    if dispatch_write(ui, AppCommand::LifeUpsertOccasion(o)) {
        ui.notice.set(Some("경조사를 기록했습니다.".to_string()));
        true
    } else {
        false
    }
}

/// 금액 입력 파싱 — 빈 칸은 None(미입력), 음수·숫자 아님은 거부.
/// 정규화는 [`parse_won_input`] 단일 출처(콤마·비숫자 벗김)에 맡긴다.
fn parse_amount(v: &str) -> Option<Option<i64>> {
    let t = v.trim();
    if t.is_empty() {
        return Some(None);
    }
    parse_won_input(t).filter(|a| *a >= 0).map(Some)
}

/// 섹션 4 경조사 — 행(날짜·종류 배지·상대·금액·메모·수정·삭제) + 추가 폼.
/// 연도 필터(v14) — ◀ {year} ▶ 세션 신호(기본 view_tz 오늘 연도), 종류별
/// 합계 칩 행이 함께 나온다(occasion_year_summary 단일 출처).
fn OccasionSection() -> Element {
    let mut ui = use_context::<UiState>();
    let life = ui.life.read().clone();
    let tz = context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    let occasions = life.map(|l| l.occasions).unwrap_or_default();
    // 연도 필터(세션 한정, 비영속) — 기본은 오늘의 연도.
    let mut year = use_signal(|| today.year());
    let year_v = *year.read();
    let year_rows: Vec<Occasion> =
        occasions.iter().filter(|o| o.date.year() == year_v).cloned().collect();
    let count = year_rows.len();
    let (sum, _, by_kind) = viewmodel::occasion_year_summary(&occasions, year_v);
    let sum_fmt = won(sum);
    let kind_chips: Vec<(String, String)> = by_kind
        .iter()
        .map(|(k, v)| (k.clone(), format!("₩{}", won(*v))))
        .collect();
    // 수수 순수(v15) — 선택 연도의 보냄·받음·순수 한 줄. 금액 미기입 행은
    // 양쪽 합계에서 빠진다(occasion_net 규약). 순수는 부호 톤(+=녹색, -=빨강).
    let (net_sent, net_recv, net) = viewmodel::occasion_net(&occasions, year_v);
    let net_sent_txt = format!("보냄 ₩{}", won(net_sent));
    let net_recv_txt = format!("받음 ₩{}", won(net_recv));
    let net_txt = format!("순수 ₩{}", won(net));
    let net_cls = match net {
        n if n > 0 => "life-net-v pos",
        n if n < 0 => "life-net-v neg",
        _ => "life-net-v",
    };
    // 행당 인라인 상태 — 삭제 2차 확인(편집은 life_pop 팝오버).
    let mut del_confirm = use_signal(|| None::<OccasionId>);
    let is_adding = *ui.life_pop.read() == Some(LifePop::Occasion);

    rsx! {
        div { class: "life-sec sec-occ", "data-testid": "life-sec-occasion",
            div { class: "life-sec-head",
                span { class: "life-sec-dot occ" }
                span { class: "life-sec-title", "경조사" }
                span { class: "life-count", "{count}건" }
                button { class: "life-add-btn",
                    title: if is_adding { "추가 닫기" } else { "경조사 기록" },
                    "aria-label": "경조사 기록",
                    // 토글 보존 — BillSection + 버튼과 같은 계약.
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        del_confirm.set(None);
                        ui.life_pop.set(if is_adding { None } else { Some(LifePop::Occasion) });
                    },
                    if is_adding { "✕" } else { "+" }
                }
            }
            div { class: "life-occ-tools",
                div { class: "life-year-nav", "data-testid": "life-occasion-year",
                    button {
                        class: "life-year-btn",
                        title: "이전 해",
                        "aria-label": "이전 해",
                        onclick: move |_| year.set(year_v - 1),
                        "◀"
                    }
                    span { class: "life-year-label", title: "선택 연도 합계 ₩{sum_fmt}", "{year_v}" }
                    button {
                        class: "life-year-btn",
                        title: "다음 해",
                        "aria-label": "다음 해",
                        onclick: move |_| year.set(year_v + 1),
                        "▶"
                    }
                }
                if !kind_chips.is_empty() {
                    div { class: "life-filter-row", "data-testid": "life-occ-kinds",
                        for (k, amt) in kind_chips {
                            span { class: "life-kind-chip", key: "{k}", title: "{k} 합계", "{k} {amt}" }
                        }
                    }
                }
                div { class: "life-occ-net", "data-testid": "life-occ-net",
                    title: "수수 구분 기준 합계 · 순수 = 받음 − 보냄",
                    "{net_sent_txt} · {net_recv_txt} · "
                    span { class: "{net_cls}", "{net_txt}" }
                }
            }
            if year_rows.is_empty() && !is_adding {
                div { class: "life-empty",
                    if occasions.is_empty() {
                        "경조사 기록이 없습니다. + 로 추가하세요."
                    } else {
                        "{year_v}년 기록이 없습니다."
                    }
                }
            }
            div { class: "life-grid occ", "data-testid": "life-occ-grid",
                for o in year_rows {
                    OccasionRow { key: "{o.id}", occ: o, del_confirm }
                }
            }
            if is_adding {
                OccasionAddForm {}
            }
        }
    }
}

/// 경조사 추가 인라인 폼 — 상대 이름·종류(select 6종)·수수 세그(보냄|받음,
/// v15)·금액(선택)·메모(선택)·날짜(date, 기본 오늘 = view_tz). 구독·인물
/// 폼과 같은 composition 가드 패턴(전역 단축키 충돌만 막는다 — CJK 확정은
/// 입력기 몫).
#[component]
fn OccasionAddForm() -> Element {
    let mut ui = use_context::<UiState>();
    let tz = context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    let today_s = today.format("%Y-%m-%d").to_string();
    let mut name = use_signal(String::new);
    let mut kind = use_signal(|| "wedding".to_string());
    let mut amount = use_signal(String::new);
    let mut memo = use_signal(String::new);
    let mut date = use_signal(move || today_s.clone());
    let mut received = use_signal(|| false);
    // 사전 알림(v16) — 선택 키("0"=없음). 기본은 끔이다.
    let mut remind = use_signal(|| "0".to_string());
    // 조사 관계(v17) — 선택 키(""=없음). 기본은 미기입이다(기존 표기 유지).
    let mut rel = use_signal(String::new);
    let name_v = name.read().clone();
    let kind_v = kind.read().clone();
    let amount_v = amount.read().clone();
    let memo_v = memo.read().clone();
    let date_v = date.read().clone();
    let remind_v = remind.read().clone();
    let rel_v = rel.read().clone();
    let is_received = *received.read();
    let valid = !name_v.trim().is_empty()
        && NaiveDate::parse_from_str(date_v.trim(), "%Y-%m-%d").is_ok()
        && parse_amount(&amount_v).is_some();
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };
    let mut submit = move |ui: &mut UiState| {
        let Some(kind_k) = kind_from_str(&kind.read()) else { return };
        let Some(date_d) = NaiveDate::parse_from_str(date.read().trim(), "%Y-%m-%d").ok() else {
            return;
        };
        let Some(amt) = parse_amount(&amount.read()) else { return };
        let memo_t = memo.read().trim().to_string();
        let memo_o = if memo_t.is_empty() { None } else { Some(memo_t) };
        let dir = if *received.read() {
            domain::OccasionDirection::Received
        } else {
            domain::OccasionDirection::Sent
        };
        let remind_days = viewmodel::remind_days_from_key(&remind.read()).flatten();
        let relation = viewmodel::relation_from_key(&rel.read());
        if submit_occasion(ui, &name.read(), kind_k, date_d, amt, memo_o, dir, remind_days, relation) {
            name.set(String::new());
            amount.set(String::new());
            memo.set(String::new());
            date.set(today.format("%Y-%m-%d").to_string());
            kind.set("wedding".to_string());
            remind.set("0".to_string());
            rel.set(String::new());
            received.set(false);
            ui.life_pop.set(None);
        }
    };

    rsx! {
        LifePopCard { title: "경조사 기록", dot: "life-sec-dot occ", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-occ-add",
            input {
                class: "life-input",
                r#type: "text",
                placeholder: "상대 이름 · Enter",
                maxlength: "40",
                autofocus: true,
                value: "{name_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                oninput: move |e| name.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            select {
                class: "life-input life-kind",
                value: "{kind_v}",
                "aria-label": "종류",
                onchange: move |e| kind.set(e.value()),
                for k in OCCASION_KINDS {
                    option { value: kind_str(k), selected: kind_v == kind_str(k), "{k.display()}" }
                }
            }
            // 조사 관계(v17) — 누구의 경조사인지(프리셋 셀렉트, 기본 없음).
            // 장례는 행 배지·알림 제목이 "부모상"처럼 결합 표기된다.
            select {
                class: "life-input life-kind life-relation",
                value: "{rel_v}",
                "aria-label": "관계",
                title: "누구의 경조사인지, 선택(장례는 본인상·부모상·조부상 등으로 표기)",
                "data-testid": "life-occ-relation",
                onchange: move |e| rel.set(e.value()),
                for (key, label) in OCCASION_RELATIONS {
                    option { value: key, selected: rel_v == key, "{label}" }
                }
            }
            // 수수 세그(v15) — 내가 보냈는지 받았는지(기본 보냄).
            div { class: "life-seg life-dir", "data-testid": "life-occ-dir",
                button {
                    class: if is_received { "life-seg-btn" } else { "life-seg-btn on" },
                    title: "내가 보낸 축의금·부의금",
                    onclick: move |_| received.set(false),
                    "보냄"
                }
                button {
                    class: if is_received { "life-seg-btn on" } else { "life-seg-btn" },
                    title: "내가 받은 경조사",
                    onclick: move |_| received.set(true),
                    "받음"
                }
            }
            input {
                class: "life-input narrow",
                r#type: "text",
                inputmode: "numeric",
                placeholder: "금액",
                title: "축의금·부의금 금액(원), 선택(비우면 합계에서 제외, 건수엔 포함)",
                aria_label: "경조사 금액",
                value: "{amount_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| amount.set(format_won_input(&e.value())),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            input {
                class: "life-input life-date",
                r#type: "date",
                "aria-label": "날짜",
                title: "경조사 날짜, 올해 합계는 이 연도 기준",
                value: "{date_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| date.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            // 사전 알림(v16) — None/1/3/7/30일 전. 발화는 life_alerts 기존.
            select {
                class: "life-input life-kind life-remind",
                value: "{remind_v}",
                "aria-label": "사전 알림",
                title: "지정 일수가 된 날 생활 알림으로 미리 알려준다(기본 끔)",
                "data-testid": "life-occ-remind",
                onchange: move |e| remind.set(e.value()),
                for (key, label) in OCCASION_REMINDS {
                    option { value: key, selected: remind_v == key, "{label}" }
                }
            }
            input {
                class: "life-input life-relation",
                r#type: "text",
                placeholder: "메모",
                maxlength: "40",
                title: "메모, 선택",
                aria_label: "경조사 메모",
                value: "{memo_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                oninput: move |e| memo.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            }
            div { class: "life-pop-foot",
                button { class: "btn", onclick: move |_| ui.life_pop.set(None), "취소" }
                button {
                    class: "btn primary",
                    disabled: !valid,
                    onclick: move |_| submit(&mut ui),
                    "기록"
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct OccasionRowProps {
    occ: Occasion,
    del_confirm: Signal<Option<OccasionId>>,
}

/// 경조사 행 — 날짜(YY.MM.DD)·종류 배지(중립 .life-st — v17부터 관계 결합
/// 라벨: "부모상"·"자녀 결혼", 관계 없으면 기존 종류 표기)·수수 상태 칩
/// (보냄 중립/받음 info, v16부터 둘 다 표시)·상대 이름(강조색 링크 느낌,
/// 클릭 없음)·금액(없으면 표시 생략)·메모(말줄임)·수정(앵커 팝오버 편집)·
/// hover 삭제(2차 확인).
fn OccasionRow(props: OccasionRowProps) -> Element {
    let mut ui = use_context::<UiState>();
    let OccasionRowProps { occ, mut del_confirm } = props;
    let id = occ.id;
    let name = occ.name.clone();
    let date_txt = occ.date.format("%y.%m.%d").to_string();
    // 종류 배지 — 관계 결합 라벨 단일 출처(domain::display_label). 관계 없는
    // 행은 기존 종류 표기 그대로다.
    let kind_label = domain::display_label(occ.kind, occ.relation.as_deref());
    let memo = occ.memo.clone().filter(|m| !m.trim().is_empty());
    // 수수 상태 칩 — 받음은 --info 톤, 보냄은 중립 잉크(둘 다 항상 표시).
    let received = occ.direction == domain::OccasionDirection::Received;
    // 사전 알림 칩(v16) — 설정된 행만(remind_days Some(n)=D-n일 전). 발화는
    // life_alerts 기존(W2)이고 행은 설정 유무만 보여준다.
    let remind_txt = occ.remind_days.map(|n| format!("알림 D-{n}"));
    // 클로저·rsx별 소유 사본 — Occasion은 Copy가 아니다.
    let occ_edit = occ.clone();
    let del_label = format!("{name} 삭제");
    let confirm_text =
        format!("'{name}' 경조사 기록을 삭제할까요? 장부에서 완전히 지워집니다.");

    rsx! {
        div { class: "life-item",
            // 열 계약(.life-grid.occ) — [날짜][유형][보냄·받음][사전 알림][대상]
            // [금액][메모][수정][삭제]. 금액·메모·알림이 없으면 칸만 비운다.
            div { class: "life-row", "data-testid": "life-occ-row",
                span { class: "lg-cell",
                    span { class: "life-date-txt", title: "경조사 날짜", "{date_txt}" }
                }
                span { class: "lg-cell",
                    span { class: "life-st", title: "종류·관계", "{kind_label}" }
                }
                // 수수 상태 칩(참고 디자인) — 보냄=중립 · 받음=정보 톤.
                // 기존엔 받음만 배지로 내보냈다(보냄이 기본이라 생략) — 상태가
                // 항상 보이는 칩 쌍으로 바뀌었다.
                span { class: "lg-cell",
                if received {
                    span {
                        class: "life-badge dir-received",
                        title: "내가 받은 경조사(수수 구분)",
                        "받음"
                    }
                } else {
                    span {
                        class: "life-badge dir-sent",
                        title: "내가 보낸 축의금·부의금(수수 구분)",
                        "보냄"
                    }
                }
                }
                span { class: "lg-cell",
                    if let Some(txt) = remind_txt {
                        span {
                            class: "life-st rem",
                            "data-testid": "life-occ-remind-badge",
                            title: "사전 알림 켬 — 지정 일수가 되면 생활 알림",
                            "{txt}"
                        }
                    }
                }
                span { class: "lg-cell lg-name",
                    span { class: "life-name static linklike", title: "상대 · {name}", "{name}" }
                }
                // [금액] 0원도 유효 값 — None(미기입)만 빈 칸.
                span { class: "lg-cell end",
                    if let Some(v) = occ.amount {
                        span { class: "life-amount", title: "축의금·부의금", "{won(v)}원" }
                    }
                }
                span { class: "lg-cell lg-memo",
                    if let Some(m) = memo {
                        span { class: "life-memo", title: "{m}", "{m}" }
                    }
                }
                span { class: "lg-cell",
                button {
                    class: "life-act",
                    "data-testid": "life-occ-edit",
                    title: "금액·메모·날짜·종류·관계 수정",
                    // 토글 보존 — mousedown 전파를 끊어 바깥 닫기가 먼저 팝오버를
                    // 닫지 않게 한다(앵커는 click 좌표로 기록).
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        del_confirm.set(None);
                        let open = *ui.life_pop.read() == Some(LifePop::EditOcc(id));
                        ui.life_pop.set(if open { None } else { Some(LifePop::EditOcc(id)) });
                    },
                    "수정"
                }
                }
                span { class: "lg-cell center",
                button {
                    class: "life-del",
                    "data-testid": "life-occ-del",
                    title: "삭제(복구 없음)",
                    "aria-label": "{del_label}",
                    onclick: move |_| {
                        ui.life_pop.set(None);
                        let next = if *del_confirm.read() == Some(id) { None } else { Some(id) };
                        del_confirm.set(next);
                    },
                    "✕"
                }
                }
            }
            if *del_confirm.read() == Some(id) {
                div { class: "life-del-confirm", role: "alert",
                    div { class: "life-del-text",
                        "{confirm_text}"
                    }
                    div { class: "life-del-actions",
                        button { class: "btn", onclick: move |_| del_confirm.set(None), "취소" }
                        button { class: "btn danger", "data-testid": "life-occ-del-confirm",
                            onclick: move |_| {
                                del_confirm.set(None);
                                dispatch_write(&mut ui, AppCommand::LifeDeleteOccasion(id));
                            },
                            "삭제"
                        }
                    }
                }
            }
            if *ui.life_pop.read() == Some(LifePop::EditOcc(id)) {
                OccasionEditForm { occ: occ_edit }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct OccasionEditFormProps {
    occ: Occasion,
}

/// 경조사 편집 저장 — 금액·메모·날짜·종류·수수 구분·사전 알림·조사 관계만
/// 원본에 덮어 쓰고 전체 upsert. 유효하지 않은 입력은 조용히 무시(버튼이 이미
/// disabled).
fn save_occasion_edit(
    ui: &mut UiState,
    occ: &Occasion,
    amount: Signal<String>,
    kind: Signal<String>,
    date: Signal<String>,
    memo: Signal<String>,
    received: bool,
    remind: Signal<String>,
    rel: Signal<String>,
) -> bool {
    let (Some(amt), Some(date_d)) = (
        parse_amount(&amount.read()),
        NaiveDate::parse_from_str(date.read().trim(), "%Y-%m-%d").ok(),
    ) else { return false };
    let Some(kind_k) = kind_from_str(&kind.read()) else { return false };
    let memo_t = memo.read().trim().to_string();
    let mut o = occ.clone();
    o.amount = amt;
    o.date = date_d;
    o.kind = kind_k;
    o.memo = if memo_t.is_empty() { None } else { Some(memo_t) };
    o.direction = if received {
        domain::OccasionDirection::Received
    } else {
        domain::OccasionDirection::Sent
    };
    o.remind_days = viewmodel::remind_days_from_key(&remind.read()).flatten();
    o.relation = viewmodel::relation_from_key(&rel.read());
    dispatch_write(ui, AppCommand::LifeUpsertOccasion(o))
}

/// 경조사 편집 팝오버(앵커 = 수정 버튼 클릭 지점) — 금액·메모·날짜·종류·
/// 사전 알림·조사 관계(v17)를 바꾼다(상대 이름은 행에 고정 — 장부 기입 오류는
/// 삭제 후 재기록 경로). 저장은 전체 upsert다.
fn OccasionEditForm(props: OccasionEditFormProps) -> Element {
    let mut ui = use_context::<UiState>();
    let OccasionEditFormProps { occ } = props;
    // 신호 초기값은 먼저 뽑는다 — 클로저가 String·Occasion 사본을 소유하게
    // (부분 이동·move 경합 없음, SubAddForm 선례).
    let date0 = occ.date.format("%Y-%m-%d").to_string();
    let memo0 = occ.memo.clone().unwrap_or_default();
    let kind0 = kind_str(occ.kind).to_string();
    let remind0 = occ.remind_days.map(|n| n.to_string()).unwrap_or_else(|| "0".to_string());
    let rel0 = occ.relation.clone().unwrap_or_default();
    let mut amount =
        use_signal(move || occ.amount.map(|a| format_won_input(&a.to_string())).unwrap_or_default());
    let mut memo = use_signal(move || memo0.clone());
    let mut date = use_signal(move || date0.clone());
    let mut kind = use_signal(move || kind0.clone());
    let mut remind = use_signal(move || remind0.clone());
    let mut rel = use_signal(move || rel0.clone());
    let mut received = use_signal(move || occ.direction == domain::OccasionDirection::Received);
    let amount_v = amount.read().clone();
    let memo_v = memo.read().clone();
    let date_v = date.read().clone();
    let kind_v = kind.read().clone();
    let remind_v = remind.read().clone();
    let rel_v = rel.read().clone();
    let is_received = *received.read();
    let valid = parse_amount(&amount_v).is_some()
        && NaiveDate::parse_from_str(date_v.trim(), "%Y-%m-%d").is_ok()
        && kind_from_str(&kind_v).is_some();
    // 클로저·rsx별 소유 사본 — Enter 경로 3곳·버튼이 각각 하나씩 쓴다
    // (Occasion은 Copy가 아니므로 SubEditForm과 같은 복제 패턴).
    let occ_amt = occ.clone();
    let occ_date = occ.clone();
    let occ_memo = occ.clone();
    let occ_btn = occ;
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };

    rsx! {
        LifePopCard { title: "경조사 수정", dot: "life-sec-dot occ", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-occ-edit-form",
            input {
                class: "life-input narrow",
                r#type: "text",
                inputmode: "numeric",
                aria_label: "경조사 금액",
                placeholder: "금액",
                value: "{amount_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| amount.set(format_won_input(&e.value())),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter
                        && save_occasion_edit(&mut ui, &occ_amt, amount, kind, date, memo, *received.read(), remind, rel)
                    {
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    }
                },
            }
            select {
                class: "life-input life-kind",
                value: "{kind_v}",
                "aria-label": "종류",
                onchange: move |e| kind.set(e.value()),
                for k in OCCASION_KINDS {
                    option { value: kind_str(k), selected: kind_v == kind_str(k), "{k.display()}" }
                }
            }
            // 조사 관계(v17) — 현재 관계가 초기 선택(없으면 없음).
            select {
                class: "life-input life-kind life-relation",
                value: "{rel_v}",
                "aria-label": "관계",
                title: "누구의 경조사인지, 선택(장례는 본인상·부모상·조부상 등으로 표기)",
                "data-testid": "life-occ-relation",
                onchange: move |e| rel.set(e.value()),
                for (key, label) in OCCASION_RELATIONS {
                    option { value: key, selected: rel_v == key, "{label}" }
                }
            }
            // 수수 세그(v15) — 편집에서도 보냄/받음을 바꾼다.
            div { class: "life-seg life-dir", "data-testid": "life-occ-dir",
                button {
                    class: if is_received { "life-seg-btn" } else { "life-seg-btn on" },
                    title: "내가 보낸 축의금·부의금",
                    onclick: move |_| received.set(false),
                    "보냄"
                }
                button {
                    class: if is_received { "life-seg-btn on" } else { "life-seg-btn" },
                    title: "내가 받은 경조사",
                    onclick: move |_| received.set(true),
                    "받음"
                }
            }
            input {
                class: "life-input life-date",
                r#type: "date",
                "aria-label": "날짜",
                title: "경조사 날짜, 올해 합계는 이 연도 기준",
                value: "{date_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| date.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter
                        && save_occasion_edit(&mut ui, &occ_date, amount, kind, date, memo, *received.read(), remind, rel)
                    {
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    }
                },
            }
            // 사전 알림(v16) — 현재 설정이 초기 선택(없으면 없음).
            select {
                class: "life-input life-kind life-remind",
                value: "{remind_v}",
                "aria-label": "사전 알림",
                title: "지정 일수가 된 날 생활 알림으로 미리 알려준다(기본 끔)",
                "data-testid": "life-occ-remind",
                onchange: move |e| remind.set(e.value()),
                for (key, label) in OCCASION_REMINDS {
                    option { value: key, selected: remind_v == key, "{label}" }
                }
            }
            input {
                class: "life-input life-relation",
                r#type: "text",
                aria_label: "경조사 메모",
                placeholder: "메모",
                maxlength: "40",
                value: "{memo_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                oninput: move |e| memo.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter
                        && save_occasion_edit(&mut ui, &occ_memo, amount, kind, date, memo, *received.read(), remind, rel)
                    {
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    }
                },
            }
            }
            div { class: "life-pop-foot",
                button {
                    class: "btn",
                    onclick: move |_| ui.life_pop.set(None),
                    "취소"
                }
                button {
                    class: "btn primary",
                    disabled: !valid,
                    onclick: move |_| {
                        if save_occasion_edit(&mut ui, &occ_btn, amount, kind, date, memo, *received.read(), remind, rel) {
                            ui.life_pop.set(None);
                        }
                    },
                    "저장"
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 섹션 5 저축(v14) — 미니 피기뱅크. 목표액 대비 진행 막대(강조색 채움)와
// +/− 입출금(팝오버 금액 입력, −는 음수 델타). 삭제는 하드 삭제 + 인라인
// 2차 확인. 색은 중립 잉크 + 강조색 채움(새 --life-* 없음).
// ---------------------------------------------------------------------------

/// 저축 추가 제출 — 이름·목표액(≥0) 검증은 유스케이스와 한 번 더(방어).
/// 새 목표는 현재 금액 0에서 시작한다.
fn submit_saving(ui: &mut UiState, name: &str, target: i64) -> bool {
    let name = name.trim();
    if name.is_empty() || target < 0 {
        return false;
    }
    let goal = SavingGoal {
        id: SavingGoalId::generate(),
        name: name.to_string(),
        target_amount: target,
        current_amount: 0,
        archived: false,
    };
    if dispatch_write(ui, AppCommand::LifeUpsertSaving(goal)) {
        ui.notice.set(Some("저축 목표를 추가했습니다.".to_string()));
        true
    } else {
        false
    }
}

/// 섹션 5 저축 — 행(이름·진행 막대·₩현재/목표·예상 완료일·납입·+/−·삭제) +
/// 추가 폼 + 기여 이력(행 아래 최근 5건·전체 개수). 정렬은 저장소 규약(이름순)
/// 을 그대로 쓴다 — 카드 파생이 필요 없는 섹션이다.
fn SavingSection() -> Element {
    let mut ui = use_context::<UiState>();
    let life = ui.life.read().clone();
    let tz = context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    let contributions = life.as_ref().map(|l| l.saving_contributions.clone()).unwrap_or_default();
    let goals: Vec<SavingGoal> = life
        .map(|l| l.savings)
        .unwrap_or_default()
        .into_iter()
        .filter(|g| !g.archived)
        .collect();
    let count = goals.len();
    let mut del_confirm = use_signal(|| None::<SavingGoalId>);
    let is_adding = *ui.life_pop.read() == Some(LifePop::Saving);

    rsx! {
        div { class: "life-sec sec-saving", "data-testid": "life-sec-saving",
            div { class: "life-sec-head",
                span { class: "life-sec-dot occ" }
                span { class: "life-sec-title", "저축" }
                span { class: "life-count", "{count}건" }
                button { class: "life-add-btn",
                    title: if is_adding { "추가 닫기" } else { "저축 목표 추가" },
                    "aria-label": "저축 목표 추가",
                    // 토글 보존 — BillSection + 버튼과 같은 계약.
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        del_confirm.set(None);
                        ui.life_pop.set(if is_adding { None } else { Some(LifePop::Saving) });
                    },
                    if is_adding { "✕" } else { "+" }
                }
            }
            if goals.is_empty() && !is_adding {
                div { class: "life-empty", "저축 목표가 없습니다. + 로 추가하세요." }
            }
            div { class: "life-grid saving", "data-testid": "life-saving-grid",
                for g in goals {
                    SavingRow {
                        key: "{g.id}",
                        goal: g,
                        today,
                        contributions: contributions.clone(),
                        del_confirm,
                    }
                }
            }
            if is_adding {
                SavingAddForm {}
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct SavingRowProps {
    goal: SavingGoal,
    today: NaiveDate,
    /// 기여 로그 전체(append-only) — 행에서 saving_id로 걸러 쓴다
    /// (예상 완료일·이력 블록의 근거).
    contributions: Vec<domain::SavingContribution>,
    del_confirm: Signal<Option<SavingGoalId>>,
}

/// 저축 행 — 이름·진행 막대(목표액 대비 %, 강조색 채움 — 100% 초과는 가득 참)
/// ·₩현재/목표·예상 완료일(saving_eta None이면 미표시 — 완료·속도 없음)·
/// 납입(입금/출금 세그·기여일 팝오버)·+(입금)·−(출금, 음수 델타)·hover 삭제
/// (인라인 2차 확인). 기여 로그가 있으면 행 아래 최근 5건 + 전체 개수.
fn SavingRow(props: SavingRowProps) -> Element {
    let mut ui = use_context::<UiState>();
    let SavingRowProps { goal, today, contributions, mut del_confirm } = props;
    let id = goal.id;
    let name = goal.name.clone();
    let pct = if goal.target_amount > 0 {
        ((goal.current_amount as f64 / goal.target_amount as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let pct_txt = if pct >= 100.0 { 100 } else { pct as i64 };
    let cur_txt = won(goal.current_amount);
    let tgt_txt = won(goal.target_amount);
    // 예상 완료일(v16) — 최근 90일 기여 속도 외삽의 표기
    // (viewmodel::saving_eta_label). None이면 미표시다.
    let eta = viewmodel::saving_eta_label(&goal, &contributions, today);
    // 기여 이력(v16) — 최근 5건 + 전체 개수.
    let (hist_rows, hist_total) = viewmodel::recent_contributions(&contributions, id, 5);
    let hist_total_txt = format!("최근 {n}건 · 총 {t}건", n = hist_rows.len(), t = hist_total);
    let hist_rows_render: Vec<(String, String, String, String)> = hist_rows
        .iter()
        .map(|r| {
            let (txt, cls) = if r.amount < 0 {
                (format!("-₩{}", won(r.amount.abs())), "neg")
            } else {
                (format!("+₩{}", won(r.amount)), "pos")
            };
            (r.id.to_string(), r.on_date.format("%y.%m.%d").to_string(), txt, cls.to_string())
        })
        .collect();
    let del_label = format!("{name} 삭제");
    let confirm_text =
        format!("'{name}' 저축 목표를 삭제할까요? 기록이 지워지고 되돌릴 수 없습니다.");

    rsx! {
        div { class: "life-item",
            // 열 계약(.life-grid.saving) — [아이콘][목표명][진행바][현재·목표]
            // [예상 완료][달성률][납입][+][−][삭제]. 목표명 열은 카드 공통 폭이라
            // 모든 진행바 트랙의 시작·끝이 같다. 예상 완료가 없으면 칸만 빈다.
            div { class: "life-row saving", "data-testid": "life-saving-row",
                // 목표 아이콘 — 이름 키워드에서 유도(여행=plane·노트북=laptop·
                // 비상=shield, 나머지 과녁). 색은 .ic currentColor(--dim 톤).
                span { class: "lg-cell center",
                    span { class: "life-save-ico", title: "저축 목표", { crate::icons::saving_goal_icon(&name) } }
                }
                span { class: "lg-cell lg-name",
                    span { class: "life-name static", title: "저축 목표 · {name}", "{name}" }
                }
                span { class: "lg-cell lg-bar",
                    div { class: "life-save-bar", title: "목표 대비 {pct_txt}%",
                        div { class: "life-save-fill", style: "width:{pct:.0}%" }
                    }
                }
                span { class: "lg-cell end",
                    span { class: "life-amount", title: "현재 / 목표",
                        "₩{cur_txt} / ₩{tgt_txt}"
                    }
                }
                span { class: "lg-cell",
                    if let Some(txt) = eta {
                        span {
                            class: "life-save-eta",
                            "data-testid": "life-saving-eta",
                            title: "최근 90일 기여 속도로 외삽한 예상 완료일",
                            "{txt}"
                        }
                    }
                }
                // [달성률] 0%도 유효 값 — 항상 표시, 오른쪽 정렬.
                span { class: "lg-cell end",
                    span { class: "life-st", title: "진행률", "{pct_txt}%" }
                }
                span { class: "lg-cell",
                button {
                    class: "life-sub-btn",
                    "data-testid": "life-saving-contrib",
                    title: "납입 기록 — 입금·출금과 날짜를 정해 기여 로그로 남긴다",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        del_confirm.set(None);
                        let open = *ui.life_pop.read() == Some(LifePop::SavingContrib(id));
                        ui.life_pop.set(if open { None } else { Some(LifePop::SavingContrib(id)) });
                    },
                    "납입"
                }
                }
                span { class: "lg-cell",
                button {
                    class: "life-sub-btn",
                    "data-testid": "life-saving-add-amt",
                    title: "입금 기록",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        del_confirm.set(None);
                        ui.life_pop.set(Some(LifePop::SavingAmount { id, neg: false }));
                    },
                    "+"
                }
                }
                span { class: "lg-cell",
                button {
                    class: "life-sub-btn",
                    "data-testid": "life-saving-sub-amt",
                    title: "출금 기록(현재 금액에서 감산, 0 아래로는 내려가지 않는다)",
                    onmousedown: move |e| e.stop_propagation(),
                    onclick: move |e| {
                        let p = e.client_coordinates();
                        record_pop_anchor(&mut ui, p.x, p.y);
                        del_confirm.set(None);
                        ui.life_pop.set(Some(LifePop::SavingAmount { id, neg: true }));
                    },
                    "−"
                }
                }
                span { class: "lg-cell center",
                button {
                    class: "life-del",
                    "data-testid": "life-saving-del",
                    title: "삭제(복구 없음)",
                    "aria-label": "{del_label}",
                    onclick: move |_| {
                        ui.life_pop.set(None);
                        let next = if *del_confirm.read() == Some(id) { None } else { Some(id) };
                        del_confirm.set(next);
                    },
                    "✕"
                }
                }
            }
            // 기여 이력(v16) — 로그가 있을 때만. 출금은 부호·색(−·--danger)으로.
            if !hist_rows_render.is_empty() {
                div { class: "life-contrib-hist", "data-testid": "life-saving-contrib-hist",
                    for (rid, date_txt, amt_txt, amt_cls) in hist_rows_render {
                        div { class: "life-contrib-row", key: "{rid}",
                            span { class: "life-date-txt", "{date_txt}" }
                            span { class: "life-contrib-amt {amt_cls}", "{amt_txt}" }
                        }
                    }
                    div { class: "life-hist-foot", "{hist_total_txt}" }
                }
            }
            if *del_confirm.read() == Some(id) {
                div { class: "life-del-confirm", role: "alert",
                    div { class: "life-del-text",
                        "{confirm_text}"
                    }
                    div { class: "life-del-actions",
                        button { class: "btn", onclick: move |_| del_confirm.set(None), "취소" }
                        button { class: "btn danger", "data-testid": "life-saving-del-confirm",
                            onclick: move |_| {
                                del_confirm.set(None);
                                dispatch_write(&mut ui, AppCommand::LifeDeleteSaving(id));
                            },
                            "삭제"
                        }
                    }
                }
            }
            if let Some(neg) = match *ui.life_pop.read() {
                Some(LifePop::SavingAmount { id: pop_id, neg }) if pop_id == id => Some(neg),
                _ => None,
            } {
                SavingAmountForm { goal: goal.clone(), neg }
            }
            if *ui.life_pop.read() == Some(LifePop::SavingContrib(id)) {
                SavingContribForm { goal: goal.clone(), today }
            }
        }
    }
}

/// 저축 추가 인라인 폼 — 이름·목표액(≥0). 현재 금액은 0에서 시작(+/−로 쌓는다).
#[component]
fn SavingAddForm() -> Element {
    let mut ui = use_context::<UiState>();
    let mut name = use_signal(String::new);
    let mut target = use_signal(String::new);
    let name_v = name.read().clone();
    let target_v = target.read().clone();
    let tgt = parse_won_input(&target_v).filter(|t| *t >= 0);
    let valid = !name_v.trim().is_empty() && tgt.is_some();
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };
    let mut submit = move |ui: &mut UiState| {
        if submit_saving(ui, &name.read(), parse_won_input(&target.read()).unwrap_or(-1)) {
            name.set(String::new());
            target.set(String::new());
            ui.life_pop.set(None);
        }
    };

    rsx! {
        LifePopCard { title: "저축 목표 추가", dot: "life-sec-dot occ", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-saving-add",
            input {
                class: "life-input",
                r#type: "text",
                placeholder: "이름 · Enter",
                maxlength: "40",
                autofocus: true,
                value: "{name_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oncompositionstart: move |_| ui.set_composing(true),
                oncompositionend: move |_| ui.set_composing(false),
                oninput: move |e| name.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            input {
                class: "life-input narrow",
                r#type: "text",
                inputmode: "numeric",
                placeholder: "목표액",
                title: "목표 금액(원)",
                aria_label: "목표 금액",
                value: "{target_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| target.set(format_won_input(&e.value())),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                    }
                    if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            }
            div { class: "life-pop-foot",
                button { class: "btn", onclick: move |_| ui.life_pop.set(None), "취소" }
                button {
                    class: "btn primary",
                    disabled: !valid,
                    onclick: move |_| submit(&mut ui),
                    "추가"
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct SavingAmountFormProps {
    goal: SavingGoal,
    neg: bool,
}

/// 저축 입출금 팝오버(앵커 = +/− 버튼) — 금액(≥1) 하나만 입력한다. −는 음수
/// 델타로 변환해 보낸다(도메인이 0 아래로 클램프한다 — 포화 산술).
fn SavingAmountForm(props: SavingAmountFormProps) -> Element {
    let mut ui = use_context::<UiState>();
    let SavingAmountFormProps { goal, neg } = props;
    let id = goal.id;
    let title = if neg { "출금 기록" } else { "입금 기록" };
    let mut amount = use_signal(String::new);
    let amount_v = amount.read().clone();
    let parsed = parse_won_input(&amount_v).filter(|a| *a >= 1);
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };
    // 제출 — 클로저가 상태를 소유하지 않게 모듈 함수로(Enter·버튼 2경로).
    let apply = move |ui: &mut UiState, amt: i64, neg: bool, id: SavingGoalId| {
        let delta = if neg { -amt } else { amt };
        if dispatch_write(ui, AppCommand::LifeAddSavingAmount { id, delta }) {
            ui.life_pop.set(None);
        }
    };

    rsx! {
        LifePopCard { title: "{title}", dot: "life-sec-dot occ", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-saving-amt-form",
            input {
                class: "life-input narrow",
                r#type: "text",
                inputmode: "numeric",
                autofocus: true,
                placeholder: "금액",
                aria_label: if neg { "출금 금액" } else { "입금 금액" },
                title: if neg {
                    "빼는 금액(원). 현재 금액이 0 아래로는 내려가지 않는다"
                } else {
                    "넣는 금액(원)"
                },
                "data-testid": "life-saving-amt-input",
                value: "{amount_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| amount.set(format_won_input(&e.value())),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter {
                        if let Some(amt) = parsed {
                            apply(&mut ui, amt, neg, id);
                        }
                    }
                },
            }
            }
            div { class: "life-pop-foot",
                button { class: "btn", onclick: move |_| ui.life_pop.set(None), "취소" }
                button {
                    class: "btn primary",
                    disabled: parsed.is_none(),
                    onclick: move |_| {
                        if let Some(amt) = parsed {
                            apply(&mut ui, amt, neg, id);
                        }
                    },
                    "기록"
                }
            }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct SavingContribFormProps {
    goal: SavingGoal,
    today: NaiveDate,
}

/// 저축 납입 팝오버(앵커 = 납입 버튼) — 입금/출금 세그(출금 = 음수 amount) +
/// 금액(≥1) + 기여일(기본 오늘, 소급 기입 허용). `LifeAddSavingContribution`
/// 경유 — 클램프(과출금 0)·로그 append는 유스케이스 기존 계약이다. 기존 +/−
/// 버튼(즉시 델타 폼)과 별개 경로로 남는다.
fn SavingContribForm(props: SavingContribFormProps) -> Element {
    let mut ui = use_context::<UiState>();
    let SavingContribFormProps { goal, today } = props;
    let id = goal.id;
    let today_s = today.format("%Y-%m-%d").to_string();
    let mut amount = use_signal(String::new);
    let mut on_date = use_signal(move || today_s.clone());
    let mut neg = use_signal(|| false);
    let amount_v = amount.read().clone();
    let date_v = on_date.read().clone();
    let is_neg = *neg.read();
    let parsed = parse_won_input(&amount_v).filter(|a| *a >= 1);
    let date_d = NaiveDate::parse_from_str(date_v.trim(), "%Y-%m-%d").ok();
    let valid = parsed.is_some() && date_d.is_some();
    let guard = move |ui: &mut UiState| {
        ui.set_input_focused(true);
    };
    let blur = move |ui: &mut UiState| {
        ui.set_input_focused(false);
        ui.set_composing(false);
    };
    // 제출 — 클로저가 상태를 소유하지 않게 모듈 경유(Enter·버튼 2경로).
    // 캡처는 Copy 값(parsed·date_d·is_neg·id)뿐이라 mut 불요.
    let submit = move |ui: &mut UiState| {
        let (Some(amt), Some(d)) = (parsed, date_d) else { return };
        let signed = if is_neg { -amt } else { amt };
        if dispatch_write(
            ui,
            AppCommand::LifeAddSavingContribution { saving_id: id, amount: signed, on_date: d },
        ) {
            ui.notice.set(Some("납입을 기록했습니다.".to_string()));
            ui.life_pop.set(None);
        }
    };

    rsx! {
        LifePopCard { title: "납입 기록", dot: "life-sec-dot occ", wide: false,
        div { class: "life-add-form pop", "data-testid": "life-saving-contrib-form",
            // 입금/출금 세그 — occasion 수수 세그와 같은 부품(기본 입금).
            div { class: "life-seg", "data-testid": "life-saving-contrib-dir",
                button {
                    class: if is_neg { "life-seg-btn" } else { "life-seg-btn on" },
                    title: "넣는 금액(원)",
                    onclick: move |_| neg.set(false),
                    "입금"
                }
                button {
                    class: if is_neg { "life-seg-btn on" } else { "life-seg-btn" },
                    title: "빼는 금액(원) — 현재 금액이 0 아래로는 내려가지 않는다",
                    onclick: move |_| neg.set(true),
                    "출금"
                }
            }
            input {
                class: "life-input narrow",
                r#type: "text",
                inputmode: "numeric",
                autofocus: true,
                placeholder: "금액",
                aria_label: if is_neg { "출금 금액" } else { "입금 금액" },
                title: "납입 금액(원). 출금은 현재액에서 빼고 로그는 음수로 남는다",
                "data-testid": "life-saving-contrib-amount",
                value: "{amount_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| amount.set(format_won_input(&e.value())),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            input {
                class: "life-input life-date",
                r#type: "date",
                aria_label: "기여일",
                title: "납입 날짜, 기본 오늘 · 예상 완료일 계산에 쓰인다",
                "data-testid": "life-saving-contrib-date",
                value: "{date_v}",
                onfocus: move |_| guard(&mut ui),
                onblur: move |_| blur(&mut ui),
                oninput: move |e| on_date.set(e.value()),
                onkeydown: move |e| {
                    if e.key() == Key::Escape {
                        e.stop_propagation();
                        ui.life_pop.set(None);
                        ui.set_input_focused(false);
                    } else if e.key() == Key::Enter {
                        submit(&mut ui);
                    }
                },
            }
            }
            div { class: "life-pop-foot",
                button { class: "btn", onclick: move |_| ui.life_pop.set(None), "취소" }
                button {
                    class: "btn primary",
                    disabled: !valid,
                    onclick: move |_| submit(&mut ui),
                    "기록"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{format_won_input, parse_amount, parse_won_input};

    #[test]
    fn 빈_입력은_포맷도_빈_문자열이고_파싱은_없다() {
        assert_eq!(format_won_input(""), "");
        assert_eq!(parse_won_input(""), None);
        // 공백뿐 입력도 같은 취급 — 입력 중 자연 섞임을 벗긴 뒤 숫자열이 없다.
        assert_eq!(format_won_input("   "), "");
        assert_eq!(parse_won_input("   "), None);
    }

    #[test]
    fn 순수_숫자는_3자리마다_콤마가_붙는다() {
        assert_eq!(format_won_input("0"), "0");
        assert_eq!(format_won_input("14900"), "14,900");
        assert_eq!(format_won_input("12345678"), "12,345,678");
        assert_eq!(parse_won_input("14,900"), Some(14_900));
    }

    #[test]
    fn 이미_콤마_있는_입력은_재포맷해도_동일하다() {
        // 라이브 포맷이 매 입력마다 다시 돌므로 멱등이어야 한다.
        assert_eq!(format_won_input("1,234"), "1,234");
        assert_eq!(format_won_input("12,345,678"), "12,345,678");
        assert_eq!(format_won_input(format_won_input("1234567").as_str()), "1,234,567");
    }

    #[test]
    fn 콤마와_공백이_섞여도_숫자만_추출해_다시_그룹한다() {
        assert_eq!(format_won_input("1 234"), "1,234");
        assert_eq!(format_won_input(" 12, 345 "), "12,345");
        assert_eq!(parse_won_input(" 12, 345 "), Some(12_345));
    }

    #[test]
    fn 비숫자는_전부_벗겨_숫자열만_남긴다() {
        // 붙여넣기 방어 — "12a3"는 거절이 아니라 정규화다.
        assert_eq!(format_won_input("12a3"), "123");
        assert_eq!(format_won_input("abc"), "");
        assert_eq!(parse_won_input("abc"), None);
        // 음수 기호도 금액 필드(0 이상 전제)라 버린다 — 기존 `>= 0`·`>= 1`
        // 필터와 함께 부호 입력은 성립하지 않는다.
        assert_eq!(format_won_input("-500"), "500");
        assert_eq!(parse_won_input("-500"), Some(500));
    }

    #[test]
    fn 열자리_이상도_그룹하며_선행_0은_입력을_존중한다() {
        assert_eq!(format_won_input("1234567890"), "1,234,567,890");
        assert_eq!(format_won_input("007"), "007");
        assert_eq!(format_won_input("0012"), "0,012");
        assert_eq!(parse_won_input("007"), Some(7));
        assert_eq!(parse_won_input("0,012"), Some(12));
    }

    #[test]
    fn i64_초과_입력은_표시는_유지하고_파싱만_거절한다() {
        let raw = "9223372036854775808"; // i64::MAX + 1
        assert_eq!(format_won_input(raw), "9,223,372,036,854,775,808");
        assert_eq!(parse_won_input(raw), None);
        assert_eq!(parse_won_input("9,223,372,036,854,775,807"), Some(i64::MAX));
    }

    #[test]
    fn parse_amount는_빈_칸을_금액_없음으로_받고_나머지는_단일_파서에_맡긴다() {
        // 기존 계약 유지 — 빈 칸 Some(None)·유효 Some(Some)·거부 None.
        // (포맷 상태에 부호가 남을 수 없어 음수 문자열도 숫자열로 정규된다.)
        assert_eq!(parse_amount(""), Some(None));
        assert_eq!(parse_amount("1,000"), Some(Some(1_000)));
        assert_eq!(parse_amount("0"), Some(Some(0)));
        assert_eq!(parse_amount("abc"), None);
    }
}
