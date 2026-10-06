-- v9 (2026-10-04): 일정 카테고리 — 색상 필터 대체, 사용자 정의 일정 유형.
-- 계획 docs/superpowers/plans/2026-10-04-categories.md
-- 카테고리는 로컬 전용 주석: 원격 전파 없음, events.category_id는
-- event_repository upsert의 DO UPDATE SET에 없다(동기화 보존 계약).
CREATE TABLE categories (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    icon       TEXT NOT NULL,
    color      TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

-- 컬럼은 반드시 끝에 추가 — EVENT_COLUMNS 위치 매핑(row_to_event) 안전성.
ALTER TABLE events ADD COLUMN category_id TEXT NULL;
