-- 생활 대시보드(v10) — 인간관계 체크인·생활납기·구독 (스펙 2026-10-04 §4).
CREATE TABLE people (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    relation TEXT NOT NULL DEFAULT '기타',
    cycle_days INTEGER NOT NULL,
    memo TEXT,
    archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE checkins (
    id TEXT PRIMARY KEY,
    person_id TEXT NOT NULL REFERENCES people(id),
    checked_on TEXT NOT NULL,
    memo TEXT
);
CREATE INDEX idx_checkins_person ON checkins(person_id, checked_on);
CREATE TABLE bills (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    due_day INTEGER NOT NULL CHECK (due_day BETWEEN 1 AND 31),
    amount_hint INTEGER,
    memo TEXT,
    archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE bill_payments (
    id TEXT PRIMARY KEY,
    bill_id TEXT NOT NULL REFERENCES bills(id),
    period TEXT NOT NULL,
    paid_on TEXT NOT NULL,
    amount INTEGER,
    UNIQUE (bill_id, period)
);
CREATE TABLE subscriptions (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    amount INTEGER NOT NULL,
    cycle TEXT NOT NULL,
    anchor_on TEXT NOT NULL,
    status TEXT NOT NULL,
    started_on TEXT,
    cancelled_on TEXT,
    memo TEXT
);
