-- v1 초기 스키마 — PRD §10.3 테이블 13종.
--
-- 설계 결정(스키마 수준):
-- - 시간 컬럼 분해: timed는 원본 표기(start/end_rfc3339, 오프셋 포함)와
--   조회창 쿼리용 UTC 키(start/end_utc)로 이중 저장한다. UTC 키는 고정
--   포맷(RFC3339 Micros + Z)이라 사전식 비교 == 시간 비교. 종일은
--   YYYY-MM-DD 2컬럼(end는 배타적, EC-AD-10). 모두 조인 없는 인덱스 스캔
--   대상이다 (§10.4 범위 동기화).
-- - EC-DST-07/EC-RR-14(스키마 부분): timed 행의 tz 결측 금지를 CHECK로
--   강제한다. 종일은 floating(존 독립, EC-AD-05)이 도메인 정의라 tz 없음이
--   정직한 값이다 — NOT NULL 전면 강제는 가짜 존을 기록하게 만들므로
--   `is_all_day=1 OR tz IS NOT NULL`로 정확히 강제한다.
-- - JSON은 정본이 아니라 내부 구조 캐리어다(§29 "JSON blob 정본 금지"):
--   이벤트 본체·조회 키·revision은 모두 컬럼 분해되고, 반복 규칙 중
--   RECURRENCE-ID 회차는 event_exceptions 행으로 분해해 행이 정본이다.
-- - secret 원문 컬럼은 존재하지 않는다(§16.1) — 계정은 비민속 metadata만.

-- 1) accounts — provider 계정 비민감 metadata. provider='local' 행으로
--    provider 없는 로컬 계정도 표현한다(§10.3).
CREATE TABLE accounts (
    id           TEXT PRIMARY KEY NOT NULL,   -- ULID 문자열 (§8.1)
    provider     TEXT NOT NULL,
    display_name TEXT,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
);

-- 2) calendars — canonical calendar metadata, color, visibility.
CREATE TABLE calendars (
    id               TEXT PRIMARY KEY NOT NULL,
    account_id       TEXT NOT NULL REFERENCES accounts(id),
    provider         TEXT NOT NULL,
    remote_id        TEXT,
    title            TEXT NOT NULL,
    color_background TEXT NOT NULL,           -- #RRGGBB (CalendarColor 검증은 도메인)
    color_foreground TEXT,
    visible          INTEGER NOT NULL DEFAULT 1 CHECK (visible IN (0, 1)),
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL
);
CREATE UNIQUE INDEX idx_calendars_remote
    ON calendars(account_id, remote_id) WHERE remote_id IS NOT NULL;

-- 3) events — canonical event current snapshot.
CREATE TABLE events (
    id                    TEXT PRIMARY KEY NOT NULL,
    calendar_id           TEXT NOT NULL REFERENCES calendars(id),
    -- canonical SourceRef 비정규화(§8.1): 참조 테이블(event_remote_refs)은
    -- 복수 계정 매핑을 허용하므로 "이 행의 정본 출처"는 행 자체에 있어야
    -- 한다. tombstone 생성도 이 열들로 조인 없이 결정된다.
    account_id            TEXT NOT NULL REFERENCES accounts(id),
    provider              TEXT NOT NULL,
    remote_id             TEXT,
    title                 TEXT NOT NULL,
    is_all_day            INTEGER NOT NULL CHECK (is_all_day IN (0, 1)),
    -- timed 전용: 원본 오프셋 보존 RFC3339 + UTC 조회 키
    start_rfc3339         TEXT,
    end_rfc3339           TEXT,
    start_utc             TEXT,
    end_utc               TEXT,
    -- allday 전용: DATE 2컬럼, end는 배타적
    start_date            TEXT,
    end_date_exclusive    TEXT,
    -- EC-DST-07/EC-RR-14: timed는 tz 결측 금지(NOT NULL 강제의 이행)
    tz                    TEXT CHECK (is_all_day = 1 OR tz IS NOT NULL),
    -- 조회창 필터용 분해 컬럼(§10.4): 반복 규칙 보유 여부와 규칙 종료 키.
    -- 종료 반복(UNTIL)은 이 키로 창 필터에서 제외 가능 — 무한 반복은
    -- NULL로 유지되어 후보에서 빠지지 않는다.
    is_recurring          INTEGER NOT NULL DEFAULT 0 CHECK (is_recurring IN (0, 1)),
    recurrence_json       TEXT,   -- 규칙 본문(EXDATE 포함) — RECURRENCE-ID 회차는 event_exceptions가 정본
    recurrence_until_key  TEXT,   -- UNTIL 종료 날짜 YYYY-MM-DD, 무한 반복은 NULL
    location              TEXT,
    attendees_json        TEXT NOT NULL DEFAULT '[]',
    reminders_json        TEXT NOT NULL DEFAULT '[]',
    color_json            TEXT,
    revision_kind         TEXT NOT NULL,
    revision_value        TEXT,
    created_at            TEXT NOT NULL,
    updated_at            TEXT NOT NULL,
    CHECK (
        (is_all_day = 1 AND start_date IS NOT NULL AND end_date_exclusive IS NOT NULL
            AND start_rfc3339 IS NULL AND end_rfc3339 IS NULL
            AND start_utc IS NULL AND end_utc IS NULL)
     OR (is_all_day = 0 AND start_rfc3339 IS NOT NULL AND end_rfc3339 IS NOT NULL
            AND start_utc IS NOT NULL AND end_utc IS NOT NULL
            AND start_date IS NULL AND end_date_exclusive IS NULL)
    ),
    CHECK (is_all_day = 0 OR end_date_exclusive IS NULL
        OR end_date_exclusive > start_date)  -- EC-AD-10: end ≤ start 거부
);
CREATE INDEX idx_events_range_timed   ON events(start_utc, end_utc);
CREATE INDEX idx_events_range_allday  ON events(start_date, end_date_exclusive);
CREATE INDEX idx_events_calendar      ON events(calendar_id);
CREATE INDEX idx_events_recurring     ON events(is_recurring) WHERE is_recurring = 1;

-- 4) event_exceptions — RECURRENCE-ID 회차(삭제·수정)와 원본 규칙 매핑.
--    cancelled=1(삭제 회차)일 때 when_json은 NULL, 수정 회차는 EventTime 직렬화.
CREATE TABLE event_exceptions (
    event_id      TEXT NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    original_date TEXT NOT NULL,              -- 마스터 규칙상 원본 회차 (YYYY-MM-DD)
    cancelled     INTEGER NOT NULL CHECK (cancelled IN (0, 1)),
    when_json     TEXT,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL,
    PRIMARY KEY (event_id, original_date),
    CHECK (cancelled = 1 OR when_json IS NOT NULL)
);

-- 5) event_remote_refs — provider/account/remote id/revision mapping.
CREATE TABLE event_remote_refs (
    event_id      TEXT NOT NULL REFERENCES events(id) ON DELETE CASCADE,
    account_id    TEXT NOT NULL REFERENCES accounts(id),
    provider      TEXT NOT NULL,
    remote_id     TEXT NOT NULL,
    revision_kind TEXT,
    revision_value TEXT,
    synced_at     TEXT NOT NULL,
    PRIMARY KEY (provider, account_id, remote_id)
);
CREATE INDEX idx_refs_by_event ON event_remote_refs(event_id);

-- 6) event_tombstones — 로컬 삭제 표식(§10.3). GC는 원본 provider가 영구
--    삭제를 확인한 뒤에만(application이 purge 호출). 로컬 생성 이벤트는
--    remote_id가 없으므로 PK는 event_id, 원격 부활 방지 조회는 인덱스.
CREATE TABLE event_tombstones (
    event_id    TEXT PRIMARY KEY NOT NULL,
    calendar_id TEXT,
    account_id  TEXT NOT NULL,
    provider    TEXT NOT NULL,
    remote_id   TEXT,
    deleted_at  TEXT NOT NULL
);
CREATE INDEX idx_tombstones_remote ON event_tombstones(account_id, remote_id);
CREATE INDEX idx_tombstones_deleted ON event_tombstones(deleted_at);

-- 7) sync_cursors — syncToken/deltaLink/getctag 등 cursor.
--    account 수준 커서를 위해 calendar_id에 '' 스코프 센티널을 쓴다 — 복합
--    PK는 NULL을 허용하지 않기 때문이다. 이 센티넬은 cursor 스코프 키로만
--    쓰이며 데이터 값이 아니다(SourceRef의 remote_id 센티넬 금지와 무관).
CREATE TABLE sync_cursors (
    account_id  TEXT NOT NULL REFERENCES accounts(id),
    calendar_id TEXT NOT NULL DEFAULT '',
    cursor_kind TEXT NOT NULL,
    value       TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    PRIMARY KEY (account_id, calendar_id, cursor_kind)
);

-- 8) tasks — 할 일 정본(§9.0.2). due는 날짜 전용(EC-LG-03 — 시각 성분 차단).
CREATE TABLE tasks (
    id             TEXT PRIMARY KEY NOT NULL,
    account_id     TEXT NOT NULL REFERENCES accounts(id),
    provider       TEXT NOT NULL,
    remote_id      TEXT,
    title          TEXT NOT NULL,
    notes          TEXT,
    status         TEXT NOT NULL CHECK (status IN ('needs-action', 'completed')),
    due            TEXT,                      -- YYYY-MM-DD
    completed_at   TEXT,                      -- UTC RFC3339
    tasklist       TEXT,
    position       TEXT,
    revision_kind  TEXT NOT NULL,
    revision_value TEXT,
    created_at     TEXT NOT NULL,
    updated_at     TEXT NOT NULL
);
CREATE INDEX idx_tasks_list   ON tasks(account_id, tasklist, position);
CREATE INDEX idx_tasks_status ON tasks(status);

-- 9) settings — versioned application settings. version은 쓰기마다 증가하며
--    낙관적 동시성 제어(CAS)에 쓴다.
CREATE TABLE settings (
    key        TEXT PRIMARY KEY NOT NULL,
    value_json TEXT NOT NULL,
    version    INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT NOT NULL
);

-- 10) overlay_instances — monitor, position, size, mode, opacity, lock.
CREATE TABLE overlay_instances (
    id         TEXT PRIMARY KEY NOT NULL,
    monitor_id TEXT NOT NULL,
    pos_x      REAL NOT NULL,
    pos_y      REAL NOT NULL,
    width      REAL NOT NULL,
    height     REAL NOT NULL,
    mode       TEXT NOT NULL,
    opacity    REAL NOT NULL CHECK (opacity >= 0 AND opacity <= 1),
    locked     INTEGER NOT NULL DEFAULT 0 CHECK (locked IN (0, 1)),
    z_order    INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);
CREATE INDEX idx_overlay_monitor ON overlay_instances(monitor_id);

-- 11) outbox — offline create/update/delete retry queue. next_attempt_at은
--     지수 backoff 스케줄 결과(repository가 기록).
CREATE TABLE outbox (
    id              TEXT PRIMARY KEY NOT NULL,
    op              TEXT NOT NULL,
    payload_json    TEXT NOT NULL,
    status          TEXT NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'failed', 'done')),
    attempts        INTEGER NOT NULL DEFAULT 0,
    max_attempts    INTEGER NOT NULL DEFAULT 8,
    next_attempt_at TEXT NOT NULL,
    last_error      TEXT,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL
);
CREATE INDEX idx_outbox_due ON outbox(status, next_attempt_at);

-- 12) notifications — 발화 예정 알림 큐(§32.1). 장치 재부팅·앱 재시작 후
--     복원 원본이다. event_id에 FK를 걸지 않는다: 이벤트 삭제 후에도
--     tombstone/GC 주기와 무관하게 큐 이력이 남아야 복원·중복 양제가 가능.
CREATE TABLE notifications (
    id                 TEXT PRIMARY KEY NOT NULL,
    event_id           TEXT,
    original_date      TEXT,                -- 반복 회차 알림 식별용 RECURRENCE-ID
    kind               TEXT NOT NULL CHECK (kind IN ('before-start', 'absolute')),
    minutes_before     INTEGER,
    fire_at_utc        TEXT NOT NULL,
    status             TEXT NOT NULL DEFAULT 'scheduled'
                       CHECK (status IN ('scheduled', 'snoozed', 'fired', 'cancelled')),
    snoozed_until_utc  TEXT,
    fired_at_utc       TEXT,
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL,
    CHECK (kind != 'before-start' OR minutes_before IS NOT NULL)
);
CREATE INDEX idx_notifications_due ON notifications(status, fire_at_utc);

-- 13) migrations — schema/data migration history (프레임워크가 개시 때
--     이미 생성하므로 IF NOT EXISTS — §28 idempotent).
CREATE TABLE IF NOT EXISTS migrations (
    version    INTEGER PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    applied_at TEXT NOT NULL
);
