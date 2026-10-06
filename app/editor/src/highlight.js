// 코드 구문 강조(배치 5 §1) — 의존 없는 정규식 토크나이저. 주석·문자열·숫자·키워드
// 4토큰만 — 번들 한도 안에서 흔한 언어의 "읽을 만함"을 노린다. 완전한 파서가 아니다.

// 언어별 규칙 소스 — 캡처 그룹 없이(non-capturing) 정의해야 분류가 어긋나지 않는다.
const RULES = {
  js: {
    com: String.raw`\/\/[^\n]*|\/\*[\s\S]*?\*\/`,
    str: String.raw`"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'|` + '`(?:[^`\\\\]|\\\\.)*`',
    kw: 'const|let|var|function|return|if|else|for|while|class|new|import|export|from|async|await|try|catch|finally|throw|switch|case|break|continue|typeof|instanceof|in|of|do|yield|static|get|set|extends|super|this|delete|void',
  },
  rust: {
    com: String.raw`\/\/[^\n]*|\/\*[\s\S]*?\*\/`,
    str: String.raw`"(?:[^"\\\n]|\\.)*"`,
    kw: 'fn|let|mut|pub|struct|enum|impl|trait|use|mod|match|if|else|for|while|loop|return|self|Self|crate|super|where|async|await|move|ref|const|static|type|dyn|as|in|unsafe',
  },
  py: {
    com: '#[^\\n]*',
    str: '(?:[rRbBfF]{0,2})"""[\\s\\S]*?"""|(?:[rRbBfF]{0,2})\'\'\'[\\s\\S]*?\'\'\'' + '|' + String.raw`"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'`,
    kw: 'def|return|if|elif|else|for|while|class|import|from|as|with|try|except|finally|raise|lambda|yield|pass|break|continue|and|or|not|in|is|global|nonlocal|assert|async|await|del|self',
  },
  bash: {
    com: '#[^\\n]*',
    str: String.raw`"(?:[^"\\\n]|\\.)*"|'[^'\n]*'`,
    kw: 'if|then|else|elif|fi|for|while|do|done|case|esac|function|return|local|export|source|in|echo|cd|exit',
  },
  sql: {
    com: '--[^\\n]*|/\\*[\\s\\S]*?\\*/',
    str: String.raw`'(?:[^'\\]|'\\'')*'`,
    kw: 'SELECT|FROM|WHERE|INSERT|INTO|VALUES|UPDATE|SET|DELETE|CREATE|TABLE|ALTER|DROP|JOIN|LEFT|RIGHT|INNER|OUTER|ON|GROUP|BY|ORDER|HAVING|LIMIT|OFFSET|AND|OR|NOT|NULL|AS|DISTINCT|COUNT|SUM|AVG|MIN|MAX|INDEX|PRIMARY|KEY|FOREIGN|REFERENCES|UNION|EXISTS|CASE|WHEN|THEN|END|WITH|RETURNING',
  },
  json: {
    str: '"(?:[^"\\\\\\n]|\\\\.)*"',
    kw: '\\b(?:true|false|null)\\b',
  },
  css: {
    com: '/\\*[\\s\\S]*?\\*/',
    str: String.raw`"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'`,
    kw: '@media|@import|@keyframes|@font-face|important|from|to',
  },
};

// 별칭 — 흔한 표기만. 모르는 언어는 강조 없이 원문(토큰 없음이 안전).
const ALIAS = {
  javascript: 'js', jsx: 'js', ts: 'js', typescript: 'js', tsx: 'js', mjs: 'js', cjs: 'js',
  rs: 'rust', python: 'py', python3: 'py', py3: 'py', rb: 'py',
  sh: 'bash', shell: 'bash', zsh: 'bash', console: 'bash',
  postgres: 'sql', postgresql: 'sql', mysql: 'sql', sqlite: 'sql',
  json5: 'json', jsonc: 'json',
  scss: 'css', less: 'css',
};

/// ``` 정보 문자열 → 언어 키. 모르면 null. 순수 — 테스트 대상.
export function detectLang(info) {
  const key = String(info || '').trim().toLowerCase().split(/[\s{]/)[0];
  return ALIAS[key] ?? (RULES[key] ? key : null);
}

/// 코드 텍스트 → [from, to, cls] 토큰 목록. cls는 com|str|num|kw. 순수 — 테스트 대상.
export function codeTokens(text, lang) {
  const spec = RULES[lang];
  if (!spec || !text) return [];
  const kinds = [];
  const parts = [];
  if (spec.com) { kinds.push('com'); parts.push(spec.com); }
  if (spec.str) { kinds.push('str'); parts.push(spec.str); }
  kinds.push('num');
  parts.push(String.raw`\b\d+(?:\.\d+)?\b`);
  if (spec.kw) { kinds.push('kw'); parts.push(`\\b(?:${spec.kw})\\b`); }
  const re = new RegExp(parts.map(s => `(${s})`).join('|'), 'g');
  const out = [];
  let m;
  while ((m = re.exec(text))) {
    const gi = m.slice(1).findIndex(g => g !== undefined);
    out.push([m.index, m.index + m[0].length, kinds[gi] ?? 'num']);
  }
  return out;
}
