// Purpose: 출발 알림(Time to Leave) — 자동차 이동시간 기반 "지금 출발" 알림 로직.
//   후보 선별 · 목적지 지오코딩 · route(교통) 캐시 · 출발시각/상태(A예고·B출발·C지각) 계산 ·
//   발화(인앱 간단 / OS 지도형) · 장소 있는 일정의 기존 시간 리마인더 억제.
//   로직 전부 이 파일. 지도 스트립 렌더는 상세지도 헬퍼 재사용(다음 단계). (APP_DC_RULES 준수)
(function (global) {
  const LOOKAHEAD_MS = 2.5 * 3600 * 1000;  // 시작이 향후 2.5시간 이내인 일정만 route 조회 후보
  const ROUTE_TTL_MS = 4 * 60 * 1000;       // 평시 route 캐시 유효기간
  const ROUTE_TTL_NEAR_MS = 60 * 1000;      // 출발 임박(±15분)엔 촘촘히 갱신
  const NEAR_MS = 15 * 60 * 1000;
  const PAST_GRACE_MS = 5 * 60 * 1000;      // 시작 5분 지난 일정은 스킵

  function registerPlanBCalendarDepartureHelpers(Component) {
    Object.assign(Component.prototype, {

      _departBufferMin() { const n = parseInt(this.state.departBuffer, 10); return isNaN(n) ? 15 : Math.max(0, Math.min(60, n)); },
      _departLeadMin() { const n = parseInt(this.state.departLead, 10); return isNaN(n) ? 15 : Math.max(0, Math.min(30, n)); },

      // 이 일정에 출발 알림이 적용 대상인가? (설정 On · 시간일정 · 장소 있음 · 출발지 설정됨)
      _departApplies(e) {
        if (!this.state.departAlert) return false;
        if (!e || e.allDay) return false; // writable 불요: 출발 알림은 읽기 전용 → 반복 일정·구독도 장소만 있으면 대상
        if (!(e.loc && String(e.loc).trim())) return false;
        const o = this.state.originPlace;
        return !!(o && !isNaN(o.lat) && !isNaN(o.lng));
      },

      // 기존 시간 리마인더를 억제할지 — 출발 알림이 적용되고 경로 조회가 성공한 경우에만.
      // (지오코딩/경로 실패면 억제하지 않아 일반 리마인더로 폴백)
      _departSuppressReminder(e) {
        if (!this._departApplies(e)) return false;
        const c = this._routeCache && this._routeCache[e.id];
        return !!(c && c.ok);
      },

      // 장소 문자열 → 좌표(캐시 + 카카오 지오코딩). 실패 시 null.
      async _departGeocode(loc) {
        const key = String(loc || '').trim(); if (!key) return null;
        let c = this._placeCoords()[key];
        if (c && !isNaN(c.lat) && !isNaN(c.lng)) return c;
        const g = (this._kakaoapi && this._kakaoapi.geocode) ? await this._kakaoapi.geocode(key) : null;
        if (!(g && g.ok && !isNaN(g.lat) && !isNaN(g.lng))) return null;
        c = { lat: g.lat, lng: g.lng, name: g.name || key, addr: g.address || '' };
        this._rememberPlace(key, c.lat, c.lng, c.name, c.addr);
        return c;
      },

      // 이벤트별 route 캐시. TTL 지나면 재조회. { ok, duration, distance, taxi, toll, roadsGeo, origin, dest }.
      async _departRoute(e, now) {
        if (!this._routeCache) this._routeCache = {};
        const st = this._evStart(e); if (!st) return null;
        const o = this.state.originPlace;
        const cached = this._routeCache[e.id];
        const near = (st.getTime() - now) < NEAR_MS;
        const ttl = near ? ROUTE_TTL_NEAR_MS : ROUTE_TTL_MS;
        if (cached && (now - cached.at) < ttl) return cached;
        const dest = await this._departGeocode(e.loc);
        if (!dest) { const r = { at: now, ok: false }; this._routeCache[e.id] = r; return r; }
        const api = (window.electronAPI && window.electronAPI.map) || null;
        if (!(api && api.route)) return null;
        let rr; try { rr = await api.route(o.lat, o.lng, dest.lat, dest.lng); } catch (_) { rr = null; }
        const rec = (rr && rr.ok)
          ? { at: now, ok: true, duration: rr.duration, distance: rr.distance, taxi: rr.taxi, toll: rr.toll,
              roadsGeo: rr.roadsGeo || null, dest, origin: { lat: o.lat, lng: o.lng, name: o.name || '출발' } }
          : { at: now, ok: false };
        this._routeCache[e.id] = rec;
        return rec;
      },

      // 15초 틱에서 호출. 후보별로 route 확보 → 출발시각/상태 계산 → 상태 전이 시 1회 발화.
      async _checkDeparture(now) {
        if (!this.state.departAlert) return;
        if (this.state.modal === 'create') return;      // 편집/새일정 입력 중엔 경로·타일 작업 보류(입력 방해 방지)
        if (!this._departed) this._departed = {};      // eventId → 마지막 발화 상태 'A'|'B'|'C'
        const bufMin = this._departBufferMin(), leadMin = this._departLeadMin();
        const all = [...this.googleEvents, ...this.msEvents, ...(this.caldavEvents || []), ...(this.icsEvents || []), ...(this.notionEvents || [])]; // 전 소스. 장소·출발지 없는 건 _departApplies에서 제외
        for (const e of all) {
          if (!this._departApplies(e)) continue;
          if (this._departSnooze && this._departSnooze[e.id] > now) continue;   // 미루기 중
          const st = this._evStart(e); if (!st) continue;
          const startMs = st.getTime();
          if (startMs < now - PAST_GRACE_MS) continue;   // 이미 시작
          if (startMs - now > LOOKAHEAD_MS) continue;     // 너무 먼 미래
          const rt = await this._departRoute(e, now);
          if (!rt || !rt.ok) continue;                    // 지오코딩/경로 실패 → 일반 리마인더로
          // 타일 선페치(예열): 시작 90분 이내로 다가온 후보면 지도 프레임/타일을 발화 전에 미리 캐시.
          const _dark = this.state.theme === 'dark';
          if ((startMs - now) < 90 * 60000 && !(this._stripCache && this._stripCache[e.id] && this._stripCache[e.id].dark === _dark)) {
            this._prewarmDepartStrip(e.id, rt, _dark);    // fire-and-forget
          }
          const travelMs = (rt.duration || 0) * 1000;
          const departMs = startMs - bufMin * 60000 - travelMs;  // 출발시각
          const etaMs = now + travelMs;                          // 지금 출발 시 도착
          const lateMs = etaMs - startMs;                        // >0 이면 지각
          let state = null, mins = 0;
          if (lateMs > 60000) { state = 'C'; mins = Math.round(lateMs / 60000); }
          else if (now >= departMs) { state = 'B'; }
          else if (now >= departMs - leadMin * 60000) { state = 'A'; mins = Math.max(1, Math.round((departMs - now) / 60000)); }
          else continue;                                          // 아직
          const prev = this._departed[e.id];
          if (prev === state) continue;
          const rank = { A: 1, B: 2, C: 3 };
          if (prev && rank[state] < rank[prev]) continue;         // 되돌아가지 않음(A→B→C 단방향)
          this._departed[e.id] = state;
          try { this._emitDeparture(e, state, { rt, departMs, etaMs, startMs, mins, bufMin }); }
          catch (err) { this._departed[e.id] = prev; console.error('출발 알림 발화 실패:', err); }
        }
      },

      // hh:mm(오전/오후) 문자열 — ms 기준.
      _clockFromMs(ms) { const d = new Date(ms); return this.fmt(d.getHours() + d.getMinutes() / 60); },

      // 소요/지연 분 → "N시간 M분" 표기(60분 미만은 "N분", 정각은 "N시간"). 예: 167 → "2시간 47분".
      _departDur(min) {
        const m = Math.max(0, Math.round(min || 0));
        if (m < 60) return m + '분';
        const h = Math.floor(m / 60), r = m % 60;
        return r ? (h + '시간 ' + r + '분') : (h + '시간');
      },

      // 토스트 표시 모델(인앱·OS 공용 데이터). 상태별 배지/문구/색.
      _departModel(e, state, info) {
        const rt = info.rt;
        const startTime = this._clockFromMs(info.startMs);
        const etaTime = this._clockFromMs(info.etaMs);
        const departTime = this._clockFromMs(info.departMs);
        const travelMin = Math.max(1, Math.round((rt.duration || 0) / 60));
        const travelDur = this._departDur(travelMin);   // "N시간 M분" 표기
        const distKm = rt.distance ? ((rt.distance / 1000).toFixed(1) + 'km') : '';
        const originName = (this.state.originPlace && this.state.originPlace.name) || '출발지';
        // 장소는 상세 주소 대신 지오코딩된 장소명만(없으면 원본 location).
        const place = (info.rt && info.rt.dest && info.rt.dest.name) || (e.loc && String(e.loc).trim()) || '';
        const acc = this._accent();
        const WARN = '#C8791A';
        let badgeText, isWarn = false, snoozeLabel = '10분 미루기';
        if (state === 'A') { badgeText = this._departDur(info.mins) + ' 후 출발'; snoozeLabel = '나중에'; }
        else if (state === 'B') { badgeText = '지금 출발하세요'; snoozeLabel = '10분 미루기'; }
        else { badgeText = this._departDur(info.mins) + ' 지각 예상'; isWarn = true; snoozeLabel = '알림'; }
        // metaLine: 장소 · 시작시각(공통). subLine: 상태/지연 정보(줄바꿈, 상태색으로 강조).
        const metaLine = [place, startTime + ' 시작'].filter(Boolean).join(' · ');
        let subLine, subColor;
        if (state === 'A') { subLine = [departTime + ' 출발 권장', '여유 ' + this._departDur(info.bufMin), distKm].filter(Boolean).join(' · '); subColor = 'var(--text2,#4A4F60)'; }
        else if (state === 'B') { subLine = '지금 출발하세요 · 자동차 ' + travelDur; subColor = acc; }
        else { subLine = this._departDur(info.mins) + ' 지각 예상 · 지금 출발 시 ' + etaTime + ' 도착'; subColor = WARN; }
        return {
          isDepart: true, dstate: state, isWarn,
          badgeText, badgeBg: isWarn ? WARN : acc,
          title: e.title || '일정',
          metaLine, subLine, subColor,
          fromLine: originName + ' · 자동차 ' + travelDur,
          etaText: etaTime + ' 도착', etaColor: isWarn ? WARN : 'var(--text2,#4A4F60)',
          snoozeLabel, accent: acc,
        };
      },

      // 상태 전이 시 같은 id 토스트를 교체(upsert). ts 스탬프·저장 포함.
      _putToast(t) {
        const list = [...(this.state.toasts || []).filter(x => x.id !== t.id), { ...t, ts: Date.now() }];
        this.setState({ toasts: list }); this._saveToasts(list);
      },

      // 카카오맵 길찾기 URL (to 링크 우선, 없으면 검색).
      _departNavUrl(eventId) {
        const c = this._routeCache && this._routeCache[eventId];
        const d = c && c.dest;
        const e = this.findEv(eventId);
        const name = (d && d.name) || (e && e.loc) || '목적지';
        return (d && !isNaN(d.lat) && !isNaN(d.lng))
          ? 'https://map.kakao.com/link/to/' + encodeURIComponent(name) + ',' + d.lat + ',' + d.lng
          : 'https://map.kakao.com/link/search/' + encodeURIComponent((e && e.loc) || name);
      },
      _departNavigate(eventId) { try { window.open(this._departNavUrl(eventId), '_blank'); } catch (_) {} },

      // OS 토스트용 "코스업" 지도 스트립 데이터. 출발→목적지를 수평(왼쪽 출발/오른쪽 목적지)으로
      // 회전시켜 360×104 스트립을 채운다. 타일=dataURI, 경로=교통색 세그먼트, 핀=스트립 최종좌표(회전 반영).
      // 스트립 프레임(정적: 회전·줌·중심·타일·핀). 타일 페치 포함 → 선페치 대상.
      async _departStripFrame(rec, dark) {
        try {
          const C = window.PlanBCalendarCore;
          const api = (window.electronAPI && window.electronAPI.map) || null;
          if (!rec || !rec.origin || !rec.dest || !(api && api.tile)) return null;
          const o = rec.origin, d = rec.dest;
          const S = 440, usableW = 300, usableH = 76, stripW = 360, stripH = 104;
          const cLat = (o.lat + d.lat) / 2, cLng = (o.lng + d.lng) / 2;
          const proj = (p, z) => C.projectLatLng(cLat, cLng, S, S, z, p.lat, p.lng);
          const p0 = proj(o, 13), p1 = proj(d, 13);
          const rotDeg = -Math.atan2(p1.y - p0.y, p1.x - p0.x) * 180 / Math.PI;
          const rr = rotDeg * Math.PI / 180, cs = Math.cos(rr), sn = Math.sin(rr);
          const pts = [{ lat: o.lat, lng: o.lng }, { lat: d.lat, lng: d.lng }];
          (rec.roadsGeo || []).forEach(r => (r.pts || []).forEach(p => pts.push(p)));
          let z = 5;
          for (let cand = 18; cand >= 3; cand--) {
            let a = 1e9, b = -1e9, c2 = 1e9, e2 = -1e9;
            for (const p of pts) { const q = proj(p, cand); const rx = (q.x - S / 2) * cs - (q.y - S / 2) * sn, ry = (q.x - S / 2) * sn + (q.y - S / 2) * cs;
              if (rx < a) a = rx; if (rx > b) b = rx; if (ry < c2) c2 = ry; if (ry > e2) e2 = ry; }
            if ((b - a) <= usableW && (e2 - c2) <= usableH) { z = cand; break; }
          }
          // 타일(S×S) → dataURI. 콜드 캐시 첫 요청에서 일부 실패 시 구멍 방지 위해 재시도.
          const mv = C.buildMapTiles(cLat, cLng, S, S, z, d.lat, d.lng);
          const fetchTile = async (t) => {
            for (let k = 0; k < 3; k++) {
              // noLabels=true: 코스업 회전 지도라 지명 라벨이 옆으로 눕는 걸 피하려 라벨 없는 타일 사용.
              try { const tr = await api.tile(t.z, t.x, t.y, !!dark, true); if (tr && tr.ok) return { src: tr.dataUri, left: t.left, top: t.top }; } catch (_) {}
              await new Promise(r => setTimeout(r, 300));
            }
            return null;
          };
          const tiles = (await Promise.all((mv.tiles || []).map(fetchTile))).filter(Boolean);
          if (!tiles.length) return null;
          const offX = (stripW - S) / 2, offY = (stripH - S) / 2;
          const fin = (p) => { const q = proj(p, z); const rx = (q.x - S / 2) * cs - (q.y - S / 2) * sn, ry = (q.x - S / 2) * sn + (q.y - S / 2) * cs; return { x: Math.round(offX + S / 2 + rx), y: Math.round(offY + S / 2 + ry) }; };
          return { S, rot: rotDeg, layerLeft: Math.round(offX), layerTop: Math.round(offY), tiles, originPin: fin(o), destPin: fin(d), z, cLat, cLng };
        } catch (_) { return null; }
      },
      // 교통색 세그먼트(실시간: 최신 route 기준). 프레임의 z/center로 재투영 — 페치 없음.
      _departStripSegs(rec, frame, dark) {
        const C = window.PlanBCalendarCore, S = frame.S, z = frame.z, cLat = frame.cLat, cLng = frame.cLng;
        const COL = dark ? { 1: '#E85D5D', 2: '#EDB84A', 3: '#EDB84A', 4: '#3DBE72', 6: '#6B7280' } : { 1: '#D64B4B', 2: '#E0A72E', 3: '#E0A72E', 4: '#3AA564', 6: '#6B7280' };
        const DEF = '#9AA0B0';
        const roads = rec.roadsGeo || [];
        const ptStr = (p) => { const q = C.projectLatLng(cLat, cLng, S, S, z, p.lat, p.lng); return Math.round(q.x) + ',' + Math.round(q.y); };
        const segs = [];
        for (let i = 0; i < roads.length; i++) { const rd = roads[i]; const co = (rd.pts || []).slice(); const nx = roads[i + 1]; if (nx && nx.pts && nx.pts.length) co.push(nx.pts[0]); if (co.length < 2) continue; segs.push({ pts: co.map(ptStr).join(' '), color: COL[rd.state] || DEF }); }
        return segs;
      },
      // 선페치(예열): 후보 진입 시 프레임+타일을 미리 캐시(테마별). fire-and-forget.
      async _prewarmDepartStrip(eventId, rec, dark) {
        if (!this._stripCache) this._stripCache = {};
        const c = this._stripCache[eventId];
        if (c && c.dark === dark && c.frame) return;   // 이미 예열됨
        const frame = await this._departStripFrame(rec, dark);
        if (frame) this._stripCache[eventId] = { frame, dark };
      },
      // 최종 스트립 = 프레임(캐시 재사용) + 세그먼트(항상 최신 교통).
      async _buildDepartMapStrip(eventId, rec, dark) {
        try {
          let frame = null;
          const c = this._stripCache && this._stripCache[eventId];
          if (c && c.dark === dark && c.frame) frame = c.frame;   // 예열된 타일 즉시 재사용
          else { frame = await this._departStripFrame(rec, dark); if (frame) { if (!this._stripCache) this._stripCache = {}; this._stripCache[eventId] = { frame, dark }; } }
          if (!frame) return null;
          const segs = this._departStripSegs(rec, frame, dark);   // 교통색은 발화 시점 최신
          return { S: frame.S, rot: frame.rot, layerLeft: frame.layerLeft, layerTop: frame.layerTop, tiles: frame.tiles, segs, originPin: frame.originPin, destPin: frame.destPin };
        } catch (_) { return null; }
      },

      // 출발 알림 미루기 — 지정 분만큼 재발화 보류 + 상태기록 리셋(이후 재평가).
      _departSnoozeEvent(eventId, min) {
        if (!this._departSnooze) this._departSnooze = {};
        const m = (min === 'start') ? 10 : (parseInt(min, 10) || 10);
        this._departSnooze[eventId] = Date.now() + m * 60000;
        if (this._departed) delete this._departed[eventId];
        this._dismissToast('depart_' + eventId);
      },

      // 발화 — 센터 기록 + (포커스: 인앱 간단형 / 비포커스: OS 커스텀 창 지도형).
      _emitDeparture(e, state, info) {
        const id = 'depart_' + e.id;
        const model = this._departModel(e, state, info);
        this._pushNotif({ id, type: 'reminder', eventId: e.id, accountKey: this._alertKey(e), title: e.title, sub: model.metaLine });
        if (this._inDnd && this._inDnd()) return;   // 방해금지: 센터에만 누적
        if (typeof document !== 'undefined' && document.hasFocus()) {
          this._putToast({ id, eventId: e.id, kind: 'departure', ...model });
        } else {
          this._emitDepartureOS(e, id, model, info);
        }
      },
      // 트래픽 바: 지도 대신 출발→도착 한 줄 바(구간 길이 비율 + 실시간 교통색). 네트워크/타일 불필요.
      _departTrafficBar(rec, dark) {
        const roads = (rec && rec.roadsGeo) || [];
        if (!roads.length) return null;
        const COL = dark ? { 1: '#E85D5D', 2: '#EDB84A', 3: '#EDB84A', 4: '#3DBE72', 6: '#6B7280' } : { 1: '#D64B4B', 2: '#E0A72E', 3: '#E0A72E', 4: '#3AA564', 6: '#6B7280' };
        const DEF = '#9AA0B0';
        const dist = (a, b) => { const dy = (a.lat - b.lat), dx = (a.lng - b.lng) * Math.cos(((a.lat || 0) * Math.PI) / 180); return Math.sqrt(dx * dx + dy * dy); };
        const raw = []; let total = 0;
        for (const rd of roads) { const pts = rd.pts || []; let len = 0; for (let i = 1; i < pts.length; i++) len += dist(pts[i - 1], pts[i]); if (!(len > 0)) len = 1e-6; raw.push({ len, color: COL[rd.state] || DEF }); total += len; }
        if (!(total > 0)) return null;
        const out = []; // 인접 동색 병합 → 바 조각 최소화
        for (const r of raw) { const pct = (r.len / total) * 100; const last = out[out.length - 1]; if (last && last.color === r.color) last.pct += pct; else out.push({ pct, color: r.color }); }
        return out;
      },
      async _emitDepartureOS(e, id, model, info) {
        const bar = this._departTrafficBar(info.rt, this.state.theme === 'dark'); // 지도 대신 트래픽 바(출발→도착)
        const payload = {
          id, eventId: e.id, kind: 'departure', theme: (this.state.theme === 'dark' ? 'dark' : 'light'),
          autoMs: 0, silent: !this.state.alertSound, navUrl: this._departNavUrl(e.id), bar,
          badgeText: model.badgeText, badgeBg: model.badgeBg, isWarn: model.isWarn, accent: model.accent,
          etaText: model.etaText, etaColor: model.etaColor, title: model.title,
          metaLine: model.metaLine, subLine: model.subLine, subColor: model.subColor,
          fromLine: model.fromLine, snoozeLabel: model.snoozeLabel,
        };
        if (window.electronAPI && window.electronAPI.notify) window.electronAPI.notify(payload);
        else this._putToast({ id, eventId: e.id, kind: 'departure', ...model });   // 폴백: 인앱
      },

    });
  }
  global.PlanBCalendarRegisterDepartureHelpers = registerPlanBCalendarDepartureHelpers;
})(window);
