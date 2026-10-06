//! Windows OS 토스트 알림(WinRT) — D-3b 폴백 경로.
//!
//! §32.1:1917 "창 생성 실패 시 폴백" — 커스텀 토스트 창 경로(toast.rs)가
//! 실패하거나 동시 상한을 초과할 때 호출된다. 실패는 Err 문자열로 반환하고
//! 로그는 호출자가 남긴다(이 crate은 로그를 모른다).


use windows::core::{HSTRING, HRESULT};
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

/// unpackaged app 식별자(AUMID) 가칭 — 시작 메뉴 고정·등록은 별도 과제.
const APP_ID: &str = "Calendar-RS";

/// RPC_E_CHANGED_MODE(0x80010106) — 호출 스레드가 이미 다른 아파트 모델로
/// 초기화된 경우의 HRESULT. windows crate 상수 노출 위치가 feature 구성에
/// 좌우되지 않도록 리터럴로 둔다.
const RPC_E_CHANGED_MODE: HRESULT = HRESULT(0x8001_0106_u32 as i32);

/// toast XML text 노드용 이스케이프 — 제목·본문의 `<`, `&` 등이 템플릿을
/// 깨지 않도록 한다. 엔티티 5종만 치환하는 최소 구현.
fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// 스레드별 COM 초기화 보장(D-III 재리뷰 HIGH 교정) — `CoInitializeEx`는
/// **스레드 단위** 계약이므로 `Once`(프로세스 1회)로는 부족하다: 최초 호출
/// 스레드만 초기화되고 나머지 스레드는 `CO_E_NOTINITIALIZED`로 실패한다.
/// drain 스레드(tao 이벤트 루프가 이미 초기화)와 백그라운드 sink 스레드
/// (미초기화) 양쪽에서 동작하려면 show()마다 호출해야 한다 — 이후 호출은
/// 스레드당 저비용 idempotent(S_FALSE)다. `thread_local` 플래그로 같은
/// 스레드의 반복 호출을 건너뛴다. 이미 초기화된 스레드의
/// RPC_E_CHANGED_MODE(다른 아파트 모델 — 기존 초기화가 그대로 유효하고
/// show()는 이벤트 콜백 구독이 없어 마셜링 리스크 없음)도 성공으로 처리.
/// CoUninitialize 불균형은 프로세스 수명 앱에서 허용(스레드 수명 = 프로세스
/// 수명 — drain·fire_due 모두 장기 스레드). 초기화 실패는 Err로 반환해
/// 호출자의 폴백 오류 로그(NOTIFY_FALLBACK_OS_ERR)로 수렴한다 — 조용한
/// 격하 금지(기존 패턴).
fn ensure_com() -> Result<(), String> {
    thread_local! {
        static COM_INITED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if COM_INITED.with(std::cell::Cell::get) {
        return Ok(());
    }
    // SAFETY: CoInitializeEx는 현재 스레드의 COM 초기화 상태만 설정하는
    // API다. 추가 out 매개변수나 해제 의무는 없다(위 CoUninitialize 주석).
    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if hr.is_err() && hr != RPC_E_CHANGED_MODE {
        return Err(format!("COM 초기화 실패(CoInitializeEx): {hr}"));
    }
    COM_INITED.with(|c| c.set(true));
    Ok(())
}

/// OS 토스트 알림 1건을 표시한다(ToastGeneric 템플릿 — 제목 1줄 + 본문 1줄).
pub fn show(title: &str, body: &str) -> Result<(), String> {
    ensure_com()?;
    let xml = format!(
        "<toast><visual><binding template=\"ToastGeneric\">\
         <text>{}</text><text>{}</text></binding></visual></toast>",
        escape_xml(title),
        escape_xml(body),
    );
    let doc = XmlDocument::new()
        .map_err(|e| format!("XmlDocument 생성 실패: {e}"))?;
    doc.LoadXml(&HSTRING::from(xml))
        .map_err(|e| format!("toast XML 로드 실패: {e}"))?;
    let toast = ToastNotification::CreateToastNotification(&doc)
        .map_err(|e| format!("ToastNotification 생성 실패: {e}"))?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
        .map_err(|e| format!("ToastNotifier 생성 실패(AUMID={APP_ID}): {e}"))?;
    notifier
        .Show(&toast)
        .map_err(|e| format!("OS 토스트 표시 실패: {e}"))
}

#[cfg(all(test, windows))]
mod tests {
    use super::escape_xml;

    /// `&` 선처리 순서 회귀 — `&`를 가장 먼저 치환해야 후속 치환으로 만들어진
    /// 엔티티가 이중 이스케이프되지 않는다(D-III 재리뷰 LOW H — 판별 입력에는
    /// 원본 `&`와 `<`가 공존해야 한다).
    #[test]
    fn ampersand_is_escaped_first_to_avoid_double_escaping() {
        assert_eq!(escape_xml("a & b < c"), "a &amp; b &lt; c");
    }

    /// `<script>` 유사 문자열은 태그로 해석되지 않고 텍스트 노드로 흡수된다 —
    /// 템플릿 XML이 깨지지 않는다.
    #[test]
    fn markup_like_string_is_absorbed_as_text_node() {
        assert_eq!(
            escape_xml("<script>alert('x')</script>"),
            "&lt;script&gt;alert(&apos;x&apos;)&lt;/script&gt;"
        );
    }

    /// 따옴표 치환 — 속성값 위치에 삽입돼도 템플릿을 깨지 않는다.
    #[test]
    fn quotes_are_escaped() {
        assert_eq!(escape_xml("a\"b'c"), "a&quot;b&apos;c");
    }
}
