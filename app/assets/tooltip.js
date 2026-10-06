// 전역 툴팁 — 웹뷰(WKWebView)는 `title` 속성 말풍선을 띄우지 않아, 아이콘 버튼이 무엇인지 알 수 없었다.
// 이벤트 위임으로 [title]·[aria-label](아이콘만 있는 버튼) 위에 0.35초 머물면 말풍선을 보인다.
(() => {
  if (window.__appTip) return;
  window.__appTip = true;
  let tip = null, timer = 0, cur = null, saved = null;

  const hide = () => {
    clearTimeout(timer);
    if (tip) { tip.remove(); tip = null; }
    if (cur && saved !== null) { try { cur.setAttribute('title', saved); } catch (_) {} }
    cur = null; saved = null;
  };

  const textOf = el => {
    const t = el.getAttribute('title');
    if (t && t.trim()) return { text: t.trim(), fromTitle: true };
    // 글자 없이 아이콘만 있는 버튼은 aria-label을 설명으로 쓴다.
    if (el.matches('button, [role="button"]') && !el.textContent.trim()) {
      const a = el.getAttribute('aria-label');
      if (a && a.trim()) return { text: a.trim(), fromTitle: false };
    }
    return null;
  };

  const show = (el, text) => {
    tip = document.createElement('div');
    tip.className = 'app-tip';
    tip.setAttribute('role', 'tooltip');
    tip.textContent = text;
    document.body.appendChild(tip);
    const r = el.getBoundingClientRect(), t = tip.getBoundingClientRect();
    const vw = document.documentElement.clientWidth, vh = document.documentElement.clientHeight;
    let left = Math.min(Math.max(8, r.left + r.width / 2 - t.width / 2), vw - t.width - 8);
    let top = r.bottom + 8;
    if (top + t.height > vh - 8) top = Math.max(8, r.top - t.height - 8);
    tip.style.left = left + 'px';
    tip.style.top = top + 'px';
  };

  document.addEventListener('mouseover', e => {
    const el = e.target instanceof Element ? e.target.closest('[title], button[aria-label], [role="button"][aria-label]') : null;
    if (el === cur) return;
    hide();
    if (!el || el.disabled && !el.getAttribute('title')) return;
    const info = textOf(el);
    if (!info) return;
    cur = el;
    if (info.fromTitle) { saved = el.getAttribute('title'); el.removeAttribute('title'); } // 기본 말풍선·중복 방지
    timer = setTimeout(() => { if (cur === el && el.isConnected) show(el, info.text); }, 350);
  }, true);
  document.addEventListener('mouseout', e => {
    if (cur && !(e.relatedTarget instanceof Node && cur.contains(e.relatedTarget))) hide();
  }, true);
  ['mousedown', 'keydown', 'wheel', 'scroll', 'blur'].forEach(ev => window.addEventListener(ev, hide, true));

  // 보기 모드 코드 복사 — 렌더된 HTML의 .ne-copy 버튼 위임 처리(innerHTML이라 리스너 못 붙임).
  document.addEventListener('click', e => {
    const btn = e.target instanceof Element ? e.target.closest('.ne-copy') : null;
    if (!btn) return;
    const box = btn.closest('.ne-codebox');
    const code = box ? box.querySelector('pre') : null;
    if (!code) return;
    const done = () => { btn.classList.add('ok'); setTimeout(() => btn.classList.remove('ok'), 900); };
    const text = code.textContent || '';
    const fallback = () => {
      const ta = document.createElement('textarea');
      ta.value = text; ta.style.position = 'fixed'; ta.style.opacity = '0';
      document.body.appendChild(ta); ta.select();
      try { document.execCommand('copy'); done(); } catch { }
      ta.remove();
    };
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(done, fallback);
    } else fallback();
  });
})();
