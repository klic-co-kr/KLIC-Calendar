-- 구독 브랜드 아이콘(v12) — 프리셋 기업 키("youtube" 등)를 구독 행에 영속한다.
-- NULL = 직접 입력(프리셋 없음) — 기존 행·커스텀 구독은 시드 없이 그대로 두어
-- 첫글자 제네릭 타일로 표시된다(되돌릴 이전 값이 없어 시드 불필요).
ALTER TABLE subscriptions ADD COLUMN icon TEXT;
