-- v7: 노트 폴더(계층·단일 소속)·태그(다중) + FTS5 trigram 검색 색인(스펙 2026-10-02 §1, §7).
CREATE TABLE folders (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    parent_id  TEXT REFERENCES folders(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL
);
CREATE INDEX idx_folders_parent ON folders(parent_id);
CREATE TABLE tags (
    name TEXT PRIMARY KEY NOT NULL COLLATE NOCASE
);
CREATE TABLE note_tags (
    note_id  TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
    tag_name TEXT NOT NULL COLLATE NOCASE REFERENCES tags(name) ON DELETE CASCADE,
    PRIMARY KEY (note_id, tag_name)
);
CREATE INDEX idx_note_tags_tag ON note_tags(tag_name);
ALTER TABLE notes ADD COLUMN folder_id TEXT REFERENCES folders(id) ON DELETE SET NULL;
CREATE INDEX idx_notes_folder ON notes(folder_id);
CREATE VIRTUAL TABLE notes_fts USING fts5(
    title, body,
    content='notes', content_rowid='rowid',
    tokenize='trigram'
);
INSERT INTO notes_fts(rowid, title, body) SELECT rowid, title, body FROM notes;
CREATE TRIGGER notes_fts_ai AFTER INSERT ON notes BEGIN
    INSERT INTO notes_fts(rowid, title, body) VALUES (new.rowid, new.title, new.body);
END;
CREATE TRIGGER notes_fts_ad AFTER DELETE ON notes BEGIN
    INSERT INTO notes_fts(notes_fts, rowid, title, body) VALUES ('delete', old.rowid, old.title, old.body);
END;
CREATE TRIGGER notes_fts_au AFTER UPDATE OF title, body ON notes
WHEN new.title <> old.title OR new.body <> old.body BEGIN
    INSERT INTO notes_fts(notes_fts, rowid, title, body) VALUES ('delete', old.rowid, old.title, old.body);
    INSERT INTO notes_fts(rowid, title, body) VALUES (new.rowid, new.title, new.body);
END;
