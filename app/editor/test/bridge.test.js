import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';

// jsdom은 devDependency가 아니다(--no-save로만 설치). 없으면 이 브리지 테스트는 건너뛴다.
const require = createRequire(import.meta.url);
let JSDOM = null;
try { JSDOM = require('jsdom').JSDOM; } catch { }

test('mount은 ready를 보내고, 줄바꿈 걸친 이미지 문서도 열리며, 생성 실패 시 error를 보낸다', { skip: JSDOM ? false : 'jsdom 미설치(npm install --no-save jsdom)' }, async () => {
  const dom = new JSDOM('<div id="e"></div><div id="e2"></div><div id="e3"></div>', { pretendToBeVisual: true });
  const w = dom.window;
  globalThis.window = w;
  globalThis.document = w.document;
  globalThis.Range = w.Range;
  globalThis.FileReader = w.FileReader;
  globalThis.MutationObserver = w.MutationObserver;
  globalThis.ResizeObserver = w.ResizeObserver;
  globalThis.IntersectionObserver = w.IntersectionObserver;
  globalThis.Window = w.Window;
  globalThis.getComputedStyle = w.getComputedStyle.bind(w);
  for (const k of ['InputEvent', 'KeyboardEvent', 'MouseEvent', 'CompositionEvent', 'ClipboardEvent', 'DragEvent', 'TouchEvent', 'CompositionEvent']) {
    if (w[k]) globalThis[k] = w[k];
  }
  globalThis.requestAnimationFrame = () => 1; // change 타이밍은 이 테스트 대상 아님
  globalThis.cancelAnimationFrame = () => { };
  if (w.Range && w.Range.prototype) {
    w.Range.prototype.getClientRects = () => [];
    w.Range.prototype.getBoundingClientRect = () => ({ left: 0, right: 0, top: 0, bottom: 0, width: 0, height: 0 });
  }

  await import('../src/index.js'); // 부수효과: window.NoteEditor 설정
  const NE = w.NoteEditor;
  assert.ok(NE && NE.mount, 'window.NoteEditor 노출');

  const msgs = [];
  NE.mount(document.getElementById('e'), 'k1', '# a\n- [ ] b', m => msgs.push(m));
  assert.ok(msgs.some(m => m.type === 'ready'), 'ready 전송, 받음: ' + JSON.stringify(msgs));

  // 이전엔 Decoration 검증 RangeError로 mount 자체가 죽던 문서 — 이제 열리고 원문이 보인다.
  NE.mount(document.getElementById('e2'), 'k2', '첫줄\n\n![a\nb](/attachments/x.png)\n끝', m => msgs.push(m));
  const text = document.getElementById('e2').querySelector('.cm-content').textContent;
  assert.ok(text.includes('![a'), '여러 줄 이미지 원문 유지: ' + JSON.stringify(text));
  assert.ok(text.includes('/attachments/x.png'), '경로도 원문 유지');

  // 뷰 생성이 예외로 죽으면(체크박스 위젯 DOM 생성 실패) error 메시지를 보낸다(등록 안 됨 → command는 무해).
  const origCreate = document.createElement.bind(document);
  document.createElement = tag => { if (tag === 'input') throw new Error('boom-input'); return origCreate(tag); };
  try {
    assert.throws(() => NE.mount(document.getElementById('e3'), 'bad', '머리\n- [ ] a\n끝', m => msgs.push(m)), /boom-input/);
  } finally {
    document.createElement = origCreate;
  }
  assert.ok(msgs.some(m => m.type === 'error'), 'error 전송, 받음: ' + JSON.stringify(msgs));
  assert.doesNotThrow(() => NE.command('bad', { type: 'insert', text: 'x' }), '없는 키 command는 no-op');
});
