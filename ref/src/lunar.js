// Purpose: 양력→음력 변환 (메인 프로세스 전용, korean-lunar-calendar MIT · 1000~2050년)
// - 네트워크 불필요(로컬 계산). 렌더러가 표시 창 범위를 IPC 로 요청 → 날짜별 음력 맵 반환.
const KLC = require('korean-lunar-calendar');
const KoreanLunarCalendar = KLC.default || KLC;

const MAX_DAYS = 500; // 렌더러 로드창(±120일)보다 넉넉한 상한 — 폭주 방지
const _p2 = (n) => String(n).padStart(2, '0');

/**
 * from~to(포함, 'YYYY-MM-DD')의 날짜별 음력.
 * @returns {{'YYYY-MM-DD': {m:number, d:number, leap:boolean}}} 변환 불가 연도(범위 밖)는 생략
 */
function lunarRange({ from, to } = {}) {
  const [fy, fm, fd] = String(from || '').split('-').map(Number);
  const [ty, tm, td] = String(to || '').split('-').map(Number);
  if (!fy || !ty) throw new Error('from/to 형식 오류(YYYY-MM-DD)');
  const cur = new Date(fy, fm - 1, fd);
  const end = new Date(ty, tm - 1, td);
  const out = {};
  const cal = new KoreanLunarCalendar();
  let guard = 0;
  while (cur <= end && guard++ < MAX_DAYS) {
    try {
      if (cal.setSolarDate(cur.getFullYear(), cur.getMonth() + 1, cur.getDate())) {
        const l = cal.getLunarCalendar();
        out[cur.getFullYear() + '-' + _p2(cur.getMonth() + 1) + '-' + _p2(cur.getDate())] =
          { m: l.month, d: l.day, leap: !!l.intercalation };
      }
    } catch (_) { /* 지원 범위(1000~2050) 밖 → 생략 */ }
    cur.setDate(cur.getDate() + 1);
  }
  return out;
}

module.exports = { lunarRange };
