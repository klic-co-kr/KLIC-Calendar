// S47 시간 칸 높이(Killendar grid density · Android-Week-View 확대) — 설정 72px →
// 눈금·그리드 높이·블록 위치/높이·빈 시간 클릭 분 환산·짧은 블록 판정이 모두 따른다.
export const title = "시간 칸 높이(주·일 그리드 밀도)·통계 기간";
export const boot = { fixture: "seed" };

const setSelect = (sel, v) => `(() => { const s = document.querySelector(${JSON.stringify(sel)}); if (!s) return false;
  s.value = ${JSON.stringify(v)}; s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`;
const geo = `(() => { const g = document.querySelector('.daygrid .wtimegrid'); const h = document.querySelector('.whour');
  const b = Array.from(document.querySelectorAll('.daygrid .wblock')).find(x => x.textContent.includes('시드 단일 타임드'));
  return { grid: Math.round(g.getBoundingClientRect().height), hour: Math.round(h.getBoundingClientRect().height),
    top: b ? Math.round(b.getBoundingClientRect().top - g.getBoundingClientRect().top) : null,
    bh: b ? Math.round(b.getBoundingClientRect().height) : null, short: b ? b.classList.contains('short') : null }; })()`;

async function clickAt(t, minute) {
  await t.evalJs(`(() => { const c = document.querySelector('.content'); const g = document.querySelector('.daygrid .wtimegrid');
    const r = g.getBoundingClientRect(); c.scrollTop += r.top + ${minute} / 1440 * r.height - c.getBoundingClientRect().top - 120; return true; })()`);
  await t.sleep(150);
  const pt = `const g = document.querySelector('.daygrid .wtimegrid'); const r = g.getBoundingClientRect();
    const x = r.left + r.width * 0.9; const y = r.top + ${minute} / 1440 * r.height;`;
  await t.evalJs(`(() => { ${pt} const el = document.elementFromPoint(x, y); if (!el) return false;
    el.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, clientX: x, clientY: y, button: 0, buttons: 1 })); return true; })()`);
  await t.sleep(150);
  await t.evalJs(`(() => { ${pt} g.dispatchEvent(new MouseEvent('mouseup', { bubbles: true, clientX: x, clientY: y, button: 0, buttons: 0 })); return true; })()`);
  await t.sleep(400);
  return t.evalJs("Array.from(document.querySelectorAll('.editor input[type=time]')).map(i => i.value)");
}

export async function run(t) {
  await t.gotoDate("2026-09-16", "d");
  let g = await t.evalJs(geo);
  t.assert("기본 42px·1008px·10:00 블록 top 420", g.hour === 42 && g.grid === 1008 && g.top === 420 && g.bh === 42, JSON.stringify(g));
  t.assert("설정 열기", await t.click("button[title=설정]"));
  t.assert("시간 칸 '크게 (72px)'", await t.evalJs(setSelect("[data-testid=set-hour-height]", "72")));
  await t.sleep(400);
  t.assert("DB hourHeight=72", ((await t.api("/db/settings")).settings || {}).hourHeight === 72);
  await t.click(".settings-close");
  await t.sleep(400);
  g = await t.evalJs(geo);
  t.assert("72px·1728px·10:00 블록 top 720·높이 72", g.hour === 72 && g.grid === 1728 && g.top === 720 && g.bh === 72, JSON.stringify(g));
  const times = await clickAt(t, 14 * 60 + 5);
  t.assert("빈 시간 클릭(72px) → 14:00~15:00", (await t.state()).editor_open && times[0] === "14:00" && times[1] === "15:00", JSON.stringify(times));
  await t.key("Escape");
  const half = await t.evalJs("getComputedStyle(document.documentElement).getPropertyValue('--half-line').trim()");
  t.assert("72px → 30분 보조선 켜짐", half !== "transparent" && half.length > 0, half);
  await t.shot("s47-72px");
  // 촘촘히 32px — 그리드·블록 축소.
  await t.api("/dispatch", { cmd: "update_setting", key: "hourHeight", value: 32 });
  await t.sleep(400);
  g = await t.evalJs(geo);
  t.assert("32px → 보조선 없음", (await t.evalJs("getComputedStyle(document.documentElement).getPropertyValue('--half-line').trim()")) === "transparent");
  t.assert("32px·768px·1시간 블록 높이 32(두 줄 경계)", g.hour === 32 && g.grid === 768 && g.short === false && g.bh === 32, JSON.stringify(g));
  await t.api("/dispatch", { cmd: "update_setting", key: "hourHeight", value: 42 });
  await statsPeriod(t);
}

// 통계 기간 전환(7·30·90일) — 별도 export로 run 끝에서 호출.
export async function statsPeriod(t) {
  t.assert("설정 열기(통계)", await t.click("button[title=설정]"));
  t.assert("통계 탭", await t.clickText("통계", ".settings-tab"));
  const label = () => t.evalJs("document.querySelector('.insight-card .insight-label')?.textContent || ''");
  const total = () => t.evalJs("document.querySelector('.insight-card .insight-num')?.textContent || ''");
  await t.sleep(300);
  t.assert("기본 30일", (await label()) === "최근 30일 회의 시간", await label());
  const t30 = await total();
  await t.click("[data-testid=insight-days-7]");
  await t.sleep(400);
  t.assert("7일 전환 → 라벨·집계 변경(시드는 2주 전)", (await label()) === "최근 7일 회의 시간" && (await total()) !== t30, `${t30} → ${await total()}`);
  await t.click("[data-testid=insight-days-90]");
  await t.sleep(400);
  t.assert("90일 = 30일 이상", (await label()) === "최근 90일 회의 시간", await total());
  await t.shot("s47-stats");
  await t.click(".settings-close");
}
