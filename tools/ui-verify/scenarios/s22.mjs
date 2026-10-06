// S22 오버레이 투명도(peekaboo 참고) — 평소/호버 불투명도·hover-reveal·항상 위·클릭 통과.
// alpha는 위젯 NSWindow alphaValue를 되읽은 실측값(/state.widget.alpha).
export const title = "위젯 투명도·hover-reveal·항상 위·클릭 통과";
export const boot = { fixture: "seed" };

const near = (a, b) => typeof a === "number" && Math.abs(a - b) < 0.011;

async function widget(t, pred, tries = 20) {
  let w = null;
  for (let i = 0; i < tries; i++) {
    w = (await t.state()).widget;
    if (w && pred(w)) return w;
    await t.sleep(150);
  }
  return w;
}

export async function run(t) {
  await t.api("/dispatch", { cmd: "widget_hover", on: false });
  const r = await t.api("/dispatch", { cmd: "set_overlay", mode: "Widget" });
  t.assert("위젯 열기", r.ok === true, JSON.stringify(r));
  let w = await widget(t, (x) => near(x.bg_alpha, 0.9));
  t.assert("기본: 배경만 투명 — 창 1.0·배경 0.9(글자 선명)", w?.bg_only && near(w.alpha, 1.0) && near(w.bg_alpha, 0.9), JSON.stringify(w));

  // 설정 패널 슬라이더(UI 경로) — 위젯 탭 평소 불투명도 35%.
  t.assert("설정 열기", await t.click("button[title=설정]"));
  t.assert("위젯 탭", await t.clickText("위젯", ".settings button, .settings [role=tab], .set-tab"));
  const setRange = (id, v) => `(() => { const el = document.querySelector('[data-testid=${id}]'); if (!el) return false;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, '${v}');
    el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`;
  t.assert("평소 불투명도 슬라이더 35", await t.evalJs(setRange("set-widget-opacity", 35)));
  await t.sleep(300);
  w = await widget(t, (x) => near(x.bg_alpha, 0.35));
  t.assert("평소 0.35 즉시 반영(배경)", near(w?.bg_alpha, 0.35) && near(w.alpha, 1.0) && !w.hovered, JSON.stringify(w));
  let db = (await t.api("/db/settings")).settings || {};
  t.assert("widgetOpacity 영속", near(db.widgetOpacity, 0.35), JSON.stringify(db));
  t.assert("라벨 35%", (await t.evalJs("Array.from(document.querySelectorAll('.set-label')).some(l => l.textContent.includes('평소 불투명도 35%'))")) === true);

  // hover-reveal — 호버 불투명도 95%, 커서 진입 → 0.95, 이탈 → 0.35.
  await t.evalJs(setRange("set-widget-hover-opacity", 95));
  await t.sleep(300);
  await t.api("/dispatch", { cmd: "widget_hover", on: true });
  w = await widget(t, (x) => near(x.bg_alpha, 0.95));
  t.assert("호버 → 0.95 드러남", near(w?.bg_alpha, 0.95) && w.hovered, JSON.stringify(w));
  await t.api("/dispatch", { cmd: "widget_hover", on: false });
  w = await widget(t, (x) => near(x.bg_alpha, 0.35));
  t.assert("이탈 → 0.35 고스트", near(w?.bg_alpha, 0.35) && !w.hovered, JSON.stringify(w));
  // 전체 투명(창 알파) 모드로 전환 → 창 alphaValue 0.35(글자까지 흐림).
  t.assert("배경만 투명 끄기", await t.click("[data-testid=set-widget-bgonly]"));
  w = await widget(t, (x) => !x.bg_only && near(x.alpha, 0.35));
  t.assert("창 알파 모드 → NSWindow alphaValue 0.35", !w?.bg_only && near(w?.alpha, 0.35) && near(w.bg_alpha, 0.9), JSON.stringify(w));
  await t.click("[data-testid=set-widget-bgonly]");
  w = await widget(t, (x) => x.bg_only && near(x.alpha, 1.0));
  t.assert("다시 배경만 → 창 1.0 복귀", w?.bg_only && near(w.alpha, 1.0), JSON.stringify(w));

  // 항상 위·클릭 통과 토글.
  t.assert("항상 위 클릭", await t.click("[data-testid=set-widget-ontop]"));
  t.assert("클릭 통과 클릭", await t.click("[data-testid=set-widget-clickthrough]"));
  w = await widget(t, (x) => x.on_top && x.click_through);
  t.assert("항상 위·클릭 통과 적용", w?.on_top === true && w?.click_through === true, JSON.stringify(w));
  db = (await t.api("/db/settings")).settings || {};
  t.assert("widgetOnTop·widgetClickThrough 영속", db.widgetOnTop === true && db.widgetClickThrough === true, JSON.stringify(db));
  await t.shot("s22-settings");

  // 실제 커서 폴링 복귀(override 해제) — 루프 생존 확인.
  await t.api("/dispatch", { cmd: "widget_hover", on: null });
  await t.sleep(400);
  t.assert("실측 커서 폴링 복귀 후 위젯 상태 유지", !!(await t.state()).widget);
  // 클릭 통과 해제 → 닫기.
  await t.click("[data-testid=set-widget-clickthrough]");
  await t.api("/dispatch", { cmd: "set_overlay", mode: "Disabled" });
  w = null;
  for (let i = 0; i < 15; i++) { w = (await t.state()).widget; if (!w) break; await t.sleep(200); }
  t.assert("Disabled → 적용 상태 해제", w === null || w === undefined, JSON.stringify(w));
}
