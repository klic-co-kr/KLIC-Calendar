//! 메모 워크스페이스 탭·문서 상태 — 순수 모델(신호·디스패치 없음).

use std::time::{Duration, Instant};

use application::chrono::{DateTime, Datelike, FixedOffset, Utc};
use application::{Note, NoteId, NoteKind};

use crate::notes::NoteTarget;

pub const MAX_TABS: usize = 10;
pub const DRAFT_DELAY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenOutcome {
    Activated,
    Opened,
    /// 새 탭을 열면서 이 탭을 닫았다(가장 오래 비활성).
    Evicted(NoteId),
    /// 닫을 수 있는 탭이 없어(미저장 등) 열지 않았다.
    Refused,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TabSet {
    /// (id, 마지막 활성 시계) — 표시 순서.
    tabs: Vec<(NoteId, u64)>,
    active: Option<NoteId>,
    clock: u64,
    /// 탐색 이력(배치 5 §8) — 문서 열기(open 경로)만 기록, 뒤로·앞으로는 기록하지 않는다.
    /// 탭 전환(activate 직행)도 기록하지 않는다 — 이력은 위키링크·날짜·칩 점프의 흐적.
    history: Vec<NoteId>,
    hidx: usize,
}

/// 이력 상한 — 오래된 것부터 버린다. 세션 한정(저장하지 않는다).
pub const HISTORY_MAX: usize = 100;

impl TabSet {
    pub fn ids(&self) -> Vec<NoteId> {
        self.tabs.iter().map(|t| t.0).collect()
    }
    pub fn active(&self) -> Option<NoteId> {
        self.active
    }
    pub fn contains(&self, id: NoteId) -> bool {
        self.tabs.iter().any(|t| t.0 == id)
    }
    /// 문서 열기를 이력에 기록 — 연속 같은 곳은 무시, 뒤로 온 뒤 새 점프면 앞 이력은 버린다
    /// (브라우저 탐색과 같다). 순수 — 테스트 대상.
    pub fn record(&mut self, id: NoteId) {
        if self.history.get(self.hidx) == Some(&id) {
            return;
        }
        self.history.truncate(self.hidx + 1);
        self.history.push(id);
        if self.history.len() > HISTORY_MAX {
            let drop = self.history.len() - HISTORY_MAX;
            self.history.drain(..drop);
        }
        self.hidx = self.history.len() - 1;
    }
    /// 뒤로 — 이전 위치(없으면 None). 기록하지 않는다.
    pub fn back(&mut self) -> Option<NoteId> {
        if self.hidx == 0 {
            return None;
        }
        self.hidx -= 1;
        self.history.get(self.hidx).copied()
    }
    /// 앞으로 — 다음 위치(없으면 None). 기록하지 않는다.
    pub fn forward(&mut self) -> Option<NoteId> {
        if self.hidx + 1 >= self.history.len() {
            return None;
        }
        self.hidx += 1;
        self.history.get(self.hidx).copied()
    }
    pub fn activate(&mut self, id: NoteId) -> bool {
        self.clock += 1;
        let c = self.clock;
        match self.tabs.iter_mut().find(|t| t.0 == id) {
            Some(t) => {
                t.1 = c;
                self.active = Some(id);
                true
            }
            None => false,
        }
    }
    /// 열기 — 이미 있으면 활성화. 가득 차면 활성 아닌 탭 중 가장 오래된 것을 `can_close` 통과 시 닫는다.
    pub fn open(&mut self, id: NoteId, can_close: impl Fn(NoteId) -> bool) -> OpenOutcome {
        if self.activate(id) {
            return OpenOutcome::Activated;
        }
        let mut evicted = None;
        if self.tabs.len() >= MAX_TABS {
            let victim = self
                .tabs
                .iter()
                .filter(|t| Some(t.0) != self.active && can_close(t.0))
                .min_by_key(|t| t.1)
                .map(|t| t.0);
            match victim {
                Some(v) => {
                    self.tabs.retain(|t| t.0 != v);
                    evicted = Some(v);
                }
                None => return OpenOutcome::Refused,
            }
        }
        self.clock += 1;
        self.tabs.push((id, self.clock));
        self.active = Some(id);
        match evicted {
            Some(v) => OpenOutcome::Evicted(v),
            None => OpenOutcome::Opened,
        }
    }
    /// 닫기 — 활성 탭이었으면 오른쪽(없으면 왼쪽)을 활성화하고 그 id를 돌려준다.
    pub fn close(&mut self, id: NoteId) -> Option<NoteId> {
        let Some(i) = self.tabs.iter().position(|t| t.0 == id) else { return self.active };
        self.tabs.remove(i);
        if self.active == Some(id) {
            self.active = None;
            let next = self.tabs.get(i).or_else(|| i.checked_sub(1).and_then(|j| self.tabs.get(j))).map(|t| t.0);
            if let Some(n) = next {
                self.activate(n);
            }
        }
        self.active
    }
    pub fn restore(ids: &[NoteId], active: Option<NoteId>, exists: impl Fn(NoteId) -> bool) -> TabSet {
        let mut t = TabSet::default();
        for id in ids.iter().copied().filter(|id| exists(*id)).take(MAX_TABS) {
            t.open(id, |_| false);
        }
        match active.filter(|a| t.contains(*a)) {
            Some(a) => {
                t.activate(a);
            }
            None => {
                if let Some(first) = t.tabs.first().map(|x| x.0) {
                    t.activate(first);
                }
            }
        }
        t
    }
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "ids": self.ids().iter().map(|i| i.to_string()).collect::<Vec<_>>(),
            "active": self.active.map(|a| a.to_string()),
        })
    }
    pub fn from_json(v: &serde_json::Value) -> (Vec<NoteId>, Option<NoteId>) {
        let parse = |s: &str| ulid::Ulid::from_string(s).ok().map(NoteId);
        let ids = v.get("ids").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|s| s.as_str().and_then(parse)).collect()).unwrap_or_default();
        let active = v.get("active").and_then(|x| x.as_str()).and_then(parse);
        (ids, active)
    }
}

/// 열린 노트 1개의 편집 상태(워크스페이스 탭 또는 모달).
#[derive(Debug, Clone, PartialEq)]
pub struct TabDoc {
    pub target: NoteTarget,
    pub note: Option<Note>,
    /// 첨부 폴더 키 = 저장 id.
    pub draft_id: NoteId,
    pub latest: String,
    pub saved: String,
    pub last_change: Option<Instant>,
    /// 삭제됨 — 자동 저장·확정 대상 아님.
    pub deleted: bool,
    /// 한 번이라도 활성화되어 편집기가 마운트됨(지연 마운트).
    pub mounted: bool,
    /// Rust → 편집기 문서 교체 요청(일련번호, 본문). 편집기가 포커스 중이면 blur 후 적용.
    pub set_doc: Option<(u64, String)>,
    /// 모달에서 열린 문서(탭 아님).
    pub in_modal: bool,
    /// 마지막 확정 이후 변경 있음 — 초안 저장으로 `is_dirty`가 풀려도 확정(할 일·Google)은 남는다.
    pub unfinalized: bool,
}

impl TabDoc {
    pub fn fresh(target: NoteTarget, note: Option<Note>, initial: String) -> TabDoc {
        let draft_id = note.as_ref().map(|n| n.id).or(target.id).unwrap_or_else(NoteId::generate);
        // saved = 처음 보여준 본문(템플릿·보드 병합본 포함) — 열기만 하고 닫으면 미저장도, 확정도 아니다(P2).
        let saved = initial.clone();
        TabDoc { target, note, draft_id, latest: initial, saved, last_change: None, deleted: false, mounted: false, set_doc: None, in_modal: false, unfinalized: false }
    }
    /// 확정이 필요한가(모드 전환·종료 시점 판정).
    pub fn needs_finalize(&self) -> bool {
        !self.deleted && (self.is_dirty() || self.unfinalized)
    }
    pub fn is_dirty(&self) -> bool {
        !self.deleted && self.latest != self.saved
    }
    pub fn due_for_draft(&self, now: Instant) -> bool {
        self.is_dirty() && self.last_change.is_some_and(|t| now.duration_since(t) >= DRAFT_DELAY)
    }
}

/// 목록·탭 표시 제목.
pub fn display_title(n: &Note) -> String {
    match n.kind {
        NoteKind::Memo => if n.title.is_empty() { "새 메모".into() } else { n.title.clone() },
        NoteKind::Daily => format!("업무일지 · {}", n.date.format("%Y-%m-%d")),
        NoteKind::Weekly => format!("주간보고 · {} 주", n.date.format("%Y-%m-%d")),
        NoteKind::Meeting => format!("회의 · {}", n.title),
    }
}

/// 오늘(표시 존)이면 HH:MM, 아니면 M월 D일.
pub fn rel_time(updated: DateTime<FixedOffset>, now: DateTime<Utc>, tz: &application::TzName) -> String {
    let z = tz.tz();
    let u = updated.with_timezone(&z);
    let n = now.with_timezone(&z);
    if u.date_naive() == n.date_naive() {
        u.format("%H:%M").to_string()
    } else {
        format!("{}월 {}일", u.month(), u.day())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::NoteId;

    fn ids(n: usize) -> Vec<NoteId> {
        (0..n).map(|_| NoteId::generate()).collect()
    }

    #[test]
    fn 탐색_이력은_기록하고_뒤로_앞으로를_얹지_않는다() {
        let v = ids(3);
        let mut t = TabSet::default();
        for id in &v {
            t.record(*id);
        }
        assert_eq!(t.back(), Some(v[1]), "마지막에서 뒤로");
        assert_eq!(t.back(), Some(v[0]));
        assert_eq!(t.back(), None, "첫 위치에서 더 없음");
        assert_eq!(t.forward(), Some(v[1]));
        // 뒤로 온 뒤 새 기록 — 앞 이력은 버려진다.
        t.record(v[2]);
        assert_eq!(t.forward(), None, "새 기록이 앞 이력을 잘랐다");
        assert_eq!(t.back(), Some(v[1]));
        // 연속 같은 곳은 무시 — 현재 위치(v1)를 다시 기록해도 변화 없다.
        let before = t.hidx;
        t.record(v[1]);
        assert_eq!(t.hidx, before);
    }

    #[test]
    fn 이미_열린_탭은_활성화만() {
        let mut t = TabSet::default();
        let v = ids(2);
        assert_eq!(t.open(v[0], |_| true), OpenOutcome::Opened);
        assert_eq!(t.open(v[1], |_| true), OpenOutcome::Opened);
        assert_eq!(t.open(v[0], |_| true), OpenOutcome::Activated);
        assert_eq!(t.ids(), vec![v[0], v[1]], "순서 유지");
        assert_eq!(t.active(), Some(v[0]));
    }

    #[test]
    fn 열개_초과시_가장_오래_비활성인_탭을_닫는다() {
        let mut t = TabSet::default();
        let v = ids(11);
        for id in &v[..10] {
            t.open(*id, |_| true);
        }
        t.activate(v[0]); // v[1]이 가장 오래 비활성
        assert_eq!(t.open(v[10], |_| true), OpenOutcome::Evicted(v[1]));
        assert_eq!(t.ids().len(), MAX_TABS);
        assert!(!t.contains(v[1]));
    }

    #[test]
    fn 닫을_수_없는_탭만_있으면_새_탭을_거부한다() {
        let mut t = TabSet::default();
        let v = ids(11);
        for id in &v[..10] {
            t.open(*id, |_| true);
        }
        assert_eq!(t.open(v[10], |_| false), OpenOutcome::Refused);
        assert!(!t.contains(v[10]));
        assert_eq!(t.ids().len(), 10);
    }

    #[test]
    fn 활성_탭을_닫으면_오른쪽_없으면_왼쪽이_활성() {
        let mut t = TabSet::default();
        let v = ids(3);
        for id in &v {
            t.open(*id, |_| true);
        }
        t.activate(v[1]);
        assert_eq!(t.close(v[1]), Some(v[2]));
        assert_eq!(t.close(v[2]), Some(v[0]));
        assert_eq!(t.close(v[0]), None);
        assert_eq!(t.active(), None);
    }

    #[test]
    fn restore는_없는_id를_빼고_활성을_대체한다() {
        let v = ids(3);
        let gone = v[1];
        let t = TabSet::restore(&v, Some(gone), |id| id != gone);
        assert_eq!(t.ids(), vec![v[0], v[2]]);
        assert_eq!(t.active(), Some(v[0]));
        let t = TabSet::restore(&v, None, |_| true);
        assert_eq!(t.active(), Some(v[0]));
        let many = ids(15);
        assert_eq!(TabSet::restore(&many, None, |_| true).ids().len(), MAX_TABS);
    }

    #[test]
    fn json_왕복() {
        let mut t = TabSet::default();
        let v = ids(2);
        t.open(v[0], |_| true);
        t.open(v[1], |_| true);
        let (got, active) = TabSet::from_json(&t.to_json());
        assert_eq!(got, v);
        assert_eq!(active, Some(v[1]));
        assert_eq!(TabSet::from_json(&serde_json::json!("garbage")), (vec![], None));
    }

    fn doc(latest: &str, saved: &str) -> TabDoc {
        let d = application::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let mut x = TabDoc::fresh(crate::notes::NoteTarget::new_memo(NoteId::generate(), d, None), None, saved.into());
        x.latest = latest.into();
        x
    }

    #[test]
    fn 자동저장은_변경_후_1초가_지나야() {
        let now = Instant::now();
        let mut d = doc("ab", "a");
        d.last_change = Some(now);
        assert!(!d.due_for_draft(now + Duration::from_millis(999)));
        assert!(d.due_for_draft(now + DRAFT_DELAY));
        let mut clean = doc("a", "a");
        clean.last_change = Some(now);
        assert!(!clean.due_for_draft(now + DRAFT_DELAY * 5), "변경 없음");
    }

    #[test]
    fn 삭제된_문서는_자동저장_대상이_아니다() {
        let now = Instant::now();
        let mut d = doc("ab", "a");
        d.last_change = Some(now);
        d.deleted = true;
        assert!(!d.due_for_draft(now + DRAFT_DELAY * 2));
        assert!(!d.is_dirty(), "삭제 후엔 미저장 표시도 없음");
    }

    #[test]
    fn 새_노트는_입력_전엔_미저장이_아니다() {
        let d = application::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let t = crate::notes::NoteTarget { kind: application::NoteKind::Daily, date: d, event_id: None, title: "업무일지".into(), when: String::new(), id: None, folder: None };
        let x = TabDoc::fresh(t, None, "## 오늘 일정\n- 09:00 회의\n".into());
        assert!(!x.is_dirty(), "템플릿만 보여 준 상태");
        assert!(!x.needs_finalize(), "열고 닫기만 하면 노트를 만들지 않음");
    }

    #[test]
    fn 초안_저장_후에도_확정_대기는_남는다() {
        let mut d = doc("ab", "a");
        d.unfinalized = true;
        d.saved = d.latest.clone(); // 초안 저장 완료
        assert!(!d.is_dirty());
        assert!(d.needs_finalize(), "할 일·Google 확정은 아직");
        d.deleted = true;
        assert!(!d.needs_finalize());
    }

    #[test]
    fn 표시_제목() {
        let now = application::chrono::Utc::now().fixed_offset();
        let d = application::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let m = application::Note::new(application::NoteKind::Memo, d, None, "", "", now);
        assert_eq!(display_title(&m), "새 메모");
        let w = application::Note::new(application::NoteKind::Weekly, d, None, "", "x", now);
        assert_eq!(display_title(&w), "주간보고 · 2026-10-01 주");
    }

    #[test]
    fn 상대_시각_오늘은_시분_그외는_월일() {
        use application::chrono::TimeZone;
        let tz = application::TzName::new("Asia/Seoul").unwrap();
        let now = application::chrono::Utc.with_ymd_and_hms(2026, 10, 1, 5, 0, 0).unwrap(); // 14:00 KST
        let today = application::chrono::Utc.with_ymd_and_hms(2026, 10, 1, 0, 30, 0).unwrap().fixed_offset(); // 09:30 KST
        assert_eq!(rel_time(today, now, &tz), "09:30");
        let older = application::chrono::Utc.with_ymd_and_hms(2026, 9, 3, 0, 0, 0).unwrap().fixed_offset();
        assert_eq!(rel_time(older, now, &tz), "9월 3일");
    }
}
