//! 카테고리 유스케이스 (v9 — 계획 2026-10-04).
//!
//! 계약:
//! - 이름은 trim 후 1~60자, 저장소 내 이름 유일.
//! - color는 `#RRGGBB`(`domain::EventColor::hex` 검증 재사용).
//! - icon은 비지 않는다(빈 키면 InvalidInput).
//! - `SetEventCategory`는 로컬 전용 — outbox 미발행, 알림 재계산 없음
//!   (카테고리는 알림·원격 어느 쪽에도 영향 없는 표시 주석).

use domain::{Category, CategoryId, EventColor, EventId};
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::usecases::Usecases;

/// 카테고리 생성 입력.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateCategoryInput {
    pub name: String,
    pub icon: String,
    /// `#RRGGBB`.
    pub color: String,
}

/// 카테고리 수정 입력 — 모든 필드 필수(수정은 전체 교체).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateCategoryInput {
    pub id: CategoryId,
    pub name: String,
    pub icon: String,
    /// `#RRGGBB`.
    pub color: String,
}

fn valid_name(raw: &str) -> AppResult<String> {
    let t = raw.trim();
    if t.is_empty() || t.chars().count() > 60 {
        return Err(AppError::InvalidInput("카테고리 이름은 1~60자여야 한다".into()));
    }
    Ok(t.to_string())
}

fn valid_color(raw: &str) -> AppResult<String> {
    let t = raw.trim();
    // `EventColor::hex`는 검증용 — 저장은 검증을 통과한 원본 hex 문자열.
    EventColor::hex(t)
        .map(|_| t.to_string())
        .ok_or_else(|| AppError::InvalidInput(format!("카테고리 색은 #RRGGBB여야 한다: {raw}")))
}

fn ensure_unique(uc: &Usecases<'_>, name: &str, except: Option<CategoryId>) -> AppResult<()> {
    if uc.categories.list()?.iter().any(|c| c.name == name && Some(c.id) != except) {
        return Err(AppError::InvalidInput(format!("이미 있는 카테고리 이름이다: {name}")));
    }
    Ok(())
}

/// 카테고리 전체 목록 — 생성순(storage list 계약).
pub fn list_categories(uc: &Usecases<'_>) -> AppResult<Vec<Category>> {
    Ok(uc.categories.list()?)
}

/// 카테고리를 만든다. 반환은 생성된 카테고리.
pub fn create_category(uc: &Usecases<'_>, input: CreateCategoryInput) -> AppResult<Category> {
    let name = valid_name(&input.name)?;
    let icon = input.icon.trim();
    if icon.is_empty() {
        return Err(AppError::InvalidInput("아이콘을 고른다".into()));
    }
    let color = valid_color(&input.color)?;
    ensure_unique(uc, &name, None)?;
    let category = Category::new(CategoryId::generate(), name, icon, color);
    uc.categories.insert(&category)?;
    Ok(category)
}

/// 카테고리를 수정한다(전체 교체). 반환은 수정된 카테고리.
pub fn update_category(uc: &Usecases<'_>, input: UpdateCategoryInput) -> AppResult<Category> {
    let mut existing = uc
        .categories
        .get(input.id)?
        .ok_or_else(|| AppError::NotFound(format!("categories:{}", input.id)))?;
    let name = valid_name(&input.name)?;
    let icon = input.icon.trim();
    if icon.is_empty() {
        return Err(AppError::InvalidInput("아이콘을 고른다".into()));
    }
    existing.color = valid_color(&input.color)?;
    ensure_unique(uc, &name, Some(input.id))?;
    existing.name = name;
    existing.icon = icon.to_string();
    if !uc.categories.update(&existing)? {
        return Err(AppError::NotFound(format!("categories:{}", input.id)));
    }
    Ok(existing)
}

/// 카테고리를 삭제한다 — 배정 해제는 storage 트랜잭션이 한다(delete 계약).
/// 반환은 삭제 행 수(0이면 NotFound 승격).
pub fn delete_category(uc: &Usecases<'_>, id: CategoryId) -> AppResult<usize> {
    let n = uc.categories.delete(id)?;
    if n == 0 {
        return Err(AppError::NotFound(format!("categories:{id}")));
    }
    Ok(n)
}

/// 이벤트에 카테고리를 배정/해제한다 — **배정 전용 경로**(upsert 우회).
/// outbox 미발행(로컬 전용 주석 — 모듈 문서 계약).
pub fn set_event_category(
    uc: &Usecases<'_>,
    event_id: EventId,
    category_id: Option<CategoryId>,
) -> AppResult<EventId> {
    uc.events
        .get(event_id)?
        .ok_or_else(|| AppError::NotFound(format!("events:{event_id}")))?;
    // 대상 카테고리 선검증 — 매달린 배정을 저장소에 남기지 않는다.
    // 없는 엔티티는 §27 계약대로 `categories:{id}` NotFound다(계획 본문
    // 코드 기준 — 케이스 주석의 InvalidInput 표기는 본문 코드가 이긴다).
    if let Some(cid) = category_id {
        if uc.categories.get(cid)?.is_none() {
            return Err(AppError::NotFound(format!("categories:{cid}")));
        }
    }
    if !uc.categories.assign(event_id, category_id)? {
        return Err(AppError::NotFound(format!("events:{event_id}")));
    }
    Ok(event_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{AppCommand, CommandEffect};
    use crate::error::AppError;
    use crate::service::ApplicationService;
    use crate::usecases::create_event::CreateEventInput;
    use domain::chrono::{Duration, Utc};
    use std::sync::Arc;

    /// 발화하지 않는 sink — svc 조립용(application crate은 sink 구현체를
    /// 소유하지 않는다 — app의 ToastSink·테스트의 RecordingSink가 구현).
    struct NoopSink;

    impl crate::ports::NotificationSink for NoopSink {
        fn fire(&self, _: &crate::ports::NotificationPayload) -> crate::error::AppResult<()> {
            Ok(())
        }
    }

    /// 기존 조립 패턴(tests/common `TestApp::assemble`, app/src/main.rs
    /// composition root)과 같은 임시 SQLite + Store* 포트 전체 조립.
    /// 카테고리는 로컬 전용이라 provider registry는 비어 있다.
    struct TestSvc {
        _dir: tempfile::TempDir,
        store: Arc<storage::Store>,
        service: ApplicationService,
    }

    fn svc() -> TestSvc {
        let dir = tempfile::tempdir().expect("tempdir");
        let store =
            Arc::new(storage::Store::open(dir.path().join("calendar.db")).expect("store 열기"));
        let service = ApplicationService::new(crate::service::ApplicationPorts {
            events: Arc::new(crate::ports::StoreEventRepository::new(store.clone())),
            categories: Arc::new(crate::ports::StoreCategoryRepository::new(store.clone())),
            tasks: Arc::new(crate::ports::StoreTaskRepository::new(store.clone())),
            bills: Arc::new(crate::ports::StoreBillRepository::new(store.clone())),
            subs: Arc::new(crate::ports::StoreSubscriptionRepository::new(store.clone())),
            people: Arc::new(crate::ports::StorePersonRepository::new(store.clone())),
            occasions: Arc::new(crate::ports::StoreOccasionRepository::new(store.clone())),
            savings: Arc::new(crate::ports::StoreSavingGoalRepository::new(store.clone())),
            notes: Arc::new(crate::ports::StoreNoteRepository::new(store.clone())),
            folders: Arc::new(crate::ports::StoreFolderStore::new(store.clone())),
            tags: Arc::new(crate::ports::StoreTagStore::new(store.clone())),
            providers: Arc::new(crate::ports::InMemoryProviderRegistry::new(Vec::new())),
            settings: Arc::new(crate::ports::StoreSettings::new(store.clone())),
            queue: Arc::new(crate::ports::InMemoryNotificationQueue::new()),
            sink: Arc::new(NoopSink),
            outbox: Arc::new(crate::sync::OutboxQueue::new(store.clone())),
            view_tz: domain::TzName::new("Asia/Seoul").expect("유효한 IANA 존"),
        });
        TestSvc { _dir: dir, store, service }
    }

    fn kst() -> domain::TzName {
        domain::TzName::new("Asia/Seoul").expect("유효한 IANA 존")
    }

    /// 로컬 캘린더 시딩 + timed 이벤트 1개 생성 — 배정 테스트의 대상.
    fn local_event(s: &TestSvc, title: &str) -> domain::EventId {
        s.service
            .dispatch(AppCommand::EnsureLocalCalendar)
            .expect("기본 캘린더 시딩");
        let calendar = match s.service.dispatch(AppCommand::ListCalendars).expect("캘린더 목록") {
            CommandEffect::Calendars(list) => list
                .into_iter()
                .find(|c| c.source.provider == domain::ProviderKind::Local)
                .expect("로컬 캘린더"),
            other => panic!("Calendars 효과여야 한다: {other:?}"),
        };
        let start = Utc::now().fixed_offset();
        let event = domain::Event::new(
            domain::EventId::generate(),
            domain::SourceRef::local(calendar.source.account_id),
            calendar.id,
            title,
            domain::EventTime::timed(start, start + Duration::hours(1), kst())
                .expect("1시간 창은 유효"),
        );
        let id = event.id;
        s.service
            .dispatch(AppCommand::CreateEvent(CreateEventInput { event }))
            .expect("로컬 이벤트 생성");
        id
    }

    /// 카테고리 1개 생성 — 커맨드 경로로(유스케이스 직접 호출 회피).
    fn make_category(s: &TestSvc, name: &str) -> Category {
        match s
            .service
            .dispatch(AppCommand::CreateCategory(CreateCategoryInput {
                name: name.into(),
                icon: "tag".into(),
                color: "#3B82F6".into(),
            }))
            .expect("카테고리 생성")
        {
            CommandEffect::Category(c) => c,
            other => panic!("Category 효과여야 한다: {other:?}"),
        }
    }

    /// GetEvent 경유 배정 상태 확인.
    fn assert_assigned(s: &TestSvc, eid: domain::EventId, expected: Option<CategoryId>) {
        match s.service.dispatch(AppCommand::GetEvent(eid)).expect("이벤트 조회") {
            CommandEffect::Event(e) => assert_eq!(e.category_id, expected, "배정 상태"),
            other => panic!("Event 효과여야 한다: {other:?}"),
        }
    }

    #[test]
    fn 생성_검증과_중복_이름_거부() {
        let s = svc();
        // trim 검증 — 브리프 스케치 케이스.
        let ok = s
            .service
            .dispatch(AppCommand::CreateCategory(CreateCategoryInput {
                name: "  업무 ".into(),
                icon: "briefcase".into(),
                color: "#3B82F6".into(),
            }))
            .unwrap();
        let CommandEffect::Category(c) = ok else { panic!() };
        assert_eq!(c.name, "업무", "이름 trim");

        // 1) 빈 이름 → InvalidInput.
        let err = s
            .service
            .dispatch(AppCommand::CreateCategory(CreateCategoryInput {
                name: "   ".into(),
                icon: "tag".into(),
                color: "#000000".into(),
            }))
            .unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)), "빈 이름은 거부: {err:?}");

        // 1) 61자 → InvalidInput.
        let err = s
            .service
            .dispatch(AppCommand::CreateCategory(CreateCategoryInput {
                name: "가".repeat(61),
                icon: "tag".into(),
                color: "#000000".into(),
            }))
            .unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)), "61자는 거부: {err:?}");

        // 2) color "#12345"(6자리 아님) → InvalidInput.
        let err = s
            .service
            .dispatch(AppCommand::CreateCategory(CreateCategoryInput {
                name: "색".into(),
                icon: "tag".into(),
                color: "#12345".into(),
            }))
            .unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)), "형식 안 맞는 색은 거부: {err:?}");

        // 3) 중복 이름 생성 → InvalidInput("이미 있는 카테고리 이름").
        let err = s
            .service
            .dispatch(AppCommand::CreateCategory(CreateCategoryInput {
                name: "업무".into(),
                icon: "tag".into(),
                color: "#000000".into(),
            }))
            .unwrap_err();
        assert!(
            matches!(&err, AppError::InvalidInput(m) if m.contains("이미 있는 카테고리 이름")),
            "중복 이름은 거부: {err:?}"
        );

        // 빈 아이콘 → InvalidInput(모듈 계약 — icon은 비지 않는다).
        let err = s
            .service
            .dispatch(AppCommand::CreateCategory(CreateCategoryInput {
                name: "아이콘 없음".into(),
                icon: "   ".into(),
                color: "#000000".into(),
            }))
            .unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)), "빈 아이콘은 거부: {err:?}");
    }

    #[test]
    fn 수정은_자기_이름_유지를_허용하고_없는_id는_notfound() {
        let s = svc();
        let c = make_category(&s, "업무");
        let other = make_category(&s, "사이드");

        // 이름·아이콘·색 전체 교체.
        let eff = s
            .service
            .dispatch(AppCommand::UpdateCategory(UpdateCategoryInput {
                id: c.id,
                name: "집중".into(),
                icon: "target".into(),
                color: "#10B981".into(),
            }))
            .unwrap();
        let CommandEffect::Category(updated) = eff else { panic!() };
        assert_eq!(updated.name, "집중");
        assert_eq!(updated.icon, "target");
        assert_eq!(updated.color, "#10B981");

        // 자기 이름 그대로 → 허용(ensure_unique의 except = 자기 id).
        let eff = s
            .service
            .dispatch(AppCommand::UpdateCategory(UpdateCategoryInput {
                id: c.id,
                name: "집중".into(),
                icon: "target".into(),
                color: "#10B981".into(),
            }))
            .unwrap();
        let CommandEffect::Category(same) = eff else { panic!() };
        assert_eq!(same.name, "집중", "자기 이름 유지는 허용");

        // 다른 카테고리가 쓰는 이름으로 → InvalidInput.
        let err = s
            .service
            .dispatch(AppCommand::UpdateCategory(UpdateCategoryInput {
                id: c.id,
                name: "사이드".into(),
                icon: "target".into(),
                color: "#10B981".into(),
            }))
            .unwrap_err();
        assert!(
            matches!(&err, AppError::InvalidInput(m) if m.contains("이미 있는 카테고리 이름")),
            "남의 이름 중복은 거부: {err:?}"
        );
        // 반증 — except 조건이 남의 이름까지 허용했다면 '사이드'가 지워졌을 것이다.
        let list = match s.service.dispatch(AppCommand::ListCategories).unwrap() {
            CommandEffect::Categories(list) => list,
            other => panic!("Categories 효과여야 한다: {other:?}"),
        };
        assert_eq!(
            list.iter().find(|x| x.id == other.id).map(|x| x.name.as_str()),
            Some("사이드"),
            "중복 거부 때 '사이드'는 훼손되지 않는다"
        );

        // 없는 id → NotFound.
        let err = s
            .service
            .dispatch(AppCommand::UpdateCategory(UpdateCategoryInput {
                id: CategoryId::generate(),
                name: "아무거나".into(),
                icon: "tag".into(),
                color: "#000000".into(),
            }))
            .unwrap_err();
        assert!(matches!(err, AppError::NotFound(_)), "없는 id는 NotFound: {err:?}");
    }

    #[test]
    fn 삭제는_배정을_해제하고_없는_삭제는_notfound() {
        let s = svc();
        let c = make_category(&s, "업무");
        let eid = local_event(&s, "배정될 일정");

        s.service
            .dispatch(AppCommand::SetEventCategory { event_id: eid, category_id: Some(c.id) })
            .unwrap();
        assert_assigned(&s, eid, Some(c.id));

        // 삭제 — 배정 해제는 저장소 트랜잭션 몫(delete 계약).
        s.service.dispatch(AppCommand::DeleteCategory(c.id)).unwrap();
        assert_assigned(&s, eid, None);

        // 이미 지운 카테고리의 재삭제 → 0행 → NotFound 승격(usecase 계약).
        let err = s.service.dispatch(AppCommand::DeleteCategory(c.id)).unwrap_err();
        assert!(matches!(err, AppError::NotFound(_)), "재삭제는 NotFound: {err:?}");
    }

    #[test]
    fn 배정은_재배정과_해제를_거치고_outbox를_쌓지_않는다() {
        let s = svc();
        let c1 = make_category(&s, "업무");
        let c2 = make_category(&s, "사이드");
        let eid = local_event(&s, "배정 대상");

        // 배정.
        s.service
            .dispatch(AppCommand::SetEventCategory { event_id: eid, category_id: Some(c1.id) })
            .unwrap();
        assert_assigned(&s, eid, Some(c1.id));
        // 재배정.
        s.service
            .dispatch(AppCommand::SetEventCategory { event_id: eid, category_id: Some(c2.id) })
            .unwrap();
        assert_assigned(&s, eid, Some(c2.id));
        // 해제(None).
        s.service
            .dispatch(AppCommand::SetEventCategory { event_id: eid, category_id: None })
            .unwrap();
        assert_assigned(&s, eid, None);

        // 없는 카테고리 id → NotFound("categories:{id}" — §27 계약, 본문 코드).
        let err = s
            .service
            .dispatch(AppCommand::SetEventCategory {
                event_id: eid,
                category_id: Some(CategoryId::generate()),
            })
            .unwrap_err();
        assert!(matches!(err, AppError::NotFound(_)), "없는 카테고리는 NotFound: {err:?}");

        // 없는 이벤트 id → NotFound.
        let err = s
            .service
            .dispatch(AppCommand::SetEventCategory {
                event_id: domain::EventId::generate(),
                category_id: Some(c1.id),
            })
            .unwrap_err();
        assert!(matches!(err, AppError::NotFound(_)), "없는 이벤트는 NotFound: {err:?}");

        // outbox 미발행 — 카테고리는 로컬 전용 주석(케이스 6). 대기 op 0이
        // 핵심 근거이고, failed 조회가 비어 있음이 브리프가 정한 관측 지점.
        let snap = s.service.snapshot();
        assert_eq!(snap.outbox.pending, 0, "SetEventCategory는 outbox op를 쌓지 않는다");
        assert!(
            s.service.list_failed_outbox().unwrap().is_empty(),
            "ListFailedOutbox는 비어 있다"
        );
    }

    #[test]
    fn 목록은_생성순으로_돌아온다() {
        let s = svc();
        let a = make_category(&s, "업무");
        let b = make_category(&s, "사이드");
        let list = match s.service.dispatch(AppCommand::ListCategories).unwrap() {
            CommandEffect::Categories(list) => list,
            other => panic!("Categories 효과여야 한다: {other:?}"),
        };
        assert_eq!(
            list.iter().map(|c| c.id).collect::<Vec<_>>(),
            vec![a.id, b.id],
            "storage list 계약(created_at, id 순) 그대로"
        );
    }
}
