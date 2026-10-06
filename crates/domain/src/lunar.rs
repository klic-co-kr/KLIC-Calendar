//! 한국 음력(시헌력 규칙·KST)과 24절기 — 순수 표 조회.
//!
//! 표 [`crate::lunar_data`]는 `tools/lunar-gen/gen.py`가 PyEphem 천문 계산으로
//! 만들고 KASI 역서 기반 표(korean-lunar-calendar)와 1912~2049년 월 초하루
//! 1706건 교차 검사에서 불일치 0건이다. 한국 표준시로 날짜를 자르므로 중국
//! 음력과 다른 해가 있다(예: 2027 설 — 한국 2/7, 중국 2/6).
//!
//! 지원 범위: 음력 1912년 정월 ~ 2100년 말(EC-LG-01 연도 상한). 범위 밖은 `None`.

use chrono::{Datelike, NaiveDate};

use crate::lunar_data::{FIRST_YEAR, LAST_YEAR, LUNAR_YEARS, SOLAR_TERM_DAYS};

/// 음력 날짜. `leap`=윤달.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LunarDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub leap: bool,
}

impl LunarDate {
    /// 짧은 표기 — 초하루는 `"8.1"`/`"윤6.1"`, 그 외 일자만(`"15"`).
    pub fn short_label(&self) -> String {
        if self.day == 1 {
            format!("{}{}.1", if self.leap { "윤" } else { "" }, self.month)
        } else {
            self.day.to_string()
        }
    }

    /// 전체 표기 — `"음력 2025년 윤6월 1일"`.
    pub fn full_label(&self) -> String {
        format!(
            "음력 {}년 {}{}월 {}일",
            self.year,
            if self.leap { "윤" } else { "" },
            self.month,
            self.day
        )
    }
}

/// 연도 레코드 해석.
struct YearInfo {
    new_year: NaiveDate,
    /// 윤달 번호(0=없음).
    leap: u8,
    bits: u32,
}

impl YearInfo {
    fn get(year: i32) -> Option<Self> {
        if !(FIRST_YEAR..=LAST_YEAR).contains(&year) {
            return None;
        }
        let bits = LUNAR_YEARS[(year - FIRST_YEAR) as usize];
        let off = (bits >> 17) & 0x7f;
        let new_year = NaiveDate::from_ymd_opt(year, 1, 1)? + chrono::Duration::days(off as i64);
        Some(Self { new_year, leap: ((bits >> 13) & 0xf) as u8, bits })
    }

    fn month_count(&self) -> usize {
        if self.leap > 0 {
            13
        } else {
            12
        }
    }

    fn month_len(&self, idx: usize) -> u8 {
        if self.bits & (1 << idx) != 0 {
            30
        } else {
            29
        }
    }

    /// 인덱스 → (월 번호, 윤달 여부).
    fn label(&self, idx: usize) -> (u8, bool) {
        let l = self.leap as usize;
        if l == 0 || idx < l {
            (idx as u8 + 1, false)
        } else if idx == l {
            (self.leap, true)
        } else {
            (idx as u8, false)
        }
    }

    /// (월 번호, 윤달) → 인덱스.
    fn index(&self, month: u8, leap: bool) -> Option<usize> {
        if !(1..=12).contains(&month) {
            return None;
        }
        if leap {
            return (self.leap == month).then_some(month as usize);
        }
        let l = self.leap;
        Some(if l > 0 && month > l { month as usize } else { month as usize - 1 })
    }
}

/// 양력 → 음력. 범위 밖은 `None`.
pub fn to_lunar(date: NaiveDate) -> Option<LunarDate> {
    let mut year = date.year();
    let mut info = YearInfo::get(year)?;
    if date < info.new_year {
        year -= 1;
        info = YearInfo::get(year)?;
    }
    let mut offset = (date - info.new_year).num_days();
    for idx in 0..info.month_count() {
        let len = info.month_len(idx) as i64;
        if offset < len {
            let (month, leap) = info.label(idx);
            return Some(LunarDate { year, month, day: offset as u8 + 1, leap });
        }
        offset -= len;
    }
    None // LAST_YEAR 말일 이후(다음 해 표 없음)
}

/// 음력 → 양력. 해당 달에 없는 날(29일 달의 30일)·없는 윤달은 `None`.
pub fn from_lunar(year: i32, month: u8, day: u8, leap: bool) -> Option<NaiveDate> {
    let info = YearInfo::get(year)?;
    let idx = info.index(month, leap)?;
    if day == 0 || day > info.month_len(idx) {
        return None;
    }
    let before: i64 = (0..idx).map(|i| info.month_len(i) as i64).sum();
    Some(info.new_year + chrono::Duration::days(before + day as i64 - 1))
}

/// 음력 기념일(생일·제사) 해석 — 그해 달이 29일이면 30일을 29일로, 윤달
/// 기념일은 그해 윤달이 없으면 평달로 대체한다(관행).
pub fn from_lunar_anniversary(year: i32, month: u8, day: u8, leap: bool) -> Option<NaiveDate> {
    let info = YearInfo::get(year)?;
    let leap = leap && info.leap == month;
    let idx = info.index(month, leap)?;
    let day = day.min(info.month_len(idx));
    from_lunar(year, month, day, leap)
}

/// 24절기 이름(소한부터 양력 순서).
pub const SOLAR_TERM_NAMES: [&str; 24] = [
    "소한", "대한", "입춘", "우수", "경칩", "춘분", "청명", "곡우", "입하", "소만", "망종", "하지",
    "소서", "대서", "입추", "처서", "백로", "추분", "한로", "상강", "입동", "소설", "대설", "동지",
];

/// 24절기 하나. `index` 0=소한 … 23=동지.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SolarTerm {
    pub index: u8,
    pub date: NaiveDate,
}

impl SolarTerm {
    pub fn name(&self) -> &'static str {
        SOLAR_TERM_NAMES[self.index as usize]
    }
}

/// 양력 연도의 24절기(KST 날짜). 범위 밖은 빈 벡터.
pub fn solar_terms(year: i32) -> Vec<SolarTerm> {
    if !(FIRST_YEAR..=LAST_YEAR).contains(&year) {
        return Vec::new();
    }
    let days = &SOLAR_TERM_DAYS[(year - FIRST_YEAR) as usize];
    days.iter()
        .enumerate()
        .filter_map(|(i, d)| {
            NaiveDate::from_ymd_opt(year, i as u32 / 2 + 1, *d as u32)
                .map(|date| SolarTerm { index: i as u8, date })
        })
        .collect()
}

/// 그 날이 절기일이면 반환.
pub fn solar_term_on(date: NaiveDate) -> Option<SolarTerm> {
    if !(FIRST_YEAR..=LAST_YEAR).contains(&date.year()) {
        return None;
    }
    let m0 = date.month0() as usize;
    let days = &SOLAR_TERM_DAYS[(date.year() - FIRST_YEAR) as usize];
    (0..2).map(|k| m0 * 2 + k).find(|&i| days[i] as u32 == date.day()).map(|i| SolarTerm {
        index: i as u8,
        date,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }
    fn l(year: i32, month: u8, day: u8, leap: bool) -> LunarDate {
        LunarDate { year, month, day, leap }
    }

    #[test]
    fn seollal_and_chuseok_known_dates() {
        // 한국천문연구원 역서 공표값.
        assert_eq!(to_lunar(d(2024, 2, 10)), Some(l(2024, 1, 1, false)));
        assert_eq!(to_lunar(d(2025, 1, 29)), Some(l(2025, 1, 1, false)));
        assert_eq!(to_lunar(d(2026, 2, 17)), Some(l(2026, 1, 1, false)));
        assert_eq!(to_lunar(d(2024, 9, 17)), Some(l(2024, 8, 15, false)));
        assert_eq!(to_lunar(d(2025, 10, 6)), Some(l(2025, 8, 15, false)));
        assert_eq!(to_lunar(d(2026, 9, 25)), Some(l(2026, 8, 15, false)));
    }

    #[test]
    fn korea_differs_from_china_2027() {
        // 중국 춘절 2027-02-06, 한국 설 2027-02-07 (KST 자정 경계).
        assert_eq!(to_lunar(d(2027, 2, 7)), Some(l(2027, 1, 1, false)));
        assert_eq!(to_lunar(d(2027, 2, 6)).map(|x| x.year), Some(2026));
    }

    #[test]
    fn leap_months() {
        // 2023 윤2월(3/22 시작), 2025 윤6월(7/25 시작), 2020 윤4월(5/23 시작).
        assert_eq!(to_lunar(d(2023, 3, 22)), Some(l(2023, 2, 1, true)));
        assert_eq!(to_lunar(d(2025, 7, 25)), Some(l(2025, 6, 1, true)));
        assert_eq!(to_lunar(d(2020, 5, 23)), Some(l(2020, 4, 1, true)));
        assert_eq!(to_lunar(d(2025, 8, 23)), Some(l(2025, 7, 1, false)));
        assert_eq!(l(2025, 6, 1, true).short_label(), "윤6.1");
        assert_eq!(l(2025, 6, 1, true).full_label(), "음력 2025년 윤6월 1일");
    }

    #[test]
    fn roundtrip_every_day_in_range() {
        let mut cur = from_lunar(1912, 1, 1, false).unwrap();
        let end = d(2100, 12, 31);
        let mut prev: Option<LunarDate> = None;
        while cur <= end {
            let Some(ld) = to_lunar(cur) else { break };
            assert_eq!(from_lunar(ld.year, ld.month, ld.day, ld.leap), Some(cur), "{cur}");
            if let Some(p) = prev {
                // 날짜 연속성: 다음 날은 day+1 이거나 새 달의 1일.
                assert!(ld.day == p.day + 1 || ld.day == 1, "{cur} {p:?} {ld:?}");
            }
            prev = Some(ld);
            cur = cur.succ_opt().unwrap();
        }
        assert!(cur > d(2100, 12, 31) || to_lunar(cur).is_none());
    }

    #[test]
    fn out_of_range_is_none() {
        assert_eq!(to_lunar(d(1911, 6, 1)), None);
        assert_eq!(to_lunar(d(2102, 1, 1)), None);
        assert_eq!(from_lunar(2101, 1, 1, false), None);
        assert!(solar_terms(1800).is_empty());
    }

    #[test]
    fn invalid_lunar_inputs() {
        assert_eq!(from_lunar(2024, 2, 1, true), None); // 2024 윤달 없음
        assert_eq!(from_lunar(2024, 13, 1, false), None);
        assert_eq!(from_lunar(2024, 1, 0, false), None);
    }

    #[test]
    fn anniversary_clamps_day_30_and_missing_leap() {
        // 음력 2024년 12월은 29일 달 → 30일 기념일은 29일로.
        let info = YearInfo::get(2024).unwrap();
        let idx = info.index(12, false).unwrap();
        if info.month_len(idx) == 29 {
            assert_eq!(from_lunar(2024, 12, 30, false), None);
            assert_eq!(
                from_lunar_anniversary(2024, 12, 30, false),
                from_lunar(2024, 12, 29, false)
            );
        }
        // 윤달 기념일, 그해 윤달 없음 → 평달.
        assert_eq!(from_lunar_anniversary(2024, 6, 1, true), from_lunar(2024, 6, 1, false));
    }

    #[test]
    fn solar_terms_known_dates() {
        // KASI 2025·2026 절기표.
        let t25 = solar_terms(2025);
        assert_eq!(t25.len(), 24);
        assert_eq!(t25[2].name(), "입춘");
        assert_eq!(t25[2].date, d(2025, 2, 3));
        assert_eq!(t25[11].date, d(2025, 6, 21)); // 하지
        assert_eq!(t25[23].date, d(2025, 12, 21)); // 동지
        assert_eq!(solar_term_on(d(2026, 2, 4)).map(|t| t.name()), Some("입춘"));
        assert_eq!(solar_term_on(d(2026, 3, 20)).map(|t| t.name()), Some("춘분"));
        assert_eq!(solar_term_on(d(2026, 3, 21)), None);
        assert_eq!(solar_term_on(d(2024, 12, 21)).map(|t| t.name()), Some("동지"));
    }
}
