import { describe, expect, it } from 'vitest';
import { detectLanguage, highlightCodeElement, tokenizeCode, type TokenKind } from './codeHighlight';

describe('detectLanguage', () => {
  it('reads language-* and lang-* classes and canonicalizes aliases', () => {
    const code = document.createElement('code');
    code.className = 'language-rs extra';
    expect(detectLanguage(code)).toBe('rust');
    code.className = 'hljs lang-py';
    expect(detectLanguage(code)).toBe('python');
    code.className = 'language-mermaid';
    expect(detectLanguage(code)).toBe('mermaid');
    code.className = '';
    expect(detectLanguage(code)).toBeNull();
  });
});

describe('tokenizeCode', () => {
  it('preserves the exact source and finds expected token kinds across languages', () => {
    const cases: { language: string; source: string; kinds: TokenKind[] }[] = [
      { language: 'ts', source: 'const n = 42; // note\nconst s = "hi";', kinds: ['kw', 'num', 'com', 'str'] },
      { language: 'rs', source: 'fn main() { let x: i32 = 5; // ok\n}', kinds: ['kw', 'fn', 'num', 'com'] },
      { language: 'py', source: 'def f():\n    # note\n    return "hi"', kinds: ['kw', 'fn', 'com', 'str'] },
      { language: 'json', source: '{"a": 1, "b": true, "c": "x"}', kinds: ['type', 'num', 'kw', 'str'] },
      { language: 'sh', source: 'if [ -f $X ]; then echo 1; else exit 0; fi # done', kinds: ['kw', 'type', 'num', 'com'] },
      { language: 'html', source: '<div class="x">hi</div><!-- c -->', kinds: ['kw', 'type', 'str', 'com'] },
      { language: 'css', source: '.a { color: red; margin: 4px; } /* c */', kinds: ['type', 'num', 'com'] },
      { language: 'sql', source: 'SELECT id FROM users WHERE n = 3; -- c', kinds: ['kw', 'num', 'com'] },
      { language: 'yaml', source: 'name: demo\nenabled: true # c\n', kinds: ['type', 'kw', 'com'] },
    ];

    for (const { language, source, kinds } of cases) {
      const tokens = tokenizeCode(source, language);
      expect(tokens.map((token) => token.value).join(''), language).toBe(source);
      const found = new Set(tokens.map((token) => token.kind));
      for (const kind of kinds) expect(found.has(kind), `${language} missing ${kind}`).toBe(true);
    }
  });

  it('returns a single plain token for unsupported languages and empty source', () => {
    expect(tokenizeCode('raw', 'brainfuck')).toEqual([{ kind: null, value: 'raw' }]);
    expect(tokenizeCode('', 'ts')).toEqual([]);
  });
});

describe('highlightCodeElement', () => {
  it('writes inert textContent token spans and is idempotent', () => {
    const code = document.createElement('code');
    code.className = 'language-html';
    code.textContent = '<script>alert(1)</script>';

    highlightCodeElement(code, 'html');

    expect(code.textContent).toBe('<script>alert(1)</script>');
    expect(code.querySelector('script')).toBeNull();
    expect(code.dataset.rtHighlighted).toBe('1');
    expect(code.querySelector('.rt-tok-kw')?.textContent).toBe('script');

    highlightCodeElement(code, 'html');
    expect(code.querySelectorAll('.rt-tok-kw')).toHaveLength(2);
  });
});
