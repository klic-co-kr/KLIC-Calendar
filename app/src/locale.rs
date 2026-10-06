//! 루트 lang 속성 — 한자 통합 자형 선택(스펙 3.8d).

/// OS 로케일 → BCP47 `lang`. 축약은 언어 기본까지(한자 통합 자형 선택용) —
/// `zh`는 한자 간체·번체를 스크립트 서브태그로 구분한다. 미지원 로케일은
/// 앱 기본 언어 `ko`로 폴백한다.
pub fn doc_lang(raw: Option<&str>) -> &'static str {
    let Some(r) = raw else { return "ko" };
    let r = r.replace('_', "-").to_ascii_lowercase();
    if r.starts_with("ja") {
        "ja"
    } else if r.starts_with("zh") {
        if r.contains("hant") || r.ends_with("-tw") || r.ends_with("-hk") || r.ends_with("-mo") { "zh-Hant" } else { "zh-Hans" }
    } else {
        "ko"
    }
}

/// 현재 OS 로케일의 `lang` — 루트 컴포넌트 부팅 1회 주입용.
pub fn current() -> &'static str {
    doc_lang(sys_locale::get_locale().as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn os_로케일을_lang으로() {
        assert_eq!(doc_lang(Some("ko-KR")), "ko");
        assert_eq!(doc_lang(Some("ja_JP")), "ja");
        assert_eq!(doc_lang(Some("zh-CN")), "zh-Hans");
        assert_eq!(doc_lang(Some("zh-Hans-CN")), "zh-Hans");
        assert_eq!(doc_lang(Some("zh-TW")), "zh-Hant");
        assert_eq!(doc_lang(Some("zh-HK")), "zh-Hant");
        assert_eq!(doc_lang(Some("zh-Hant")), "zh-Hant");
        assert_eq!(doc_lang(Some("en-US")), "ko", "미지원은 ko");
        assert_eq!(doc_lang(None), "ko");
    }
}
