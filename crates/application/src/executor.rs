//! std 전용 최소 executor — async provider port를 동기 유스케이스에서
//! 구동하는 경계다.
//!
//! ## 판정 기록 — 왜 block_on이 여기 있는가
//!
//! - provider-api의 port(`EventReader`/`EventWriter`/`TaskProvider`)는
//!   async trait이다(PRD §9). 반면 이 crate의 실행 계약은 **동기 API +
//!   std::thread**(§7.1 — storage가 동기이고 application이 감싼다)이며
//!   뼈대 Cargo.toml 의존이 고정돼 async runtime 의존(tokio)을 넣을 수
//!   없다.
//! - provider-*의 HTTP 스택은 ureq(동기 client — provider-ics transport
//!   실행 모델 판정)라 port future는 외부 wake 없이 첫 poll에 완료된다.
//!   따라서 런타임 없이도 port를 구동할 수 있다.
//! - 그래도 Pending 후 외부 스레드의 wake를 기다리는 future(테스트 mock,
//!   향후 주입 transport)를 정직하게 다루기 위해 noop-waker 스핀 대신
//!   `std::thread::park` 기반 waker를 쓴다 — wake가 오면 unpark로 진행한다.
//!
//! PRD §7.1 "단 하나의 runtime은 app이 소유"와의 정합: app이 실제 async
//! runtime을 들고 오면 이 block_on 대신 runtime 위에서 port를 구동한 뒤
//! 결과를 동기 경계로 넘기면 된다 — [`crate::ports`]의 port만 지키면
//! application 내부 구동 방식은 교체 가능하다.

use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

/// 현재 스레드를 블록하고 future를 완료까지 구동한다.
pub fn block_on<F: Future>(fut: F) -> F::Output {
    /// park/unpark waker — wake 신호를 현재 스레드의 unpark로 전달한다.
    struct ThreadWake(std::thread::Thread);

    impl Wake for ThreadWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }

        fn wake_by_ref(self: &Arc<Self>) {
            self.0.unpark();
        }
    }

    let mut fut = Box::pin(fut);
    let waker: Waker = Waker::from(Arc::new(ThreadWake(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    loop {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => {
                // 외부에서 wake가 없으면 영원히 park할 수 있다 — 이
                // executor의 계약은 "port future는 동기 IO로 완료된다"
                // 이다(PRD §9.4 ureq 실행 모델). 무한 park 위험은
                // 스핀 폴링의 CPU 소모보다 정직한 선택으로 기록한다.
                std::thread::park();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 즉시_완료_future를_구동한다() {
        assert_eq!(block_on(async { 1 + 1 }), 2);
    }

    #[test]
    fn yield_once_future를_구동한다() {
        struct YieldOnce(bool);
        impl Future for YieldOnce {
            type Output = u8;
            fn poll(mut self: std::pin::Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u8> {
                if self.0 {
                    Poll::Ready(7)
                } else {
                    self.0 = true;
                    cx.waker().wake_by_ref();
                    Poll::Pending
                }
            }
        }
        assert_eq!(block_on(YieldOnce(false)), 7);
    }
}
