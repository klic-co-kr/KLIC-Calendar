-- 경조사 기록(v13) — 축의금·부의금 장부 (스펙 생활 대시보드 증분).
-- 인간관계(people)와는 별개 섹션 — 상대는 people과 연결하지 않는 자유 텍스트
-- 이름(name). 금액·메모는 기록 선택(NULL = 미입력 — 합계 제외·건수 포함).
CREATE TABLE occasions (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    date TEXT NOT NULL,
    amount INTEGER,
    memo TEXT
);
