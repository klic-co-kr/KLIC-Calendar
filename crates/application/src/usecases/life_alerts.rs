//! 생활 마감 알림 판정 (스펙 2026-10-04 §8) — 순수 함수.
//!
//! 오늘 발사할 알림의 **판정**만 한다 — 발화·중복 억제(dedup)·게이트는 app
//! 15초 루프 몫이다(본문: notifications fire_due와 같은 발화 사이트, dedup은
//! settings 키). 판정 입력은 [`LoadLifeResult`] 스냅샷과 오늘(`view_tz`
//! 기준)뿐이라 결정적 테스트가 가능하다.
//!
//! ## 규칙 (스펙 §8)
//!
//! - **bill**: 관리 납기일([`domain::Bill::next_due`] — 당일 포함 최초 due)까지
//!   D-3·D-1·D-0이고 해당 기간의 완납 기록이 없을 때. 기간 키는 **관리
//!   due의 것**이라 당월 due가 지나 미납이어도(롤오버 상태) 지난 due로는
//!   발생하지 않고 다음 달 due 기준으로 판정한다.
//! - **sub**: Active만 — [`domain::Subscription::next_due`]까지 **정확히**
//!   3일일 때(Paused·Cancelled는 next_due 자체가 없다).
//! - **person**: [`domain::person::is_overdue`](주기 초과 엄격, 기록 없으면
//!   연체)면 — 경과일과 무관하게 인물당 1건이다. "당일 1회"는 dedup 키의
//!   오늘 날짜가 담당한다.
//! - **occasion** (v16): `remind_days = Some(n)`인 경조사가 **다가오는 행**일
//!   때 — 저장 날짜까지 **정확히** n일이면 1건이다. 경조사 장부는 단발 기록
//!   (결혼식·장례·돌잔치 축의금 원장)이라 **연 반복이 없다**: 저장 날짜가 지난
//!   행(`date < today`)은 기일이 매년 돌아와도 영원히 건너뛴다 — 선행 알림은
//!   다가오는 행만 대상이다. None은 알림 안 함. n은 사용자 설정값이라 D-0·
//!   D-7 등 어떤 임계든 가능하다(sub의 고정 D-3과 다른 점).
//!
//! ## dedup 키 형식
//!
//! `"life|{kind}|{id}|{기준일}"` — bill은 기준 자리가 기간 "YYYY-MM"
//! (기간당 판정), sub·person·occasion은 ISO 날짜 "YYYY-MM-DD"다(occasion은
//! 저장 날짜 — 단발이라 회차가 없다). app 루프가 settings 키
//! `lifeNotified|{dedup_key}`의 저장값(마지막 발사일)과 오늘을 비교해 당일
//! 재발사를 막는다.

use domain::chrono::NaiveDate;

use crate::usecases::manage_life::LoadLifeResult;

/// 오늘 발사할 생활 알림 1건.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifeAlert {
    /// dedup 키 — `"life|{kind}|{id}|{기준일}"`(모듈 문서 형식표).
    pub dedup_key: String,
    pub title: String,
    pub body: String,
}

/// 오늘 발사할 생활 알림 목록 (스펙 §8). 순서는 bill → sub → person →
/// occasion, 각 목록은 스냅샷 순서를 따른다.
pub fn due_alerts(life: &LoadLifeResult, today: NaiveDate) -> Vec<LifeAlert> {
    let mut out = Vec::new();

    // bill — 관리 due(당일 포함 최초)의 잔여 일수가 3·1·0이고 해당 기간의
    // 완납 기록이 없다. 기간 키는 관리 due의 것이라 지난 당월 due는 여기서
    // 자연히 탈락한다(롤오버 → 다음 달 due 기준).
    for b in &life.bills {
        let due = b.next_due(today);
        let period = domain::bill::period_key(due);
        let paid = life
            .payments
            .iter()
            .any(|p| p.bill_id == b.id && p.period == period);
        if paid {
            continue;
        }
        let days = (due - today).num_days();
        let label = match days {
            3 => "3일 남았습니다",
            1 => "내일입니다",
            0 => "오늘입니다",
            _ => continue,
        };
        out.push(LifeAlert {
            dedup_key: format!("life|bill|{}|{period}", b.id),
            title: format!("{} 납기 D-{days}", b.name),
            body: format!("납기일({})이 {label}", due.format("%m-%d")),
        });
    }

    // sub — Active만 next_due가 있다(Paused·Cancelled는 None). 임계는
    // 정확히 3일 전뿐이다.
    for s in &life.subs {
        let Some(next) = s.next_due(today) else { continue };
        if (next - today).num_days() != 3 {
            continue;
        }
        out.push(LifeAlert {
            dedup_key: format!("life|sub|{}|{next}", s.id),
            title: format!("{} 결제 D-3", s.name),
            body: format!("결제일({}) — {}원 결제 예정", next.format("%m-%d"), s.amount),
        });
    }

    // person — 주기 초과 엄격 연체. 인물당 1건(경과일 무관)이고 "당일 1회"
    // 는 dedup 키의 오늘 날짜가 담당한다.
    for p in &life.people {
        let last = life
            .checkins
            .iter()
            .filter(|c| c.person_id == p.id)
            .map(|c| c.checked_on)
            .max();
        if !domain::person::is_overdue(p.cycle_days, last, today) {
            continue;
        }
        let body = match last {
            Some(d) => format!("마지막 연락 후 {}일 경과", (today - d).num_days()),
            None => "연락 기록이 없습니다".to_string(),
        };
        out.push(LifeAlert {
            dedup_key: format!("life|person|{}|{today}", p.id),
            title: format!("{} 연락 권유", p.name),
            body,
        });
    }

    // occasion — remind_days = Some(n)이고 다가오는 행만 판정 대상(None은 알림
    // 안 함). 단발 계약: 경조사는 연 반복이 아니므로 저장 날짜가 지난 행은
    // 기일이 돌아와도 되살리지 않는다(선행 알림 = 다가오는 행의 사전 통지).
    // 판정은 저장 날짜까지 잔여가 정확히 n일일 때뿐이다(sub의 "정확히 3일"과
    // 같은 계약).
    for o in &life.occasions {
        let Some(n) = o.remind_days else { continue };
        if o.date < today {
            continue;
        }
        let days = (o.date - today).num_days();
        if days != n as i64 {
            continue;
        }
        // 당일 문체는 납기(bill)와 같다 — "내일입니다"·"오늘입니다".
        let label = match days {
            1 => "내일입니다".to_string(),
            0 => "오늘입니다".to_string(),
            _ => format!("{days}일 남았습니다"),
        };
        out.push(LifeAlert {
            dedup_key: format!("life|occasion|{}|{}", o.id, o.date),
            // 제목 문체는 기존 "{이름} {종류} D-n" 자리 그대로고 종류 자리만
            // 관계 결합 라벨로 바뀐다(v17 — "박할머니 부모상 D-3"). 관계 없는
            // 행은 결합 라벨이 종류 표기라 기존 문장과 한 글자도 같다. 결합
            // 규칙은 domain display_title 단일 출처.
            title: format!("{} D-{days}", domain::display_title(&o.name, o.kind, o.relation.as_deref())),
            body: format!("경조사일({})이 {label}", o.date.format("%m-%d")),
        });
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::{
        Bill, BillId, BillPayment, Checkin, Person, PersonId, SubCycle, SubStatus, Subscription,
        SubscriptionId,
    };

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).expect("유효한 날짜")
    }

    fn bill(due_day: u8) -> Bill {
        Bill {
            id: BillId::generate(),
            name: "전기".into(),
            due_day,
            amount_hint: None,
            memo: None,
            archived: false,
            tracked_on: None,
        }
    }

    fn sub(anchor: NaiveDate, status: SubStatus) -> Subscription {
        Subscription {
            id: SubscriptionId::generate(),
            name: "넷플릭스".into(),
            amount: 17_000,
            cycle: SubCycle::Monthly,
            anchor_on: anchor,
            status,
            started_on: None,
            cancelled_on: None,
            memo: None,
            icon: None,
            trial_end: None,
            category: None,
            paused_until: None,
            sort_order: 0,
        }
    }

    fn person(cycle_days: u32) -> Person {
        Person {
            id: PersonId::generate(),
            name: "엄마".into(),
            relation: "가족".into(),
            cycle_days,
            memo: None,
            archived: false,
            birthday: None,
            favorite: false,
        }
    }

    fn checkin(person_id: PersonId, on: NaiveDate) -> Checkin {
        Checkin { id: format!("c-{person_id}-{on}"), person_id, checked_on: on, memo: None }
    }

    fn payment(bill_id: domain::BillId, period: &str) -> BillPayment {
        BillPayment { id: format!("p-{bill_id}-{period}"), bill_id, period: period.into(), paid_on: d(2026, 10, 1), amount: None }
    }

    fn life(
        bills: Vec<Bill>,
        payments: Vec<BillPayment>,
        subs: Vec<Subscription>,
        people: Vec<Person>,
        checkins: Vec<Checkin>,
    ) -> LoadLifeResult {
        LoadLifeResult {
            bills,
            payments,
            subs,
            people,
            checkins,
            occasions: Vec::new(),
            sub_payments: Vec::new(),
            savings: Vec::new(),
            person_dates: Vec::new(),
            gifts: Vec::new(),
            saving_contributions: Vec::new(),
        }
    }

    #[test]
    fn 납기는_d3_d1_당일에_각각_발생한다() {
        let b = bill(25);
        for (day, days) in [(22, 3), (24, 1), (25, 0)] {
            let alerts = due_alerts(&life(vec![b.clone()], vec![], vec![], vec![], vec![]), d(2026, 10, day));
            assert_eq!(alerts.len(), 1, "10-{day}: 정확히 1건");
            assert_eq!(alerts[0].title, format!("전기 납기 D-{days}"), "제목에 잔여 일수");
            assert!(alerts[0].body.contains("납기일"), "본문에 납기일 안내: {}", alerts[0].body);
        }
    }

    #[test]
    fn 완납한_납기는_발생하지_않는다() {
        let b = bill(25);
        let paid = vec![payment(b.id, "2026-10")];
        for day in [22, 24, 25] {
            let alerts = due_alerts(&life(vec![b.clone()], paid.clone(), vec![], vec![], vec![]), d(2026, 10, day));
            assert!(alerts.is_empty(), "당월 완납 — 10-{day} 무발생");
        }
    }

    #[test]
    fn 납기_d2와_지난_due는_발생하지_않는다() {
        let b = bill(25);
        // D-2 — 스펙 임계(3·1·0) 밖.
        let d2 = due_alerts(&life(vec![b.clone()], vec![], vec![], vec![], vec![]), d(2026, 10, 23));
        assert!(d2.is_empty(), "D-2 무발생");
        // 지남 + 미납 — 롤오버 상태. 당월 due로는 발생하지 않는다.
        let passed = due_alerts(&life(vec![b], vec![], vec![], vec![], vec![]), d(2026, 10, 26));
        assert!(passed.is_empty(), "지난 due 무발생(다음 달 due로 롤오버)");
    }

    #[test]
    fn 롤오버_미납은_다음_달_due_기준으로_판정한다() {
        // due_day 1 — 당월(10/1)은 지났고 미납. 관리 due는 11/1로 롤오버됐다.
        let b = bill(1);
        let alerts = due_alerts(&life(vec![b.clone()], vec![], vec![], vec![], vec![]), d(2026, 10, 29));
        assert_eq!(alerts.len(), 1, "다음 달 due D-3 — 다음 달 기준으로 발생");
        assert_eq!(
            alerts[0].dedup_key,
            format!("life|bill|{}|2026-11", b.id),
            "기간 키는 관리 due(다음 달)의 것"
        );
    }

    #[test]
    fn 구독은_다음_결제일_정확히_3일_전에만_발생한다() {
        let s = sub(d(2026, 9, 17), SubStatus::Active); // next_due = 10/17
        for (day, expect) in [(13, false), (14, true), (15, false), (16, false), (17, false)] {
            let alerts = due_alerts(&life(vec![], vec![], vec![s.clone()], vec![], vec![]), d(2026, 10, day));
            assert_eq!(alerts.len(), usize::from(expect), "10-{day}: D-3만 발생");
        }
        let only = due_alerts(&life(vec![], vec![], vec![s], vec![], vec![]), d(2026, 10, 14));
        assert_eq!(only[0].title, "넷플릭스 결제 D-3");
    }

    #[test]
    fn 일시정지와_해지_구독은_발생하지_않는다() {
        let paused = sub(d(2026, 9, 17), SubStatus::Paused);
        let cancelled = sub(d(2026, 9, 17), SubStatus::Cancelled);
        let alerts = due_alerts(&life(vec![], vec![], vec![paused, cancelled], vec![], vec![]), d(2026, 10, 14));
        assert!(alerts.is_empty(), "Active만 판정 대상");
    }

    #[test]
    fn 연체_인물은_경과일과_무관하게_1건이다() {
        let overdue_10d = person(7);
        let overdue_no_log = person(30);
        let fresh = person(7);
        let checkins = vec![
            checkin(overdue_10d.id, d(2026, 9, 24)), // 10일 경과 > 7 — 연체
            checkin(fresh.id, d(2026, 10, 4)),       // 당일 — 미연체
        ];
        let alerts = due_alerts(
            &life(
                vec![],
                vec![],
                vec![],
                vec![overdue_10d.clone(), overdue_no_log.clone(), fresh],
                checkins,
            ),
            d(2026, 10, 4),
        );
        assert_eq!(alerts.len(), 2, "연체 2인만 — 최신 체크인 인물 제외");
        assert!(alerts.iter().any(|a| a.dedup_key == format!("life|person|{}|2026-10-04", overdue_10d.id)));
        assert!(alerts.iter().any(|a| a.dedup_key == format!("life|person|{}|2026-10-04", overdue_no_log.id)));
        assert!(
            alerts.iter().any(|a| a.body.contains("기록이 없습")),
            "체크인 없는 인물의 본문: {:?}",
            alerts.iter().map(|a| &a.body).collect::<Vec<_>>()
        );
    }

    #[test]
    fn 연체_경계는_주기_초과_엄격이다() {
        let p = person(7);
        let checkins = vec![checkin(p.id, d(2026, 9, 27))]; // 정확히 7일 경과
        let alerts = due_alerts(&life(vec![], vec![], vec![], vec![p], checkins), d(2026, 10, 4));
        assert!(alerts.is_empty(), "7일 주기 7일 경과 = 미연체(엄격 >)");
    }

    #[test]
    fn 빈_생활_스냅샷은_알림이_없다() {
        let alerts = due_alerts(&life(vec![], vec![], vec![], vec![], vec![]), d(2026, 10, 22));
        assert!(alerts.is_empty());
    }

    // ── 경조사 사전 알림(v16 remind_days) ──

    fn occasion(remind_days: Option<i32>, date: NaiveDate) -> domain::Occasion {
        domain::Occasion {
            id: domain::OccasionId::generate(),
            kind: domain::OccasionKind::Wedding,
            name: "김철수".into(),
            date,
            amount: Some(50_000),
            memo: None,
            direction: domain::OccasionDirection::Sent,
            remind_days,
            relation: None,
        }
    }

    fn occasion_life(occasions: Vec<domain::Occasion>) -> LoadLifeResult {
        LoadLifeResult {
            bills: Vec::new(),
            payments: Vec::new(),
            subs: Vec::new(),
            people: Vec::new(),
            checkins: Vec::new(),
            occasions,
            sub_payments: Vec::new(),
            savings: Vec::new(),
            person_dates: Vec::new(),
            gifts: Vec::new(),
            saving_contributions: Vec::new(),
        }
    }

    #[test]
    fn 경조사는_지정_일수가_된_날_발생한다() {
        // 단발 경조사(10/17)의 remind_days = 7 — D-7은 10/10이다. 판정 기준은
        // 저장 날짜 그 자체다(연 반복 없음).
        let o = occasion(Some(7), d(2026, 10, 17));
        let alerts = due_alerts(&occasion_life(vec![o.clone()]), d(2026, 10, 10));
        assert_eq!(alerts.len(), 1, "D-7 당일 — 정확히 1건");
        assert_eq!(alerts[0].title, "김철수 결혼 D-7", "제목 문체는 이름 종류 D-n");
        assert_eq!(
            alerts[0].dedup_key,
            format!("life|occasion|{}|2026-10-17", o.id),
            "기준 자리는 저장 날짜 ISO(sub의 회차 자리와 같은 자리다)"
        );
        assert!(alerts[0].body.contains("경조사일"), "본문: {}", alerts[0].body);
    }

    #[test]
    fn 과거_단발_경조사는_다시_알리지_않는다() {
        // 단발 계약 — 저장 날짜가 지난 경조사(결혼식·장례 원장)는 연 반복으로
        // 되살아나지 않는다. 작년 10/17 행의 기일이 돌아와 D-7이 되어도 무발생.
        let past = occasion(Some(7), d(2025, 10, 17));
        let alerts = due_alerts(&occasion_life(vec![past]), d(2026, 10, 10));
        assert!(alerts.is_empty(), "지난 경조사 — 기일 재도래에도 무발생");

        // D-30 설정 30일 전 경조사도 같다(리뷰 지적 시나리오).
        let old = occasion(Some(30), d(2026, 9, 5));
        let alerts = due_alerts(&occasion_life(vec![old]), d(2026, 10, 5));
        assert!(alerts.is_empty(), "30일 전에 이미 지난 행 — 무발생");
    }

    #[test]
    fn 경조사는_전후_일수에_무발생이다() {
        let o = occasion(Some(7), d(2026, 10, 17));
        for day in [9, 11] {
            let alerts = due_alerts(&occasion_life(vec![o.clone()]), d(2026, 10, day));
            assert!(alerts.is_empty(), "10-{day}: D-{} 무발생", 17 - day);
        }
    }

    #[test]
    fn 알림_설정_없는_경조사는_당일에도_무발생이다() {
        // remind_days = None — 다가오는 행의 D-0(당일)조차 알림 대상이 아니다.
        let silent = occasion(None, d(2026, 10, 10));
        let alerts = due_alerts(&occasion_life(vec![silent]), d(2026, 10, 10));
        assert!(alerts.is_empty(), "None은 알림 안 함");
    }

    #[test]
    fn 경조사는_당일_알림도_지정하면_발생한다() {
        // remind_days = 0 — 당일 행의 D-Day 알림. 본문은 납기(bill)의 당일
        // 문체를 따른다("오늘입니다").
        let o = occasion(Some(0), d(2026, 10, 10));
        let alerts = due_alerts(&occasion_life(vec![o]), d(2026, 10, 10));
        assert_eq!(alerts.len(), 1, "D-0 — 당일 알림");
        assert_eq!(alerts[0].title, "김철수 결혼 D-0");
        assert!(alerts[0].body.contains("오늘"), "본문: {}", alerts[0].body);
    }

    #[test]
    fn 경조사_제목의_종류_자리는_관계_결합_라벨이다() {
        // v17 relation — 종류 자리가 display_title 결합으로 바뀐다("부모상").
        // 이름·D-n 위치는 기존 문체 그대리고 관계 없는 행은 결합이 종류 표기라
        // 기존 문장과 같다(위 테스트들).
        let mut funeral = occasion(Some(3), d(2026, 10, 13));
        funeral.kind = domain::OccasionKind::Funeral;
        funeral.name = "박할머니".into();
        funeral.relation = Some("부모".into());
        let alerts = due_alerts(&occasion_life(vec![funeral]), d(2026, 10, 10));
        assert_eq!(alerts.len(), 1, "D-3 — 정확히 1건");
        assert_eq!(alerts[0].title, "박할머니 부모상 D-3", "제목은 이름 + 관계 결합 + D-n");
        assert_eq!(alerts[0].dedup_key.split('|').nth(1), Some("occasion"));

        // 돌잔치 접두 결합 — "자녀 돌잔치".
        let mut dol = occasion(Some(7), d(2026, 10, 17));
        dol.kind = domain::OccasionKind::FirstBirthday;
        dol.name = "이아기".into();
        dol.relation = Some("자녀".into());
        let alerts = due_alerts(&occasion_life(vec![dol]), d(2026, 10, 10));
        assert_eq!(alerts[0].title, "이아기 자녀 돌잔치 D-7");
    }

    #[test]
    fn dedup_키는_life_kind_id_기준일_형식이다() {
        let b = bill(25);
        let s = sub(d(2026, 9, 25), SubStatus::Active); // next_due = 10/25 — today 기준 D-3
        let p = person(7);
        let checkins = vec![checkin(p.id, d(2026, 9, 20))]; // 32일 경과 > 7
        let alerts = due_alerts(
            &life(vec![b.clone()], vec![], vec![s.clone()], vec![p.clone()], checkins),
            d(2026, 10, 22),
        );
        assert_eq!(alerts.len(), 3, "셋 종류가 한 번씩");
        let keys: Vec<&str> = alerts.iter().map(|a| a.dedup_key.as_str()).collect();
        assert!(keys.contains(&format!("life|bill|{}|2026-10", b.id).as_str()), "bill — 기간 키");
        assert!(keys.contains(&format!("life|sub|{}|2026-10-25", s.id).as_str()), "sub — next_due ISO");
        assert!(keys.contains(&format!("life|person|{}|2026-10-22", p.id).as_str()), "person — 오늘 ISO");
    }
}
