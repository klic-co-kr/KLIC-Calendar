// Purpose: Record and query the user's frequently/recently used values (title, location, attendee email) for local autocomplete.
// 로컬(localStorage)에만 저장. 장소는 http(s) URL이면 저장하지 않는다(웹미팅 링크 제외 요구).
(function(global){
  const KEYS = { title:'plan_recent_titles', location:'plan_recent_locations', email:'plan_recent_emails' };
  const CAP = 60;

  function load(kind){ try{ return JSON.parse(localStorage.getItem(KEYS[kind]) || '{}') || {}; }catch(_){ return {}; } }
  function save(kind, map){ try{ localStorage.setItem(KEYS[kind], JSON.stringify(map)); }catch(_){} }

  function registerPlanBCalendarRecentsHelpers(Component){
    if(!Component || !Component.prototype) return;
    Object.assign(Component.prototype, {
      // 값 기록: 빈도(n) +1, 최근 사용시각(t) 갱신. 상한 초과 시 점수 낮은 것부터 정리.
      _recRecord(kind, value){
        if(!KEYS[kind]) return;
        const v = String(value || '').trim();
        if(!v || v.length > 200) return;
        if(kind === 'location' && /^https?:\/\//i.test(v)) return; // URL 장소는 저장 안 함
        const map = load(kind);
        const e = map[v] || { n:0, t:0 };
        e.n++; e.t = Date.now();
        map[v] = e;
        const keys = Object.keys(map);
        if(keys.length > CAP){
          keys.sort((a,b)=> (map[a].n - map[b].n) || (map[a].t - map[b].t));
          for(let i=0; i<keys.length - CAP; i++) delete map[keys[i]];
        }
        save(kind, map);
      },
      // 부분 매칭 후보를 "자주 쓴 순 + 최근 보정"으로 정렬해 반환. 입력과 완전히 같은 값은 제외.
      _recQuery(kind, prefix, limit){
        if(!KEYS[kind]) return [];
        const q = String(prefix || '').trim().toLowerCase();
        if(!q) return [];
        const map = load(kind);
        const now = Date.now();
        return Object.keys(map)
          .filter(k => k.toLowerCase().includes(q) && k.toLowerCase() !== q)
          .map(k => { const e = map[k]; const days = (now - (e.t||0)) / 86400000; const score = (e.n||0) * 10 + Math.max(0, 20 - days); return { v:k, score }; })
          .sort((a,b)=> b.score - a.score)
          .slice(0, limit || 6)
          .map(x => x.v);
      },
    });
  }

  global.PlanBCalendarRegisterRecentsHelpers = registerPlanBCalendarRecentsHelpers;
})(window);
