//! NotificationSink 구현 — 커스텀 토스트 창 1차 경로 + OS 알림 폴백
//! (PRD §32.1).
//!
//! 판정(상위 D1 확정): 발화 창 UI는 커스텀 토스트 창이 1차다. 폴백 전환은
//! §32.1 "폴백은 구현체 내부 책임"에 따라 sink와 UI drain(toast.rs) 내부에서
//! 일어나고 유스케이스는 모른다 — 창 생성 실패·캡 초과분의 OS 폴백
//! (platform::os_notification::show + NOTIFY_FALLBACK 마커)은 drain 쪽
//! (toast::fallback_to_os, D-3b)이 담당하고, 이 모듈의 폴백은 수신 단말
//! 소실 시([`LoggingSink`])뿐이다.
//!
//! 스레드 경계(R1, 스파이크 실측): sink는 백그라운드 fire_due 스레드
//! (main.rs 15초 폴링)에서 호출되므로 Send+Sync여야 하고, 반면 창 생성
//! 경로 `DesktopContext::new_window`는 Rc 기반(!Send)이다. 그래서
//! [`ToastSink`]는 채널 송신만 하고, 창 생성은 UI 스레드 drain
//! (toast::register_drain — 루트 컴포넌트 use_future)이 받아 한다.

use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};

use application::{AppResult, NotificationPayload, NotificationSink};

/// 토스트 채널 — 프로세스 수명 단일. 송신 단말은 sink가, 수신 단말은 UI
/// 스레드 drain이 1회 가져간다([`take_toast_receiver`]). 조립 순서와
/// 무관하게 성립하도록 lazy 초기화한다.
static TOAST_CHANNEL: OnceLock<(
    mpsc::Sender<NotificationPayload>,
    Mutex<Option<mpsc::Receiver<NotificationPayload>>>,
)> = OnceLock::new();

fn toast_channel() -> &'static (
    mpsc::Sender<NotificationPayload>,
    Mutex<Option<mpsc::Receiver<NotificationPayload>>>,
) {
    TOAST_CHANNEL.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        (tx, Mutex::new(Some(rx)))
    })
}

/// UI 스레드 drain용 수신 단말 — 토스트 창 생성 훅(toast::register_drain)이
/// 최초 1회 가져간다. 두 번째 호출부터는 `None`.
pub(crate) fn take_toast_receiver() -> Option<mpsc::Receiver<NotificationPayload>> {
    let (_, rx) = toast_channel();
    rx.lock().ok()?.take()
}

/// 발화를 토스트 창 채널로 브리지하는 sink — Send+Sync(Sender만 보유).
/// 창 생성은 하지 않는다(R1 — 위 모듈 문서).
pub struct ToastSink {
    tx: mpsc::Sender<NotificationPayload>,
}

impl ToastSink {
    pub fn new() -> Self {
        Self { tx: toast_channel().0.clone() }
    }
}

impl NotificationSink for ToastSink {
    fn fire(&self, payload: &NotificationPayload) -> AppResult<()> {
        crate::context::log(&format!(
            "NOTIFY_FIRE(toast) id={} event={} at={} date={}",
            payload.id,
            payload.event_id,
            payload.fire_at.to_rfc3339(),
            payload.original_date
        ));
        crate::sound::play_current();
        match self.tx.send(payload.clone()) {
            Ok(()) => Ok(()),
            Err(e) => {
                // 수신 단말 소실(drain 미기동·종료) — 구현체 내부 폴백(§32.1).
                // drain으로도 전달할 수 없으므로 OS 폴백을 이 자리에서 직접
                // 호출한다(D-3b — §32.1:1917). OS 폴백 실패 시 최후 기록은
                // 로그(LoggingSink)뿐이다. mark_fired는 이 fire()의 Ok 반환
                // 시점에 진행되므로, 폴백 성공 여부와 무관하게 발화는 1회로
                // 흡수된다(표시 수단 교체일 뿐).
                crate::context::log(&format!("TOAST_SEND_ERR {e} → OS 폴백"));
                let body = payload.fire_at.format("%m-%d %H:%M").to_string();
                if let Err(fe) = platform::os_notification::show(&crate::privacy::display_title(&payload.title), &body) {
                    crate::context::log(&format!("NOTIFY_FALLBACK_OS_ERR id={} {fe}", payload.id));
                    return LoggingSink.fire(payload);
                }
                Ok(())
            }
        }
    }
}

/// 발화를 로그로 기록하는 sink — 수신 단말 소실 + OS 폴백 실패 시의 최후
/// 기록 경로.
pub struct LoggingSink;

impl NotificationSink for LoggingSink {
    fn fire(&self, payload: &NotificationPayload) -> AppResult<()> {
        crate::context::log(&format!(
            "NOTIFY_FIRE(d1_pending_os_fallback) id={} event={} at={} date={}",
            payload.id,
            payload.event_id,
            payload.fire_at.to_rfc3339(),
            payload.original_date
        ));
        Ok(())
    }
}
