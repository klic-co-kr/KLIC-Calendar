//! ui-settings.json `plan_settings` → 신규 settings 키 매핑(Phase 8 4차).
//!
//! 포맷 근거(ref/ 실측):
//! - `ui-settings.json` = `{kv: {<key>: <객체 통째 JSON 문자열>}}` — main.js:760-770
//!   (localStorage 미러). 레거시 `_persist`는 객체 **전체를 1회** JSON.stringify로
//!   쓴다(ref/renderer/app.dc.html:4041) — 내부 값은 원 타입 유지:
//!   bool(`weekMon: true`), number(`overlapThreshold: 84`), 배열(`widgetOrder`).
//!   문자열 파싱은 첫 bool에서 전체 실패 → 실측 포맷 그대로 Value로 읽는다.
//! - 레거시 plan_settings 키 전수 = app.dc.html:2611 SETTINGS_KEYS(약 29종).
//! - 이관 매핑(계획 판정 — 신규 화이트리스트 keys와 1:1만): weekMon·t24·
//!   theme·accent·overlapThreshold·showWeekend·showDeclined·showWeekNum·
//!   alertsEnabled·alertSound·defaultAlertMin·dndEnabled·dndStart·dndEnd·
//!   allDayAlert·widgetOrder·widgetCollapsed·widgetHidden·sbsOrder — 19종.
//!   나머지(view·monthVariant·originPlace 등)는 신규 체계가 소유 — 무시.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::legacy::{files_named, LegacyInventory};

/// ui-settings.json 루트(kv 미러).
#[derive(Debug, Default, Deserialize)]
pub struct UiSettings {
    #[serde(default)]
    pub kv: BTreeMap<String, String>,
}

/// 매핑 결과 — (신규 settings 키, 값 JSON). 값은 타입 복원된 serde_json 값.
pub type MappedSettings = BTreeMap<String, serde_json::Value>;

/// plan_settings 값(원 타입 그대로) → 신규 값 정규화(순수).
/// bool 10종 / 정수 2종(threshold·alertMin) / 나머지(문자열·widgetOrder 등
/// 배열)은 원본 통과. 레거시 예전 버전의 문자열 인코딩("true"/"1")도 복원.
fn typed(key: &str, raw: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match key {
        "weekMon" | "t24" | "showWeekend" | "showDeclined" | "showWeekNum"
        | "alertsEnabled" | "dndEnabled" | "allDayAlert" | "widgetCollapsed"
        | "widgetHidden" => match raw {
            Value::Bool(b) => Value::Bool(*b),
            Value::String(s) => Value::Bool(s == "true" || s == "1"),
            other => other.clone(),
        },
        "overlapThreshold" | "defaultAlertMin" => match raw {
            Value::Number(n) => Value::Number(n.clone()),
            Value::String(s) => s
                .parse::<i64>()
                .map(Value::from)
                .unwrap_or_else(|_| Value::String(s.clone())),
            other => other.clone(),
        },
        _ => raw.clone(),
    }
}

/// 이관 대상 신규 키 ↔ 레거시 키 — 1:1이라 동일 이름(레거시 화이트리스트
/// 명칭 그대로 — 보존 제약 3 준수).
const MAPPED_KEYS: [&str; 19] = [
    "weekMon",
    "t24",
    "theme",
    "accent",
    "overlapThreshold",
    "showWeekend",
    "showDeclined",
    "showWeekNum",
    "alertsEnabled",
    "alertSound",
    "defaultAlertMin",
    "dndEnabled",
    "dndStart",
    "dndEnd",
    "allDayAlert",
    "widgetOrder",
    "widgetCollapsed",
    "widgetHidden",
    "sbsOrder",
];

/// ui-settings.json → 신규 settings 키 매핑(순수). 첫 내용 있는 파일 정본.
pub fn map_ui_settings(inv: &LegacyInventory) -> MappedSettings {
    for f in files_named(inv, "ui-settings.json") {
        if let Ok(ui) = serde_json::from_str::<UiSettings>(&f.content) {
            let Some(raw_settings) = ui.kv.get("plan_settings") else {
                continue;
            };
            // plan_settings 값 자체가 JSON 문자열(객체 통째 stringify) — 이중
            // 파싱. 내부 값은 원 타입(bool·number·배열) → Value로 읽는다.
            let Ok(inner) = serde_json::from_str::<BTreeMap<String, serde_json::Value>>(raw_settings)
            else {
                continue;
            };
            let mut out = MappedSettings::new();
            for key in MAPPED_KEYS {
                if let Some(v) = inner.get(key) {
                    out.insert(key.to_string(), typed(key, v));
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
    }
    MappedSettings::new()
}
