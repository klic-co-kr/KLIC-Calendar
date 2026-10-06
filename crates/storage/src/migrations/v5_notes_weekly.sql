-- v5: 노트 종류에 주간보고(weekly) 추가 — CHECK 변경은 테이블 재작성으로.
CREATE TABLE notes_v5 (
    id         TEXT PRIMARY KEY NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('daily', 'meeting', 'weekly')),
    date       TEXT NOT NULL,
    event_id   TEXT,
    title      TEXT NOT NULL DEFAULT '',
    body       TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    CHECK ((kind IN ('daily', 'weekly') AND event_id IS NULL) OR (kind = 'meeting' AND event_id IS NOT NULL))
);
INSERT INTO notes_v5 (id, kind, date, event_id, title, body, created_at, updated_at)
    SELECT id, kind, date, event_id, title, body, created_at, updated_at FROM notes;
DROP TABLE notes;
ALTER TABLE notes_v5 RENAME TO notes;
CREATE INDEX idx_notes_date ON notes(date);
CREATE UNIQUE INDEX ux_notes_daily ON notes(date) WHERE kind = 'daily';
CREATE UNIQUE INDEX ux_notes_weekly ON notes(date) WHERE kind = 'weekly';
CREATE UNIQUE INDEX ux_notes_meeting ON notes(event_id, date) WHERE kind = 'meeting';
