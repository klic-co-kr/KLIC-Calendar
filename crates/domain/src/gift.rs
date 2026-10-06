//! 선물 기록(Gift) 모델 — 준 선물·받은 선물·선물 아이디어 (생활 3차 확장, v16).
//!
//! 한 행은 사람 한 명과 연결된 선물 한 건이다. 아이디어(`is_idea = true`)는
//! 아직 주고받지 않은 계획 — `on_date`는 아이디어 등록일이고, 실제 선물은
//! 주고받은 날짜를 기록한다. 금액은 미정일 수 있다(None — 기록 선택 필드,
//! occasion.amount와 같은 규약).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use crate::id::{GiftId, PersonId};

/// 선물 방향 — 준 선물 / 받은 선물. serde는 소문자("given"/"received")로
/// 직렬화하며, storage `gifts.direction` 컬럼 표기도 같은 값이다
/// ([`direction_str`]이 단일 출처).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GiftDirection {
    /// 준 선물.
    Given,
    /// 받은 선물.
    Received,
}

/// [`GiftDirection`] 문자열 표기 — storage `gifts.direction` 컬럼의 단일 출처.
/// serde `rename_all = "lowercase"` 표기와 같은 값이라 컬럼 기록·JSON 직렬화가
/// 한 곳에서 일치한다(변경은 마이그레이션을 수반한다).
pub fn direction_str(d: GiftDirection) -> &'static str {
    match d {
        GiftDirection::Given => "given",
        GiftDirection::Received => "received",
    }
}

/// [`direction_str`] 역변환 — 알 수 없는 값은 `None`(호출자가 오류로 승격).
pub fn direction_from_str(s: &str) -> Option<GiftDirection> {
    match s {
        "given" => Some(GiftDirection::Given),
        "received" => Some(GiftDirection::Received),
        _ => None,
    }
}

/// 선물 기록 한 건 — 준/받은 선물 또는 선물 아이디어.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gift {
    pub id: GiftId,
    pub person_id: PersonId,
    /// 준 선물 / 받은 선물.
    pub direction: GiftDirection,
    /// 선물 품목 — 자유 텍스트("커피 원두" 등).
    pub item: String,
    /// 금액 — None은 금액 미정(합계 제외, 건수 포함).
    pub amount: Option<i64>,
    /// 주고받은 날짜. 아이디어(`is_idea`)는 등록일이다.
    pub on_date: NaiveDate,
    /// 선물 아이디어 여부 — true면 아직 실제 주고받지 않은 계획이다.
    pub is_idea: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn 방향_문자열은_왕복하고_직렬화와_같은_표기다() {
        // storage 컬럼의 단일 출처 — 소문자 표기 고정.
        assert_eq!(direction_str(GiftDirection::Given), "given");
        assert_eq!(direction_str(GiftDirection::Received), "received");
        for d0 in [GiftDirection::Given, GiftDirection::Received] {
            assert_eq!(direction_from_str(direction_str(d0)), Some(d0), "왕복: {d0:?}");
            // serde 직렬화("given")와 컬럼 표기가 같다는 계약 — 한쪽만
            // 바뀌면 이 검증이 깨진다.
            let json = serde_json::to_string(&d0).unwrap();
            assert_eq!(json, format!("\"{}\"", direction_str(d0)), "직렬화 == 컬럼 표기");
        }
        assert_eq!(direction_from_str("Given"), None, "표기는 소문자 고정");
        assert_eq!(direction_from_str("sent"), None, "알 수 없는 값 거부");
        assert_eq!(direction_from_str(""), None);
    }

    #[test]
    fn 선물은_직렬화를_왕복한다() {
        let g = Gift {
            id: GiftId::generate(),
            person_id: PersonId::generate(),
            direction: GiftDirection::Given,
            item: "커피 원두".into(),
            amount: Some(35_000),
            on_date: d(2026, 9, 15),
            is_idea: false,
        };
        let json = serde_json::to_value(&g).unwrap();
        assert_eq!(json["direction"], "given", "소문자 직렬화");
        assert_eq!(json["amount"], 35_000);
        assert_eq!(json["on_date"], "2026-09-15");
        let back: Gift = serde_json::from_value(json).unwrap();
        assert_eq!(back, g, "id는 ULID 문자열로 왕복");

        // 받은 선물 + 금액 미정 — 기록 선택 필드.
        let received = Gift {
            direction: GiftDirection::Received,
            amount: None,
            item: "근조화환".into(),
            ..g
        };
        let json = serde_json::to_value(&received).unwrap();
        assert_eq!(json["direction"], "received");
        assert_eq!(json["amount"], serde_json::Value::Null, "금액 미정은 None");
        let back: Gift = serde_json::from_value(json).unwrap();
        assert_eq!(back, received);
    }

    #[test]
    fn 아이디어는_등록일을_쓴다() {
        // 아이디어 행 — on_date의 의미가 "등록일"로 바뀐다(구조는 같다).
        let idea = Gift {
            id: GiftId::generate(),
            person_id: PersonId::generate(),
            direction: GiftDirection::Given,
            item: "럭키 세트".into(),
            amount: None,
            on_date: d(2026, 10, 5),
            is_idea: true,
        };
        let back: Gift = serde_json::from_value(serde_json::to_value(&idea).unwrap()).unwrap();
        assert_eq!(back, idea);
        assert!(back.is_idea);
    }
}
