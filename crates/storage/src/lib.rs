//! # storage — SSOT 저장소 (PRD §7, §10.3, §10.4, §28)
//!
//! 모든 데이터가 통과하는 임계경로다. 이 crate이 지키는 계약:
//!
//! ## §7.1 동시성 계약
//! - rusqlite 동기 API만 쓴다. async 경계는 application이 `spawn_blocking`
//!   으로 감싼다 — 이 crate은 런타임 의존이 없다.
//! - 쓰기는 [`Store`]가 소유한 **단일 writer 연결**(Mutex 직렬화)로만 간다.
//!   읽기는 [`Store::reader`]의 독립 read-only 연결로 분리한다 — WAL 하에서
//!   writer 트랜잭션 중에도 reader는 블록 없이 읽는다.
//! - 개시 설정: `journal_mode=WAL`, `busy_timeout=5000ms`([`BUSY_TIMEOUT_MS`]),
//!   `synchronous=NORMAL`, `foreign_keys=ON`.
//! - 마이그레이션은 [`Store::open`]이 단일 writer에서 부팅 1회 실행한다(§28).
//!
//! ## 스키마
//! §10.3 테이블 13종을 v1으로 만든다 — [`migrations`] 참조. 시간 컬럼은
//! 조회창 쿼리가 가능하도록 분해한다(timed = 원본 RFC3339 + UTC 조회 키,
//! 종일 = DATE 2컬럼 배타적 end).
//!
//! ## §29 Storage 체크리스트 대응
//! - migration version 존재 → `migrations` 테이블 기록·재실행 멱등
//! - transaction boundary → [`Store::write_tx`] + repository `_in` 변형
//! - JSON blob 정본 금지 → 본체·조회 키·revision은 컬럼 분해, JSON은 내부
//!   구조 캐리어뿐(RECURRENCE-ID 회차는 행 테이블이 정본)
//! - secret 원문 없음 → 계정은 비민감 metadata만(§16.1 — 토큰은 secure-store)
//!
//! 금지 import 점검(§29): Dioxus·Provider SDK·OS API import는 이 crate에
//! 존재하지 않는다. chrono는 `domain::chrono` 재수출만 사용한다.

pub mod bill_repository;
pub mod calendar_repository;
pub mod category_repository;
pub mod cursor_repository;
pub mod db;
pub mod encoding;
pub mod error;
pub mod event_repository;
pub mod folder_repository;
pub mod gift_repository;
pub mod migrations;
pub mod note_repository;
pub mod notification_repository;
pub mod occasion_repository;
pub mod outbox_repository;
pub mod person_repository;
pub mod saving_repository;
pub mod settings_repository;
pub mod subscription_repository;
pub mod tag_repository;
pub mod task_repository;

pub use db::{Store, BUSY_TIMEOUT_MS};
pub use error::{StorageError, StorageResult};
