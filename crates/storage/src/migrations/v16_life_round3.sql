-- 생활 3차 확장(v16) — 인물 즐겨찾기, 인물 추가 기념일, 선물 기록, 구독 일시중지
-- 재개일·수동 순서, 저축 기여 로그, 경조사 사전 알림일 (2026-10-05).
-- 인물 즐겨찾기
ALTER TABLE people ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0;

-- 인물 추가 기념일 (생일 외: 결혼기념일·회갑·만난날 등, 연 반복)
CREATE TABLE person_dates (
    id TEXT PRIMARY KEY,
    person_id TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,      -- 자유 텍스트(예: '결혼기념일')
    date TEXT NOT NULL       -- YYYY-MM-DD (연·월·일 사용, 연 반복 계산은 파생 몫)
);
CREATE INDEX idx_person_dates_person ON person_dates(person_id, date);

-- 선물 기록 (준 선물/받은 선물 + 선물 아이디어) — 경조사 연동은 표시 수준(스키마 링크 없음)
CREATE TABLE gifts (
    id TEXT PRIMARY KEY,
    person_id TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    direction TEXT NOT NULL CHECK(direction IN ('given','received')),
    item TEXT NOT NULL,
    amount INTEGER,           -- NULL 허용(금액 미정)
    on_date TEXT NOT NULL,    -- YYYY-MM-DD; 아이디어는 등록일
    is_idea INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_gifts_person ON gifts(person_id, on_date);

-- 구독: 일시중지 재개일 + 수동 순서
ALTER TABLE subscriptions ADD COLUMN paused_until TEXT;  -- NULL=해당 없음, YYYY-MM-DD=재개 예정일(당일 재개). Paused 상태에서만 의미
ALTER TABLE subscriptions ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;

-- 저축 기여 로그 (append-only; current_amount와 병행)
CREATE TABLE saving_contributions (
    id TEXT PRIMARY KEY,
    saving_id TEXT NOT NULL REFERENCES savings(id) ON DELETE CASCADE,
    amount INTEGER NOT NULL,  -- 음수 허용(인출), current_amount 클램프(0 미만 금지)는 유스케이스 몫
    on_date TEXT NOT NULL
);
CREATE INDEX idx_saving_contributions_saving ON saving_contributions(saving_id, on_date);

-- 경조사 사전 알림일
ALTER TABLE occasions ADD COLUMN remind_days INTEGER;  -- NULL=알림 안 함, N=D-N 알림
