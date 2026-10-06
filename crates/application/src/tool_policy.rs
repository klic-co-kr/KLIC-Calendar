//! AI·CLI·MCP 도구 노출 정책 — **모든 [`AppCommand`]는 여기서 분류돼야 한다.**
//!
//! `tool_policy`는 와일드카드(`_`) 없이 모든 변형을 나열한다. 새 명령을 `AppCommand`에 더하면
//! 이 파일에 분류가 없어 **컴파일이 실패**한다 — 도구 레지스트리(AI 패널·CLI·MCP)가 새 기능을
//! 조용히 빠뜨리는 일을 구조로 막는다. 분류를 정하며 아래도 함께 한다(CLAUDE.md "도구 계층 동기화"):
//!
//! - `Read`/`Write`면 도구 정의(이름·설명·입력 스키마)를 레지스트리에 추가하고 테스트를 단다.
//! - `Excluded`면 **사유**를 적는다(내부 동작·되돌릴 수 없음·사용자 설정 영역 등).
//!
//! 이 모듈은 분류만 한다 — 실행·승인 UI·전송(CLI/MCP)은 상위 계층 몫이다.

use crate::command::AppCommand;

/// 도구로 노출할 때의 취급.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolPolicy {
    /// 조회 — 부작용 없음. 자동 실행 가능(결과는 개인정보 표시 필터를 거쳐 모델로 간다).
    Read,
    /// 변경 — 사용자 승인 후 실행(미리보기 카드). 되돌리기 경로가 있어야 한다.
    Write,
    /// 도구로 노출하지 않는다 — 사유 필수.
    Excluded(&'static str),
}

const INTERNAL: &str = "앱 내부 동작(동기화·큐·오버레이) — 사용자 요청 대상 아님";
const SETTINGS: &str = "설정·보안 영역 — AI가 바꾸지 않는다";
const IRREVERSIBLE: &str = "되돌릴 수 없는 삭제 — AI에 노출하지 않는다";
const LIFE: &str = "생활 데이터(인간관계·결제·경조사) 민감 — AI 도구 미노출";

/// 명령 분류 — 와일드카드 금지(새 변형이 컴파일 오류가 되도록).
pub fn tool_policy(cmd: &AppCommand) -> ToolPolicy {
    use AppCommand::*;
    use ToolPolicy::*;
    match cmd {
        // ── 일정 조회 ──
        LoadRange(..) | GetEvent(..) | SearchEvents { .. } | ListCalendars | GetInsights { .. } => Read,
        // ── 일정 변경 ──
        CreateEvent { .. } | UpdateEvent { .. } | RespondInvite { .. } | RestoreEvent { .. } => Write,
        DeleteEvent { .. } => Write, // 로컬은 tombstone·RestoreEvent로 복원 가능, 원격은 outbox 삭제 — 승인 필수
        CreateCalendar { .. } | UpdateCalendar { .. } => Write,
        DeleteCalendar { .. } => Excluded(IRREVERSIBLE),
        // ── 카테고리(v9) ──
        ListCategories => Read,
        CreateCategory { .. } | UpdateCategory { .. } | SetEventCategory { .. } => Write,
        DeleteCategory { .. } => Excluded(IRREVERSIBLE), // 배정 소실 복구 불가 — UI 전용
        PurgeAccount { .. } => Excluded(IRREVERSIBLE),
        // ── 할 일 ──
        ListTasks { .. } => Read,
        CreateTask { .. } | UpdateTask { .. } | CompleteTask { .. } | ReopenTask { .. } | DeleteTask { .. } => Write,
        // ── 노트 조회 ──
        GetDailyNote { .. } | GetDatedNote { .. } | GetMeetingNote { .. } | GetNote { .. } | ListNotes { .. }
        | SearchNotes { .. } | ListRecentNotes { .. } | ListTrash { .. } | ListFolders { .. } | ListTags { .. }
        | ListNoteTags { .. } | GetNoteMeta { .. } => Read,
        // ── 노트 변경 ──
        SaveNote { .. } | SetNotePinned { .. } | SetNoteFolder { .. } | SetNoteTags { .. } | MoveNoteToTrash { .. }
        | RestoreNoteFromTrash { .. } => Write,
        CreateFolder { .. } | RenameFolder { .. } | MoveFolder { .. } | RenameTag { .. } => Write,
        DeleteFolder { .. } | DeleteTag { .. } => Write, // 노트는 보존(폴더·태그 연결만 해제) — 승인 필수
        DeleteNote { .. } | EmptyTrash => Excluded(IRREVERSIBLE),
        SaveNoteDraft { .. } => Excluded("에디터 자동 저장 전용 — 도구는 SaveNote를 쓴다"),
        // ── 앱 내부·설정 ──
        SyncAccount(..) | SyncAll => Excluded("동기화는 앱이 주기적으로 한다 — 사용자 요청 대상 아님"),
        DrainOutbox { .. } | RetryFailedOutbox { .. } | ListFailedOutbox { .. } | DiscardFailedOutbox { .. }
        | PurgeTombstones { .. } | EnsureLocalCalendar | SetOverlayMode { .. } | SetOverlayPlacement { .. }
        | RestoreOverlay { .. } => Excluded(INTERNAL),
        UpdateSettings { .. } | ReadSettings { .. } => Excluded(SETTINGS),
        // ── 생활(v10) — 전부 미노출(스펙 §5). 경조사(v13)·생활 확장(v14)·
        // 가져오기(v15)·생활 3차 확장(v16) 포함 ──
        LoadLife | LifeUpsertBill(..) | LifeDeleteBill(..) | LifePayBill { .. } | LifeUnpayBill { .. }
        | LifeUpsertSubscription(..) | LifeDeleteSubscription(..) | LifeSetSubscriptionStatus { .. }
        | LifeUpsertPerson(..) | LifeDeletePerson(..) | LifeCheckin { .. } | LifeUndoCheckin(..)
        | LifeUpsertOccasion(..) | LifeDeleteOccasion(..)
        | LifePaySubscription { .. } | LifeUpsertSaving(..) | LifeDeleteSaving(..)
        | LifeAddSavingAmount { .. } | LifeImportLife { .. }
        | LifeAddPersonDate { .. } | LifeDeletePersonDate(..) | LifeAddGift(..) | LifeDeleteGift(..)
        | LifeTogglePersonFavorite(..) | LifeSetSubPaused { .. } | LifeAddSavingContribution { .. }
        | LifeReorderSubscriptions { .. }
            => Excluded(LIFE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 읽기_변경_제외_대표_분류() {
        assert_eq!(tool_policy(&AppCommand::ListCalendars), ToolPolicy::Read);
        assert_eq!(tool_policy(&AppCommand::SearchNotes { query: "x".into(), limit: 1, folder: Default::default(), tag: None }), ToolPolicy::Read);
        assert_eq!(tool_policy(&AppCommand::EmptyTrash), ToolPolicy::Excluded(IRREVERSIBLE));
        assert!(matches!(tool_policy(&AppCommand::SyncAll), ToolPolicy::Excluded(_)));
    }

    fn sample_sub() -> domain::Subscription {
        domain::Subscription {
            id: domain::SubscriptionId::generate(),
            name: "넷플릭스".into(),
            amount: 17_000,
            cycle: domain::SubCycle::Monthly,
            anchor_on: domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
            status: domain::SubStatus::Active,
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

    fn sample_person() -> domain::Person {
        domain::Person {
            id: domain::PersonId::generate(),
            name: "엄마".into(),
            relation: "가족".into(),
            cycle_days: 7,
            memo: None,
            archived: false,
            birthday: None,
            favorite: false,
        }
    }

    #[test]
    fn 생활_커맨드는_전부_제외다() {
        let cmds = vec![
            AppCommand::LoadLife,
            AppCommand::LifeUpsertBill(domain::Bill {
                id: domain::BillId::generate(),
                name: "전기".into(),
                due_day: 25,
                amount_hint: None,
                memo: None,
                archived: false,
                tracked_on: None,
            }),
            AppCommand::LifeDeleteBill(domain::BillId::generate()),
            AppCommand::LifePayBill {
                bill_id: domain::BillId::generate(),
                period: "2026-10".into(),
                amount: None,
            },
            AppCommand::LifeUnpayBill {
                bill_id: domain::BillId::generate(),
                period: "2026-10".into(),
            },
            AppCommand::LifeUpsertSubscription(sample_sub()),
            AppCommand::LifeDeleteSubscription(domain::SubscriptionId::generate()),
            AppCommand::LifeSetSubscriptionStatus {
                id: domain::SubscriptionId::generate(),
                status: domain::SubStatus::Paused,
            },
            AppCommand::LifeUpsertPerson(sample_person()),
            AppCommand::LifeDeletePerson(domain::PersonId::generate()),
            AppCommand::LifeCheckin { person_id: domain::PersonId::generate(), memo: None },
            AppCommand::LifeUndoCheckin(domain::PersonId::generate()),
            AppCommand::LifeUpsertOccasion(domain::Occasion {
                id: domain::OccasionId::generate(),
                kind: domain::OccasionKind::Wedding,
                name: "김철수".into(),
                date: domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
                amount: Some(50_000),
                memo: None,
                direction: domain::OccasionDirection::Sent,
                remind_days: None,
                relation: None,
            }),
            AppCommand::LifeDeleteOccasion(domain::OccasionId::generate()),
            // v14 생활 확장 — 구독 결제 이력·저축 목표.
            AppCommand::LifePaySubscription {
                sub_id: domain::SubscriptionId::generate(),
                paid_on: domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 17).unwrap(),
                amount: 15_500,
            },
            AppCommand::LifeUpsertSaving(domain::SavingGoal {
                id: domain::SavingGoalId::generate(),
                name: "비상금".into(),
                target_amount: 1_000_000,
                current_amount: 350_000,
                archived: false,
            }),
            AppCommand::LifeDeleteSaving(domain::SavingGoalId::generate()),
            AppCommand::LifeAddSavingAmount {
                id: domain::SavingGoalId::generate(),
                delta: -50_000,
            },
            // v15 생활 2차 확장 — 가져오기(병합 업서트)도 민감 데이터라 미노출.
            AppCommand::LifeImportLife {
                payload: r#"{"bills":[]}"#.into(),
            },
            // v16 생활 3차 확장 — 기념일·선물·즐겨찾기·일시중지·기여 로그·재정렬.
            AppCommand::LifeAddPersonDate {
                person_id: domain::PersonId::generate(),
                kind: "결혼기념일".into(),
                date: domain::chrono::NaiveDate::from_ymd_opt(2015, 10, 17).unwrap(),
            },
            AppCommand::LifeDeletePersonDate(domain::PersonDateId::generate()),
            AppCommand::LifeAddGift(domain::Gift {
                id: domain::GiftId::generate(),
                person_id: domain::PersonId::generate(),
                direction: domain::GiftDirection::Given,
                item: "커피 원두".into(),
                amount: Some(35_000),
                on_date: domain::chrono::NaiveDate::from_ymd_opt(2026, 9, 15).unwrap(),
                is_idea: false,
            }),
            AppCommand::LifeDeleteGift(domain::GiftId::generate()),
            AppCommand::LifeTogglePersonFavorite(domain::PersonId::generate()),
            AppCommand::LifeSetSubPaused {
                sub_id: domain::SubscriptionId::generate(),
                paused_until: Some(domain::chrono::NaiveDate::from_ymd_opt(2026, 11, 1).unwrap()),
            },
            AppCommand::LifeAddSavingContribution {
                saving_id: domain::SavingGoalId::generate(),
                amount: -50_000,
                on_date: domain::chrono::NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(),
            },
            AppCommand::LifeReorderSubscriptions {
                ordered_ids: vec![domain::SubscriptionId::generate()],
            },
        ];
        for c in &cmds {
            assert!(matches!(tool_policy(c), ToolPolicy::Excluded(_)), "제외여야: {c:?}");
        }
    }

    #[test]
    fn 카테고리_분류() {
        use domain::{CategoryId, EventId};
        assert_eq!(tool_policy(&AppCommand::ListCategories), ToolPolicy::Read);
        assert_eq!(
            tool_policy(&AppCommand::CreateCategory(crate::usecases::manage_categories::CreateCategoryInput {
                name: "x".into(), icon: "tag".into(), color: "#000000".into() })),
            ToolPolicy::Write,
        );
        assert_eq!(
            tool_policy(&AppCommand::UpdateCategory(crate::usecases::manage_categories::UpdateCategoryInput {
                id: CategoryId::generate(), name: "x".into(), icon: "tag".into(), color: "#000000".into() })),
            ToolPolicy::Write,
        );
        assert_eq!(
            tool_policy(&AppCommand::SetEventCategory {
                event_id: EventId::generate(),
                category_id: Some(CategoryId::generate()),
            }),
            ToolPolicy::Write,
        );
        assert!(matches!(
            tool_policy(&AppCommand::DeleteCategory(CategoryId::generate())),
            ToolPolicy::Excluded(_),
        ));
    }

    #[test]
    fn 제외에는_사유가_있다() {
        for p in [tool_policy(&AppCommand::EmptyTrash), tool_policy(&AppCommand::SyncAll), tool_policy(&AppCommand::ReadSettings(vec![]))] {
            match p {
                ToolPolicy::Excluded(why) => assert!(!why.trim().is_empty()),
                other => panic!("제외여야 한다: {other:?}"),
            }
        }
    }
}
