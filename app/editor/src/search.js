// 찾기·바꾸기 패널 한국어 구절 — @codemirror/search가 EditorState.phrases로 참조한다.
// 키는 라이브러리가 쓰는 영어 기본 문자열 그대로(search.js 소스의 phrases 참조).
export const koPhrases = {
  Find: '찾기',
  Replace: '바꾸기',
  next: '다음',
  previous: '이전',
  all: '모두',
  close: '닫기',
  'replace all': '모두 바꾸기',
  'match case': '대소문자 구분',
  regexp: '정규식',
  'by word': '단어 단위',
  'current match': '현재 일치',
  'replaced $ matches': '$개를 바꿨습니다',
  'replaced match on line $': '$번 줄의 일치를 바꿨습니다',
  'on line': '줄',
};
