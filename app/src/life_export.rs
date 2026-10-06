//! 생활 데이터 I/O(v15·v16) — CSV 내보내기·JSON 백업·가져오기 파일 읽기.
//!
//! 규격은 application `life_io::LifeExport`(11개 목록 + exported_at)이 단일
//! 출처다 — JSON 백업은 이 문서를 serde로 그대로 직렬화하고, CSV는 같은
//! 문서의 정본 구역(구역마다 머리행)으로 편다. 저장 경로는 노트 내보내기
//! 선례(`notes::export_note`)를 따른다 — 데이터 폴더 `exports/`에 직접 쓰고
//! noticebar로 경로를 알린다(별도 저장 대화상자 없음).
//!
//! 순수 함수(`to_life_csv`·`export_doc`)는 단위 테스트 대상 — 파일·UiState
//! 경로는 그 위의 얇은 층이다.

use application::chrono::{DateTime, FixedOffset, Utc};
use application::usecases::life_io::LifeExport;
use application::LoadLifeResult;
use dioxus::prelude::*;

use crate::state::UiState;
use crate::viewmodel;

/// 내보내기 문서 조립 — LoadLife 스냅샷 11개 목록을 그대로 옮기고
/// `exported_at`은 표시 존 현재 시각으로 찍는다(life_io 모듈 문서 계약).
pub fn export_doc(life: &LoadLifeResult, now: DateTime<FixedOffset>) -> LifeExport {
    LifeExport {
        bills: life.bills.clone(),
        payments: life.payments.clone(),
        subscriptions: life.subs.clone(),
        sub_payments: life.sub_payments.clone(),
        people: life.people.clone(),
        checkins: life.checkins.clone(),
        occasions: life.occasions.clone(),
        savings: life.savings.clone(),
        person_dates: life.person_dates.clone(),
        gifts: life.gifts.clone(),
        saving_contributions: life.saving_contributions.clone(),
        exported_at: now,
    }
}

/// CSV 필드 이스케이프 — 쉼표·따옴표·줄바꿈이 있으면 감싸고 따옴표를 두 배로
/// (export.rs `csv_field`와 같은 규칙 — 단일 출처 후보지만 calendar 표준
/// RFC 4180 그대로다).
fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// 빈 칸 표기 — None 필드(메모·금액·생일 등)는 빈 열로.
fn opt<T: std::fmt::Display>(v: Option<T>) -> String {
    v.map(|x| x.to_string()).unwrap_or_default()
}

/// 자유 텍스트 빈 칸 — None은 빈 열, Some은 [`csv_field`] 이스케이프.
fn opt_text(v: Option<&str>) -> String {
    v.map(csv_field).unwrap_or_default()
}

/// 구독 주기 표기 — 도메인에 문자열 헬퍼가 없어(status_str과 달리
/// cycle_str이 없다) 여기서 정의. 저장 표기 관례(status_str "active" 등
/// 영문 snake)에 맞춘다: "monthly" / "yearly".
fn cycle_str(c: domain::SubCycle) -> &'static str {
    match c {
        domain::SubCycle::Monthly => "monthly",
        domain::SubCycle::Yearly => "yearly",
    }
}

fn push_section(out: &mut String, title: &str, header: &[&str], rows: Vec<String>) {
    // 구역 구분 빈 줄 — 첫 구역 앞(BOM 직후)에는 넣지 않는다.
    if out.trim_start_matches('\u{feff}').ends_with("\r\n") {
        out.push_str("\r\n");
    }
    out.push_str(&csv_field(title));
    out.push_str("\r\n");
    if rows.is_empty() {
        return; // 빈 구역은 머리행 없이 제목만 — 구역 존재는 알리고 열 계약은 없다
    }
    out.push_str(&header.join(","));
    out.push_str("\r\n");
    for r in rows {
        out.push_str(&r);
        out.push_str("\r\n");
    }
}

/// LifeExport 문서 → 생활 CSV(UTF-8 BOM·CRLF — Outlook CSV와 같은 Excel
/// 한글 규칙). 정본 구역(제목행 + 머리행 + 데이터행) 8개 — 사람이 읽는
/// 표기용이고 전체 왕복 정본은 JSON 백업이다. 구역 순서는 LifeExport
/// 필드 순서. 이름·메모 같은 자유 텍스트는 csv_field로 감싼다.
pub fn to_life_csv(doc: &LifeExport) -> String {
    let mut out = String::from("\u{feff}");
    push_section(
        &mut out,
        "납기",
        &["이름", "납기일", "예상금액", "메모", "보관"],
        doc.bills
            .iter()
            .map(|b| {
                [csv_field(&b.name), b.due_day.to_string(), opt(b.amount_hint), opt_text(b.memo.as_deref()), b.archived.to_string()].join(",")
            })
            .collect(),
    );
    push_section(
        &mut out,
        "완납기록",
        &["납기ID", "기간", "완납일", "금액"],
        doc.payments
            .iter()
            .map(|p| [p.bill_id.to_string(), csv_field(&p.period), p.paid_on.to_string(), opt(p.amount)].join(","))
            .collect(),
    );
    push_section(
        &mut out,
        "구독",
        // 열 순서 = 머리행 그대로. 주기는 cycle_str("monthly"/"yearly" —
        // status_str과 같은 영문 저장 표기), 상태는 status_str.
        &["이름", "금액", "주기", "기준일", "상태", "카테고리", "체험종료일", "아이콘", "메모"],
        doc.subscriptions
            .iter()
            .map(|s| {
                [
                    csv_field(&s.name),
                    s.amount.to_string(),
                    cycle_str(s.cycle).to_string(),
                    s.anchor_on.to_string(),
                    domain::status_str(s.status).to_string(),
                    opt(s.category.as_deref()),
                    opt(s.trial_end),
                    opt(s.icon.as_deref()),
                    opt_text(s.memo.as_deref()),
                ]
                .join(",")
            })
            .collect(),
    );
    push_section(
        &mut out,
        "구독결제기록",
        &["구독ID", "결제일", "금액"],
        doc.sub_payments
            .iter()
            .map(|p| [p.sub_id.to_string(), p.paid_on.to_string(), p.amount.to_string()].join(","))
            .collect(),
    );
    push_section(
        &mut out,
        "인물",
        &["이름", "관계", "주기(일)", "생일", "메모", "보관"],
        doc.people
            .iter()
            .map(|p| {
                [csv_field(&p.name), csv_field(&p.relation), p.cycle_days.to_string(), opt(p.birthday), opt_text(p.memo.as_deref()), p.archived.to_string()]
                    .join(",")
            })
            .collect(),
    );
    push_section(
        &mut out,
        "체크인기록",
        &["인물ID", "기록일", "메모"],
        doc.checkins
            .iter()
            .map(|c| [c.person_id.to_string(), c.checked_on.to_string(), opt_text(c.memo.as_deref())].join(","))
            .collect(),
    );
    push_section(
        &mut out,
        "경조사",
        // 관계(v17) — 관계어 그대로("부모"·"조부"), 미기입은 빈 칸. 종류 열은
        // kind 분류 표기 그대로(표시 결합 라벨이 아니다 — 가져오기 역변환 대상).
        &["날짜", "종류", "상대", "관계", "수수", "금액", "메모"],
        doc.occasions
            .iter()
            .map(|o| {
                [
                    o.date.to_string(),
                    o.kind.display().to_string(),
                    csv_field(&o.name),
                    opt_text(o.relation.as_deref()),
                    o.direction.display().to_string(),
                    opt(o.amount),
                    opt_text(o.memo.as_deref()),
                ]
                .join(",")
            })
            .collect(),
    );
    push_section(
        &mut out,
        "저축",
        &["이름", "목표액", "현재액", "보관"],
        doc.savings
            .iter()
            .map(|g| [csv_field(&g.name), g.target_amount.to_string(), g.current_amount.to_string(), g.archived.to_string()].join(","))
            .collect(),
    );
    out
}

/// 내보내기 파일명 — "life-YYYYMMDD"(표시 존 오늘). 확장자는 호출부가 붙인다.
fn export_base_name() -> String {
    let tz = crate::context::ctx().view_tz.clone();
    let today = viewmodel::today(&tz);
    format!("life-{}", today.format("%Y%m%d"))
}

/// 같은 날 재내보내기는 (2) 번호로 피한다 — 노트 내보내기 선례(기존 파일
/// 덮어쓰지 않음).
fn uniqued(path: std::path::PathBuf, ext: &str) -> std::path::PathBuf {
    let mut p = path;
    let mut k = 2;
    while p.exists() {
        let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("life").to_string();
        p = p.with_file_name(format!("{stem} ({k}).{ext}"));
        k += 1;
    }
    p
}

/// 생활 CSV 내보내기 — 스냅샷이 없으면 안내만. 성공은 noticebar에 경로.
pub fn export_csv(ui: &mut UiState) {
    let Some(life) = ui.life.read().clone() else {
        ui.notice.set(Some("내보낼 생활 데이터가 없습니다".to_string()));
        return;
    };
    let dir = crate::context::data_dir_current().join("exports");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        ui.error.set(Some(format!("내보내기 폴더 생성 실패: {e}")));
        return;
    }
    let doc = export_doc(&life, Utc::now().fixed_offset());
    let path = uniqued(dir.join(format!("{}.csv", export_base_name())), "csv");
    if let Err(e) = std::fs::write(&path, to_life_csv(&doc)) {
        ui.error.set(Some(format!("CSV 내보내기 실패: {e}")));
        return;
    }
    ui.notice.set(Some(format!("CSV 내보냈습니다: {}", path.display())));
}

/// 생활 JSON 백업 — LifeExport 규격 그대로(가져오기가 같은 문서를 읽는다).
pub fn export_json(ui: &mut UiState) {
    let Some(life) = ui.life.read().clone() else {
        ui.notice.set(Some("백업할 생활 데이터가 없습니다".to_string()));
        return;
    };
    let dir = crate::context::data_dir_current().join("exports");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        ui.error.set(Some(format!("내보내기 폴더 생성 실패: {e}")));
        return;
    }
    let doc = export_doc(&life, Utc::now().fixed_offset());
    let body = match serde_json::to_string_pretty(&doc) {
        Ok(b) => b,
        Err(e) => {
            ui.error.set(Some(format!("JSON 직렬화 실패: {e}")));
            return;
        }
    };
    let path = uniqued(dir.join(format!("{}.json", export_base_name())), "json");
    if let Err(e) = std::fs::write(&path, body) {
        ui.error.set(Some(format!("JSON 백업 실패: {e}")));
        return;
    }
    ui.notice.set(Some(format!("JSON 백업했습니다: {}", path.display())));
}

/// 가져오기 파일 읽기 — 크기 상한(10MB, 유스케이스 가드와 같은 값)을 읽기
/// 단계에서 먼저 검사해 비정상 큰 파일을 문자열로 올리지 않는다.
/// (파일명, payload JSON 원문).
pub fn read_import_payload(path: &std::path::Path) -> Result<(String, String), String> {
    const MAX_BYTES: u64 = 10_000_000;
    let len = std::fs::metadata(path).map_err(|e| format!("파일을 읽을 수 없습니다: {e}"))?.len();
    if len > MAX_BYTES {
        return Err("가져오기 파일이 10MB 상한을 넘습니다".to_string());
    }
    let payload =
        std::fs::read_to_string(path).map_err(|e| format!("파일을 읽을 수 없습니다: {e}"))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("life.json")
        .to_string();
    Ok((name, payload))
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::chrono::NaiveDate;
    use domain::{
        Bill, BillId, Occasion, OccasionDirection, OccasionId, OccasionKind, Person, PersonId,
        SavingGoal, SavingGoalId, SubCycle, SubStatus, Subscription, SubscriptionId,
    };

    fn d(y: i32, m: u32, dd: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, dd).unwrap()
    }

    fn doc() -> LifeExport {
        let sub = Subscription {
            id: SubscriptionId::generate(),
            name: "넷플릭스, 프리미엄".into(),
            amount: 17_000,
            cycle: SubCycle::Monthly,
            anchor_on: d(2026, 9, 25),
            status: SubStatus::Active,
            started_on: None,
            cancelled_on: None,
            memo: Some("가족 공유".into()),
            icon: Some("netflix".into()),
            trial_end: Some(d(2026, 10, 20)),
            category: Some("스트리밍".into()),
            paused_until: None,
            sort_order: 0,
        };
        let occ = Occasion {
            id: OccasionId::generate(),
            kind: OccasionKind::Wedding,
            name: "김철수".into(),
            date: d(2026, 6, 12),
            amount: Some(100_000),
            memo: Some("따옴표 \"와, 쉼표".to_string()),
            direction: OccasionDirection::Received,
            remind_days: None,
            relation: None,
        };
        LifeExport {
            bills: vec![Bill {
                id: BillId::generate(),
                name: "전기".into(),
                due_day: 25,
                amount_hint: Some(30_000),
                memo: None,
                archived: false,
                tracked_on: None,
            }],
            payments: vec![],
            subscriptions: vec![sub],
            sub_payments: vec![],
            people: vec![Person {
                id: PersonId::generate(),
                name: "엄마".into(),
                relation: "가족".into(),
                cycle_days: 7,
                memo: None,
                archived: false,
                birthday: None,
                favorite: false,
            }],
            checkins: vec![],
            occasions: vec![occ],
            savings: vec![SavingGoal {
                id: SavingGoalId::generate(),
                name: "여행".into(),
                target_amount: 1_000_000,
                current_amount: 300_000,
                archived: false,
            }],
            person_dates: vec![],
            gifts: vec![],
            saving_contributions: vec![],
            exported_at: Utc::now().fixed_offset(),
        }
    }

    #[test]
    fn csv는_구역별_머리행과_bom_crlf를_낸다() {
        let csv = to_life_csv(&doc());
        assert!(csv.starts_with('\u{feff}'), "Excel 한글 BOM");
        let body = csv.trim_start_matches('\u{feff}');
        assert!(body.starts_with("납기\r\n이름,납기일,예상금액,메모,보관\r\n"), "{body}");
        assert!(body.contains("\r\n\r\n구독\r\n이름,금액,주기,기준일,상태,카테고리,체험종료일,아이콘,메모\r\n"));
        assert!(body.contains("\r\n\r\n경조사\r\n날짜,종류,상대,관계,수수,금액,메모\r\n"));
        assert!(body.contains("\r\n\r\n저축\r\n"));
        // 8개 구역 제목이 모두 있다(첫 구역은 줄 시작, 나머지는 빈 줄 뒤).
        for sec in ["완납기록", "구독", "구독결제기록", "인물", "체크인기록", "경조사", "저축"] {
            assert!(body.contains(&format!("\r\n\r\n{sec}\r\n")), "구역 {sec} 누락");
        }
    }

    #[test]
    fn csv_구독_행은_머리행과_열_수가_정합하다() {
        // 인용이 필요 없는 평범한 필드로 행을 만들어 쉼표 분할로 열 단위 검사
        // (부분 문자열 단언은 열 어긋남을 못 잡는다 — 이 테스트의 존재 이유).
        let mut d = doc();
        d.subscriptions[0].name = "넷플릭스".into();
        d.subscriptions[0].memo = None;
        d.subscriptions[0].icon = None;
        d.subscriptions[0].category = Some("스트리밍".into());
        d.subscriptions[0].cycle = SubCycle::Monthly;
        let body = to_life_csv(&d).trim_start_matches('\u{feff}').to_string();
        // 구독은 세 번째 구역(납기·완납기록 뒤) — 구역 첫 줄은 제목.
        let sec = body.split("\r\n\r\n").nth(2).expect("구독 구역");
        let mut lines = sec.split("\r\n");
        assert_eq!(lines.next(), Some("구독"), "구역 제목줄");
        let header = lines.next().expect("머리행");
        let data = lines.next().expect("데이터행");
        let h: Vec<&str> = header.split(',').collect();
        let f: Vec<&str> = data.split(',').collect();
        assert_eq!(h.len(), 9, "머리행 9열: {header}");
        assert_eq!(f.len(), 9, "데이터행 9열(주기 누락이면 8): {data}");
        assert_eq!(h[2], "주기");
        assert_eq!(f[2], "monthly", "주기 열 — monthly/yearly 표기");
        assert_eq!(f[4], "active", "상태 열 위치(status_str)");
        assert_eq!(f[6], "2026-10-20", "체험 종료일 열 위치");
        // 매년 구독은 주기 열로 구분된다.
        d.subscriptions[0].cycle = SubCycle::Yearly;
        let yearly = to_life_csv(&d);
        assert!(yearly.contains("\r\n넷플릭스,17000,yearly,"), "매년 표기");
    }

    #[test]
    fn csv는_자유_텍스트를_이스케이프한다() {
        let csv = to_life_csv(&doc());
        // 구독 이름에 쉼표 — 감싼 필드로.
        assert!(csv.contains("\"넷플릭스, 프리미엄\""), "{csv}");
        // 경조사 메모의 따옴표·쉼표 — 두 배 이스케이프.
        assert!(csv.contains("\"따옴표 \"\"와, 쉼표\""), "{csv}");
        // 받음 표기·체험 종료일·카테고리 열.
        assert!(csv.contains("받음"), "수수 구분 표기");
        assert!(csv.contains("2026-10-20"), "체험 종료일");
        assert!(csv.contains("스트리밍"), "카테고리");
    }

    #[test]
    fn csv_경조사_행은_관계_열을_왕복_가능한_위치에_낸다() {
        // v17 관계 열 — 헤더 기반 매핑이라 위치는 자유지만, 열 수 정합과 값
        // 위치를 고정해 둔다(내보내기↔가져오기 왕복의 발 검증).
        let mut d = doc();
        d.occasions[0].kind = OccasionKind::Funeral;
        d.occasions[0].memo = None;
        d.occasions[0].relation = Some("부모".into());
        let body = to_life_csv(&d).trim_start_matches('\u{feff}').to_string();
        // 경조사는 일곱째 구역(납기·완납기록·구독·구독결제기록·인물·체크인기록 뒤).
        let sec = body.split("\r\n\r\n").nth(6).expect("경조사 구역");
        let mut lines = sec.split("\r\n");
        assert_eq!(lines.next(), Some("경조사"), "구역 제목줄");
        let header = lines.next().expect("머리행");
        let data = lines.next().expect("데이터행");
        let h: Vec<&str> = header.split(',').collect();
        let f: Vec<&str> = data.split(',').collect();
        assert_eq!(h.len(), 7, "머리행 7열: {header}");
        assert_eq!(f.len(), 7, "데이터행 7열(관계 누락이면 6): {data}");
        assert_eq!(h[3], "관계", "관계 열은 상대 다음");
        assert_eq!(f[3], "부모", "관계어 그대로(조사 결합 표기 아님)");
        assert_eq!(f[1], "장례", "종류 열은 kind 분류 표기");
        // 미기입 행은 빈 열 — 구버전 행도 열 수가 유지된다.
        d.occasions[0].relation = None;
        let body = to_life_csv(&d).trim_start_matches('\u{feff}').to_string();
        let row = body.split("\r\n\r\n").nth(6).unwrap().lines().nth(2).unwrap();
        assert_eq!(row.split(',').count(), 7, "빈 관계도 열 자리를 지킨다: {row}");
    }

    #[test]
    fn 빈_구역은_제목만_내고_빈_문서도_구역_8개다() {
        let empty = export_doc(
            &LoadLifeResult {
                bills: vec![],
                payments: vec![],
                subs: vec![],
                people: vec![],
                checkins: vec![],
                occasions: vec![],
                sub_payments: vec![],
                savings: vec![],
                person_dates: vec![],
                gifts: vec![],
                saving_contributions: vec![],
            },
            Utc::now().fixed_offset(),
        );
        let csv = to_life_csv(&empty);
        let body = csv.trim_start_matches('\u{feff}');
        assert!(body.starts_with("납기\r\n"), "첫 구역 제목");
        for sec in ["완납기록", "구독", "구독결제기록", "인물", "체크인기록", "경조사", "저축"] {
            assert!(body.contains(&format!("\r\n\r\n{sec}\r\n")), "빈 구역 {sec}도 제목은 있다");
        }
        assert!(!body.contains("이름,납기일"), "빈 구역은 머리행 없음");
    }

    #[test]
    fn json은_가져오기_규격으로_왕복한다() {
        let original = doc();
        let json = serde_json::to_string(&original).expect("직렬화");
        let back: LifeExport = serde_json::from_str(&json).expect("역직렬화");
        assert_eq!(back.subscriptions[0].category.as_deref(), Some("스트리밍"));
        assert_eq!(back.occasions[0].direction, OccasionDirection::Received);
        assert_eq!(back.savings[0].current_amount, 300_000);
    }
}
