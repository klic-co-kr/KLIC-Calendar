// Purpose: 네트워크 단절(오프라인) 오류 판별.
//   provider 모듈들은 "캘린더별 실패(403 등)는 스킵"하되, 네트워크 계층 오류만은 위로 던져
//   listEvents 전체를 실패시킨다 → 렌더러가 캐시를 보존하고 오프라인 배너를 띄운다.
//   (빈 배열을 정상 응답처럼 반환하면 범위 병합이 일정을 지우고 그 상태가 캐시에 재저장되어 오염됨)
const NET_ERR_RE = /ENOTFOUND|ECONNREFUSED|ECONNRESET|ETIMEDOUT|ESOCKETTIMEDOUT|EAI_AGAIN|ENETUNREACH|EHOSTUNREACH|ENETDOWN|fetch failed|socket hang up|network\s*error|net::ERR/i;

/** e(문자열 또는 Error, 중첩 cause 체인 포함)가 네트워크 계층 오류인지. HTTP 4xx/5xx 응답은 해당 없음. */
function isNetErr(e) {
  if (typeof e === 'string') return NET_ERR_RE.test(e);
  let cur = e;
  const seen = new Set();
  while (cur && typeof cur === 'object' && !seen.has(cur)) {
    seen.add(cur);
    if (NET_ERR_RE.test(String(cur.code || '') + ' ' + String(cur.message || ''))) return true;
    cur = cur.cause; // undici fetch 는 원인 코드를 e.cause 에 숨긴다("fetch failed" 겉면)
  }
  return false;
}

module.exports = { isNetErr, NET_ERR_RE };
