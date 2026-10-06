//! 실행 취소 / 다시 실행(rust-calendar Undo/Redo — Ctrl/⌘+Z, Ctrl/⌘+Shift+Z·Ctrl+Y).
//!
//! 기록은 쓰기 단일 경로([`crate::views::dispatch_write`])에서 한다 — 편집기
//! 저장·삭제·드래그 이동·리사이즈가 모두 같은 길을 지나므로 빠짐없이 잡힌다.
//! 되돌리기 자체는 service를 직접 호출해 다시 기록되지 않게 한다.
//!
//! - 생성 취소 = 삭제, 다시 = 복원(RestoreEvent, 같은 id).
//! - 수정 취소 = 이전 값으로 수정(현재 개정 유지 — 원격 CAS 전제 보존).
//! - 삭제 취소 = 로컬은 복원(같은 id), 원격은 새로 생성(원격 삭제가 이미
//!   나갔을 수 있어 부활 대신 사본).

use std::sync::Mutex;

use application::{AppCommand, CommandEffect, CreateEventInput, Event, ProviderKind, UpdateEventInput};

const CAP: usize = 50;

#[derive(Debug, Clone)]
pub enum UndoOp {
    Created(Event),
    Updated { before: Event, after: Event },
    Deleted(Event),
}

impl UndoOp {
    fn title(&self) -> &str {
        match self {
            UndoOp::Created(e) | UndoOp::Deleted(e) => &e.title,
            UndoOp::Updated { after, .. } => &after.title,
        }
    }
}

static UNDO: Mutex<Vec<UndoOp>> = Mutex::new(Vec::new());
static REDO: Mutex<Vec<UndoOp>> = Mutex::new(Vec::new());

/// 사용자 쓰기 기록(다시 실행 스택은 비운다).
pub fn record(op: UndoOp) {
    if let Ok(mut u) = UNDO.lock() {
        u.push(op);
        if u.len() > CAP {
            u.remove(0);
        }
    }
    if let Ok(mut r) = REDO.lock() {
        r.clear();
    }
}

/// dispatch 전 — 기록에 필요한 이전 상태를 뽑는다.
pub fn prepare(cmd: &AppCommand) -> Option<Pending> {
    let get = |id| match crate::context::ctx().service.dispatch(AppCommand::GetEvent(id)) {
        Ok(CommandEffect::Event(e)) => Some(e),
        _ => None,
    };
    match cmd {
        AppCommand::CreateEvent(i) => Some(Pending::Create(i.event.clone())),
        AppCommand::UpdateEvent(i) => get(i.event.id).map(|b| Pending::Update(b, i.event.clone())),
        AppCommand::DeleteEvent(id) => get(*id).map(Pending::Delete),
        _ => None,
    }
}

pub enum Pending {
    Create(Event),
    Update(Event, Event),
    Delete(Event),
}

/// dispatch 성공 후 기록.
pub fn commit(p: Pending) {
    record(match p {
        Pending::Create(e) => UndoOp::Created(e),
        Pending::Update(before, after) => UndoOp::Updated { before, after },
        Pending::Delete(e) => UndoOp::Deleted(e),
    });
}

fn svc(cmd: AppCommand) -> Result<(), String> {
    crate::context::ctx().service.dispatch(cmd).map(|_| ()).map_err(|e| format!("{e:?}"))
}

/// 현재 저장본의 개정을 유지한 채 `target` 값으로 되쓴다.
fn write_back(target: &Event) -> Result<(), String> {
    let mut e = target.clone();
    if let Ok(CommandEffect::Event(cur)) =
        crate::context::ctx().service.dispatch(AppCommand::GetEvent(target.id))
    {
        e.revision = cur.revision;
        e.source = cur.source;
    }
    svc(AppCommand::UpdateEvent(UpdateEventInput { event: e }))
}

/// 삭제된 일정 되살리기 — 로컬은 같은 id 복원, 원격은 사본 생성(새 id 반환).
fn revive(e: &Event) -> Result<Event, String> {
    if e.source.provider == ProviderKind::Local {
        svc(AppCommand::RestoreEvent(e.clone()))?;
        Ok(e.clone())
    } else {
        let mut copy = e.clone();
        copy.id = application::EventId::generate();
        copy.source.remote_id = None;
        copy.revision = domain::Revision::Unversioned;
        svc(AppCommand::CreateEvent(CreateEventInput { event: copy.clone() }))?;
        Ok(copy)
    }
}

/// 되돌리기 — 성공 시 알림 문구.
pub fn undo() -> Result<Option<String>, String> {
    let Some(op) = UNDO.lock().ok().and_then(|mut u| u.pop()) else { return Ok(None) };
    let title = op.title().to_string();
    let redo_op = match op {
        UndoOp::Created(e) => {
            svc(AppCommand::DeleteEvent(e.id))?;
            (UndoOp::Created(e), format!("'{title}' 만들기를 취소했습니다"))
        }
        UndoOp::Updated { before, after } => {
            write_back(&before)?;
            (UndoOp::Updated { before, after }, format!("'{title}' 변경을 취소했습니다"))
        }
        UndoOp::Deleted(e) => {
            let back = revive(&e)?;
            (UndoOp::Deleted(back), format!("'{title}' 삭제를 취소했습니다"))
        }
    };
    let (op, msg) = redo_op;
    if let Ok(mut r) = REDO.lock() {
        r.push(op);
    }
    Ok(Some(msg))
}

/// 다시 실행.
pub fn redo() -> Result<Option<String>, String> {
    let Some(op) = REDO.lock().ok().and_then(|mut r| r.pop()) else { return Ok(None) };
    let title = op.title().to_string();
    let (back, msg) = match op {
        UndoOp::Created(e) => {
            let e2 = revive(&e)?;
            (UndoOp::Created(e2), format!("'{title}' 다시 만들었습니다"))
        }
        UndoOp::Updated { before, after } => {
            write_back(&after)?;
            (UndoOp::Updated { before, after }, format!("'{title}' 변경을 다시 적용했습니다"))
        }
        UndoOp::Deleted(e) => {
            svc(AppCommand::DeleteEvent(e.id))?;
            (UndoOp::Deleted(e), format!("'{title}' 다시 삭제했습니다"))
        }
    };
    if let Ok(mut u) = UNDO.lock() {
        u.push(back);
    }
    Ok(Some(msg))
}

#[cfg_attr(not(feature = "uitest"), allow(dead_code))]
pub fn depth() -> (usize, usize) {
    (UNDO.lock().map(|u| u.len()).unwrap_or(0), REDO.lock().map(|r| r.len()).unwrap_or(0))
}
