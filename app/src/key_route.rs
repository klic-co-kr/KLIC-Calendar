//! 네이티브(wry) 키 이벤트 라우팅 — 모드·조합·포커스에 따른 순수 판정.
//! 앱 단축키는 DOM keydown이 아니라 tao `KeyboardInput`으로 들어온다(스펙 3.8a).

use crate::state::AppMode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyKind {
    Char(String),
    Escape,
    Enter,
    ArrowLeft,
    ArrowRight,
    Delete,
    /// Windows IME 처리 중 키(tao `Key::Process`, Windows는 `Unidentified`도).
    ImeProcess,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyIn {
    /// Ctrl 또는 ⌘.
    pub cmd: bool,
    pub shift: bool,
    pub kind: KeyKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCtx {
    pub mode: AppMode,
    pub composing: bool,
    pub typing: bool,
    pub rich_focused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteAction {
    ToggleMode,
    /// 생활 모드 진입(⌘⇧L) — 전역(어느 모드에서든).
    GoLife,
    NewMemo,
    CloseTab,
    FocusSearch,
    /// 집중 모드 — 사이드바(레일·네비) 숨김 토글(⌘\).
    ToggleFocus,
    /// 마지막으로 닫은 탭 복원(⌘⇧T).
    ReopenTab,
    /// 노트 탐색 뒤로·앞으로(⌘[ ⌘], 배치 5 §8).
    NavBack,
    NavForward,
    /// 메모 글자 크기 — ⌘+·⌘−·⌘0(메모 모드에서는 앱 배율 대신 본문 배율).
    FontBigger,
    FontSmaller,
    FontReset,
    /// 메모 모드, 텍스트 입력 밖의 Esc — 사이드바 메뉴·삭제 확인 닫기(Q10).
    Escape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// 앱은 아무것도 하지 않는다(웹뷰가 받음).
    Swallow,
    Note(NoteAction),
    /// 기존 캘린더 경로(apply_shortcut 등)로 계속.
    Legacy,
}

pub fn route(ctx: &KeyCtx, k: &KeyIn) -> Route {
    if ctx.composing || k.kind == KeyKind::ImeProcess {
        return Route::Swallow;
    }
    let ch = match &k.kind {
        KeyKind::Char(c) => Some(c.to_lowercase()),
        _ => None,
    };
    if k.cmd && k.shift && ch.as_deref() == Some("m") {
        return Route::Note(NoteAction::ToggleMode);
    }
    if k.cmd && k.shift && ch.as_deref() == Some("l") {
        return Route::Note(NoteAction::GoLife);
    }
    match ctx.mode {
        AppMode::Notes => {
            if k.cmd && !k.shift {
                match ch.as_deref() {
                    Some("n") => return Route::Note(NoteAction::NewMemo),
                    Some("w") => return Route::Note(NoteAction::CloseTab),
                    Some("k") => return Route::Note(NoteAction::FocusSearch),
                    Some("\\") => return Route::Note(NoteAction::ToggleFocus),
                    // 배율 키는 메모 모드에서 본문 글자 크기로 — 앱 배율은 캘린더 모드에서.
                    Some("=" | "+") => return Route::Note(NoteAction::FontBigger),
                    Some("-" | "_") => return Route::Note(NoteAction::FontSmaller),
                    Some("0") => return Route::Note(NoteAction::FontReset),
                    Some("[") => return Route::Note(NoteAction::NavBack),
                    Some("]") => return Route::Note(NoteAction::NavForward),
                    _ => {}
                }
            }
            if k.cmd && k.shift && ch.as_deref() == Some("t") {
                return Route::Note(NoteAction::ReopenTab);
            }
            if k.kind == KeyKind::Escape && !ctx.typing {
                return Route::Note(NoteAction::Escape);
            }
            Route::Swallow
        }
        // 캘린더·생활 — 기존 경로(apply_shortcut). Life에서 캘린더 뷰 단축키는
        // 숨은 캘린더 상태를 바꾸지만 상태는 보존되므로 복귀 시 그대로다.
        AppMode::Calendar | AppMode::Life => {
            if ctx.rich_focused {
                if k.kind == KeyKind::Escape {
                    return Route::Swallow;
                }
                if k.cmd && matches!(ch.as_deref(), Some("z" | "y")) {
                    return Route::Swallow;
                }
            }
            Route::Legacy
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppMode;

    fn ctx(mode: AppMode) -> KeyCtx {
        KeyCtx { mode, composing: false, typing: false, rich_focused: false }
    }
    fn ch(c: &str) -> KeyIn {
        KeyIn { cmd: false, shift: false, kind: KeyKind::Char(c.into()) }
    }
    fn cmd(c: &str, shift: bool) -> KeyIn {
        KeyIn { cmd: true, shift, kind: KeyKind::Char(c.into()) }
    }
    fn key(kind: KeyKind) -> KeyIn {
        KeyIn { cmd: false, shift: false, kind }
    }

    #[test]
    fn 조합_중이거나_ime_처리키면_전부_삼킨다() {
        let mut c = ctx(AppMode::Calendar);
        c.composing = true;
        for k in [key(KeyKind::Escape), key(KeyKind::Enter), key(KeyKind::Delete), ch("m"), cmd("k", false), cmd("m", true)] {
            assert_eq!(route(&c, &k), Route::Swallow, "{k:?}");
        }
        assert_eq!(route(&ctx(AppMode::Calendar), &key(KeyKind::ImeProcess)), Route::Swallow);
        assert_eq!(route(&ctx(AppMode::Notes), &key(KeyKind::ImeProcess)), Route::Swallow);
    }

    #[test]
    fn 모드_전환은_전역() {
        assert_eq!(route(&ctx(AppMode::Calendar), &cmd("m", true)), Route::Note(NoteAction::ToggleMode));
        assert_eq!(route(&ctx(AppMode::Notes), &cmd("M", true)), Route::Note(NoteAction::ToggleMode));
        let mut typing = ctx(AppMode::Notes);
        typing.typing = true;
        typing.rich_focused = true;
        assert_eq!(route(&typing, &cmd("m", true)), Route::Note(NoteAction::ToggleMode), "편집 중에도");
    }

    #[test]
    fn 생활_전환은_전역() {
        for mode in [AppMode::Calendar, AppMode::Notes, AppMode::Life] {
            assert_eq!(route(&ctx(mode), &cmd("l", true)), Route::Note(NoteAction::GoLife), "{mode:?}");
        }
        // 대문자 입력도 같은 토글(⌘⇧M과 동일 규약).
        assert_eq!(route(&ctx(AppMode::Life), &cmd("L", true)), Route::Note(NoteAction::GoLife));
        // ⌘⇧M은 생활에서도 토글로 남는다.
        assert_eq!(route(&ctx(AppMode::Life), &cmd("m", true)), Route::Note(NoteAction::ToggleMode));
    }

    #[test]
    fn 메모_모드_명령() {
        let c = ctx(AppMode::Notes);
        assert_eq!(route(&c, &cmd("n", false)), Route::Note(NoteAction::NewMemo));
        assert_eq!(route(&c, &cmd("w", false)), Route::Note(NoteAction::CloseTab));
        assert_eq!(route(&c, &cmd("k", false)), Route::Note(NoteAction::FocusSearch));
        assert_eq!(route(&c, &cmd("t", true)), Route::Note(NoteAction::ReopenTab), "⌘⇧T 복원");
        assert_eq!(route(&c, &cmd("\\", false)), Route::Note(NoteAction::ToggleFocus), "집중 모드 단축키");
    }

    #[test]
    fn 메모_모드는_캘린더_단축키와_전역_undo를_막는다() {
        let c = ctx(AppMode::Notes);
        for k in [ch("m"), ch("t"), key(KeyKind::ArrowLeft), key(KeyKind::Delete), key(KeyKind::Other), key(KeyKind::Enter), cmd("z", false), cmd("1", false), cmd("b", false)] {
            assert_eq!(route(&c, &k), Route::Swallow, "{k:?}");
        }
    }

    #[test]
    fn 메모_모드_배율_키는_메모_글자_크기로() {
        let c = ctx(AppMode::Notes);
        assert_eq!(route(&c, &cmd("=", false)), Route::Note(NoteAction::FontBigger));
        assert_eq!(route(&c, &cmd("+", false)), Route::Note(NoteAction::FontBigger));
        assert_eq!(route(&c, &cmd("-", false)), Route::Note(NoteAction::FontSmaller));
        assert_eq!(route(&c, &cmd("_", false)), Route::Note(NoteAction::FontSmaller));
        assert_eq!(route(&c, &cmd("0", false)), Route::Note(NoteAction::FontReset));
        assert_eq!(route(&ctx(AppMode::Calendar), &cmd("=", false)), Route::Legacy, "캘린더 모드는 기존 앱 배율");
        assert_eq!(route(&ctx(AppMode::Calendar), &cmd("0", false)), Route::Legacy);
    }

    #[test]
    fn 메모_모드_esc는_입력_밖에서만_메뉴_닫기() {
        let c = ctx(AppMode::Notes);
        assert_eq!(route(&c, &key(KeyKind::Escape)), Route::Note(NoteAction::Escape));
        let mut typing = c;
        typing.typing = true;
        assert_eq!(route(&typing, &key(KeyKind::Escape)), Route::Swallow, "입력 중 Esc는 웹뷰(편집기는 브리지 escape)");
        let mut comp = c;
        comp.composing = true;
        assert_eq!(route(&comp, &key(KeyKind::Escape)), Route::Swallow, "조합 취소 우선");
    }

    #[test]
    fn 캘린더_모드는_기존_경로_단_리치_편집기_포커스_중_esc는_브리지가_처리() {
        let c = ctx(AppMode::Calendar);
        assert_eq!(route(&c, &ch("m")), Route::Legacy);
        assert_eq!(route(&c, &key(KeyKind::Escape)), Route::Legacy);
        assert_eq!(route(&c, &cmd("n", false)), Route::Legacy, "캘린더에선 ⌘N 미사용 — 기존 경로");
        let mut rich = c;
        rich.typing = true;
        rich.rich_focused = true;
        assert_eq!(route(&rich, &key(KeyKind::Escape)), Route::Swallow);
        assert_eq!(route(&rich, &key(KeyKind::Delete)), Route::Legacy, "typing 가드는 기존 apply_shortcut이 처리");
        assert_eq!(route(&rich, &cmd("z", false)), Route::Swallow, "편집기 undo는 CodeMirror");
    }
}
