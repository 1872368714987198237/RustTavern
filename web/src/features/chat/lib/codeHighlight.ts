/**
 * Lightweight, dependency-free syntax tokenizer for fenced code blocks.
 * Tokenization is pure; DOM output only ever uses `textContent` on spans,
 * never raw HTML, so backend-rendered code stays inert.
 */

export type TokenKind = 'kw' | 'str' | 'num' | 'com' | 'type' | 'fn' | 'op';

export interface CodeToken {
  kind: TokenKind | null;
  value: string;
}

interface Rule {
  kind: TokenKind;
  source: string;
}

interface LanguageSpec {
  rules: readonly Rule[];
  flags: string;
}

const LANGUAGE_ALIASES: Record<string, string> = {
  ts: 'ts', typescript: 'ts', tsx: 'tsx', js: 'js', javascript: 'js', mjs: 'js', cjs: 'js', jsx: 'jsx',
  rust: 'rust', rs: 'rust', python: 'python', py: 'python', json: 'json', bash: 'bash', sh: 'bash',
  shell: 'bash', zsh: 'bash', html: 'html', xml: 'html', svg: 'html', css: 'css', scss: 'css', sql: 'sql',
  yaml: 'yaml', yml: 'yaml', mermaid: 'mermaid',
};

const DQ = String.raw`"(?:[^"\\\n]|\\.)*"`;
const SQ = String.raw`'(?:[^'\\\n]|\\.)*'`;
const BT = String.raw`\x60(?:[^\x60\\]|\\[\s\S])*\x60`;
const NUMBER = String.raw`\b(?:0[xX][0-9a-fA-F]+|0[bB][01]+|\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)\b`;

const JS_RULES: readonly Rule[] = [
  { kind: 'com', source: String.raw`\/\/[^\n]*|\/\*[\s\S]*?\*\/` },
  { kind: 'str', source: `${BT}|${DQ}|${SQ}` },
  { kind: 'num', source: NUMBER },
  { kind: 'kw', source: String.raw`\b(?:abstract|as|async|await|break|case|catch|class|const|continue|debugger|default|delete|do|else|enum|export|extends|finally|for|from|function|get|if|implements|import|in|instanceof|interface|let|new|of|package|private|protected|public|readonly|return|satisfies|set|static|super|switch|this|throw|try|type|typeof|var|void|while|with|yield)\b` },
  { kind: 'kw', source: String.raw`\b(?:true|false|null|undefined|NaN|Infinity)\b` },
  { kind: 'type', source: String.raw`\b(?:any|string|number|boolean|unknown|never|object|symbol|bigint)\b|\b[A-Z][A-Za-z0-9_]*\b` },
  { kind: 'fn', source: String.raw`\b[A-Za-z_$][\w$]*(?=\s*\()` },
  { kind: 'op', source: String.raw`=>|\.\.\.|[+\-*/%=<>!&|^~?:]+` },
];

const RUST_RULES: readonly Rule[] = [
  { kind: 'com', source: String.raw`\/\/[^\n]*|\/\*[\s\S]*?\*\/` },
  { kind: 'str', source: `${DQ}|${String.raw`\x27(?:[^\x27\\\n]|\\.)\x27`}` },
  { kind: 'num', source: NUMBER },
  { kind: 'kw', source: String.raw`\b(?:as|async|await|break|const|continue|crate|dyn|else|enum|extern|fn|for|if|impl|in|let|loop|match|mod|move|mut|pub|ref|return|self|Self|static|struct|super|trait|type|unsafe|use|where|while)\b` },
  { kind: 'kw', source: String.raw`\b(?:true|false|Some|None|Ok|Err)\b` },
  { kind: 'type', source: String.raw`\b[A-Z][A-Za-z0-9_]*\b` },
  { kind: 'fn', source: String.raw`\b[a-z_][a-z0-9_]*(?=\s*\()` },
  { kind: 'op', source: String.raw`->|=>|::|[+\-*/%=<>!&|^~?:]+` },
];

const PYTHON_RULES: readonly Rule[] = [
  { kind: 'com', source: String.raw`#[^\n]*` },
  { kind: 'str', source: String.raw`"""[\s\S]*?"""|'''[\s\S]*?'''|[rRbBuUfF]{0,2}(?:"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*')` },
  { kind: 'num', source: NUMBER },
  { kind: 'kw', source: String.raw`\b(?:and|as|assert|async|await|break|class|continue|def|del|elif|else|except|finally|for|from|global|if|import|in|is|lambda|nonlocal|not|or|pass|raise|return|try|while|with|yield)\b` },
  { kind: 'kw', source: String.raw`\b(?:True|False|None)\b` },
  { kind: 'type', source: String.raw`\b[A-Z][A-Za-z0-9_]*\b` },
  { kind: 'fn', source: String.raw`\b[A-Za-z_]\w*(?=\s*\()` },
  { kind: 'op', source: String.raw`[+\-*/%=<>!&|^~:@]+` },
];

const JSON_RULES: readonly Rule[] = [
  { kind: 'type', source: String.raw`"(?:[^"\\\n]|\\.)*"(?=\s*:)` },
  { kind: 'str', source: DQ },
  { kind: 'num', source: NUMBER },
  { kind: 'kw', source: String.raw`\b(?:true|false|null)\b` },
  { kind: 'op', source: String.raw`[{}\[\],:]` },
];

const BASH_RULES: readonly Rule[] = [
  { kind: 'com', source: String.raw`#[^\n]*` },
  { kind: 'str', source: `${DQ}|${SQ}` },
  { kind: 'type', source: String.raw`\$\{[A-Za-z_]\w*\}|\$[A-Za-z_]\w*|\$\d` },
  { kind: 'num', source: NUMBER },
  { kind: 'kw', source: String.raw`\b(?:if|then|else|elif|fi|for|while|until|do|done|case|esac|in|function|return|export|local|readonly|declare|source|alias|unset|set|echo|cd|exit|shift)\b` },
  { kind: 'fn', source: String.raw`\b[A-Za-z_][\w-]*(?=\s*\(\))` },
  { kind: 'op', source: String.raw`&&|\|\||[|&;<>]|[=!]=` },
];

const HTML_RULES: readonly Rule[] = [
  { kind: 'com', source: String.raw`<!--[\s\S]*?-->` },
  { kind: 'kw', source: String.raw`<!DOCTYPE[^>]*>|(?<=<\/?)[A-Za-z][\w:-]*` },
  { kind: 'type', source: String.raw`\b[A-Za-z_:][\w:.-]*(?=\s*=)` },
  { kind: 'str', source: `${DQ}|${SQ}` },
  { kind: 'num', source: String.raw`&[A-Za-z#0-9]+;` },
  { kind: 'op', source: String.raw`<\/|>|/|=` },
];

const CSS_RULES: readonly Rule[] = [
  { kind: 'com', source: String.raw`\/\*[\s\S]*?\*\/` },
  { kind: 'str', source: `${DQ}|${SQ}` },
  { kind: 'kw', source: String.raw`@[a-zA-Z-]+|::[a-zA-Z-]+|:(?:hover|focus|active|visited|first-child|last-child|before|after|not|root|disabled|checked)\b` },
  { kind: 'num', source: String.raw`#[0-9a-fA-F]{3,8}\b|\b-?\d*\.?\d+(?:px|rem|em|%|s|ms|vh|vw|vmin|vmax|deg|fr)?\b` },
  { kind: 'type', source: String.raw`[a-zA-Z-]+(?=\s*:)` },
  { kind: 'fn', source: String.raw`[a-zA-Z-]+(?=\()` },
  { kind: 'op', source: String.raw`[>+~*]|[{};]` },
];

const SQL_RULES: readonly Rule[] = [
  { kind: 'com', source: String.raw`--[^\n]*|\/\*[\s\S]*?\*\/` },
  { kind: 'str', source: String.raw`'(?:[^']|'')*'|"(?:[^"]|"")*"` },
  { kind: 'num', source: NUMBER },
  { kind: 'kw', source: String.raw`\b(?:SELECT|FROM|WHERE|INSERT|INTO|VALUES|UPDATE|SET|DELETE|CREATE|TABLE|ALTER|DROP|JOIN|LEFT|RIGHT|INNER|OUTER|ON|GROUP|BY|ORDER|LIMIT|OFFSET|AS|AND|OR|NOT|NULL|IS|IN|LIKE|BETWEEN|HAVING|DISTINCT|UNION|ALL|CASE|WHEN|THEN|ELSE|END|PRIMARY|KEY|FOREIGN|REFERENCES|INDEX|VIEW|WITH|RETURNING|EXISTS|DEFAULT|CONSTRAINT|ASC|DESC)\b` },
  { kind: 'fn', source: String.raw`\b[A-Za-z_]\w*(?=\s*\()` },
  { kind: 'op', source: String.raw`<>|!=|<=|>=|[=<>+\-*/%]` },
];

const YAML_RULES: readonly Rule[] = [
  { kind: 'com', source: String.raw`#[^\n]*` },
  { kind: 'type', source: String.raw`\b[A-Za-z_][\w.-]*(?=\s*:)` },
  { kind: 'str', source: `${DQ}|${SQ}` },
  { kind: 'kw', source: String.raw`\b(?:true|false|null|yes|no|on|off)\b|---|\.\.\.` },
  { kind: 'num', source: NUMBER },
  { kind: 'fn', source: String.raw`[&*][A-Za-z0-9_-]+` },
  { kind: 'op', source: String.raw`[\[\]{},|>]` },
];

const SPECS: Record<string, LanguageSpec> = {
  ts: { rules: JS_RULES, flags: 'gm' }, tsx: { rules: JS_RULES, flags: 'gm' },
  js: { rules: JS_RULES, flags: 'gm' }, jsx: { rules: JS_RULES, flags: 'gm' },
  rust: { rules: RUST_RULES, flags: 'gm' }, python: { rules: PYTHON_RULES, flags: 'gm' },
  json: { rules: JSON_RULES, flags: 'gm' }, bash: { rules: BASH_RULES, flags: 'gm' },
  html: { rules: HTML_RULES, flags: 'gm' }, css: { rules: CSS_RULES, flags: 'gm' },
  sql: { rules: SQL_RULES, flags: 'gmi' }, yaml: { rules: YAML_RULES, flags: 'gm' },
};

const compiled = new Map<string, { re: RegExp; kinds: TokenKind[] }>();

function compile(language: string): { re: RegExp; kinds: TokenKind[] } | null {
  const cached = compiled.get(language);
  if (cached) return cached;
  const spec = SPECS[language];
  if (!spec) return null;
  const entry = {
    re: new RegExp(spec.rules.map((rule) => `(${rule.source})`).join('|'), spec.flags),
    kinds: spec.rules.map((rule) => rule.kind),
  };
  compiled.set(language, entry);
  return entry;
}

/** Canonicalizes a language label or alias; unknown labels stay lowercased. */
export function canonicalLanguage(raw: string | null | undefined): string | null {
  const value = (raw ?? '').trim().toLowerCase();
  if (!value) return null;
  return LANGUAGE_ALIASES[value] ?? value;
}

/** Reads `language-*` / `lang-*` from a `<code>` element's classes. */
export function detectLanguage(code: HTMLElement): string | null {
  for (const token of code.className.split(/\s+/)) {
    const match = /^(?:language|lang)-(.+)$/.exec(token);
    if (match?.[1]) return canonicalLanguage(match[1]);
  }
  return null;
}

/** Splits source into typed tokens whose concatenated values equal `source`. */
export function tokenizeCode(source: string, language: string | null): CodeToken[] {
  if (!source) return [];
  const canonical = canonicalLanguage(language);
  const entry = canonical ? compile(canonical) : null;
  if (!entry) return [{ kind: null, value: source }];

  const { re, kinds } = entry;
  re.lastIndex = 0;
  const tokens: CodeToken[] = [];
  let cursor = 0;
  let match: RegExpExecArray | null;
  while ((match = re.exec(source)) !== null) {
    if (match[0].length === 0) {
      re.lastIndex += 1;
      continue;
    }
    if (match.index > cursor) tokens.push({ kind: null, value: source.slice(cursor, match.index) });
    let kind: TokenKind | null = null;
    for (let group = 0; group < kinds.length; group += 1) {
      if (match[group + 1] !== undefined) {
        kind = kinds[group] ?? null;
        break;
      }
    }
    tokens.push({ kind, value: match[0] });
    cursor = match.index + match[0].length;
  }
  if (cursor < source.length) tokens.push({ kind: null, value: source.slice(cursor) });
  return tokens;
}

/** Replaces a `<code>` element's children with inert token spans (idempotent). */
export function highlightCodeElement(code: HTMLElement, language: string | null): void {
  if (code.dataset.rtHighlighted === '1') return;
  const fragment = document.createDocumentFragment();
  for (const token of tokenizeCode(code.textContent ?? '', language)) {
    if (!token.kind) {
      fragment.append(document.createTextNode(token.value));
      continue;
    }
    const span = document.createElement('span');
    span.className = `rt-tok-${token.kind}`;
    span.textContent = token.value;
    fragment.append(span);
  }
  code.replaceChildren(fragment);
  code.dataset.rtHighlighted = '1';
}
