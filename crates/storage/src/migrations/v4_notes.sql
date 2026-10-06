-- v4: 로컬 구조화 노트(업무일지·회의 노트). provider 동기화 대상 아님.
CREATE TABLE notes (
    id         TEXT PRIMARY KEY NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('daily', 'meeting')),
    date       TEXT NOT NULL,
    event_id   TEXT,
    title      TEXT NOT NULL DEFAULT '',
    body       TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    CHECK ((kind = 'daily' AND event_id IS NULL) OR (kind = 'meeting' AND event_id IS NOT NULL))
);
CREATE INDEX idx_notes_date ON notes(date);
-- 업무일지는 날짜당 1개, 회의 노트는 (일정, 회차 날짜)당 1개.
CREATE UNIQUE INDEX ux_notes_daily ON notes(date) WHERE kind = 'daily';
CREATE UNIQUE INDEX ux_notes_meeting ON notes(event_id, date) WHERE kind = 'meeting';
