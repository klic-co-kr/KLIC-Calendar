-- 생활 2차 확장(v15) — 구독 체험·카테고리, 경조사 수수 구분 (2026-10-05).
ALTER TABLE subscriptions ADD COLUMN trial_end TEXT;
ALTER TABLE subscriptions ADD COLUMN category TEXT;
ALTER TABLE occasions ADD COLUMN direction TEXT;
UPDATE occasions SET direction = 'sent' WHERE direction IS NULL;
