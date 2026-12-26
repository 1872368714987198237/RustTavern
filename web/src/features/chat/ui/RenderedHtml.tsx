import { useEffect, useRef } from 'react';
import { detectLanguage, highlightCodeElement } from '../lib/codeHighlight';
import { copyText, markCopied } from '../lib/copyText';
import { enhanceMermaidBlocks } from '../lib/mermaidBlock';

const MATH_OPTIONS = {
  delimiters: [
    { left: '$$', right: '$$', display: true },
    { left: '\\[', right: '\\]', display: true },
    { left: '\\(', right: '\\)', display: false },
    { left: '$', right: '$', display: false },
  ],
  ignoredTags: ['script', 'noscript', 'style', 'textarea', 'pre', 'code', 'option', 'svg'],
  throwOnError: false,
} as const;

type IdleWindow = Window & {
  requestIdleCallback?: (callback: () => void) => number;
  cancelIdleCallback?: (handle: number) => void;
};

function createCodeHeader(language: string | null): HTMLDivElement {
  const header = document.createElement('div');
  header.className = 'rt-code-head';
  const label = document.createElement('span');
  label.className = 'rt-code-lang';
  label.textContent = language ?? '代码';
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'rt-code-copy';
  button.dataset.codeCopy = '1';
  button.textContent = '复制';
  button.setAttribute('aria-label', '复制代码');
  header.append(label, button);
  return header;
}

function enhanceCodeBlock(pre: HTMLPreElement): void {
  if (pre.dataset.rtEnhanced === '1' || pre.dataset.rtMermaid === '1') return;
  const code = pre.querySelector('code');
  const language = code ? detectLanguage(code) : null;
  if (language === 'mermaid') return;

  pre.dataset.rtEnhanced = '1';
  const wrapper = document.createElement('div');
  wrapper.className = 'rt-code-block';
  wrapper.dataset.codeBlock = '1';
  pre.replaceWith(wrapper);
  wrapper.append(createCodeHeader(language), pre);
  if (code) highlightCodeElement(code, language);
  pre.dataset.rtHighlighted = '1';
}

function handleCodeCopyClick(event: MouseEvent): void {
  const target = event.target;
  if (!(target instanceof Element)) return;
  const button = target.closest<HTMLElement>('button[data-code-copy]');
  if (!button) return;
  const host = button.closest('[data-code-block]') ?? button.closest('pre');
  const text = host?.querySelector('code')?.textContent ?? '';
  if (!text) return;
  copyText(text);
  markCopied(button);
}

/** Backend-rendered HTML with highlighted code, lazy Mermaid, copy and KaTeX math. */
export function RenderedHtml({ html, className }: { html: string; className?: string }) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const root = ref.current;
    if (!root) return;

    const blocks = root.querySelectorAll<HTMLPreElement>('pre:not([data-render="html"])');
    for (const pre of blocks) enhanceCodeBlock(pre);
    enhanceMermaidBlocks(root, { copy: copyText });

    root.addEventListener('click', handleCodeCopyClick);

    let cancelled = false;
    const renderMath = (): void => {
      // KaTeX is optional and code-split; math never blocks the first paint or streaming.
      void import('../lib/katex')
        .then(({ renderMathInElement }) => {
          if (!cancelled && root.isConnected) renderMathInElement(root, MATH_OPTIONS);
        })
        .catch(() => undefined);
    };
    const idle = window as IdleWindow;
    let cancel: () => void;
    if (typeof idle.requestIdleCallback === 'function') {
      const handle = idle.requestIdleCallback(renderMath);
      cancel = () => idle.cancelIdleCallback?.(handle);
    } else {
      const handle = window.setTimeout(renderMath, 0);
      cancel = () => window.clearTimeout(handle);
    }

    return () => {
      cancelled = true;
      root.removeEventListener('click', handleCodeCopyClick);
      cancel();
    };
  }, [html]);

  return <div ref={ref} className={className} dangerouslySetInnerHTML={{ __html: html }} />;
}
