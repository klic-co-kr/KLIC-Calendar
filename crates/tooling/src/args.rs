//! 도구 인자 파서 — 잘못된 인자는 패닉이 아니라 모델에 돌려줄 문장이 된다.
use domain::chrono::NaiveDate;
use serde_json::{Map, Value};

use crate::registry::ToolError;

fn bad(msg: impl Into<String>) -> ToolError {
    ToolError::InvalidArgs(msg.into())
}

pub fn object(v: &Value) -> Result<&Map<String, Value>, ToolError> {
    v.as_object().ok_or_else(|| bad("인자는 JSON 객체여야 합니다"))
}

pub fn req_str(m: &Map<String, Value>, key: &str, max_chars: usize) -> Result<String, ToolError> {
    match opt_str(m, key, max_chars)? {
        Some(s) => Ok(s),
        None => Err(bad(format!("`{key}`가 필요합니다"))),
    }
}

pub fn opt_str(m: &Map<String, Value>, key: &str, max_chars: usize) -> Result<Option<String>, ToolError> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                return Err(bad(format!("`{key}`가 비어 있습니다")));
            }
            if t.chars().count() > max_chars {
                return Err(bad(format!("`{key}`는 {max_chars}자 이하여야 합니다")));
            }
            Ok(Some(t.to_string()))
        }
        Some(_) => Err(bad(format!("`{key}`는 문자열이어야 합니다"))),
    }
}

/// 1 이상 정수. 상한을 넘으면 오류가 아니라 상한으로 자른다(모델이 크게 부르는 습관 흡수).
pub fn limit(m: &Map<String, Value>, key: &str, default: u32, max: u32) -> Result<u32, ToolError> {
    match m.get(key) {
        None | Some(Value::Null) => Ok(default.min(max)),
        Some(v) => match v.as_u64() {
            Some(0) | None => Err(bad(format!("`{key}`는 1 이상의 정수여야 합니다"))),
            Some(n) => Ok(n.min(max as u64) as u32),
        },
    }
}

/// `YYYY-MM-DD`만 — 상대 표현("내일")은 모델이 오늘 날짜로 풀어 ISO로 보낸다.
pub fn iso_date(m: &Map<String, Value>, key: &str) -> Result<NaiveDate, ToolError> {
    let s = req_str(m, key, 10)?;
    if s.len() != 10 {
        return Err(bad(format!("`{key}`는 YYYY-MM-DD 형식이어야 합니다")));
    }
    NaiveDate::parse_from_str(&s, "%Y-%m-%d")
        .map_err(|_| bad(format!("`{key}`는 실제 존재하는 YYYY-MM-DD 날짜여야 합니다")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::ToolError;
    use serde_json::json;

    #[test]
    fn 객체가_아니면_거부() {
        assert!(matches!(object(&json!("x")), Err(ToolError::InvalidArgs(_))));
        assert!(matches!(object(&json!(null)), Err(ToolError::InvalidArgs(_))));
    }

    #[test]
    fn 필수_문자열_누락과_길이초과() {
        let v = json!({"q": "가나다"});
        let m = object(&v).unwrap();
        assert_eq!(req_str(m, "q", 10).unwrap(), "가나다");
        assert!(req_str(m, "missing", 10).is_err());
        assert!(req_str(m, "q", 2).is_err(), "글자 수 기준 상한");
        let v2 = json!({"q": 5});
        assert!(req_str(object(&v2).unwrap(), "q", 10).is_err(), "문자열이 아님");
        let v3 = json!({"q": "   "});
        assert!(req_str(object(&v3).unwrap(), "q", 10).is_err(), "공백만은 빈 값");
    }

    #[test]
    fn limit은_기본값과_상한을_지킨다() {
        let v = json!({});
        assert_eq!(limit(object(&v).unwrap(), "limit", 20, 50).unwrap(), 20);
        let v = json!({"limit": 4294967295u64});
        assert_eq!(limit(object(&v).unwrap(), "limit", 20, 50).unwrap(), 50, "상한으로 자른다");
        let v = json!({"limit": -3});
        assert!(limit(object(&v).unwrap(), "limit", 20, 50).is_err());
        let v = json!({"limit": 0});
        assert!(limit(object(&v).unwrap(), "limit", 20, 50).is_err());
    }

    #[test]
    fn iso_날짜만_받는다() {
        let v = json!({"d": "2026-10-03"});
        assert_eq!(iso_date(object(&v).unwrap(), "d").unwrap().to_string(), "2026-10-03");
        for bad in ["내일", "2026-13-01", "2026-02-30", "10/03/2026", ""] {
            let v = json!({"d": bad});
            assert!(iso_date(object(&v).unwrap(), "d").is_err(), "{bad}");
        }
    }
}
