// S34 실행 취소 / 다시 실행(rust-calendar Undo/Redo) — 생성·수정·삭제 각각 되돌리기·다시.
export const title = "실행 취소·다시 실행(생성·수정·삭제)";
export const boot = { fixture: "seed" };

const setVal = (sel, v) => `(() => { const el = document.querySelector(${JSON.stringify(sel)}); if (!el) return false;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, ${JSON.stringify(v)});
  el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
const has = (title) => `Array.from(document.querySelectorAll('.mlayer .chip, .mlayer .mbar')).some(c => c.textContent.includes(${JSON.stringify(title)}))`;
const openChip = (title) => `(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes(${JSON.stringify(title)})); if (!c) return false; c.click(); return true; })()`;

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  const n0 = (await t.api("/db/events")).count;
  // 생성 → 취소 → 다시.
  await t.click('.mcell[data-date="2026-09-23"]');
  await t.sleep(300);
  await t.evalJs(setVal('.editor input.editor-input[placeholder="제목"]', "S34 새 일정"));
  await t.clickText("저장", ".editor button");
  await t.sleep(400);
  t.assert("생성됨", await t.evalJs(has("S34 새 일정")));
  await t.key("Undo");
  await t.sleep(400);
  let st = await t.state();
  t.assert("Ctrl+Z → 생성 취소", !(await t.evalJs(has("S34 새 일정"))) && /만들기를 취소/.test(st.notice || ""), st.notice);
  await t.key("Redo");
  await t.sleep(400);
  t.assert("Ctrl+Shift+Z → 다시 생성", await t.evalJs(has("S34 새 일정")));
  // 수정(제목) → 취소.
  t.assert("시드 일정 편집 열기", await t.evalJs(openChip("시드 단일 타임드")));
  await t.sleep(300);
  await t.evalJs(setVal('.editor input.editor-input[placeholder="제목"]', "S34 바뀐 제목"));
  await t.clickText("저장", ".editor button");
  await t.sleep(400);
  t.assert("수정됨", await t.evalJs(has("S34 바뀐 제목")));
  await t.key("Undo");
  await t.sleep(400);
  t.assert("수정 취소 → 원래 제목", (await t.evalJs(has("시드 단일 타임드"))) && !(await t.evalJs(has("S34 바뀐 제목"))));
  // 삭제 → 취소(같은 id 복원).
  t.assert("삭제할 일정 열기", await t.evalJs(openChip("시드 겹침 타임드")));
  await t.sleep(300);
  await t.clickText("삭제", ".editor button");
  await t.sleep(400);
  t.assert("삭제됨", !(await t.evalJs(has("시드 겹침 타임드"))));
  await t.key("Undo");
  await t.sleep(400);
  st = await t.state();
  t.assert("삭제 취소 → 복원", (await t.evalJs(has("시드 겹침 타임드"))) && /삭제를 취소/.test(st.notice || ""), st.notice);
  t.assert("DB = 원래 + 새 일정 1", (await t.api("/db/events")).count === n0 + 1);
  // 입력 중 Ctrl+Z는 입력칸 몫(앱 되돌리기 안 함).
  await t.click('.mcell[data-date="2026-09-24"]');
  await t.sleep(300);
  await t.evalJs("(() => { const el = document.querySelector('.editor input.editor-input[placeholder=\"제목\"]'); el.focus(); el.dispatchEvent(new FocusEvent('focus')); return true; })()");
  await t.sleep(100);
  await t.key("Undo");
  await t.sleep(300);
  t.assert("입력 중 Ctrl+Z → 앱 기록 유지", await t.evalJs(has("시드 겹침 타임드")));
}
