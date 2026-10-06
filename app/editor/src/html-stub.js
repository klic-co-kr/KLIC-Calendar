// 번들 전용 대체 모듈: @codemirror/lang-markdown이 무조건 import하는 @codemirror/lang-html(+css·javascript, 약 170KB)을
// 빌드에서 alias로 이 스텁으로 바꾼다(300KB 한도). 마크다운 안의 HTML 블록은 중첩 파싱 없이 HTMLBlock 노드로만 남고,
// 라이브 프리뷰는 어차피 그 줄을 고정폭 원문으로 보여준다(preview.js LINE_BLOCKS).
export const html = () => ({ language: { parser: undefined }, support: [] });
export const htmlCompletionSource = () => null;
