-- v8: 노트 휴지통 — 소프트 삭제 표식(스펙 2026-10-03 배치 3 §4).
-- deleted_at이 NULL이면 살아 있는 노트. 목록·검색·마커는 NULL만, 휴지통 조회는 NOT NULL만.
ALTER TABLE notes ADD COLUMN deleted_at TEXT;
CREATE INDEX idx_notes_trash ON notes(deleted_at) WHERE deleted_at IS NOT NULL;

-- 슬롯 노트(업무일지·주간보고·회의) unique 인덱스는 "살아 있는" 노트에만 적용한다 —
-- 휴지통에 있어도 같은 날짜·일정의 새 노트를 만들 수 있어야 한다(v4·v5·v6 재작성 관례).
DROP INDEX ux_notes_daily;
CREATE UNIQUE INDEX ux_notes_daily ON notes(date) WHERE kind = 'daily' AND deleted_at IS NULL;
DROP INDEX ux_notes_weekly;
CREATE UNIQUE INDEX ux_notes_weekly ON notes(date) WHERE kind = 'weekly' AND deleted_at IS NULL;
DROP INDEX ux_notes_meeting;
CREATE UNIQUE INDEX ux_notes_meeting ON notes(event_id, date) WHERE kind = 'meeting' AND deleted_at IS NULL;
