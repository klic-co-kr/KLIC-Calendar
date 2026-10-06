//! OverlayEffect 버스 — application 명령의 `OverlayEffect`를 UI drain으로
//! 넘기는 전용 OnceLock mpsc 채널(bundle P3).
//!
//! notify.rs의 OnceLock 패턴을 미러링하지만 **별도 모듈·별도 채널**이다 —
//! 토스트 채널(notify.rs)과 위젯 경로는 서로 침범하지 않는다(bundle 보존
//! 제약: "위젯은 별도 모듈·별도 채널"). 첫 생산자는 부팅 복원
//! (main.rs boot_restore — 백그라운드 스레드)이고 소비자는 UI 스레드 drain
//! (widget.rs register_drain)이므로, 송수신이 모두 스레드 경계를 넘는다:
//! `publish`는 Sender 송신만 하고(스레드 안전), `take`는 수신 단말을
//! 소유하지 않고 잠금 후 비블로킹으로 비운다(블로킹 recv는 UI 스레드를
//! 막는다 — §10.2, toast.rs TOAST_POLL_INTERVAL 선례).
//!
//! 수신 단말을 1회 take해 버리는 방식(notify.rs 선례)을 쓰지 않은 이유:
//! effect는 토스트 payload와 달리 부팅 이후에도 명령 경로(P4
//! dispatch_overlay)에서 계속 발행될 수 있어 drain 훅이 반복 회수해야
//! 한다. 그래서 Receiver를 정적 보관하고 `take()` 호출마다 큐를 비운다.

use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};

use application::OverlayEffect;

/// effect 버스 — 프로세스 수명 단일. lazy 초기화로 조립 순서와 무관하게
/// 성립한다(notify.rs TOAST_CHANNEL 선례).
static EFFECT_BUS: OnceLock<(
    mpsc::Sender<OverlayEffect>,
    Mutex<mpsc::Receiver<OverlayEffect>>,
)> = OnceLock::new();

fn bus() -> &'static (
    mpsc::Sender<OverlayEffect>,
    Mutex<mpsc::Receiver<OverlayEffect>>,
) {
    EFFECT_BUS.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        (tx, Mutex::new(rx))
    })
}

/// effect를 버스에 송신한다 — 어느 스레드에서든 호출 가능(스레드 안전).
/// 수신 단말은 프로세스 수명 동안 정적 보관되므로 송신 실패(수신 단말
/// 소실)는 구조상 없다 — 실패는 버그이므로 무시하지 않고 로그만 남긴다.
pub fn publish(effect: OverlayEffect) {
    if let Err(e) = bus().0.send(effect) {
        crate::context::log(&format!("OVERLAY_EFFECT_SEND_ERR {e}"));
    }
}

/// UI drain 회수 — 큐에 쌓인 effect를 전부(1회 회수) 비워 반환한다.
/// 빈 큐면 빈 Vec. 비블로킹(§10.2)이므로 UI 스레드 폴링 루프에서 안전하다.
pub fn take() -> Vec<OverlayEffect> {
    let Ok(rx) = bus().1.lock() else {
        // Mutex 중독(패닉 전파) — 이론상 없다. 빈 회수로 격하.
        crate::context::log("OVERLAY_EFFECT_LOCK_POISONED");
        return Vec::new();
    };
    let mut effects = Vec::new();
    while let Ok(effect) = rx.try_recv() {
        effects.push(effect);
    }
    effects
}
