//! 경조사(Occasion) 모델 — 축의금·부의금 장부 (생활 대시보드 증분, v13).
//!
//! 인간관계(연락 체크인용)와는 별개 섹션이다 — 상대는 people 행과 연결하지
//! 않는 자유 텍스트 이름(스펙: 인간관계와 연동하지 않는다). 금액은 기록
//! 선택(None = 미입력)이고, 올해 합계 파생은 viewmodel 몫이라 여기엔 없다.
//! 조사 관계(v17, `relation`)는 누구의 경조사인지 표시를 세분화한다 —
//! 장례의 본인상·부모상·조부상, 결혼의 자녀 결혼 등. kind 분류는 그대로고
//! 결합 표기 규칙은 [`display_label`]·[`display_title`] 단일 출처다.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use crate::id::OccasionId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OccasionKind {
    Wedding,
    Funeral,
    FirstBirthday,
    Business,
    Promotion,
    Other,
}

/// [`OccasionKind`] 문자열 표기 — storage `occasions.kind` 컬럼의 단일 출처.
/// 표기 변경은 마이그레이션을 수반한다.
pub fn kind_str(k: OccasionKind) -> &'static str {
    match k {
        OccasionKind::Wedding => "wedding",
        OccasionKind::Funeral => "funeral",
        OccasionKind::FirstBirthday => "first_birthday",
        OccasionKind::Business => "business",
        OccasionKind::Promotion => "promotion",
        OccasionKind::Other => "other",
    }
}

/// [`kind_str`] 역변환 — 알 수 없는 값은 `None`(호출자가 오류로 승격).
pub fn kind_from_str(s: &str) -> Option<OccasionKind> {
    match s {
        "wedding" => Some(OccasionKind::Wedding),
        "funeral" => Some(OccasionKind::Funeral),
        "first_birthday" => Some(OccasionKind::FirstBirthday),
        "business" => Some(OccasionKind::Business),
        "promotion" => Some(OccasionKind::Promotion),
        "other" => Some(OccasionKind::Other),
        _ => None,
    }
}

impl OccasionKind {
    /// 한글 표기 — 배지·폼 버튼 라벨(UI가 그대로 쓴다). 표시 결합이 필요한
    /// 자리는 [`display_label`]·[`display_title`]을 쓴다(관계 결합 단일 출처).
    pub fn display(self) -> &'static str {
        match self {
            OccasionKind::Wedding => "결혼",
            OccasionKind::Funeral => "장례",
            OccasionKind::FirstBirthday => "돌잔치",
            OccasionKind::Business => "개업",
            OccasionKind::Promotion => "승진",
            OccasionKind::Other => "기타",
        }
    }
}

/// 관계 결합 종류 라벨 — 조사 관계(v17) 표시의 단일 출처(결합 규칙은 이 한 곳).
///
/// relation은 관계어만 저장한다("부모"·"조부"·"본인" — 상 표기는 결합이 몫).
/// 없으면(또는 빈 칸이면) 기존 표기인 종류 라벨 그대로다 — 관계 없는 행의
/// 표시는 v16 이전과 한 글자도 다르지 않다. 있으면 kind별로 결합한다:
/// 장례는 관계어에 조사 결합("부모"→"부모상"), 결혼·돌잔치는 접두 결합
/// ("자녀"→"자녀 결혼"·"자녀 돌잔치"), 나머지는 "관계어 종류 표기"
/// ("친구"→"친구 개업"). 배지·종류별 합계 칩처럼 이름 없는 라벨 자리가 쓴다.
pub fn display_label(kind: OccasionKind, relation: Option<&str>) -> String {
    let Some(r) = relation.map(str::trim).filter(|r| !r.is_empty()) else {
        return kind.display().to_string();
    };
    match kind {
        OccasionKind::Funeral => format!("{r}상"),
        OccasionKind::Wedding => format!("{r} 결혼"),
        OccasionKind::FirstBirthday => format!("{r} 돌잔치"),
        k => format!("{r} {}", k.display()),
    }
}

/// 표시 제목 — 이름 prefix + 관계 결합 라벨의 완성형. 알림 제목처럼
/// "이름 결합 라벨" 순서(기존 `"{이름} {종류}"` 자리)로 쓰는 문장의 단일
/// 출처다. 이름 위치는 호출처 문장이 정하고 결합은 [`display_label`] 한 곳이라
/// 규칙 발이 없다.
pub fn display_title(name: &str, kind: OccasionKind, relation: Option<&str>) -> String {
    format!("{name} {}", display_label(kind, relation))
}

/// 수수(送受) 구분(v15) — 내가 보낸 경조사인지 받은 것인지. 기존 행(v15 이전
/// 장부)은 전부 `Sent`로 시드된다 — 수수 기록이 없던 시절의 행은 "보낸 돈"
/// 으로 본다는 것이 마이그레이션의 해석이다. serde 기본값도 `Sent`라
/// 구버전 스냅샷(필드 없는 JSON)이 같은 해석으로 읽힌다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum OccasionDirection {
    /// 보냄 — 축의금·부의금을 내가 건넸다(기본값).
    #[default]
    Sent,
    /// 받음 — 내가 받았다.
    Received,
}

/// [`OccasionDirection`] 문자열 표기 — storage `occasions.direction` 컬럼의
/// 단일 출처(v15). 표기 변경은 마이그레이션을 수반한다.
pub fn direction_str(d: OccasionDirection) -> &'static str {
    match d {
        OccasionDirection::Sent => "sent",
        OccasionDirection::Received => "received",
    }
}

/// [`direction_str`] 역변환 — 알 수 없는 값은 `None`(호출자가 오류로 승격).
pub fn direction_from_str(s: &str) -> Option<OccasionDirection> {
    match s {
        "sent" => Some(OccasionDirection::Sent),
        "received" => Some(OccasionDirection::Received),
        _ => None,
    }
}

impl OccasionDirection {
    /// 한글 표기 — 배지·필터 버튼 라벨(UI가 그대로 쓴다).
    pub fn display(self) -> &'static str {
        match self {
            OccasionDirection::Sent => "보냄",
            OccasionDirection::Received => "받음",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Occasion {
    pub id: OccasionId,
    pub kind: OccasionKind,
    /// 상대 이름 — 자유 텍스트(people과 연동하지 않는다).
    pub name: String,
    /// 경조사 날짜 — 올해 합계 판정의 기준.
    pub date: NaiveDate,
    /// 축의금·부의금 금액. None은 미입력 — 합계 제외, 건수 포함.
    pub amount: Option<i64>,
    pub memo: Option<String>,
    /// 수수(送受) 구분(v15) — 기본값 `Sent`(기존 장부의 해석, 모듈 문서).
    #[serde(default)]
    pub direction: OccasionDirection,
    /// 사전 알림일(v16) — 경조사 N일 전 알림. None은 알림 안 함이고 Some(n)은
    /// D-n 알림이다(납기 D-3/1/0·구독 D-3 고정과 별개, 경조사 전용 설정).
    /// 발화 판정은 파생(viewmodel·알림) 몫이라 여기엔 없다.
    #[serde(default)]
    pub remind_days: Option<i32>,
    /// 조사 관계(v17) — 누구의 경조사인지("부모"·"조부"·"본인" 등 관계어만;
    /// "부모상" 같은 조사 결합 표기는 [`display_label`]·[`display_title`]의
    /// 몫). None은 관계 미기입 — 표시가 기존 종류 라벨 그대로다. 도메인은 자유
    /// 문자열을 보관하고 프리셋 목록·정렬은 앱 계층이 단일 출처다. kind
    /// 분류는 그대로라 통계·필터가 무손상이다.
    #[serde(default)]
    pub relation: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate { NaiveDate::from_ymd_opt(y, m, day).unwrap() }

    #[test]
    fn 종류_문자열은_왕복한다() {
        for k in [OccasionKind::Wedding, OccasionKind::Funeral, OccasionKind::FirstBirthday,
            OccasionKind::Business, OccasionKind::Promotion, OccasionKind::Other] {
            assert_eq!(kind_from_str(kind_str(k)), Some(k), "왕복: {k:?}");
        }
        assert_eq!(kind_from_str("party"), None, "알 수 없는 값 거부");
        assert_eq!(kind_from_str(""), None);
        assert_eq!(kind_from_str("Wedding"), None, "표기는 소문자 스네이크 고정");
    }

    #[test]
    fn 종류_표기는_고정_문자열이다() {
        // storage `occasions.kind` 컬럼의 단일 출처 — 문자열 표기 고정.
        assert_eq!(kind_str(OccasionKind::Wedding), "wedding");
        assert_eq!(kind_str(OccasionKind::Funeral), "funeral");
        assert_eq!(kind_str(OccasionKind::FirstBirthday), "first_birthday");
        assert_eq!(kind_str(OccasionKind::Business), "business");
        assert_eq!(kind_str(OccasionKind::Promotion), "promotion");
        assert_eq!(kind_str(OccasionKind::Other), "other");
    }

    #[test]
    fn 종류_표시는_한글_라벨이다() {
        assert_eq!(OccasionKind::Wedding.display(), "결혼");
        assert_eq!(OccasionKind::Funeral.display(), "장례");
        assert_eq!(OccasionKind::FirstBirthday.display(), "돌잔치");
        assert_eq!(OccasionKind::Business.display(), "개업");
        assert_eq!(OccasionKind::Promotion.display(), "승진");
        assert_eq!(OccasionKind::Other.display(), "기타");
    }

    #[test]
    fn 경조사는_직렬화를_왕복한다() {
        let o = Occasion {
            id: OccasionId::generate(),
            kind: OccasionKind::Wedding,
            name: "김철수".into(),
            date: d(2026, 10, 3),
            amount: Some(50_000),
            memo: Some("회사 동기".into()),
            direction: OccasionDirection::Sent,
            remind_days: None,
            relation: None,
        };
        let json = serde_json::to_value(&o).unwrap();
        // storage 컬럼의 단일 출처는 kind_str이고(subscription status_str 선례),
        // serde 표기는 변형 이름 — 컬럼 기록은 리포지토리가 kind_str 경유로 한다.
        assert_eq!(json["kind"], "Wedding");
        let back: Occasion = serde_json::from_value(json).unwrap();
        assert_eq!(back, o);

        // 금액·메모 없는 행도 왕복한다(기록 선택 필드).
        let bare = Occasion { amount: None, memo: None, ..o };
        let back: Occasion = serde_json::from_value(serde_json::to_value(&bare).unwrap()).unwrap();
        assert_eq!(back, bare);
    }

    #[test]
    fn 사전_알림일은_없어도_직렬화를_통과하고_값은_왕복한다() {
        // v16 remind_days — None(알림 안 함)이 기본, 구버전 스냅샷(필드 없는
        // JSON)도 None으로 읽는다(serde default).
        let o = Occasion {
            id: OccasionId::generate(),
            kind: OccasionKind::Wedding,
            name: "김철수".into(),
            date: d(2026, 10, 3),
            amount: None,
            memo: None,
            direction: OccasionDirection::Sent,
            remind_days: None,
            relation: None,
        };
        let mut json = serde_json::to_value(&o).unwrap();
        assert_eq!(json["remind_days"], serde_json::Value::Null, "기본은 None — 알림 안 함");
        json.as_object_mut().unwrap().remove("remind_days");
        let back: Occasion = serde_json::from_value(json).unwrap();
        assert_eq!(back, o, "remind_days 누락 JSON은 None 기본 — 기존 데이터 호환");

        // 값이 있으면 그대로 왕복한다(Some(n) = D-n 알림).
        let remind = Occasion { remind_days: Some(7), ..o };
        let json = serde_json::to_value(&remind).unwrap();
        assert_eq!(json["remind_days"], 7);
        let back: Occasion = serde_json::from_value(json).unwrap();
        assert_eq!(back, remind);
    }

    #[test]
    fn 수수_문자열은_왕복한다() {
        // storage `occasions.direction` 컬럼의 단일 출처 — 문자열 표기 고정.
        assert_eq!(direction_str(OccasionDirection::Sent), "sent");
        assert_eq!(direction_str(OccasionDirection::Received), "received");
        for d0 in [OccasionDirection::Sent, OccasionDirection::Received] {
            assert_eq!(direction_from_str(direction_str(d0)), Some(d0), "왕복: {d0:?}");
        }
        assert_eq!(direction_from_str("given"), None, "알 수 없는 값 거부");
        assert_eq!(direction_from_str(""), None);
        assert_eq!(direction_from_str("Sent"), None, "표기는 소문자 고정");
    }

    #[test]
    fn 수수는_기본값이_보내고_필드_누락_JSON도_보낸다() {
        // Default — 기존 장부(v15 이전)의 해석과 serde 기본값의 단일 출처.
        assert_eq!(OccasionDirection::default(), OccasionDirection::Sent);
        assert_eq!(OccasionDirection::Sent.display(), "보냄");
        assert_eq!(OccasionDirection::Received.display(), "받음");

        // direction 필드 없는 구버전 스냅샷도 Sent로 읽는다(serde default).
        let mut o = Occasion {
            id: OccasionId::generate(),
            kind: OccasionKind::Funeral,
            name: "박할머니".into(),
            date: d(2026, 9, 20),
            amount: Some(30_000),
            memo: None,
            direction: OccasionDirection::Received,
            remind_days: None,
            relation: None,
        };
        let json = serde_json::to_value(&o).unwrap();
        let stripped = {
            let mut m = json.as_object().unwrap().clone();
            m.remove("direction");
            serde_json::Value::Object(m)
        };
        let back: Occasion = serde_json::from_value(stripped).unwrap();
        assert_eq!(back.direction, OccasionDirection::Sent, "필드 누락 JSON은 기본 Sent");
        o.direction = OccasionDirection::Sent;
        assert_eq!(back, o);

        // 받은 행도 그대로 왕복한다.
        let received = Occasion { direction: OccasionDirection::Received, ..o };
        let back: Occasion =
            serde_json::from_value(serde_json::to_value(&received).unwrap()).unwrap();
        assert_eq!(back, received, "Received 왕복");
    }

    #[test]
    fn 날짜는_도메인_타입이_유효성을_보장한다() {
        // 윤년 등 date 유효성은 NaiveDate 타입이 이미 검증 — 파생 검증 없음.
        assert!(NaiveDate::from_ymd_opt(2028, 2, 29).is_some(), "윤년");
        assert!(NaiveDate::from_ymd_opt(2026, 2, 29).is_none(), "평년 2/29 거부");
    }

    #[test]
    fn 관계는_없어도_직렬화를_통과하고_값은_왕복한다() {
        // v17 relation — None(미기입)이 기본, 구버전 스냅샷(필드 없는 JSON)도
        // None으로 읽는다(serde default — v16 remind_days와 같은 계약).
        let o = Occasion {
            id: OccasionId::generate(),
            kind: OccasionKind::Funeral,
            name: "박할머니".into(),
            date: d(2026, 9, 20),
            amount: None,
            memo: None,
            direction: OccasionDirection::Sent,
            remind_days: None,
            relation: None,
        };
        let mut json = serde_json::to_value(&o).unwrap();
        assert_eq!(json["relation"], serde_json::Value::Null, "기본은 None — 미기입");
        json.as_object_mut().unwrap().remove("relation");
        let back: Occasion = serde_json::from_value(json).unwrap();
        assert_eq!(back, o, "relation 누락 JSON은 None 기본 — 기존 데이터 호환");

        // 관계어만 저장한다("부모" — "부모상" 조사 결합은 표시 함수 몫).
        let rel = Occasion { relation: Some("부모".into()), ..o };
        let json = serde_json::to_value(&rel).unwrap();
        assert_eq!(json["relation"], "부모");
        let back: Occasion = serde_json::from_value(json).unwrap();
        assert_eq!(back, rel);
    }

    #[test]
    fn 종류_라벨은_관계가_없으면_기존_표기다() {
        // 결합 규칙은 순수 추가다 — 관계 없는 행의 표기는 v16 이전과 같다.
        for k in [OccasionKind::Wedding, OccasionKind::Funeral, OccasionKind::FirstBirthday,
            OccasionKind::Business, OccasionKind::Promotion, OccasionKind::Other] {
            assert_eq!(display_label(k, None), k.display(), "None → 종류 표기: {k:?}");
            assert_eq!(display_label(k, Some("")), k.display(), "빈 칸도 없음과 같다");
            assert_eq!(display_label(k, Some("   ")), k.display(), "공백만도 없음과 같다");
            assert_eq!(display_title("김철수", k, None), format!("김철수 {}", k.display()));
        }
    }

    #[test]
    fn 장례는_관계어에_조사를_결합한다() {
        // 장례의 조사 표기 — 본인상·부모상·조부상·조모상·외조부상·외조모상.
        // 관계어만 저장한다.
        assert_eq!(display_label(OccasionKind::Funeral, Some("본인")), "본인상");
        assert_eq!(display_label(OccasionKind::Funeral, Some("부모")), "부모상");
        assert_eq!(display_label(OccasionKind::Funeral, Some("조모")), "조모상");
        assert_eq!(display_label(OccasionKind::Funeral, Some("조부")), "조부상");
        assert_eq!(display_label(OccasionKind::Funeral, Some("외조모")), "외조모상");
        assert_eq!(display_label(OccasionKind::Funeral, Some("외조부")), "외조부상");
        assert_eq!(display_label(OccasionKind::Funeral, Some("배우자")), "배우자상");
        assert_eq!(display_label(OccasionKind::Funeral, Some("자녀")), "자녀상");
        // 표시 제목 — 이름 prefix(알림 제목 문체: "{이름} {결합 라벨} D-n").
        assert_eq!(display_title("박할머니", OccasionKind::Funeral, Some("부모")), "박할머니 부모상");
        assert_eq!(display_title("김영수", OccasionKind::Funeral, Some("조부")), "김영수 조부상");
    }

    #[test]
    fn 결혼과_돌잔치는_관계어를_접두_결합한다() {
        assert_eq!(display_label(OccasionKind::Wedding, Some("자녀")), "자녀 결혼");
        assert_eq!(display_label(OccasionKind::Wedding, Some("친구")), "친구 결혼");
        assert_eq!(display_label(OccasionKind::FirstBirthday, Some("자녀")), "자녀 돌잔치");
        assert_eq!(display_label(OccasionKind::FirstBirthday, Some("손주")), "손주 돌잔치");
        assert_eq!(display_title("김아기", OccasionKind::FirstBirthday, Some("자녀")), "김아기 자녀 돌잔치");
    }

    #[test]
    fn 나머지_종류는_관계어와_종류_표기를_나열한다() {
        // 개업·승진·기타 — 조사 규칙이 없어 "{관계어} {종류 표기}" 나열이 규약.
        assert_eq!(display_label(OccasionKind::Business, Some("친구")), "친구 개업");
        assert_eq!(display_label(OccasionKind::Promotion, Some("본인")), "본인 승진");
        assert_eq!(display_label(OccasionKind::Other, Some("친척")), "친척 기타");
        assert_eq!(display_title("이사장", OccasionKind::Business, Some("친구")), "이사장 친구 개업");
    }
}
