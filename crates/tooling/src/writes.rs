//! 쓰기 도구 — 제안(build/summarize)과 결과 직렬화. 실행 경로는 propose → approve → apply뿐이다.
use application::command::{AppCommand, CommandEffect};
use application::tool_policy::ToolPolicy;
use application::usecases::manage_categories::{CreateCategoryInput, UpdateCategoryInput};
use domain::chrono::TimeZone;
use domain::{CategoryId, EventId, Note, NoteId, NoteKind};
use serde_json::{json, Value};

use crate::args::{object, opt_str, req_str};
use crate::registry::{Ctx, ToolDef, ToolError};

pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_BODY_CHARS: usize = 20000;
const MAX_ICON_CHARS: usize = 40;
const MAX_COLOR_CHARS: usize = 7;

/// 쓰기 도구의 run은 직접 호출되면 거부한다 — 실제 실행은 apply가 명령을 곧장 보낸다.
/// 카테고리 쓰기 도구(categories.rs)도 같은 구조라 크레이트 내에서 재사용한다.
pub(crate) fn rejected(_: &Ctx, _: &Value) -> Result<Value, ToolError> {
    Err(ToolError::Failed("쓰기 도구는 사용자 승인이 필요합니다".into()))
}

fn token_of(m: &serde_json::Map<String, Value>) -> Result<Option<String>, ToolError> {
    opt_str(m, "client_token", 100)
}

/// `#RRGGBB` 형태만 — 실제 검증은 유스케이스(`EventColor::hex`)가 다시 한다.
/// 승인받고 나서야 유스케이스 오류로 터지는 것을 막는 propose 단계 사전 걸러기다.
fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// 검증 + 정규 명령 + 사람이 읽을 요약 + 멱등 토큰. 저장소에 쓰지 않는다.
pub fn build(tool: &str, ctx: &Ctx, a: &Value) -> Result<(AppCommand, String, Option<String>), ToolError> {
    let m = object(a)?;
    match tool {
        "create_note" => {
            let title = req_str(m, "title", MAX_TITLE_CHARS)?;
            let body = req_str(m, "body", MAX_BODY_CHARS)?;
            let note = Note::new(NoteKind::Memo, ctx.today(), None, title.clone(), body, ctx.now());
            Ok((AppCommand::SaveNote(note), format!("노트 생성: {title}"), token_of(m)?))
        }
        "move_note_to_trash" => {
            let raw = req_str(m, "id", 40)?;
            let id: NoteId =
                serde_json::from_value(Value::String(raw.clone())).map_err(|_| ToolError::InvalidArgs("`id`가 올바른 노트 id가 아닙니다".into()))?;
            // 승인 카드를 제목으로 읽게 — Write 문맥은 Read 조회를 할 수 있다(dispatch_checked).
            // 없으면(이미 지워짐·조회 실패) id로 떨어진다 — 제안 자체는 막지 않는다.
            let label = match ctx.dispatch_checked(AppCommand::GetNote(id)) {
                Ok(CommandEffect::Note(Some(n))) => ctx.redact(&n.title), // 요약도 표시 필터를 거친다(2차 검토)
                _ => raw.clone(),
            };
            Ok((AppCommand::MoveNoteToTrash(id), format!("노트를 휴지통으로: {label}"), token_of(m)?))
        }
        "create_category" => {
            let name = req_str(m, "name", crate::categories::MAX_NAME_CHARS)?;
            let icon = req_str(m, "icon", MAX_ICON_CHARS)?;
            let color = req_str(m, "color", MAX_COLOR_CHARS)?;
            if !is_hex_color(&color) {
                return Err(ToolError::InvalidArgs(format!("`color`는 #RRGGBB여야 합니다: {color}")));
            }
            Ok((
                AppCommand::CreateCategory(CreateCategoryInput { name: name.clone(), icon, color }),
                format!("카테고리 생성: {name}"),
                token_of(m)?,
            ))
        }
        "update_category" => {
            let raw = req_str(m, "id", 40)?;
            let id: CategoryId =
                serde_json::from_value(Value::String(raw)).map_err(|_| ToolError::InvalidArgs("`id`가 올바른 카테고리 id가 아닙니다".into()))?;
            let name = req_str(m, "name", crate::categories::MAX_NAME_CHARS)?;
            let icon = req_str(m, "icon", MAX_ICON_CHARS)?;
            let color = req_str(m, "color", MAX_COLOR_CHARS)?;
            if !is_hex_color(&color) {
                return Err(ToolError::InvalidArgs(format!("`color`는 #RRGGBB여야 합니다: {color}")));
            }
            Ok((
                AppCommand::UpdateCategory(UpdateCategoryInput { id, name: name.clone(), icon, color }),
                format!("카테고리 수정: {name}"),
                token_of(m)?,
            ))
        }
        "set_event_category" => {
            let raw = req_str(m, "event_id", 40)?;
            let event_id: EventId =
                serde_json::from_value(Value::String(raw.clone())).map_err(|_| ToolError::InvalidArgs("`event_id`가 올바른 일정 id가 아닙니다".into()))?;
            let category_id = match m.get("category_id") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) => Some(serde_json::from_value::<CategoryId>(Value::String(s.clone()))
                    .map_err(|_| ToolError::InvalidArgs("`category_id`가 올바른 카테고리 id가 아닙니다".into()))?),
                Some(_) => return Err(ToolError::InvalidArgs("`category_id`는 문자열 또는 null이어야 합니다".into())),
            };
            // 승인 카드를 대상 이름으로 읽게(move_note_to_trash 선례) — 조회 실패 시 id로 떨어진다.
            let event_label = match ctx.dispatch_checked(AppCommand::GetEvent(event_id)) {
                Ok(CommandEffect::Event(e)) => ctx.redact(&e.title),
                _ => raw,
            };
            let summary = match &category_id {
                Some(cid) => {
                    let label = match ctx.dispatch_checked(AppCommand::ListCategories) {
                        Ok(CommandEffect::Categories(list)) => list
                            .iter()
                            .find(|c| &c.id == cid)
                            .map(|c| ctx.redact(&c.name))
                            .unwrap_or_else(|| cid.to_string()),
                        _ => cid.to_string(),
                    };
                    format!("일정 '{event_label}'에 카테고리 배정: {label}")
                }
                None => format!("일정 '{event_label}'의 카테고리 해제"),
            };
            Ok((AppCommand::SetEventCategory { event_id, category_id }, summary, token_of(m)?))
        }
        other => Err(ToolError::InvalidArgs(format!("알 수 없는 쓰기 도구: {other}"))),
    }
}

/// apply 결과를 모델·UI에 줄 값 — 생성·영향받은 id를 포함한다(r6 W11, 다턴 지칭용).
pub fn result_json(tool: &str, effect: CommandEffect, redact: &dyn Fn(&str) -> String) -> Result<Value, ToolError> {
    match (tool, effect) {
        ("create_note", CommandEffect::Note(Some(n))) => {
            // 모델로 나가는 제목도 표시 필터를 거친다(DD5·2-2 리뷰 Minor).
            Ok(json!({ "created": { "id": n.id.to_string(), "title": redact(&n.title) }, "applied": true }))
        }
        ("move_note_to_trash", CommandEffect::Applied(true)) => {
            Ok(json!({ "applied": true, "moved_to_trash": true }))
        }
        ("move_note_to_trash", CommandEffect::Applied(false)) => {
            Ok(json!({ "applied": false, "reason": "대상 노트가 없거나 이미 휴지통에 있습니다" }))
        }
        ("create_category", CommandEffect::Category(c)) => {
            Ok(json!({ "created": { "id": c.id.to_string(), "name": redact(&c.name) }, "applied": true }))
        }
        ("update_category", CommandEffect::Category(c)) => {
            Ok(json!({ "updated": { "id": c.id.to_string(), "name": redact(&c.name) }, "applied": true }))
        }
        // 배정·해제 모두 성공Quiet — 대상 id는 모델이 방금 보낸 인자에 있다(노트 휴지통 선례: 플래그만).
        ("set_event_category", CommandEffect::Quiet) => {
            Ok(json!({ "applied": true, "category_updated": true }))
        }
        (_, other) => Err(ToolError::Failed(format!("예상 밖 결과: {other:?}"))),
    }
}

pub fn tools() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "create_note",
            description: "새 메모 노트를 만든다(제안 — 사용자 승인 후 적용).",
            input_schema: || {
                json!({"type":"object","properties":{
                    "title":{"type":"string"},
                    "body":{"type":"string"},
                    "client_token":{"type":"string","description":"재시도 멱등성용 임의 토큰"}},
                    "required":["title","body"]})
            },
            policy: ToolPolicy::Write,
            probe: || {
                let now = domain::chrono::Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap().fixed_offset();
                AppCommand::SaveNote(Note::new(NoteKind::Memo, now.date_naive(), None, String::new(), String::new(), now))
            },
            run: rejected,
        },
        ToolDef {
            name: "move_note_to_trash",
            description: "노트를 휴지통으로 옮긴다(복원 가능 — 제안, 사용자 승인 후 적용).",
            input_schema: || {
                json!({"type":"object","properties":{
                    "id":{"type":"string"},
                    "client_token":{"type":"string"}},
                    "required":["id"]})
            },
            policy: ToolPolicy::Write,
            probe: || AppCommand::MoveNoteToTrash(NoteId::generate()),
            run: rejected,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatch::Dispatch;
    use crate::registry::{Ctx, Registry};
    use application::command::{AppCommand, CommandEffect};
    use application::error::AppResult;
    use domain::chrono::{FixedOffset, NaiveDate, TimeZone};
    use serde_json::json;
    use std::sync::Mutex;

    struct Rec {
        log: Mutex<Vec<String>>,
        stored: Mutex<Option<domain::Note>>,
    }
    impl Rec {
        fn new() -> Rec {
            Rec { log: Mutex::new(vec![]), stored: Mutex::new(None) }
        }
    }
    impl Dispatch for Rec {
        fn dispatch(&self, c: AppCommand) -> AppResult<CommandEffect> {
            self.log.lock().unwrap().push(format!("{c:?}"));
            match c {
                AppCommand::SaveNote(n) => Ok(CommandEffect::Note(Some(n))),
                AppCommand::GetNote(_) => Ok(CommandEffect::Note(self.stored.lock().unwrap().clone())),
                _ => Ok(CommandEffect::Applied(true)),
            }
        }
    }
    fn now() -> domain::chrono::DateTime<FixedOffset> {
        FixedOffset::east_opt(9 * 3600).unwrap().with_ymd_and_hms(2026, 10, 3, 9, 0, 0).unwrap()
    }
    #[test]
    fn 멱등키는_내용과_묶인다_같은_토큰_다른_내용은_거부() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let reg = Registry::new(tools());
        let c = ctx(&rec, &redact);
        let ap = reg.approver().approve(reg.proposer().propose("create_note", &c, &json!({"title":"a","body":"b","client_token":"t"})).unwrap(), now());
        reg.proposer().apply(&ap, &c).unwrap();
        // 같은 토큰으로 다른 내용을 재승인 — 옛 결과로 속이지 않고 거부한다(2차 검토).
        let ap2 = reg.approver().approve(reg.proposer().propose("create_note", &c, &json!({"title":"다른 것","body":"b","client_token":"t"})).unwrap(), now());
        let err = reg.proposer().apply(&ap2, &c).unwrap_err();
        assert!(err.model_text().contains("다른 내용"), "{err:?}");
        assert_eq!(rec.log.lock().unwrap().len(), 1);
    }

    #[test]
    fn 문맥_정책_불일치는_조용히_거부되지_않고_어댑터_버그로_말한다() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let mut defs = tools();
        defs.extend(crate::notes::tools());
        let reg = Registry::new(defs);
        // Write 문맥으로 읽기 도구 실행 — Read 전용 경로 오용(배선 버그).
        let err = reg.proposer().call_read("search_notes", &ctx(&rec, &redact), &json!({"query":"x"})).unwrap_err();
        assert!(err.model_text().contains("문맥"), "{err:?}");
        // Read 문맥으로 apply — 쓰기 적용 경로 오용(배선 버그).
        let nowv = now();
        let read_ctx = Ctx::new(nowv, nowv.date_naive(), *nowv.offset(), &redact, ToolPolicy::Read, &rec);
        let p = reg.proposer().propose("create_note", &ctx(&rec, &redact), &json!({"title":"t","body":"b"})).unwrap();
        let ap = reg.approver().approve(p, now());
        let err = reg.proposer().apply(&ap, &read_ctx).unwrap_err();
        assert!(err.model_text().contains("문맥"), "{err:?}");
        assert!(rec.log.lock().unwrap().is_empty());
    }

    fn ctx<'a>(d: &'a Rec, r: &'a dyn Fn(&str) -> String) -> Ctx<'a> {
        Ctx::new(now(), NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(), *now().offset(), r, ToolPolicy::Write, d)
    }

    #[test]
    fn 정책은_application_분류와_일치한다() {
        crate::registry::tests::assert_policy_matches(&Registry::new(tools()));
    }

    #[test]
    fn run_직접호출은_거부된다() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let reg = Registry::new(tools());
        let d = reg.get("create_note").unwrap();
        let err = (d.run)(&ctx(&rec, &redact), &json!({"title":"t","body":"b"})).unwrap_err();
        assert!(err.model_text().contains("승인"));
        assert!(rec.log.lock().unwrap().is_empty());
    }

    #[test]
    fn call_read는_쓰기_도구를_실행하지_않는다() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let reg = Registry::new(tools());
        let err = reg.proposer().call_read("create_note", &ctx(&rec, &redact), &json!({"title":"t","body":"b"})).unwrap_err();
        assert!(err.model_text().contains("승인"));
        assert!(rec.log.lock().unwrap().is_empty(), "저장소에 아무 명령도 가지 않았다");
    }

    #[test]
    fn propose는_저장소를_건드리지_않고_요약을_만든다() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let reg = Registry::new(tools());
        let p = reg.proposer().propose("create_note", &ctx(&rec, &redact), &json!({"title":"회의록","body":"내용"})).unwrap();
        assert!(p.summary().contains("회의록"));
        assert!(rec.log.lock().unwrap().is_empty());
    }

    #[test]
    fn 휴지통_제안_요약에_제목이_나온다() {
        let rec = Rec::new();
        let mut n = note_for_trash("회의록 010-1234-5678");
        *rec.stored.lock().unwrap() = Some(n.clone());
        let redact = |s: &str| s.replace("010-1234-5678", "[전화]");
        let reg = Registry::new(tools());
        let p = reg.proposer().propose("move_note_to_trash", &ctx(&rec, &redact), &json!({"id": n.id.to_string()})).unwrap();
        assert!(p.summary().contains("회의록"), "제목으로 승인 카드를 읽게: {}", p.summary());
        assert!(!p.summary().contains("010-"), "요약도 표시 필터를 거친다: {}", p.summary());
        assert!(!p.summary().contains(&n.id.to_string()), "id만 보여주지 않는다: {}", p.summary());
    }

    #[test]
    fn 노트가_없으면_요약이_id로_떨어진다() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let reg = Registry::new(tools());
        let p = reg.proposer().propose("move_note_to_trash", &ctx(&rec, &redact), &json!({"id": domain::NoteId::generate().to_string()})).unwrap();
        assert!(p.summary().contains("휴지통으로"), "{}", p.summary());
    }

    fn note_for_trash(title: &str) -> domain::Note {
        domain::Note::new(NoteKind::Memo, NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(), None, title, "본문", now())
    }

    #[test]
    fn apply는_승인된_제안만_실행한다() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let reg = Registry::new(tools());
        let c = ctx(&rec, &redact);
        let p = reg.proposer().propose("create_note", &c, &json!({"title":"회의록","body":"내용"})).unwrap();
        let ap = reg.approver().approve(p, now());
        let out = reg.proposer().apply(&ap, &c).unwrap();
        assert_eq!(out["applied"], true);
        assert!(out["created"]["id"].as_str().is_some(), "생성된 노트 id가 결과에 있다(r6 W11): {out}");
        let log = rec.log.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert!(log[0].contains("SaveNote"));
    }

    #[test]
    fn 만료된_승인은_거부된다() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let reg = Registry::new(tools());
        let c = ctx(&rec, &redact);
        let p = reg.proposer().propose("create_note", &c, &json!({"title":"t","body":"b"})).unwrap();
        let approved_at = now() - domain::chrono::Duration::seconds(crate::registry::APPROVAL_TTL_SECS as i64 + 1);
        let ap = reg.approver().approve(p, approved_at);
        let err = reg.proposer().apply(&ap, &c).unwrap_err();
        assert!(err.model_text().contains("만료"), "{err:?}");
        assert!(rec.log.lock().unwrap().is_empty());
    }

    #[test]
    fn 멱등_토큰으로_중복_적용을_막는다() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let reg = Registry::new(tools());
        let c = ctx(&rec, &redact);
        let args = json!({"title":"t","body":"b","client_token":"tok-1"});
        let ap = reg.approver().approve(reg.proposer().propose("create_note", &c, &args).unwrap(), now());
        let _first = reg.proposer().apply(&ap, &c).unwrap();
        // 같은 (도구, 토큰) 재적용 — 저장소를 건드리지 않고 원래 결과를 돌려준다(M2/W11).
        let again = reg.approver().approve(reg.proposer().propose("create_note", &c, &args).unwrap(), now());
        let out = reg.proposer().apply(&again, &c).unwrap();
        assert_eq!(out["already_applied"], true, "{out}");
        let first = reg.proposer().apply(&ap, &c).unwrap(); // 유일한 실제 적용 — 결과를 캡처
        let again = reg.approver().approve(reg.proposer().propose("create_note", &c, &args).unwrap(), now());
        let out = reg.proposer().apply(&again, &c).unwrap();
        assert_eq!(out["already_applied"], true, "{out}");
        assert_eq!(out["created"]["id"], first["created"]["id"], "원래 결과를 그대로 돌려준다(M2/W11): {out}");
        assert_eq!(rec.log.lock().unwrap().len(), 1, "두 번째 저장소 명령 없음");
    }

    #[test]
    fn 멱등키는_도구와_묶인다_같은_토큰_다른_도구는_독립() {
        // R2 핀: (도구, 토큰) 키 — create_note와 move_note_to_trash가 같은 토큰을 써도 서로 영향 없음.
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let reg = Registry::new(tools());
        let c = ctx(&rec, &redact);
        let args = json!({"title":"t","body":"b","client_token":"shared"});
        let ap1 = reg.approver().approve(reg.proposer().propose("create_note", &c, &args).unwrap(), now());
        reg.proposer().apply(&ap1, &c).unwrap();
        // 같은 토큰으로 move_note_to_trash — create_note 결과에 가로막히지 않는다.
        let n = domain::Note::new(NoteKind::Memo, NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(), None, "x", "y", now());
        let id = n.id.to_string();
        *rec.stored.lock().unwrap() = Some(n);
        let args2 = json!({"id": id, "client_token": "shared"});
        let ap2 = reg.approver().approve(reg.proposer().propose("move_note_to_trash", &c, &args2).unwrap(), now());
        let out = reg.proposer().apply(&ap2, &c).unwrap();
        assert_ne!(out.get("already_applied"), Some(&serde_json::json!(true)), "도구가 다르면 독립: {out}");
        let writes = rec.log.lock().unwrap().iter().filter(|l| l.contains("SaveNote") || l.contains("MoveNoteToTrash")).count();
        assert_eq!(writes, 2, "쓰기 2건 모두 실행(제목 조회 GetNote는 제외)");
    }

    #[test]
    fn 잘못된_인자는_propose_단계에서_걸러진다() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let reg = Registry::new(tools());
        let c = ctx(&rec, &redact);
        assert!(reg.proposer().propose("create_note", &c, &json!({"body":"제목 없음"})).is_err());
        assert!(reg.proposer().propose("move_note_to_trash", &c, &json!({"id":"x"})).is_err());
        assert!(rec.log.lock().unwrap().is_empty());
    }

    #[test]
    fn 읽기_도구는_propose할_수_없다() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let mut v = tools();
        v.extend(crate::notes::tools());
        let reg = Registry::new(v);
        assert!(reg.proposer().propose("search_notes", &ctx(&rec, &redact), &json!({"query":"x"})).is_err());
    }

    #[test]
    fn 실행_경로_강제_Read_문맥의_Write는_거부된다() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let c = Ctx::new(now(), NaiveDate::from_ymd_opt(2026, 10, 3).unwrap(), *now().offset(), &redact, ToolPolicy::Read, &rec);
        let err = c.dispatch_checked(AppCommand::MoveNoteToTrash(NoteId::generate())).unwrap_err();
        assert_eq!(err, crate::registry::ToolError::Denied("Read 도구는 이 명령을 보낼 수 없습니다".into()));
        assert!(rec.log.lock().unwrap().is_empty());
    }

    #[test]
    fn 실행_경로_강제_Excluded_명령은_Write_문맥에서도_거부() {
        let rec = Rec::new();
        let redact = |s: &str| s.to_string();
        let c = ctx(&rec, &redact);
        let err = c.dispatch_checked(AppCommand::EmptyTrash).unwrap_err();
        assert!(matches!(err, crate::registry::ToolError::Denied(_)), "{err:?}");
        // Write 문맥의 Read는 허용된다.
        assert!(c.dispatch_checked(AppCommand::ListCalendars).is_ok());
    }
}
