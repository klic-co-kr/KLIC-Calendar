// 완성 후보 문맥 — 커서 앞 텍스트에서 트리거([[제목·#태그·/메뉴)를 찾고 후보를 고른다(순수).
// 팝업 그리기·키 입력은 index.js 몫. 문법 트리를 안 보므로 코드 펜스 안에서도 뜬다 —
// 제안은 삽입할 뿐이고 Enter로 고르기 전까지 본문이 안 바뀐다.
import { formatDateKo } from './dates.js';

// [[ 뒤 커서 — 여는 괄호 위치와 입력 중 제목. 닫는 ]]가 이미 있으면(그 앞까지) 여전히 트리거다.
export function wikiCompleteContext(doc, pos) {
  const lineStart = doc.lastIndexOf('\n', pos - 1) + 1;
  const before = doc.slice(lineStart, pos);
  const m = before.match(/\[\[([^\[\]\n]*)$/);
  if (!m) return null;
  return { from: pos - m[1].length, query: m[1] };
}

// # 뒤 커서 — 줄 시작 또는 공백 뒤, # 다음에 공백·# 아닌 글자가 있을 때만.
// '# 제목'(ATX 제목)·'##' 수준은 공백·#이 나오므로 걸러진다. #만 입력(질의 없음)은 제안할 게
// 없어 트리거가 아니다.
export function tagCompleteContext(doc, pos) {
  const lineStart = doc.lastIndexOf('\n', pos - 1) + 1;
  const before = doc.slice(lineStart, pos);
  const m = before.match(/(^|\s)#([^\s#]+)$/);
  if (!m) return null;
  return { from: pos - m[2].length, query: m[2] };
}

// 후보 필터 — 대소문자 무시 부분일치, 앞머리 일치가 포함 일치보다 앞. 정확히 같으면 제안 불필요.
export function filterCandidates(list, query, limit = 8) {
  const q = query.toLowerCase();
  const starts = [], includes = [];
  for (const item of list) {
    if (!item) continue;
    const low = item.toLowerCase();
    if (low === q) continue;
    if (low.startsWith(q)) starts.push(item);
    else if (q && low.includes(q)) includes.push(item);
  }
  return starts.concat(includes).slice(0, limit);
}

// 완성 적용 — [from, 커서)를 후보로 바꾼다. 바로 뒤에 close(]])가 이미 있으면 보태지 않고
// 커서는 그 앞, 없으면 보태서 커서는 그 뒤.
export function applyCompletion(state, from, insert, close = '') {
  const head = state.selection.main.head;
  const has = close && state.sliceDoc(head, head + close.length) === close;
  const tail = has ? '' : close;
  return {
    changes: { from, to: head, insert: insert + tail },
    selection: { anchor: from + insert.length + tail.length },
  };
}

// 슬래시 메뉴 — 줄이 공백뿐일 때 / 뒤 커서. from은 슬래시 자리(삽입 때 /까지 치환).
export function slashContext(doc, pos) {
  const lineStart = doc.lastIndexOf('\n', pos - 1) + 1;
  const before = doc.slice(lineStart, pos);
  const m = before.match(/^( *)\/(\S*)$/);
  if (!m) return null;
  return { from: pos - m[2].length - 1, query: m[2], indent: m[1] };
}

// 슬래시 항목 — (라벨, 넣을 텍스트, 커서 자리). at을 빼면 텍스트 끝.
// 오늘 날짜는 모듈을 읽는 시각에 얼면 안 되므로(date: true) 고를 때 계산한다.
export const SLASH_ITEMS = [
  { label: '제목 1', text: '# ', at: 2 },
  { label: '제목 2', text: '## ', at: 3 },
  { label: '제목 3', text: '### ', at: 4 },
  { label: '글머리 목록', text: '- ', at: 2 },
  { label: '번호 목록', text: '1. ', at: 3 },
  { label: '체크리스트', text: '- [ ] ', at: 6 },
  { label: '인용', text: '> ', at: 2 },
  { label: '코드 블록', text: '```\n```', at: 4 },
  { label: '콜아웃', text: '> [!note] ', at: 10 },
  { label: '표', text: '| 항목 | 내용 |\n| --- | --- |\n|  |  |' },
  { label: '각주', text: '[^1] ', at: 4 },
  { label: '오늘 날짜', date: true },
];

export function slashItems(query) {
  const q = query.toLowerCase();
  return SLASH_ITEMS
    .filter(it => it.label.toLowerCase().includes(q))
    .map(it => (it.date ? { label: it.label, text: formatDateKo(new Date()) } : it))
    .slice(0, 12);
}

// 템플릿 삽입 — [from, 커서)를 템플릿으로 바꾸고 커서는 at(기본 텍스트 끝).
export function applyTemplate(state, from, text, at) {
  const head = state.selection.main.head;
  const anchor = from + (typeof at === 'number' ? Math.max(0, Math.min(at, text.length)) : text.length);
  return { changes: { from, to: head, insert: text }, selection: { anchor } };
}
