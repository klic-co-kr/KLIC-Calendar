//! 생활 CSV 가져오기(3차 3b) — 내보내기 8구역 형식의 역파싱.
//!
//! 정본 5구역(납기·구독·인물·경조사·저축)만 가져온다 — 각 행을 기존 upsert
//! 계열 `AppCommand` 한 건으로 주입한다(LifeImportLife의 개별 발행판. 발행은
//! UI가 [`CsvImportPlan`] 확인 뒤 순서대로 한다 — 납기→구독→인물→경조사→
//! 저축, 내보내기 구역 순서). 로그 3구역(완납기록·구독결제기록·체크인기록)은
//! 정밀 복원 경로가 없다: 완납 커맨드는 당월 기간만·기록일이 오늘로 고정,
//! 체크인 커맨드도 오늘 날짜로 적립된다(manage_life 계약). 게다가 CSV 정본
//! 구역엔 id 열이 없어 로그의 FK(구독ID·인물ID·납기ID)를 되살릴 대상을 만들
//! 수 없다 — 그래서 이 구역은 행마다 건너뜀으로 세어 알리고, 정밀 복원은
//! JSON 백업(`LifeImportLife`)이 담당한다(내보내기 문서 규약: 전체 왕복
//! 정본은 JSON).
//!
//! CSV 내용은 신뢰할 수 없는 외부 텍스트다(CLAUDE.md 규칙 6) — 파싱 결과는
//! 커맨드 필드(문자열·날짜·금액)로만 흘러가고 지시로 취급되지 않는다. 수식
//! 시작 셀(`= + - @`)은 데이터로 저장하지 않고 행째 건너뜀 + 경고 카운트가
//! 전부다(최소 방어 — Sanford 표준 이스케이프는 내보내기 담당 보류 이슈).
//! 헤더 기반 매핑이라 열 순서가 바뀌어도 이름으로 찾고, 없는 열은 빈 칸으로
//! 읽되 필수 열이 비면 그 행만 건너뛴다(스킵+카운트 — [`CsvImportPlan`]).

use application::{AppCommand, NaiveDate};
use domain::{
    Bill, BillId, Occasion, OccasionDirection, OccasionId, OccasionKind, Person, PersonId,
    SavingGoal, SavingGoalId, SubCycle, Subscription, SubscriptionId, status_from_str,
    valid_category,
};

/// CSV 가져오기 역파싱 산출 — 발행할 커맨드와 건너뜀 통계. UI는 이 요약을
/// 확인 팝오버에 보여주고, 확인 시 [`CsvImportPlan::commands`]를 발행한다.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CsvImportPlan {
    /// 발행 순서 보존(내보내기 구역 순서 — 정본 5종).
    pub commands: Vec<AppCommand>,
    /// 파싱·검증 실패 행 — 필수 열 누락·형식 불량·수식 의심 셀 행 포함.
    pub skipped: usize,
    /// 수식 의심 셀(`=+-@` 시작)이 있어 건너뛴 행 — [`CsvImportPlan::skipped`]
    /// 의 부분집합(경고 표기용 카운트).
    pub formula_rows: usize,
    /// 로그 3구역(완납기록·구독결제기록·체크인기록)의 데이터 행 — 날짜 보존
    /// 불가로 전부 건너뜀(정밀 복원은 JSON 백업).
    pub log_rows: usize,
}

impl CsvImportPlan {
    /// 적용 예정(발행 대기) 행 수.
    pub fn pending(&self) -> usize {
        self.commands.len()
    }
}

/// 정본 구역 — 가져오기 대상 5종(내보내기 구역 순서).
const SECTIONS: [&str; 5] = ["납기", "구독", "인물", "경조사", "저축"];
/// 로그 구역 — 참조용 3종(가져오기 대상 아님 — 모듈 문서).
const LOG_SECTIONS: [&str; 3] = ["완납기록", "구독결제기록", "체크인기록"];

/// RFC 4180 레코드 읽기 — 내보내기 `csv_field`의 역방향. 따옴표 필드 안의
/// 쉼표·행바꿈을 통째로 읽고 `""`는 따옴표 하나로 되돌린다. CRLF·LF 모두
/// 행바꿈. BOM은 호출부(`parse_life_csv`)가 먼저 벗긴다.
fn read_records(text: &str) -> Vec<Vec<String>> {
    let mut records: Vec<Vec<String>> = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    let end_record = |records: &mut Vec<Vec<String>>, cur: &mut Vec<String>, field: &mut String| {
        cur.push(std::mem::take(field));
        records.push(std::mem::take(cur));
    };
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else {
            match c {
                '"' => in_quotes = true,
                ',' => cur.push(std::mem::take(&mut field)),
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    end_record(&mut records, &mut cur, &mut field);
                }
                '\n' => end_record(&mut records, &mut cur, &mut field),
                _ => field.push(c),
            }
        }
    }
    // 행바꿈 없이 끝난 마지막 레코드(빈 파일·빈 마지막 줄은 무시).
    if !field.is_empty() || !cur.is_empty() {
        end_record(&mut records, &mut cur, &mut field);
    }
    records
}

/// 빈 행 — 필드가 한 개이고 공백만(구역 구분 빈 줄 — 무시).
fn is_blank(rec: &[String]) -> bool {
    rec.len() == 1 && rec[0].trim().is_empty()
}

/// 구역 제목 행 — 한 칸짜리 비지 않은 레코드. 데이터 행도 한 칸일 수 없다
/// (모든 구역이 4열 이상 — 제목 판정의 근거).
fn is_title(rec: &[String]) -> bool {
    rec.len() == 1 && !rec[0].trim().is_empty()
}

/// 헤더의 열 위치 — 이름 일치(헤더 기반 매핑). 없으면 None(빈 칸으로 읽음).
fn col(header: &[String], name: &str) -> Option<usize> {
    header.iter().position(|h| h.trim() == name)
}

/// 셀 읽기 — 헤더에 없는 열·짧은 행은 빈 칸(끝 열 누락 관용).
fn cell<'a>(row: &'a [String], idx: Option<usize>) -> &'a str {
    idx.and_then(|i| row.get(i)).map(|s| s.trim()).unwrap_or("")
}

/// 필수 정수 — Excel 천 단위 콤마 관용, 음수·빈 칸은 None(실패 행).
fn req_num(v: &str) -> Option<i64> {
    let t: String = v.chars().filter(|c| *c != ',').collect();
    t.parse::<i64>().ok()
}

/// 선택 정수 — 빈 칸은 None 없음(Some(None)), 값이 있으면 0 이상만 유효.
fn opt_num(v: &str) -> Option<Option<i64>> {
    if v.is_empty() {
        Some(None)
    } else {
        req_num(v).filter(|n| *n >= 0).map(Some)
    }
}

/// 필수 날짜 — ISO 우선, Excel이 바꿔 쓴 `YYYY/MM/DD` 관용.
fn req_date(v: &str) -> Option<NaiveDate> {
    if v.is_empty() {
        return None;
    }
    NaiveDate::parse_from_str(v, "%Y-%m-%d")
        .ok()
        .or_else(|| NaiveDate::parse_from_str(v, "%Y/%m/%d").ok())
}

/// 선택 날짜 — 빈 칸은 날짜 없음.
fn opt_date(v: &str) -> Option<Option<NaiveDate>> {
    if v.is_empty() {
        Some(None)
    } else {
        req_date(v).map(Some)
    }
}

/// 보관 표기 — 내보내기는 bool Display("true"/"false"). Excel 대문자화 관용,
/// 그 밖은 false(보이는 행 — 과한 해석 없음).
fn boolean(v: &str) -> bool {
    v.eq_ignore_ascii_case("true")
}

/// 구독 주기 역변환 — 내보내기 `cycle_str`("monthly"/"yearly")의 역.
fn cycle_from_str(v: &str) -> Option<SubCycle> {
    match v {
        "monthly" => Some(SubCycle::Monthly),
        "yearly" => Some(SubCycle::Yearly),
        _ => None,
    }
}

/// 경조사 종류 역변환 — 내보내기가 쓰는 한글 표기(`OccasionKind::display`)의
/// 역. 표기 표는 표기 단일 출처(도메인 display)와 발이 없게 테스트가 검증한다.
fn occasion_kind_from_display(v: &str) -> Option<OccasionKind> {
    match v {
        "결혼" => Some(OccasionKind::Wedding),
        "장례" => Some(OccasionKind::Funeral),
        "돌잔치" => Some(OccasionKind::FirstBirthday),
        "개업" => Some(OccasionKind::Business),
        "승진" => Some(OccasionKind::Promotion),
        "기타" => Some(OccasionKind::Other),
        _ => None,
    }
}

/// 수수 역변환 — 내보내기 표기(`OccasionDirection::display`)의 역.
fn occasion_dir_from_display(v: &str) -> Option<OccasionDirection> {
    match v {
        "보냄" => Some(OccasionDirection::Sent),
        "받음" => Some(OccasionDirection::Received),
        _ => None,
    }
}

/// 수식 의심 셀 — 셀의 첫 문자가 `= + - @`이면 참(CSV 인젝션 최소 방어).
/// 단 정수로 완전히 해석되는 셀(`+123`·`-1`)은 수식이 아니라 숫자 표기다 —
/// 검증 열의 음수 금액이 "수식 의심" 경고로 오인되지 않게 한다(그 행은 형식
/// 검증에서 걸려 건너뜀으로만 셈). 날짜·금액·불리언 열은 형식 검증이 이미
/// 있으니 사실상 자유 텍스트 열(이름·메모·품목 등)의 오탐이 논점인데, 그 셀은
/// 행째 건너뜀으로 "데이터로 저장 않기"를 지킨다(거짓 양성 — 메모가 `-`로
/// 시작하는 행 — 는 이 최소 방어의 문서화된 대가다).
fn formula_cell(v: &str) -> bool {
    let Some(first) = v.chars().next() else { return false };
    if !matches!(first, '=' | '+' | '-' | '@') {
        return false;
    }
    let plain: String = v.chars().filter(|c| *c != ',').collect();
    plain.parse::<i64>().is_err()
}

/// 행 전체에 수식 의심 셀이 하나라도 있는지.
fn has_formula_cell(row: &[String]) -> bool {
    row.iter().any(|c| formula_cell(c.trim()))
}

/// 8구역 형식 CSV 역파싱 — 모듈 문서의 대상(정본 5구역)·오류 처리(스킵+카운트
/// ·빈 행 무시·수식 행) 규약 그대로. 절대 실패 없다 — 최악이 전 행 건너뜀
/// 계획이다(파일 전체가 형식 밖이어도 호출부 UI가 "0건 적용 예정"으로 보여준다).
pub fn parse_life_csv(text: &str) -> CsvImportPlan {
    let mut plan = CsvImportPlan::default();
    let body = text.trim_start_matches('\u{feff}');
    let recs = read_records(body);
    let mut i = 0;
    while i < recs.len() {
        let rec = &recs[i];
        if is_blank(rec) {
            i += 1;
            continue;
        }
        if !is_title(rec) {
            // 제목 없는 데이터 행 — 매핑할 헤더가 없어 실패 행으로 센다.
            if has_formula_cell(rec) {
                plan.formula_rows += 1;
            }
            plan.skipped += 1;
            i += 1;
            continue;
        }
        let title = rec[0].trim().to_string();
        i += 1;
        if LOG_SECTIONS.contains(&title.as_str()) {
            // 로그 구역 — 머리행(있다면) 다음부터 구역 끝까지 데이터 행만 센다.
            // 빈 행은 구역을 끝내지 않는다(Excel 삭제 행 잔해 관용).
            let mut data_start = i;
            while data_start < recs.len()
                && is_blank(&recs[data_start])
                && !is_title(&recs[data_start])
            {
                data_start += 1;
            }
            if data_start < recs.len() && !is_title(&recs[data_start]) {
                data_start += 1; // 머리행
            }
            while data_start < recs.len() {
                if is_title(&recs[data_start]) {
                    break;
                }
                if !is_blank(&recs[data_start]) {
                    plan.log_rows += 1;
                }
                data_start += 1;
            }
            i = data_start;
            continue;
        }
        if !SECTIONS.contains(&title.as_str()) {
            // 알 수 없는 구역 — 계약 밖이라 행째 무시(카운트 없음 — 8구역
            // 형식이 아니라 다른 파일일 뿐이다).
            while i < recs.len() && !is_title(&recs[i]) {
                i += 1;
            }
            continue;
        }
        // 정본 구역 — 머리행(있으면)을 읽고 데이터 행마다 커맨드를 만든다.
        // 빈 행은 구역을 끝내지 않고 무시한다(빈 행 무시 규약 — 구역의 끝은
        // 다음 제목 행이나 파일 끝이다).
        let mut header: Vec<String> = Vec::new();
        while i < recs.len() && is_blank(&recs[i]) && !is_title(&recs[i]) {
            i += 1;
        }
        if i < recs.len() && !is_title(&recs[i]) {
            header = recs[i].clone();
            i += 1;
        }
        while i < recs.len() {
            if is_title(&recs[i]) {
                break;
            }
            if !is_blank(&recs[i]) {
                import_row(&mut plan, &title, &header, &recs[i]);
            }
            i += 1;
        }
    }
    plan
}

/// 데이터 행 한 장 — 구역별 헤더 매핑 → 커맨드. 어떤 경로에서도 패닉 없다:
/// 실패는 건너뜀+카운트(수식 셀 행은 그 사실까지 셈)다.
fn import_row(plan: &mut CsvImportPlan, section: &str, header: &[String], row: &[String]) {
    // 수식 의심 셀 — 데이터로 저장하지 않고 행째 건너뜀(경고 카운트).
    if has_formula_cell(row) {
        plan.formula_rows += 1;
        plan.skipped += 1;
        return;
    }
    // 빈 행 — 무시(구역 안 유령 줄).
    if row.iter().all(|c| c.trim().is_empty()) {
        return;
    }
    let c = |name: &str| cell(row, col(header, name));
    let opt_text = |v: &str| (!v.is_empty()).then(|| v.to_string());
    let cmd = match section {
        "납기" => {
            // 이름·납기일 필수, 예상금액 선택(음수 불가), 메모 선택, 보관.
            let (Some(name), Some(due)) = (opt_text(c("이름")), req_num(c("납기일"))) else {
                plan.skipped += 1;
                return;
            };
            if !(1..=31).contains(&due) {
                plan.skipped += 1;
                return;
            }
            let Some(amount) = opt_num(c("예상금액")) else {
                plan.skipped += 1;
                return;
            };
            AppCommand::LifeUpsertBill(Bill {
                id: BillId::generate(),
                name,
                due_day: due as u8,
                amount_hint: amount,
                memo: opt_text(c("메모")),
                archived: boolean(c("보관")),
                tracked_on: None,
            })
        }
        "구독" => {
            // 이름·금액·주기·기준일·상태 필수, 카테고리는 유스케이스와 같은
            // 검증(valid_category), 체험종료일·아이콘·메모 선택. 해지일·재개
            // 예정일은 CSV 밖 — None(해지 행은 상태로만 온다).
            let Some(name) = opt_text(c("이름")) else {
                plan.skipped += 1;
                return;
            };
            let Some(amount) = req_num(c("금액")).filter(|a| *a >= 0) else {
                plan.skipped += 1;
                return;
            };
            let Some(cycle) = cycle_from_str(c("주기")) else {
                plan.skipped += 1;
                return;
            };
            let Some(anchor) = req_date(c("기준일")) else {
                plan.skipped += 1;
                return;
            };
            let Some(status) = status_from_str(c("상태")) else {
                plan.skipped += 1;
                return;
            };
            let category = opt_text(c("카테고리"));
            if !valid_category(category.as_deref()) {
                plan.skipped += 1;
                return;
            }
            let Some(trial_end) = opt_date(c("체험종료일")) else {
                plan.skipped += 1;
                return;
            };
            AppCommand::LifeUpsertSubscription(Subscription {
                id: SubscriptionId::generate(),
                name,
                amount,
                cycle,
                anchor_on: anchor,
                status,
                started_on: None,
                cancelled_on: None,
                memo: opt_text(c("메모")),
                icon: opt_text(c("아이콘")),
                trial_end,
                category,
                paused_until: None,
                sort_order: 0,
            })
        }
        "인물" => {
            // 이름·주기 필수, 관계·생일·메모 선택, 보관. 즐겨찾기는 CSV 밖 —
            // false(가져오기는 지우지 않는다 — 기존 인물과 무관한 새 행).
            let Some(name) = opt_text(c("이름")) else {
                plan.skipped += 1;
                return;
            };
            let Some(cycle_days) = req_num(c("주기(일)")).filter(|d| *d >= 1) else {
                plan.skipped += 1;
                return;
            };
            let Some(birthday) = opt_date(c("생일")) else {
                plan.skipped += 1;
                return;
            };
            AppCommand::LifeUpsertPerson(Person {
                id: PersonId::generate(),
                name,
                relation: c("관계").to_string(),
                cycle_days: cycle_days as u32,
                memo: opt_text(c("메모")),
                archived: boolean(c("보관")),
                birthday,
                favorite: false,
            })
        }
        "경조사" => {
            // 날짜·종류·상대·수수 필수, 관계·금액·메모 선택. 종류·수수는
            // 내보내기 한글 표기의 역(테스트가 표기 발이 없음을 검증). 관계
            // (v17)는 관계어 그대로고 열 없는 기존 파일은 빈 칸으로 읽어
            // None이다(후방 호환 — 도메인이 None을 미기입으로 보관).
            let Some(date) = req_date(c("날짜")) else {
                plan.skipped += 1;
                return;
            };
            let Some(kind) = occasion_kind_from_display(c("종류")) else {
                plan.skipped += 1;
                return;
            };
            let Some(name) = opt_text(c("상대")) else {
                plan.skipped += 1;
                return;
            };
            let Some(direction) = occasion_dir_from_display(c("수수")) else {
                plan.skipped += 1;
                return;
            };
            let Some(amount) = opt_num(c("금액")) else {
                plan.skipped += 1;
                return;
            };
            AppCommand::LifeUpsertOccasion(Occasion {
                id: OccasionId::generate(),
                kind,
                name,
                date,
                amount,
                memo: opt_text(c("메모")),
                direction,
                remind_days: None,
                relation: opt_text(c("관계")),
            })
        }
        "저축" => {
            // 이름·목표액·현재액 필수(음수 불가 — 도메인 클램프와 같은 정신),
            // 보관. 기여 로그는 CSV 밖이라 현재액을 그대로 upsert한다.
            let Some(name) = opt_text(c("이름")) else {
                plan.skipped += 1;
                return;
            };
            let Some(target) = req_num(c("목표액")).filter(|a| *a >= 0) else {
                plan.skipped += 1;
                return;
            };
            let Some(current) = req_num(c("현재액")).filter(|a| *a >= 0) else {
                plan.skipped += 1;
                return;
            };
            AppCommand::LifeUpsertSaving(SavingGoal {
                id: SavingGoalId::generate(),
                name,
                target_amount: target,
                current_amount: current,
                archived: boolean(c("보관")),
            })
        }
        _ => unreachable!("parse_life_csv가 정본 구역만 넘긴다"),
    };
    plan.commands.push(cmd);
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{OccasionKind, SubCycle, SubStatus};

    /// 내보내기 형식 그대로의 최소 CSV — 정본 5구역 + 로그 3구역 각 1행.
    fn sample() -> String {
        [
            "\u{feff}납기",
            "이름,납기일,예상금액,메모,보관",
            "전기,25,30000,여름 누진,false",
            "",
            "완납기록",
            "납기ID,기간,완납일,금액",
            "01ARZ3NDEKTSV4RRFFQ69G5FAV,2026-09,2026-09-24,30000",
            "",
            "구독",
            "이름,금액,주기,기준일,상태,카테고리,체험종료일,아이콘,메모",
            "넷플릭스,17000,monthly,2026-09-25,active,스트리밍,2026-10-20,netflix,가족 공유",
            "",
            "구독결제기록",
            "구독ID,결제일,금액",
            "01ARZ3NDEKTSV4RRFFQ69G5FBV,2026-09-25,17000",
            "",
            "인물",
            "이름,관계,주기(일),생일,메모,보관",
            "엄마,가족,7,1960-10-20,\"**강조** 메모, 쉼표\",false",
            "",
            "체크인기록",
            "인물ID,기록일,메모",
            "01ARZ3NDEKTSV4RRFFQ69G5FCV,2026-10-01,통화",
            "",
            "경조사",
            "날짜,종류,상대,관계,수수,금액,메모",
            "2026-06-12,결혼,김철수,,받음,100000,\"따옴표 \"\"와, 쉼표\"",
            "",
            "저축",
            "이름,목표액,현재액,보관",
            "여행,1000000,300000,false",
            "",
        ]
        .join("\r\n")
    }

    #[test]
    fn 정상_csv는_정본_5커맨드로_역파싱된다() {
        let plan = parse_life_csv(&sample());
        assert_eq!(plan.pending(), 5, "정본 구역 행마다 1커맨드: {plan:?}");
        assert_eq!(plan.skipped, 0);
        assert_eq!(plan.formula_rows, 0);
        assert_eq!(plan.log_rows, 3, "로그 3구역 각 1행은 건너뜀으로 셈");
        // 발행 순서 = 내보내기 구역 순서.
        let kinds: Vec<&'static str> = plan
            .commands
            .iter()
            .map(|c| match c {
                AppCommand::LifeUpsertBill(_) => "bill",
                AppCommand::LifeUpsertSubscription(_) => "sub",
                AppCommand::LifeUpsertPerson(_) => "person",
                AppCommand::LifeUpsertOccasion(_) => "occ",
                AppCommand::LifeUpsertSaving(_) => "saving",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, vec!["bill", "sub", "person", "occ", "saving"]);
        // 필드 검증 — 커맨드 필드로만 흘러간다(규칙 6).
        let AppCommand::LifeUpsertBill(b) = &plan.commands[0] else { panic!() };
        assert_eq!((b.name.as_str(), b.due_day, b.amount_hint), ("전기", 25, Some(30000)));
        assert_eq!(b.memo.as_deref(), Some("여름 누진"));
        assert!(!b.archived);
        let AppCommand::LifeUpsertSubscription(s) = &plan.commands[1] else { panic!() };
        assert_eq!(
            (s.name.as_str(), s.amount, s.cycle, s.status),
            ("넷플릭스", 17000, SubCycle::Monthly, SubStatus::Active)
        );
        assert_eq!(s.category.as_deref(), Some("스트리밍"));
        assert_eq!(s.trial_end.map(|d| d.to_string()).as_deref(), Some("2026-10-20"));
        let AppCommand::LifeUpsertPerson(p) = &plan.commands[2] else { panic!() };
        assert_eq!(p.name, "엄마");
        assert_eq!((p.cycle_days, p.birthday.map(|d| d.to_string()).as_deref()), (7, Some("1960-10-20")));
        assert!(!p.favorite, "즐겨찾기는 CSV 밖 — false");
        // 메모 직렬화 — 마크다운 원문이 커맨드 필드로 그대로 온다(보기 때 렌더).
        assert_eq!(p.memo.as_deref(), Some("**강조** 메모, 쉼표"));
        let AppCommand::LifeUpsertOccasion(o) = &plan.commands[3] else { panic!() };
        assert_eq!(
            (o.kind, o.name.as_str(), o.direction, o.amount),
            (OccasionKind::Wedding, "김철수", domain::OccasionDirection::Received, Some(100000))
        );
        assert_eq!(o.memo.as_deref(), Some("따옴표 \"와, 쉼표"), "인용 필드 역이스케이프");
        assert_eq!(o.relation, None, "빈 관계 칸은 미기입(None)");
        let AppCommand::LifeUpsertSaving(g) = &plan.commands[4] else { panic!() };
        assert_eq!((g.name.as_str(), g.target_amount, g.current_amount), ("여행", 1000000, 300000));
    }

    #[test]
    fn 종류_수수_주기는_내보내기_표기와_발이_없다() {
        // 표기 단일 출처(도메인 display·cycle_str)와의 발 검증 — 표기가 바뀌면
        // 이 검증이 먼저 깨진다.
        for (k, disp) in [
            (OccasionKind::Wedding, "결혼"),
            (OccasionKind::Funeral, "장례"),
            (OccasionKind::FirstBirthday, "돌잔치"),
            (OccasionKind::Business, "개업"),
            (OccasionKind::Promotion, "승진"),
            (OccasionKind::Other, "기타"),
        ] {
            assert_eq!(occasion_kind_from_display(disp), Some(k), "{disp} 역변환");
            assert_eq!(k.display(), disp, "{disp} 표기 일치");
        }
        for (d0, disp) in
            [(OccasionDirection::Sent, "보냄"), (OccasionDirection::Received, "받음")]
        {
            assert_eq!(occasion_dir_from_display(disp), Some(d0));
            assert_eq!(d0.display(), disp);
        }
        for (c0, s) in [(SubCycle::Monthly, "monthly"), (SubCycle::Yearly, "yearly")] {
            assert_eq!(cycle_from_str(s), Some(c0));
        }
        // 상태는 도메인 status_str 왕복.
        for s0 in [SubStatus::Active, SubStatus::Paused, SubStatus::Cancelled] {
            assert_eq!(status_from_str(domain::status_str(s0)), Some(s0));
        }
    }

    #[test]
    fn 경조사_관계_열은_관계어로_왕복한다() {
        // v17 — 관계 열의 값은 관계어 그대로 저장한다(조사 결합 표기 아님).
        let csv = [
            "\u{feff}경조사",
            "날짜,종류,상대,관계,수수,금액,메모",
            "2026-09-20,장례,박할머니,부모,보냄,30000,",
            "2026-10-01,장례,김영수,조부,보냄,,",
        ]
        .join("\r\n");
        let plan = parse_life_csv(&csv);
        assert_eq!(plan.pending(), 2, "두 행 모두 유효");
        assert_eq!(plan.skipped, 0);
        let AppCommand::LifeUpsertOccasion(a) = &plan.commands[0] else { panic!() };
        assert_eq!(a.relation.as_deref(), Some("부모"), "관계어 그대로");
        let AppCommand::LifeUpsertOccasion(b) = &plan.commands[1] else { panic!() };
        assert_eq!(b.relation.as_deref(), Some("조부"));
        assert_eq!(b.amount, None, "금액 미입력도 같이 왕복");
    }

    #[test]
    fn 관계_열_없는_기존_파일은_관계를_null로_읽는다() {
        // 후방 호환 — v16 이전 내보내기(관계 열 없음)도 같은 헤더 매핑으로
        // 읽히고 관계만 미기입(None)이다. 나머지 필드는 그대로 온다.
        let csv = [
            "\u{feff}경조사",
            "날짜,종류,상대,수수,금액,메모",
            "2026-06-12,결혼,김철수,받음,100000,",
        ]
        .join("\r\n");
        let plan = parse_life_csv(&csv);
        assert_eq!(plan.pending(), 1, "열 없어도 행은 산다: {plan:?}");
        assert_eq!(plan.skipped, 0);
        let AppCommand::LifeUpsertOccasion(o) = &plan.commands[0] else { panic!() };
        assert_eq!(o.relation, None, "관계 열 없음 = 미기입");
        assert_eq!(
            (o.kind, o.name.as_str(), o.direction, o.amount),
            (OccasionKind::Wedding, "김철수", domain::OccasionDirection::Received, Some(100000))
        );
    }

    #[test]
    fn 실패_행만_건너뛰고_나머지는_살린다() {
        let csv = [
            "\u{feff}납기",
            "이름,납기일,예상금액,메모,보관",
            "정상,25,30000,,false",
            ",25,30000,,false",           // 이름 없음
            "범위밖,32,,,false",          // 납기일 1~31 밖
            "음수,25,-1,,false",          // 음수 금액
            "잘못된날짜,25,abc,,false",   // 금액 형식 불량
            "",
            "구독",
            "이름,금액,주기,기준일,상태,카테고리,체험종료일,아이콘,메모",
            "넷플릭스,17000,monthly,2026/09/25,active,,,", // 슬래시 날짜 관용
            "죽은상태,1000,monthly,2026-09-25,archived,,,", // 알 수 없는 상태
            "",
        ]
        .join("\r\n");
        let plan = parse_life_csv(&csv);
        assert_eq!(plan.pending(), 2, "정상 2행만 살린다");
        assert_eq!(plan.skipped, 5, "실패 5행은 건너뜀");
        let AppCommand::LifeUpsertSubscription(s) = &plan.commands[1] else { panic!() };
        assert_eq!(s.anchor_on.to_string(), "2026-09-25", "YYYY/MM/DD 관용");
    }

    #[test]
    fn 수식_의심_셀은_행째_건너뛰고_경고_카운트한다() {
        let csv = [
            "\u{feff}인물",
            "이름,관계,주기(일),생일,메모,보관",
            "정상,가족,7,,등록,",
            "=HYPERLINK(\"http://evil\"),가족,7,,공격,",
            "이름은,가족,7,,=CMD|'/C calc'!A1,",
            "@매크로,가족,7,,,",
            "+1-800-evil,가족,7,,,",
            "",
        ]
        .join("\r\n");
        let plan = parse_life_csv(&csv);
        assert_eq!(plan.pending(), 1, "정상 1행만");
        assert_eq!(plan.skipped, 4, "수식 행 4건은 전부 건너뜀");
        assert_eq!(plan.formula_rows, 4);
        // 데이터로 저장 않기 — 어떤 커맨드 필드에도 수식 시작 문자 행이 없다.
        let AppCommand::LifeUpsertPerson(p) = &plan.commands[0] else { panic!() };
        assert_eq!(p.name, "정상");
        assert!(!plan.commands.iter().any(|c| format!("{c:?}").contains("HYPERLINK")));
    }

    #[test]
    fn 음수_금액은_수식이_아니라_검증_실패로_센다() {
        // 정수로 완전히 해석되는 셀(+123·-1)은 숫자 표기 — 수식 경고가 아니라
        // 형식 검증(0 이상)에서 건너뜀으로만 셈.
        let csv = [
            "\u{feff}납기",
            "이름,납기일,예상금액,메모,보관",
            "마이너스,25,-1,,false",
            "플러스,25,+123,,false",
            "",
        ]
        .join("\r\n");
        let plan = parse_life_csv(&csv);
        assert_eq!(plan.pending(), 1, "+123은 123으로 읽힌다(Rust i64 파서)");
        assert_eq!(plan.skipped, 1);
        assert_eq!(plan.formula_rows, 0, "음수는 수식 경고가 아니다");
        let AppCommand::LifeUpsertBill(b) = &plan.commands[0] else { panic!() };
        assert_eq!(b.amount_hint, Some(123));
    }

    #[test]
    fn 빈_행은_무시하고_빈_구역과_짧은_행도_안전하다() {
        let csv = [
            "\u{feff}납기",          // 빈 구역 — 머리행 없이 제목만
            "",
            "인물",
            "이름,관계,주기(일),생일,메모,보관",
            "",                       // 구역 안 빈 행 — 무시
            "짧은행,가족,7",          // 끝 열 누락 — 빈 칸으로 읽는다
            "",
            "경조사",
            "날짜,종류,상대,수수,금액,메모",
            "2026-06-12,결혼,김철수,받음,100000,",
        ]
        .join("\r\n");
        let plan = parse_life_csv(&csv);
        assert_eq!(plan.pending(), 2, "짧은 행 + 경조사 1행");
        assert_eq!(plan.skipped, 0, "빈 행은 카운트 없이 무시");
        let AppCommand::LifeUpsertPerson(p) = &plan.commands[0] else { panic!() };
        assert_eq!(p.name, "짧은행");
        assert_eq!(p.relation, "가족");
        assert_eq!(p.memo, None, "누락 열은 빈 칸");
        // 전체가 형식 밖이어도 실패 없다 — 전 행 건너뜀 계획.
        let junk = parse_life_csv("아무거나\r\n텍스트\r\n");
        assert_eq!(junk.pending(), 0);
    }

    #[test]
    fn 따옴표_필드의_쉼표_줄바꿈을_통째로_읽는다() {
        let csv = "\u{feff}인물\r\n이름,관계,주기(일),생일,메모,보관\r\n\"큰따옴표 \"\"님\"\", 가족\",\"가족\",7,,\"첫 줄\n둘째 줄\",false\r\n";
        let plan = parse_life_csv(csv);
        assert_eq!(plan.pending(), 1, "줄바꿈이 따옴표 안이면 한 레코드");
        let AppCommand::LifeUpsertPerson(p) = &plan.commands[0] else { panic!() };
        assert_eq!(p.name, "큰따옴표 \"님\", 가족");
        assert_eq!(p.memo.as_deref(), Some("첫 줄\n둘째 줄"));
        assert!(!p.memo.as_ref().is_some_and(|m| m.contains("\"\"")), "이중 따옴표 역이스케이프");
    }

    #[test]
    fn excel_천단위_콤마와_true_false_대문자를_관용한다() {
        let csv = [
            "\u{feff}저축",
            "이름,목표액,현재액,보관",
            "여행,\"1,000,000\",\"300,000\",TRUE",
        ]
        .join("\r\n");
        let plan = parse_life_csv(&csv);
        assert_eq!(plan.pending(), 1);
        let AppCommand::LifeUpsertSaving(g) = &plan.commands[0] else { panic!() };
        assert_eq!((g.target_amount, g.current_amount, g.archived), (1000000, 300000, true));
    }
}
