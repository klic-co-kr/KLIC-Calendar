// 날짜 삽입 — ⌘⇧D로 커서에 오늘을 쓴다. DOM 없이 테스트 가능.

const WEEKDAY_KO = ['일', '월', '화', '수', '목', '금', '토'];

/// `2026-10-03 (토)` — 로컬 시간대 기준.
export function formatDateKo(d) {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day} (${WEEKDAY_KO[d.getDay()]})`;
}
