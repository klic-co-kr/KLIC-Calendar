//! 도메인 값 ↔ 컬럼 값 인코딩 (PRD §8.3, §10.3).
//!
//! 직렬화 규칙:
//! - timed 시각은 **원본 오프셋 보존** RFC 3339(`start_rfc3339`)와 **조회창
//!   쿼리용 UTC 고정 포맷 키**(`start_utc`)로 이중 저장한다. UTC 키는
//!   `SecondsFormat::Micros + use_z` 고정 포맷이라 사전식 정렬 == 시간 정렬이
//!   성립하므로 SQL 문자열 비교로 조회창 필터가 가능하다.
//! - 종일은 `YYYY-MM-DD` 2컬럼(end는 배타적 — 도메인 EC-AD-10과 동일
//!   불변식). 날짜 문자열 역시 사전식 == 시간 순서.
//! - chrono 타입은 `domain::chrono` 재수출만 사용한다 (PRD §7).

use domain::chrono::{DateTime, FixedOffset, NaiveDate, SecondsFormat, Utc};
use domain::{ProviderKind, Revision};
use serde::{Deserialize, Serialize};

use crate::error::{StorageError, StorageResult};

// ---------------------------------------------------------------------------
// ID 왕복 — serde 계약 경유
// ---------------------------------------------------------------------------

// storage는 Cargo.toml 의존 고정(§7)상 ulid에 직접 의존하지 않는다. ID newtype은
// domain이 serde 파생(ULID 문자열 직렬화)하므로 그 계약으로 왕복한다. 역직렬화는
// ULID 형식을 검증하므로 무효 ID가 canonical 상태로 들어오지 않는다.
pub(crate) fn id_to_string<T: Serialize>(id: &T) -> StorageResult<String> {
    serde_json::to_string(id).map_err(StorageError::from)
}

pub(crate) fn id_from_string<T: for<'de> Deserialize<'de>>(s: &str) -> StorageResult<T> {
    serde_json::from_str(s).map_err(StorageError::from)
}

/// row mapper(rusqlite::Result 시그니처) 안의 오류 변환기 — 도메인 해석
/// 실패를 rusqlite 오류로 감싼다.
pub(crate) fn row_err(e: impl std::fmt::Display) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::other(e.to_string())),
    )
}

/// timed 이벤트 원본 표기 — 오프셋 포함 RFC 3339 (§8.3: 오프셋만 저장하면
/// DST 이후 재계산이 불가능하므로 원본 오프셋과 tz 이름을 함께 보존).
pub fn rfc3339(dt: &DateTime<FixedOffset>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

/// 조회창 필터용 UTC 키. 고정 소수·`Z` 접미라 사전식 정렬 == 시간 정렬.
pub fn utc_key(dt: &DateTime<FixedOffset>) -> String {
    dt.with_timezone(&Utc).to_rfc3339_opts(SecondsFormat::Micros, true)
}

pub fn parse_rfc3339(s: &str) -> StorageResult<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(s)
        .map_err(|e| StorageError::Domain(format!("RFC 3339 파싱 실패({s}): {e}")))
}

pub fn date_key(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn parse_date(s: &str) -> StorageResult<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|e| StorageError::Domain(format!("날짜 파싱 실패({s}): {e}")))
}

/// [`Revision`] → (kind, value) 컬럼쌍. `Unversioned`는 kind만 기록한다 —
/// "개정 정보가 없는 원본"도 하나의 상태다 (PRD §8.2).
pub fn revision_to_columns(r: &Revision) -> (String, Option<String>) {
    match r {
        Revision::ETag(v) => ("etag".to_string(), Some(v.clone())),
        Revision::ChangeKey(v) => ("change-key".to_string(), Some(v.clone())),
        Revision::Sequence(v) => ("sequence".to_string(), Some(v.to_string())),
        Revision::Opaque(v) => ("opaque".to_string(), Some(v.clone())),
        Revision::Unversioned => ("unversioned".to_string(), None),
    }
}

pub fn revision_from_columns(kind: &str, value: Option<String>) -> StorageResult<Revision> {
    match kind {
        "etag" => Ok(Revision::ETag(value.unwrap_or_default())),
        "change-key" => Ok(Revision::ChangeKey(value.unwrap_or_default())),
        "sequence" => match value {
            Some(v) => v
                .parse::<u64>()
                .map(Revision::Sequence)
                .map_err(|_| invalid("revision-sequence", &v)),
            None => Err(invalid("revision", kind)),
        },
        "opaque" => Ok(Revision::Opaque(value.unwrap_or_default())),
        "unversioned" => Ok(Revision::Unversioned),
        other => Err(invalid("revision", other)),
    }
}

fn invalid(ty: &'static str, value: &str) -> StorageError {
    StorageError::InvalidEnum { ty, value: value.to_string() }
}

/// [`ProviderKind`] 문자열 파싱 — domain의 [`ProviderKind::as_str`] 역변환.
/// 알려진 provider 전부를 허용한다(v1 컷오프 전 예약값 포함 — 열거형에 이미
/// 존재하므로, §9.2).
pub fn provider_from_str(s: &str) -> StorageResult<ProviderKind> {
    match s {
        "local" => Ok(ProviderKind::Local),
        "ics" => Ok(ProviderKind::Ics),
        "google-calendar" => Ok(ProviderKind::GoogleCalendar),
        "google-tasks" => Ok(ProviderKind::GoogleTasks),
        "microsoft-graph" => Ok(ProviderKind::MicrosoftGraph),
        "caldav" => Ok(ProviderKind::CalDav),
        "notion" => Ok(ProviderKind::Notion),
        other => Err(invalid("provider", other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::chrono::TimeZone;

    #[test]
    fn utc_key_사전식_정렬이_시간_정렬과_일치한다() {
        let a = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap().fixed_offset();
        let b = Utc.with_ymd_and_hms(2027, 12, 31, 23, 59, 59).unwrap().fixed_offset();
        assert!(utc_key(&a) < utc_key(&b));
        assert_eq!(parse_rfc3339(&utc_key(&a)).unwrap(), a);
    }

    #[test]
    fn 원본_오프셋은_보존된다() {
        let tz = domain::TzName::new("Asia/Seoul").unwrap();
        let wall = NaiveDate::from_ymd_opt(2026, 9, 8)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap();
        let dt = tz.resolve_wall_clock(wall);
        let round = parse_rfc3339(&rfc3339(&dt)).unwrap();
        assert_eq!(round, dt);
        assert_eq!(rfc3339(&round), rfc3339(&dt));
    }

    #[test]
    fn revision_왕복() {
        for r in [
            Revision::ETag("\"x\"".into()),
            Revision::ChangeKey("k".into()),
            Revision::Sequence(7),
            Revision::Opaque("t".into()),
            Revision::Unversioned,
        ] {
            let (kind, value) = revision_to_columns(&r);
            assert_eq!(revision_from_columns(&kind, value).unwrap(), r);
        }
    }

    #[test]
    fn provider_왕복() {
        for p in [
            ProviderKind::Local,
            ProviderKind::Ics,
            ProviderKind::GoogleCalendar,
            ProviderKind::GoogleTasks,
            ProviderKind::MicrosoftGraph,
            ProviderKind::CalDav,
            ProviderKind::Notion,
        ] {
            assert_eq!(provider_from_str(p.as_str()).unwrap(), p);
        }
        assert!(provider_from_str("nope").is_err());
    }
}
