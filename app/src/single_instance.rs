//! 단일 인스턴스(DayPilot 관례) — 두 번째 실행은 기존 창을 앞으로 부르고 종료.
//!
//! 같은 데이터 루트에 두 프로세스가 붙으면 SQLite writer·위젯·알림이 중복된다.
//! 데이터 루트의 `instance.lock`에 OS 배타 잠금(std `File::try_lock`)을 잡고,
//! 실패하면 `instance.focus` 신호 파일을 만들고 끝낸다. 첫 인스턴스는 UI
//! 스레드에서 신호 파일을 폴링해 창을 복원·포커스한다.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

/// 잠금 결과.
pub enum Acquire {
    /// 첫 인스턴스 — 잠금 핸들은 프로세스 수명 동안 쥐고 있어야 한다.
    Primary(File),
    /// 이미 실행 중 — 신호를 보냈다.
    Secondary,
}

fn lock_path(dir: &Path) -> PathBuf {
    dir.join("instance.lock")
}

pub fn focus_signal_path(dir: &Path) -> PathBuf {
    dir.join("instance.focus")
}

pub fn acquire(dir: &Path) -> std::io::Result<Acquire> {
    let f = OpenOptions::new().create(true).truncate(false).write(true).open(lock_path(dir))?;
    match f.try_lock() {
        Ok(()) => {
            // 이전 세션 잔여 신호는 지운다(첫 인스턴스가 자기 신호로 오인 방지).
            let _ = std::fs::remove_file(focus_signal_path(dir));
            Ok(Acquire::Primary(f))
        }
        Err(std::fs::TryLockError::WouldBlock) => {
            std::fs::write(focus_signal_path(dir), b"focus")?;
            Ok(Acquire::Secondary)
        }
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

/// 신호가 있으면 소비하고 true.
pub fn take_focus_signal(dir: &Path) -> bool {
    std::fs::remove_file(focus_signal_path(dir)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_acquire_signals_and_primary_consumes() {
        let dir = tempfile::tempdir().unwrap();
        let first = acquire(dir.path()).unwrap();
        assert!(matches!(first, Acquire::Primary(_)));
        assert!(!take_focus_signal(dir.path()));
        assert!(matches!(acquire(dir.path()).unwrap(), Acquire::Secondary));
        assert!(take_focus_signal(dir.path()), "두 번째 실행이 신호를 남김");
        assert!(!take_focus_signal(dir.path()), "신호는 1회 소비");
        drop(first);
        // 병렬 테스트가 자식 프로세스를 fork하면 exec 전 잠깐 fd를 물려받아 잠금이
        // 늦게 풀릴 수 있다(테스트 한정 경합) — 짧게 재시도.
        let mut ok = false;
        for _ in 0..50 {
            if matches!(acquire(dir.path()).unwrap(), Acquire::Primary(_)) {
                ok = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(ok, "첫 인스턴스 종료 후 재획득");
    }
}
