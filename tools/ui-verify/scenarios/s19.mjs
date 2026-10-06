// S19 일정 복제(oss-insights #6) — 편집기 "복제" → 새 일정 폼(사본 제목·같은 시각) → 저장 → DB +1, 원본 유지.
export const title = "일정 복제(편집기 복제 → 새 일정 저장·원본 유지)";
export const boot = { fixture: "seed" };

export async function run(t) {
  await t.gotoDate("2026-09-16", "m");
  const n0 = (await t.api("/db/events")).count;
  await t.evalJs("(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('시드 단일 타임드')); c.click(); return true; })()");
  await t.sleep(400);
  const head0 = await t.evalJs("document.querySelector('.editor .editor-head strong')?.textContent");
  t.assert("칩 클릭 → 편집기", head0 === "일정 편집", head0);
  t.assert("복제 클릭", await t.clickText("복제", ".editor button"));
  const f = await t.evalJs(`(() => ({ head: document.querySelector('.editor .editor-head strong')?.textContent,
    title: document.querySelector('.editor input.editor-input[placeholder="제목"]')?.value,
    times: Array.from(document.querySelectorAll('.editor input[type=time]')).map(i => i.value),
    del: Array.from(document.querySelectorAll('.editor button')).some(b => b.textContent.trim() === '삭제') }))()`);
  t.assert("새 일정 폼·사본 제목·같은 시각·삭제 없음", f.head === "새 일정" && f.title === "시드 단일 타임드 (사본)"
    && f.times[0] === "10:00" && f.times[1] === "11:00" && !f.del, JSON.stringify(f));
  await t.clickText("저장", ".editor button");
  await t.sleep(600);
  const db = await t.api("/db/events");
  t.assert("DB +1·원본·사본 공존", db.count === n0 + 1 && db.titles.includes("시드 단일 타임드") && db.titles.includes("시드 단일 타임드 (사본)"),
    `${n0}→${db.count}`);
  const chip = await t.evalJs("(() => { const c = Array.from(document.querySelectorAll('.mlayer .chip')).find(x => x.textContent.includes('(사본)')); return c ? c.textContent.trim() : null; })()");
  t.assert("사본 칩 렌더", chip && chip.includes("10:00"), chip);
}
