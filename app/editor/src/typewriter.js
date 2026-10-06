// 타이프라이터 스크롤(배치 4 §5) — 커서 줄을 화면 한가운데. 순수 계산만.
// top은 스크롤 내용 기준 줄 위 좌표, viewH는 보이는 높이, lineH는 줄 높이.

// 줄을 가운데 두는 스크롤 위치 — 문서 맨 위에서는 음수 대신 0.
export function centerScroll(top, viewH, lineH) {
  const h = Math.max(1, lineH);
  return Math.max(0, top - Math.max(0, (viewH - h) / 2));
}
