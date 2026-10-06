// S29 설정 일반 탭 분류·토글 타일(스크롤 없음) + 알림 사운드(akx/Notifications CC0) 선택·미리 듣기·저장.
export const title = "설정 분류·토글 타일·알림 사운드";
export const boot = { fixture: "seed" };

export async function run(t) {
  t.assert("설정 열기", await t.click("button[title=설정]"));
  await t.sleep(300);
  const g = await t.evalJs(`(() => { const b = document.querySelector('.settings-body');
    return { groups: Array.from(b.querySelectorAll('.set-group-title')).map(e => e.textContent.trim()),
      tiles: b.querySelectorAll('.set-tile').length, sh: b.scrollHeight, ch: b.clientHeight,
      cols: new Set(Array.from(b.querySelectorAll('.set-tiles')[1].children).map(c => Math.round(c.getBoundingClientRect().left))).size }; })()`);
  // 모양(테마·강조색·창 투명도)은 테마 탭으로 분리(KLIC-Todak 외관 탭).
  t.assert("분류 3개(보기·달력 표시·기능)", g.groups.join(",") === "보기,달력 표시,기능", g.groups.join(","));
  t.assert("토글 타일 13개(전역 빠른 추가 포함)", g.tiles === 13, `tiles=${g.tiles}`);
  t.assert("일반 탭 스크롤 없음", g.sh <= g.ch + 1, `${g.sh}/${g.ch}`);
  t.assert("달력 표시 타일 2~6열(모달 1040px)", g.cols >= 2 && g.cols <= 6, `cols=${g.cols}`);
  // 타일 어디를 눌러도 토글(라벨 래핑).
  const before = (await t.state()).settings.show_week_num;
  await t.evalJs(`(() => { const t = Array.from(document.querySelectorAll('.set-tile')).find(x => x.textContent.includes('주 번호 표시')); t.querySelector('.set-label').click(); return true; })()`);
  await t.sleep(400);
  t.assert("타일 라벨 클릭 → 토글", (await t.state()).settings.show_week_num === !before);
  await t.shot("s29-general");

  // 알림 탭 — 사운드.
  t.assert("알림 탭", await t.clickText("알림", ".settings-tab"));
  await t.sleep(250);
  const opts = await t.evalJs("Array.from(document.querySelectorAll('[data-testid=set-alert-sound] option')).map(o => o.textContent.trim())");
  t.assert("사운드 12종(시스템 기본·무음 + 번들 10)", opts.length === 12 && opts[0] === "시스템 기본" && opts.includes("공손한 벨"), opts.join(","));
  await t.evalJs(`(() => { const s = document.querySelector('[data-testid=set-alert-sound]'); s.value = 'glass'; s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
  await t.sleep(250);
  t.assert("선택 즉시 미리 듣기", (await t.state()).last_sound === "glass");
  await t.evalJs(`(() => { const s = document.querySelector('[data-testid=set-alert-sound]'); s.value = 'chord'; s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
  await t.click("[data-testid=set-alert-preview]");
  t.assert("▶ 듣기 = 현재 선택", (await t.state()).last_sound === "chord");
  t.assert("저장", await t.clickText("저장", ".settings .btn.primary"));
  await t.sleep(400);
  const db = (await t.api("/db/settings")).settings || {};
  t.assert("alertSound 영속 = chord", db.alertSound === "chord", db.alertSound);
  await t.shot("s29-sound");
}
