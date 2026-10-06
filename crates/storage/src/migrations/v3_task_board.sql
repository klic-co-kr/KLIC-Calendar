-- v3: 할 일 보드(진행 중)·하위 할 일(한 단계). 로컬 전용 열.
ALTER TABLE tasks ADD COLUMN in_progress INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN parent_id TEXT;
CREATE INDEX idx_tasks_parent ON tasks(parent_id);
