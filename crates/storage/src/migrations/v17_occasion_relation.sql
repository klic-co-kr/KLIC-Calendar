-- 경조사 조사 관계(v17) — 장례의 본인상·부모상·조부상, 결혼의 자녀 결혼 등
-- 표시 세분화 (2026-10-06). kind 분류는 그대로(통계·필터 무손상)이고 관계
-- 표기만 더한다. 결합 표기 규칙은 domain display_label·display_title 단일 출처.
ALTER TABLE occasions ADD COLUMN relation TEXT;  -- NULL=미기입, 관계어만 저장("부모"·"조부" — "부모상" 조사 결합은 표시 몫)
