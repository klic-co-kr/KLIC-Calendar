// S52 카드·블록 볼륨·모션 — 왼쪽 색 띠 0건(계산 스타일) · 오른쪽 아래 안쪽 음영 · spring 진입 애니메이션.
export const title = "왼쪽 색 띠 제거·오른쪽 아래 볼륨·spring 모션";
export const boot = { fixture: "seed" };

// 계산된 box-shadow/border-left에 왼쪽 안쪽 띠(inset Npx 0 0)나 색 있는 왼쪽 보더가 있는가.
const stripes = `(() => { const bad = [];
  for (const el of document.querySelectorAll('.wblock, .arow, .chip, .mbar, .monthview, .weekview, .dayview, .agendaview, .ymonth, .qmonth, .daycol, .cmd-hit, .search-hit, .hovercard, .editor')) {
    const cs = getComputedStyle(el);
    for (const part of cs.boxShadow.split(/,(?![^(]*\\))/)) {
      const m = part.trim().match(/^(?:rgba?\\([^)]*\\)|color\\([^)]*\\)|#\\w+)?\\s*(-?[\\d.]+)px\\s+(-?[\\d.]+)px\\s+(-?[\\d.]+)px\\s+(-?[\\d.]+)px\\s+inset/);
      if (m && +m[1] > 0 && +m[2] === 0 && +m[3] === 0) bad.push(el.className + ' ← ' + part.trim().slice(0, 60));
    }
    const bl = parseFloat(cs.borderLeftWidth);
    if (bl >= 2 && cs.borderLeftColor !== cs.borderTopColor) bad.push(el.className + ' border-left ' + cs.borderLeftColor);
  }
  return bad; })()`;
const vol = (sel) => `(() => { const e = document.querySelector('${sel}'); if (!e) return null; const bs = getComputedStyle(e).boxShadow;
  return /-1[46]px -1[24]px [\\d.]+px -1[4]px inset|inset -1[46]px -1[24]px/.test(bs) ? 'vol' : bs.slice(0, 90); })()`;
const anim = (sel) => `getComputedStyle(document.querySelector('${sel}')).animationName`;

export async function run(t) {
  // 탐지기 자체 검증 — 가짜 왼쪽 띠를 넣으면 잡혀야 한다.
  await t.gotoDate("2026-09-16", "w");
  await t.sleep(300);
  await t.evalJs("(() => { const b = document.querySelector('.wblock'); b.dataset.saved = b.style.boxShadow; b.style.boxShadow = 'inset 3px 0 0 red'; return true; })()");
  await t.sleep(400); // box-shadow 전환(.22s)이 끝난 뒤 계산값을 읽는다.
  t.assert("탐지기: 가짜 띠 검출", (await t.evalJs(stripes)).length === 1);
  await t.evalJs("(() => { const b = document.querySelector('.wblock'); b.style.boxShadow = b.dataset.saved || ''; return true; })()");
  for (const [v, label] of [["w", "주"], ["d", "일"], ["a", "아젠다"], ["m", "월"], ["y", "연"], ["q", "분기"]]) {
    await t.gotoDate("2026-09-16", v);
    await t.sleep(500);
    const bad = await t.evalJs(stripes);
    t.assert(`${label}: 왼쪽 색 띠 0건`, bad.length === 0, JSON.stringify(bad).slice(0, 400));
  }
  await t.gotoDate("2026-09-16", "w");
  await t.sleep(400);
  t.assert("주 블록 오른쪽 아래 볼륨", (await t.evalJs(vol(".wblock"))) === "vol", await t.evalJs(vol(".wblock")));
  t.assert("주 카드 spring 진입(view-in)", (await t.evalJs(anim(".weekview"))) === "view-in");
  await t.shot("s52-week");
  await t.gotoDate("2026-09-16", "a");
  await t.sleep(400);
  t.assert("아젠다 행 pop-in", (await t.evalJs(anim(".arow"))) === "pop-in");
  await t.shot("s52-agenda");
  await t.api("/dispatch", { cmd: "update_setting", key: "theme", value: "dark" });
  await t.gotoDate("2026-09-16", "w");
  await t.sleep(400);
  t.assert("다크: 왼쪽 띠 0건", (await t.evalJs(stripes)).length === 0);
  t.assert("다크: 블록 볼륨", (await t.evalJs(vol(".wblock"))) === "vol");
  await t.shot("s52-week-dark");
  await t.api("/dispatch", { cmd: "update_setting", key: "theme", value: "light" });
}
