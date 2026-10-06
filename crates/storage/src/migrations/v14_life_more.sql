-- 생활 확장(v14) — 구독 결제 이력·생일·저축 목표 (GitHub 기능 조사 2026-10-05).
ALTER TABLE people ADD COLUMN birthday TEXT;
CREATE TABLE sub_payments (
    id TEXT PRIMARY KEY,
    sub_id TEXT NOT NULL REFERENCES subscriptions(id),
    paid_on TEXT NOT NULL,
    amount INTEGER NOT NULL
);
CREATE INDEX idx_sub_payments_sub ON sub_payments(sub_id, paid_on);
CREATE TABLE savings (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    target_amount INTEGER NOT NULL,
    current_amount INTEGER NOT NULL DEFAULT 0,
    archived INTEGER NOT NULL DEFAULT 0
);
