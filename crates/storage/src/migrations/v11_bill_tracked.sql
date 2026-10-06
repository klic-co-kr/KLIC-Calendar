-- 생활납기 추적 시작일(v11) — 신규 납기의 유령 누적 미납 차단 (스펙 2026-10-04 §6).
-- 누적 미납은 창 12개월의 무완납 달 수인데, 새로 만든 납기는 그 이전 달에
-- 존재하지 않았음에도 전부 미납으로 세어졌다("누적 미납 11" 클리어 불가).
-- tracked_on 이후 기간부터만 센다. NULL은 제한 없음(무제한 룩백) — NOT NULL은
-- ALTER ADD로 강제할 수 없어 nullable로 두고, 기존 행은 1970-01-01로 시드해
-- (룩백 전체 = 기존 동작) 결정적으로 만든다.
ALTER TABLE bills ADD COLUMN tracked_on TEXT;
UPDATE bills SET tracked_on = '1970-01-01' WHERE tracked_on IS NULL;
