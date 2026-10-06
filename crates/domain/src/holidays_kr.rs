//! 대한민국 법정 공휴일(「관공서의 공휴일에 관한 규정」) — 음력 기반 설·추석·
//! 부처님오신날과 대체공휴일 규칙까지 순수 계산한다. 선거일·임시공휴일은
//! 정부 고시 사항이라 제외한다(provider 구독 ICS로 보충).
//!
//! 대체공휴일 규칙:
//! - 설·추석 연휴(2014~): 연휴 중 일요일 또는 다른 공휴일과 겹치면 연휴 다음
//!   첫 비공휴일 평일 1일.
//! - 어린이날(2014~), 광복절·개천절·한글날(2021~), 삼일절(2022~),
//!   부처님오신날·성탄절(2023~): 토·일요일 또는 다른 공휴일과 겹치면 다음
//!   첫 비공휴일 평일 1일.

use chrono::{Datelike, Duration, NaiveDate, Weekday};

use crate::lunar::from_lunar;

/// 공휴일 한 건.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holiday {
    pub date: NaiveDate,
    pub name: &'static str,
    /// 대체공휴일 여부.
    pub substitute: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Sub {
    /// 대체 없음.
    None,
    /// 설·추석 — 일요일·중복만.
    Lunar,
    /// 토·일·중복.
    Weekend,
}

fn is_weekend(d: NaiveDate) -> bool {
    matches!(d.weekday(), Weekday::Sat | Weekday::Sun)
}

/// 연도의 공휴일(날짜순). 음력 표 범위 밖 연도는 양력 공휴일만.
pub fn korean_holidays(year: i32) -> Vec<Holiday> {
    let ymd = |m, d| NaiveDate::from_ymd_opt(year, m, d);
    // (그룹 날짜들, 이름, 대체 규칙)
    let mut groups: Vec<(Vec<NaiveDate>, &'static str, Sub)> = Vec::new();
    let w = |since: i32| if year >= since { Sub::Weekend } else { Sub::None };
    let lunar_sub = if year >= 2014 { Sub::Lunar } else { Sub::None };

    groups.push((ymd(1, 1).into_iter().collect(), "신정", Sub::None));
    if let Some(s) = from_lunar(year, 1, 1, false) {
        let days = vec![s - Duration::days(1), s, s + Duration::days(1)];
        groups.push((days, "설날", lunar_sub));
    }
    groups.push((ymd(3, 1).into_iter().collect(), "삼일절", w(2022)));
    if let Some(b) = from_lunar(year, 4, 8, false) {
        groups.push((vec![b], "부처님오신날", w(2023)));
    }
    groups.push((ymd(5, 5).into_iter().collect(), "어린이날", w(2014)));
    groups.push((ymd(6, 6).into_iter().collect(), "현충일", Sub::None));
    groups.push((ymd(8, 15).into_iter().collect(), "광복절", w(2021)));
    if let Some(c) = from_lunar(year, 8, 15, false) {
        let days = vec![c - Duration::days(1), c, c + Duration::days(1)];
        groups.push((days, "추석", lunar_sub));
    }
    groups.push((ymd(10, 3).into_iter().collect(), "개천절", w(2021)));
    if year >= 2013 || year <= 1990 {
        // 한글날: 1991~2012 공휴일 제외 기간.
        groups.push((ymd(10, 9).into_iter().collect(), "한글날", w(2021)));
    }
    groups.push((ymd(12, 25).into_iter().collect(), "성탄절", w(2023)));

    let mut out: Vec<Holiday> = groups
        .iter()
        .flat_map(|(days, name, _)| {
            days.iter().map(move |d| Holiday { date: *d, name, substitute: false })
        })
        .collect();

    let count_on = |out: &[Holiday], d: NaiveDate| out.iter().filter(|h| h.date == d).count();
    // 대체일 산정 — 날짜순 그룹 처리, 같은 날 중복은 한 번만.
    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by_key(|&i| groups[i].0.first().copied());
    let mut handled_dates: Vec<NaiveDate> = Vec::new();
    for i in order {
        let (days, name, rule) = &groups[i];
        if *rule == Sub::None || days.is_empty() {
            continue;
        }
        let triggers = days.iter().any(|d| {
            let weekend_hit = match rule {
                Sub::Lunar => d.weekday() == Weekday::Sun,
                _ => is_weekend(*d),
            };
            let overlap = count_on(&out, *d) > 1 && !handled_dates.contains(d);
            weekend_hit || overlap
        });
        if !triggers {
            continue;
        }
        for d in days {
            if count_on(&out, *d) > 1 {
                handled_dates.push(*d);
            }
        }
        let mut s = *days.last().unwrap() + Duration::days(1);
        while is_weekend(s) || count_on(&out, s) > 0 {
            s += Duration::days(1);
        }
        out.push(Holiday { date: s, name, substitute: true });
    }
    out.sort_by_key(|h| h.date);
    out
}

/// 그 날의 공휴일 이름(대체는 "대체공휴일"). 여러 개면 " · "로 연결.
pub fn holiday_label(date: NaiveDate, holidays: &[Holiday]) -> Option<String> {
    let names: Vec<&str> = holidays
        .iter()
        .filter(|h| h.date == date)
        .map(|h| if h.substitute { "대체공휴일" } else { h.name })
        .collect();
    (!names.is_empty()).then(|| names.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    fn dates(y: i32) -> Vec<(NaiveDate, bool)> {
        korean_holidays(y).iter().map(|h| (h.date, h.substitute)).collect()
    }

    #[test]
    fn holidays_2025() {
        let h = korean_holidays(2025);
        let subs: Vec<NaiveDate> = h.iter().filter(|x| x.substitute).map(|x| x.date).collect();
        // 3/1 토 → 3/3, 5/5 어린이날=부처님오신날 중복 → 5/6, 추석 10/5 일 → 10/8.
        assert_eq!(subs, vec![d(2025, 3, 3), d(2025, 5, 6), d(2025, 10, 8)]);
        assert!(h.iter().any(|x| x.date == d(2025, 1, 28) && x.name == "설날"));
        assert!(h.iter().any(|x| x.date == d(2025, 10, 6) && x.name == "추석"));
        assert_eq!(holiday_label(d(2025, 5, 5), &h).as_deref(), Some("부처님오신날 · 어린이날"));
        assert_eq!(holiday_label(d(2025, 5, 6), &h).as_deref(), Some("대체공휴일"));
    }

    #[test]
    fn holidays_2026() {
        let subs: Vec<NaiveDate> =
            dates(2026).into_iter().filter(|x| x.1).map(|x| x.0).collect();
        // 3/1 일 → 3/2, 부처님오신날 5/24 일 → 5/25, 8/15 토 → 8/17, 10/3 토 → 10/5.
        assert_eq!(subs, vec![d(2026, 3, 2), d(2026, 5, 25), d(2026, 8, 17), d(2026, 10, 5)]);
        let h = korean_holidays(2026);
        assert!(h.iter().any(|x| x.date == d(2026, 2, 16) && x.name == "설날"));
        assert!(h.iter().any(|x| x.date == d(2026, 9, 26) && x.name == "추석"));
    }

    #[test]
    fn holidays_2024() {
        let subs: Vec<NaiveDate> =
            dates(2024).into_iter().filter(|x| x.1).map(|x| x.0).collect();
        // 설 2/10 일 → 2/12, 어린이날 5/5 일 → 5/6.
        assert_eq!(subs, vec![d(2024, 2, 12), d(2024, 5, 6)]);
    }

    #[test]
    fn no_substitutes_before_rules() {
        assert!(dates(2010).iter().all(|x| !x.1));
        assert!(korean_holidays(2010).iter().all(|h| h.name != "한글날"));
    }
}
