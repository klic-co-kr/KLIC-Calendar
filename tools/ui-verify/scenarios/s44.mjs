// S44 AI 패널 — 상태바 토글 → 동의/설정 화면 → 게이트 검증(키 없이 저장 불가) → Esc 닫기.
export const title = "AI 패널(동의 화면·게이트·닫기)";
export const boot = { fixture: "seed" };

export async function run(t) {
  await t.click('[data-testid="ai-toggle"]');
  t.assert("패널 열림", await t.evalJs("!!document.querySelector('[data-testid=ai-panel]')"));
  t.assert("동의 화면(미동의)", await t.evalJs("!!document.querySelector('[data-testid=ai-setup]')"));

  // 외부 주소 + 모델만 채우고 키 없이 저장 — 오류 문구가 나와야 한다(수락 기준 C의 첫 관문).
  await t.evalJs(`(() => {
    const inp = [...document.querySelectorAll('.aip-setup input')];
    const url = inp.find(i => i.placeholder.includes('Base URL'));
    const model = inp.find(i => i.placeholder.includes('모델명'));
    if (url) { url.value = 'https://api.example.com/v1'; url.dispatchEvent(new Event('input', {bubbles:true})); }
    if (model) { model.value = 'test-model'; model.dispatchEvent(new Event('input', {bubbles:true})); }
  })()`);
  await t.click('[data-testid="ai-setup-save"]');
  t.assert(
    "키 없음 저장 거부",
    await t.evalJs("document.querySelector('[data-testid=ai-setup]')?.innerText.includes('API 키') ?? false")
  );

  await t.key("Escape");
  t.assert("Esc 닫힘 — 대기 카드가 있다면 drop=중단", await t.evalJs("!document.querySelector('[data-testid=ai-panel]')"));
}
