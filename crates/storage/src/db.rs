//! Store — §7.1 동시성 계약의 이행.
//!
//! 계약( PRD §7.1 )과 이 구현의 대응:
//!
//! | §7.1 요구 | 이 구현 |
//! |---|---|
//! | rusqlite 동기 API, async는 상위에서 spawn_blocking | 런타임 의존 0 — 전 API 동기. application이 래핑한다 |
//! | `Connection`은 `Send`(비`Sync`) → 단일 writer 소유 | [`Store::writer`]가 `Mutex<Connection>`으로 **쓰기 경로를 단일화**한다. 잠금이 곧 writer 직렬화다 — 동기 컨텍스트의 "전용 채널" 상당 |
//! | 읽기는 읽기 전용 연결 풀 또는 동일 태스크 경유 | **읽기 연결을 분리**한다(판단 근거는 [`Store::reader`] doc). WAL 하에서 writer 트랜잭션 중에도 reader는 블록 없이 읽는다 |
//! | `journal_mode=WAL` + `busy_timeout` 5000ms 개시 설정 | [`open_writer`]의 개시 설정. WAL은 반환값을 검증한다 |
//! | 마이그레이션은 단일 writer에서 부팅 1회 | [`Store::open`]이 writer 연결 안에서만 [`crate::migrations::run_migrations`]를 호출한다 |
//!
//! 추가 개시 설정(§7.1 명시 밖 — 근거 주석):
//! - `foreign_keys=ON` — 스키마의 참조 무결성(calendar 없는 event 금지)을
//!   런타임에 강제. SQLite는 기본 OFF라서 명시가 필요하다.
//! - `synchronous=NORMAL` — WAL 표준 조합. 커밋마다 fsync를 강제하는 FULL과
//!   달리 앱 크래시에 안전하고(전원 손실 시 최신 트랜잭션만 소실 가능)
//!   쓰기 지연이 크게 준어 PRD §10.2 transactional upsert 부하에 적합하다.

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::Connection;

use crate::error::{StorageError, StorageResult};
use crate::migrations;

/// `busy_timeout` — §7.1 가칭 5000ms를 확정값으로 채택.
pub const BUSY_TIMEOUT_MS: u64 = 5000;

/// Store: 단일 writer 연결 소유 + 독립 reader 연결 공급.
pub struct Store {
    /// 데이터베이스 파일 경로. reader 연결을 열 때마다 재사용한다.
    path: std::path::PathBuf,
    /// 단일 writer — 모든 쓰기는 이 잠금을 통과해야 한다 (§7.1).
    writer: Mutex<Connection>,
}

impl Store {
    /// 파일 DB를 열고 개시 설정을 적용한 뒤 마이그레이션을 실행한다(§7.1 —
    /// 부팅 1회, 단일 writer에서).
    pub fn open(path: impl AsRef<Path>) -> StorageResult<Self> {
        let path = path.as_ref().to_path_buf();
        let writer = open_writer(&path)?;
        migrations::run_migrations(&writer)?;
        Ok(Self { path, writer: Mutex::new(writer) })
    }

    /// 쓰기 트랜잭션 경계 (§29 Storage 체크리스트 "transaction boundary 있음").
    ///
    /// 클로저가 `Ok`를 반환하면 커밋, `Err`면 **자동 롤백**(`Transaction`의
    /// Drop이 rollback) 후 오류를 전파한다. 실패 주입 테스트가 이 경계를
    /// 검증한다.
    pub fn write_tx<T>(
        &self,
        f: impl FnOnce(&rusqlite::Transaction<'_>) -> StorageResult<T>,
    ) -> StorageResult<T> {
        let mut conn = self.writer.lock().expect("writer 잠금 중독 — panic 전파");
        let tx = conn.transaction()?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    /// 단일 문 수준의 쓰기(트랜잭션 명시가 필요 없는 경우). 동일 writer 직렬화.
    pub fn write<T>(
        &self,
        f: impl FnOnce(&mut Connection) -> StorageResult<T>,
    ) -> StorageResult<T> {
        let mut conn = self.writer.lock().expect("writer 잠금 중독 — panic 전파");
        f(&mut conn)
    }

    /// 독립 읽기 연결(호출자 소유) — **읽기 연결을 분리한다**는 판단과 근거:
    ///
    /// 1. §7.1은 "읽기 전용 연결 풀 또는 동일 태스크 경유"를 허용한다. 풀은
    ///    비동기 런타임과 함께 쓸 때 실익이 있는데 storage는 런타임 의존이
    ///    금지다. rusqlite `Connection` 생성은 저렴하므로 호출 시 열어
    ///    반환하는 방식을 채택했다 — 연결 수명·스레드 이동은 호출자가 결정한다.
    /// 2. WAL 모드는 reader와 writer의 동시 접근을 허용하므로, 별도 읽기
    ///    연결은 §19.4 "concurrent read/write" 요구를 잠금 없이 충족한다.
    ///    단일 연결 공유(비`Sync`)로는 이 테스트 자체가 불가능했다.
    pub fn reader(&self) -> StorageResult<Connection> {
        open_reader(&self.path)
    }

    /// 일관 스냅숏 백업 — `VACUUM INTO`(WAL 반영·잠금 최소). `dest`가 이미
    /// 있으면 SQLite가 거부하므로 호출자가 새 경로를 준다.
    pub fn backup_to(&self, dest: impl AsRef<Path>) -> StorageResult<()> {
        let conn = self.reader()?;
        let dest = dest.as_ref().to_string_lossy().to_string();
        conn.execute("VACUUM INTO ?1", rusqlite::params![dest])?;
        Ok(())
    }

    /// 일일 자동 백업(Deskcal 관례) — `dir/calendar-YYYYMMDD.db`가 없으면
    /// 만들고, 가장 최근 `keep`개만 남긴다. 반환: 이번에 만든 파일 경로.
    pub fn daily_backup(
        &self,
        dir: impl AsRef<Path>,
        today: &str,
        keep: usize,
    ) -> StorageResult<Option<std::path::PathBuf>> {
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir).map_err(|e| crate::error::StorageError::Domain(format!("백업 IO: {e}")))?;
        let target = dir.join(format!("calendar-{today}.db"));
        let created = if target.exists() {
            None
        } else {
            self.backup_to(&target)?;
            Some(target)
        };
        let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
            .map_err(|e| crate::error::StorageError::Domain(format!("백업 IO: {e}")))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("calendar-") && n.ends_with(".db"))
            })
            .collect();
        files.sort();
        while files.len() > keep {
            let old = files.remove(0);
            let _ = std::fs::remove_file(old);
        }
        Ok(created)
    }

    /// 데이터베이스 무결성 검사 (§19.4 "corruption handling"의 감지 절반 —
    /// 복구는 백업/재동기화가 §10.4 정책이므로 storage는 판정만 공급한다).
    pub fn integrity_check(&self) -> StorageResult<String> {
        let conn = self.writer.lock().expect("writer 잠금 중독");
        let result: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        Ok(result)
    }
}

/// writer 연결 개시 — §7.1 설정 순서대로.
fn open_writer(path: &Path) -> StorageResult<Connection> {
    let conn = Connection::open(path)?;

    // journal_mode는 결과를 반환하는 PRAGMA라 query_row로 설정·검증을 한 번에.
    let mode: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        // WAL 실패는 계약 위반이다(§7.1) — 조용히 진행하지 않는다.
        return Err(StorageError::Domain(format!("journal_mode=WAL 설정 실패: {mode}")));
    }

    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))?;
    Ok(conn)
}

/// reader 연결 개시 — read-only 플래그로 실수로 인한 쓰기를 컴파일~실행
/// 양쪽에서 차단한다. busy_timeout·foreign_keys는 연결별 설정이므로 재적용.
fn open_reader(path: &Path) -> StorageResult<Connection> {
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
        | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
        | rusqlite::OpenFlags::SQLITE_OPEN_URI;
    let conn = Connection::open_with_flags(path, flags)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrations::current_version;

    fn temp_store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Store::open(dir.path().join("calendar.db")).expect("open");
        (dir, store)
    }

    #[test]
    fn open은_WAL과_마이그레이션을_개시한다() {
        let (_dir, store) = temp_store();
        let conn = store.reader().expect("reader");
        let mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(mode.to_ascii_lowercase(), "wal");
        assert_eq!(current_version(&conn).expect("version"), 17);
    }

    #[test]
    fn reader연결은_쓰기를_거부한다() {
        let (_dir, store) = temp_store();
        let conn = store.reader().expect("reader");
        let err = conn.execute("CREATE TABLE x(a)", []);
        assert!(err.is_err(), "read-only 연결의 쓰기는 실패해야 한다");
    }

    #[test]
    fn write_tx는_클로저_실패시_롤백한다() {
        let (_dir, store) = temp_store();
        store
            .write_tx(|tx| -> StorageResult<()> {
                tx.execute("CREATE TABLE probe(a)", [])?;
                Err(crate::error::StorageError::Domain("주입 실패".into()))
            })
            .unwrap_err();
        // 롤백 확인: 테이블이 존재하지 않아야 한다.
        store.write(|conn| {
            let n: i64 = conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='probe'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 0, "클로저 Err는 롤백돼야 한다");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn integrity_check는_정상을_반환한다() {
        let (_dir, store) = temp_store();
        assert_eq!(store.integrity_check().expect("check"), "ok");
    }
}
