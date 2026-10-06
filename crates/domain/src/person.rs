//! 인간관계 체크인(Person·Checkin) 모델 (스펙 2026-10-04 §3).
//!
//! 체크인은 append-only 로그 — 마지막 날짜만 파생해 쓰고 고칠 수 없다.
//! 되돌리기는 마지막 1건 삭제(앱 커맨드)로만.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use crate::id::{PersonDateId, PersonId};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: PersonId,
    pub name: String,
    /// 가족/친구/직장/기타 — 자유 텍스트.
    pub relation: String,
    /// 연락 주기(일). 프리셋 7/14/30/90 + 직접 입력.
    pub cycle_days: u32,
    pub memo: Option<String>,
    pub archived: bool,
    /// 생일(선택, v14) — 미입력은 None. D-day 파생은 viewmodel 몫이라 여기엔
    /// 없다. 구버전 스냅샷(필드 없는 JSON)도 None으로 읽는다(serde default).
    #[serde(default)]
    pub birthday: Option<NaiveDate>,
    /// 즐겨찾기(v16) — 목록 상단 고정 등 표기 몫은 UI다. 기본 false이고
    /// 구버전 스냅샷도 false로 읽는다(serde default).
    #[serde(default)]
    pub favorite: bool,
}

/// 인물 추가 기념일(v16 `person_dates`) — 생일 외 연 반복 기념일(결혼기념일·
/// 만난날·입사일 등) 한 줄. `kind`는 자유 텍스트("결혼기념일" 등)다. 날짜의
/// 연·월·일만 쓰고 연 반복 회차 파생은 viewmodel 몫이라 여기엔 없다
/// ([`next_birthday`]와 같은 분리).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonDate {
    pub id: PersonDateId,
    pub person_id: PersonId,
    /// 기념일 종류 — 자유 텍스트(예: "결혼기념일").
    pub kind: String,
    /// 기념일 — 연·월·일만 사용한다(연 반복 계산은 viewmodel 몫).
    pub date: NaiveDate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkin {
    pub id: String,
    pub person_id: PersonId,
    pub checked_on: NaiveDate,
    /// "통화"·"만남" 등 짧은 기록.
    pub memo: Option<String>,
}

/// 마지막 체크인 이후 경과일. 기록 없으면 None.
pub fn elapsed_days(last: Option<NaiveDate>, today: NaiveDate) -> Option<u32> {
    last.map(|d| (today - d).num_days().max(0) as u32)
}

/// 연체 — 경과일 > 주기(엄격). 기록 없으면 항상 연체.
pub fn is_overdue(cycle_days: u32, last: Option<NaiveDate>, today: NaiveDate) -> bool {
    match elapsed_days(last, today) {
        Some(e) => e > cycle_days,
        None => true,
    }
}

/// 연 반복 다음 회차 — `date`의 (월, 일)을 올해에 놓고 지났으면 내년으로
/// 넘긴다. 결과는 항상 `today` 이상이다(당일 회차는 당일 — 과거 회차로 가지
/// 않는다). 2/29는 대상 연도가 평년이면 2/28로 클램프한다(구독 앵커 월말
/// 클램프 [`crate::subscription::add_months`]와 같은 규약) — 대상 연도가
/// 윤년이면 2/29 그대로다. 생일과 추가 기념일(결혼기념일 등)이 같은 연
/// 반복 규칙을 쓰도록 하는 일반형이고, [`next_birthday`]는 이 위의 얇은
/// 별칭이다.
pub fn next_annual(date: NaiveDate, today: NaiveDate) -> NaiveDate {
    let annual = |y: i32| {
        // 클램프 기준은 대상 "자신의 달"의 길이다 — 2월 길이를 전 달에
        // 적용하면 29/30/31일 회차가 전부 잘린다. 잘리는 실제 케이스는
        // 2/29 × 평년 대상 연도뿐이다(add_months 월말 클램프와 같은 규약).
        let last = NaiveDate::from_ymd_opt(y, date.month(), 1)
            .expect("월 초는 항상 존재")
            .num_days_in_month() as u32;
        NaiveDate::from_ymd_opt(y, date.month(), date.day().min(last))
            .expect("대상 연도의 회차는 클램프 후 유효")
    };
    let this_year = annual(today.year());
    if this_year >= today { this_year } else { annual(today.year() + 1) }
}

/// 다음 생일 — 생일의 (월, 일)을 올해에 놓고 지났으면 내년으로 넘긴다.
/// 결과는 항상 `today` 이상이다(당일 생일은 당일 — 과거 회차로 가지 않는다).
/// 2/29 생일은 대상 연도가 평년이면 2/28로 클램프한다 — 규칙의 단일 출처는
/// [`next_annual`]이고 생일은 그 별칭이다.
pub fn next_birthday(birthday: NaiveDate, today: NaiveDate) -> NaiveDate {
    next_annual(birthday, today)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 경과일은_마지막_체크인_기준_당일이_0이다() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 4).unwrap();
        assert_eq!(elapsed_days(None, today), None, "체크인 없음");
        assert_eq!(elapsed_days(Some(today), today), Some(0));
        assert_eq!(elapsed_days(Some(NaiveDate::from_ymd_opt(2026, 9, 27).unwrap()), today), Some(7));
    }

    #[test]
    fn 연체는_주기_초과_엄격_비교다() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 4).unwrap();
        let d7 = NaiveDate::from_ymd_opt(2026, 9, 27).unwrap();
        assert!(!is_overdue(7, Some(d7), today), "7일 주기 7일 경과 = 미연체");
        assert!(is_overdue(7, Some(NaiveDate::from_ymd_opt(2026, 9, 26).unwrap()), today));
        assert!(is_overdue(7, None, today), "기록 없으면 연체");
    }

    #[test]
    fn 연_반복_다음_회차는_올해_또는_내년이다() {
        // next_annual — next_birthday의 일반형(추가 기념일용). 당일·직전·
        // 연말 경계를 포함한다.
        let d = |y: i32, m: u32, dd: u32| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let a = d(2015, 5, 5);
        assert_eq!(next_annual(a, d(2026, 5, 5)), d(2026, 5, 5), "당일 회차는 당일 — today 이상");
        assert_eq!(next_annual(a, d(2026, 5, 4)), d(2026, 5, 5), "직전은 올해 회차");
        assert_eq!(next_annual(a, d(2026, 5, 6)), d(2027, 5, 5), "당일 지나자마자 내년");
        // 연말 경계 — 아직 안 온 연말 회차와 지나간 연초 회차.
        let nye = d(2000, 12, 31);
        assert_eq!(next_annual(nye, d(2026, 1, 1)), d(2026, 12, 31), "연말 회차는 올해");
        let newyear = d(2000, 1, 1);
        assert_eq!(next_annual(newyear, d(2026, 12, 31)), d(2027, 1, 1), "연말 기준 연초 회차는 내년");
        assert_eq!(next_annual(newyear, d(2026, 1, 1)), d(2026, 1, 1), "연초 당일");
    }

    #[test]
    fn 연_반복_다음_회차의_2_29는_대상_연도가_평년이면_2월28일이다() {
        let d = |y: i32, m: u32, dd: u32| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let leap = d(2024, 2, 29);
        assert_eq!(next_annual(leap, d(2026, 10, 5)), d(2027, 2, 28), "2027 평년 — 2/28 클램프");
        assert_eq!(next_annual(leap, d(2028, 1, 1)), d(2028, 2, 29), "대상 연도 윤년 — 2/29 그대로");
        assert_eq!(next_annual(leap, d(2026, 2, 28)), d(2026, 2, 28), "평년 대체일 당일도 회차다");
        // 클램프 기준은 대상 "자신의 달"의 길이다 — 31일 달 말일은 유지된다.
        assert_eq!(next_annual(d(1990, 3, 31), d(2026, 1, 1)), d(2026, 3, 31), "3/31은 31일 유지");
    }

    #[test]
    fn 다음_생일은_올해_또는_내년이다() {
        let d = |y: i32, m: u32, dd: u32| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let b = d(1960, 5, 5);
        assert_eq!(next_birthday(b, d(2026, 10, 4)), d(2027, 5, 5), "올해 생일 지남 → 내년");
        assert_eq!(next_birthday(b, d(2026, 3, 1)), d(2026, 5, 5), "올해 생일 전 → 올해");
        assert_eq!(
            next_birthday(b, d(2026, 5, 5)),
            d(2026, 5, 5),
            "당일 생일은 오늘 — 결과는 항상 today 이상"
        );
        assert_eq!(next_birthday(b, d(2026, 5, 6)), d(2027, 5, 5), "당일 지나자마자 내년");
    }

    #[test]
    fn 윤년_생일은_대상_연도가_평년이면_2월28일이다() {
        let d = |y: i32, m: u32, dd: u32| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        let leap = d(2024, 2, 29);
        assert_eq!(
            next_birthday(leap, d(2026, 10, 5)),
            d(2027, 2, 28),
            "스펙 예 — 2026년 회차는 지났고 2027년은 평년이라 2/28"
        );
        assert_eq!(
            next_birthday(leap, d(2028, 1, 1)),
            d(2028, 2, 29),
            "대상 연도가 윤년이면 2/29 그대로"
        );
        assert_eq!(
            next_birthday(leap, d(2026, 2, 28)),
            d(2026, 2, 28),
            "평년 대체일 당일도 생일로 친다"
        );
    }

    #[test]
    fn 다음_생일은_생일_달의_말일을_유지한다() {
        let d = |y: i32, m: u32, dd: u32| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        // 클램프 기준은 생일 "자신의 달" 길이여야 한다 — 2월 길이를 전 달에
        // 적용하면 29/30/31일 생일이 전부 잘린다(회귀: 3/31 → 3/28 버그).
        assert_eq!(next_birthday(d(1990, 3, 31), d(2026, 1, 1)), d(2026, 3, 31), "3/31 생일은 31일 유지");
        assert_eq!(next_birthday(d(1990, 1, 31), d(2026, 1, 1)), d(2026, 1, 31), "1/31 생일 당일");
        assert_eq!(next_birthday(d(1990, 1, 31), d(2026, 2, 1)), d(2027, 1, 31), "1/31 생일 내년도 31일");
        assert_eq!(next_birthday(d(1990, 12, 31), d(2026, 1, 1)), d(2026, 12, 31), "12/31 생일");
        assert_eq!(next_birthday(d(1990, 4, 30), d(2026, 5, 1)), d(2027, 4, 30), "30일 생일 내년");
    }

    #[test]
    fn 생일은_없어도_직렬화를_통과한다() {
        // v14 birthday 필드 — 구버전 스냅샷(필드 없는 JSON)도 None으로 읽는다.
        let p = Person {
            id: crate::PersonId::generate(),
            name: "엄마".into(),
            relation: "가족".into(),
            cycle_days: 7,
            memo: None,
            archived: false,
            birthday: Some(NaiveDate::from_ymd_opt(1960, 5, 5).unwrap()),
            favorite: false,
        };
        let json = serde_json::to_value(&p).unwrap();
        assert_eq!(json["birthday"], "1960-05-05", "기록은 ISO 날짜");
        let back: Person = serde_json::from_value(json).unwrap();
        assert_eq!(back, p);

        // 미입력 — None 기본, 필드가 아예 없는 구버전 JSON도 읽는다.
        let bare = Person { birthday: None, ..p };
        let mut json = serde_json::to_value(&bare).unwrap();
        assert_eq!(json["birthday"], serde_json::Value::Null, "기본은 None");
        json.as_object_mut().unwrap().remove("birthday");
        let back: Person = serde_json::from_value(json).unwrap();
        assert_eq!(back, bare, "birthday 누락 JSON은 None 기본 — 기존 데이터 호환");
    }

    #[test]
    fn 즐겨찾기는_기본값으로_읽히고_값과_왕복한다() {
        // v16 favorite — 구버전 스냅샷(필드 없는 JSON)도 false로 읽는다.
        let p = Person {
            id: crate::PersonId::generate(),
            name: "엄마".into(),
            relation: "가족".into(),
            cycle_days: 7,
            memo: None,
            archived: false,
            birthday: None,
            favorite: false,
        };
        let mut json = serde_json::to_value(&p).unwrap();
        assert_eq!(json["favorite"], false, "기본은 즐겨찾기 아님");
        json.as_object_mut().unwrap().remove("favorite");
        let back: Person = serde_json::from_value(json).unwrap();
        assert_eq!(back, p, "favorite 누락 JSON은 false 기본 — 기존 데이터 호환");

        // 값이 있으면 그대로 왕복한다.
        let starred = Person { favorite: true, ..p };
        let json = serde_json::to_value(&starred).unwrap();
        assert_eq!(json["favorite"], true);
        let back: Person = serde_json::from_value(json).unwrap();
        assert_eq!(back, starred);
    }

    #[test]
    fn 추가_기념일은_직렬화를_왕복한다() {
        // v16 person_dates — kind는 자유 텍스트, 날짜는 ISO로 왕복한다.
        let pd = PersonDate {
            id: crate::PersonDateId::generate(),
            person_id: crate::PersonId::generate(),
            kind: "결혼기념일".into(),
            date: NaiveDate::from_ymd_opt(2015, 10, 17).unwrap(),
        };
        let json = serde_json::to_value(&pd).unwrap();
        assert_eq!(json["kind"], "결혼기념일");
        assert_eq!(json["date"], "2015-10-17");
        let back: PersonDate = serde_json::from_value(json).unwrap();
        assert_eq!(back, pd, "id는 ULID 문자열로 왕복");
    }
}
