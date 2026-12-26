import { useEffect, useRef } from 'react';

const COPY_BUTTON_STYLE =
  'position:absolute;top:0.4rem;right:0.4rem;padding:0.1rem 0.45rem;border:1px solid var(--color-line);border-radius:0.45rem;background:rgb(11 12 16 / 75%);color:var(--color-fg-muted);font-size:0.6875rem;line-height:1.5;cursor:pointer;';

const MATH_OPTIONS = {
  delimiters: [
    { left: '$$', right: '$$', display: true },
    { left: '\\[...\\]', right: '\\]', display: true },
    { left: '\\(', right: '\\)', display: false },
    { left: '$', right: '$', display: false },
  ],
  ignoredTags: ['script', 'noscript', 'style', 'textarea', 'pre', 'code', 'option'],
  throwOnError: false,
} as const;

function copyText(text: string): void {
  const clipboard = typeof navigator !== 'undefined' ? navigator.clipboard : undefined;
  if (clipboard?.writeText) {
    void clipboard.writeText(text).catch(() => copyFallback(text));
    return;
  }
  copyFallback(text);
}

function copyFallback(text: string): void {
  if (typeof document === 'undefined') return;
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.opacity = '0';
  document.body.appendChild(area);
  area.select();
  try {
    if (typeof document.execCommand === 'function') document.execCommand('copy');
  } finally {
    area.remove();
  }
}

type IdleWindow = Window & {
  requestIdleCallback?: (callback: () => void) => number;
  cancelIdleCallback?: (handle: number) => void;
};

/** Backend-rendered HTML with one-click code copy and idle-time KaTeX math. */
export function RenderedHtml({ html, className }: { html: string; className?: string }) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const root = ref.current;
    if (!root) return;
    const blocks = root.querySelectorAll<HTMLPreElement>('pre:not([data-render="html"])');
    for (const pre of blocks) {
      if (pre.querySelector('button[data-code-copy]')) continue;
      pre.style.position = 'relative';
      const button = document.createElement('button');
      button.type = 'button';
      button.dataset.codeCopy = '1';
      button.textContent = '复制';
      button.setAttribute('aria-label', '复制代码');
      button.style.cssText = COPY_BUTTON_STYLE;
      pre.appendChild(button);
    }

    const handleClick = (event: MouseEvent): void => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      const button = target.closest('button[data-code-copy]');
      if (!button) return;
      const code = button.closest('pre')?.querySelector('code');
      const text = code?.textContent ?? '';
      if (!text) return;
      copyText(text);
      button.textContent = '已复制';
      window.setTimeout(() => {
        if (button.isConnected) button.textContent = '复制';
      }, 1500);
    };
    root.addEventListener('click', handleClick);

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
      root.removeEventListener('click', handleClick);
      cancel();
    };
  }, [html]);

  return <div ref={ref} className={className} dangerouslySetInnerHTML={{ __html: html }} />;
}
