-- v6: 자유 메모(memo)·고정(pinned). CHECK 변경은 테이블 재작성으로(v5 방식).
-- 정렬은 julianday(updated_at) — 저장 형식의 소수 자릿수가 가변이라 문자열 인덱스는 두지 않는다.
CREATE TABLE notes_v6 (
    id         TEXT PRIMARY KEY NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('daily', 'meeting', 'weekly', 'memo')),
    date       TEXT NOT NULL,
    event_id   TEXT,
    title      TEXT NOT NULL DEFAULT '',
    body       TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    pinned     INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    CHECK ((kind IN ('daily', 'weekly', 'memo') AND event_id IS NULL)
        OR (kind = 'meeting' AND event_id IS NOT NULL))
);
INSERT INTO notes_v6 (id, kind, date, event_id, title, body, created_at, updated_at, pinned)
    SELECT id, kind, date, event_id, title, body, created_at, updated_at, 0 FROM notes;
DROP TABLE notes;
ALTER TABLE notes_v6 RENAME TO notes;
CREATE INDEX idx_notes_date ON notes(date);
CREATE UNIQUE INDEX ux_notes_daily ON notes(date) WHERE kind = 'daily';
CREATE UNIQUE INDEX ux_notes_weekly ON notes(date) WHERE kind = 'weekly';
CREATE UNIQUE INDEX ux_notes_meeting ON notes(event_id, date) WHERE kind = 'meeting';
