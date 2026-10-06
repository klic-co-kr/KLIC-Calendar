//! 전용 tokio 런타임 — rig 호출은 이 크레이트 안에서만 async로 돈다.
//! app·application은 async 금지 규약 유지(계획 Global Constraints).

use std::sync::OnceLock;

static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

/// 프로세스 공용 런타임 — 첫 호출에 만든다.
/// (2-1 리뷰 I3) 락 없음: tokio 멀티스레드 Runtime::block_on은 동시 호출이 안전하다.
/// 예전의 Mutex<Runtime>은 한 run이 승인 대기로 멈추면 이후 모든 run까지 교착시켰다.
pub fn handle() -> &'static tokio::runtime::Runtime {
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio 런타임 생성")
    })
}

/// 블로킹 실행 — UI 스레드에서 부르면 안 된다(호출자는 별도 스레드).
pub fn block_on<T>(f: impl std::future::Future<Output = T>) -> T {
    handle().block_on(f)
}
