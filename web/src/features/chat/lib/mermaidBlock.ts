/**
 * Lazy Mermaid preview for fenced `language-mermaid` blocks.
 *
 * `mermaid` is loaded through a dynamic import only when the user opens the
 * diagram view, so the initial chat bundle pays zero bytes for it. Invalid
 * diagrams keep the source view visible and report the parse error inline.
 */

import type mermaid from 'mermaid';
import type { MermaidConfig } from 'mermaid';
import { detectLanguage } from './codeHighlight';

export interface MermaidSetupOptions {
  copy: (text: string) => void;
}

type MermaidApi = typeof mermaid;
type View = 'diagram' | 'source';
type RenderState = 'idle' | 'loading' | 'ready' | 'error';

const MERMAID_CONFIG: MermaidConfig = {
  startOnLoad: false,
  securityLevel: 'strict',
  theme: 'dark',
  themeVariables: {
    background: 'transparent',
    primaryColor: '#2a2145',
    primaryTextColor: '#f3f4f8',
    primaryBorderColor: '#7c5cff',
    lineColor: '#a3a9b8',
  },
};

let loader: Promise<MermaidApi> | null = null;
let diagramCounter = 0;

function loadMermaid(): Promise<MermaidApi> {
  // Dynamic import is required so Mermaid is only fetched when a diagram is opened.
  loader ??= import('mermaid')
    .then((module) => {
      const mermaid = module.default;
      mermaid.initialize(MERMAID_CONFIG);
      return mermaid;
    })
    .catch((error: unknown) => {
      loader = null;
      throw error;
    });
  return loader;
}

async function renderDiagram(container: HTMLElement, source: string): Promise<void> {
  const mermaid = await loadMermaid();
  diagramCounter += 1;
  const { svg } = await mermaid.render(`rt-mermaid-${diagramCounter}`, source);
  if (!container.isConnected) return;
  container.innerHTML = svg;
}

function makeToggleButton(label: string, view: View): HTMLButtonElement {
  const button = document.createElement('button');
  button.type = 'button';
  button.className = 'rt-mermaid-btn';
  button.textContent = label;
  button.dataset.mermaidView = view;
  return button;
}

function setupBlock(pre: HTMLPreElement, source: string, options: MermaidSetupOptions): void {
  const wrapper = document.createElement('div');
  wrapper.className = 'rt-mermaid';
  wrapper.dataset.rtMermaid = '1';

  const bar = document.createElement('div');
  bar.className = 'rt-mermaid-bar';
  const lang = document.createElement('span');
  lang.className = 'rt-code-lang';
  lang.textContent = 'mermaid';
  const toggle = document.createElement('div');
  toggle.className = 'rt-mermaid-toggle';
  toggle.setAttribute('role', 'group');
  toggle.setAttribute('aria-label', 'Mermaid 显示方式');
  const diagramBtn = makeToggleButton('图表', 'diagram');
  const sourceBtn = makeToggleButton('源码', 'source');
  toggle.append(diagramBtn, sourceBtn);
  const copyBtn = document.createElement('button');
  copyBtn.type = 'button';
  copyBtn.className = 'rt-code-copy';
  copyBtn.textContent = '复制';
  copyBtn.setAttribute('aria-label', '复制 Mermaid 源码');
  bar.append(lang, toggle, copyBtn);

  const error = document.createElement('p');
  error.className = 'rt-mermaid-error';
  error.dataset.mermaidError = '1';
  error.setAttribute('role', 'status');
  error.hidden = true;

  const diagram = document.createElement('div');
  diagram.className = 'rt-mermaid-diagram';
  diagram.dataset.mermaidDiagram = '1';
  diagram.hidden = true;

  pre.classList.add('rt-mermaid-source');
  pre.hidden = false;
  pre.dataset.rtMermaid = '1';

  pre.replaceWith(wrapper);
  wrapper.append(bar, error, diagram, pre);

  let view: View = 'source';
  let state: RenderState = 'idle';

  const applyView = (next: View): void => {
    view = next;
    const showDiagram = view === 'diagram';
    pre.hidden = showDiagram;
    diagram.hidden = !showDiagram;
    diagramBtn.setAttribute('aria-pressed', String(view === 'diagram'));
    sourceBtn.setAttribute('aria-pressed', String(view === 'source'));
  };
  applyView('source');

  const render = async (): Promise<void> => {
    if (state === 'loading' || state === 'ready') return;
    state = 'loading';
    error.hidden = true;
    diagram.dataset.state = 'loading';
    diagram.textContent = '正在渲染图表…';
    applyView('diagram');
    try {
      await renderDiagram(diagram, source);
      state = 'ready';
      diagram.dataset.state = 'ready';
    } catch (cause) {
      state = 'error';
      diagram.dataset.state = 'error';
      diagram.replaceChildren();
      if (!wrapper.isConnected) return;
      const reason = cause instanceof Error ? cause.message : String(cause);
      error.textContent = `图表语法错误，已显示源码：${reason}`;
      error.hidden = false;
      applyView('source');
    }
  };

  diagramBtn.addEventListener('click', () => {
    if (state === 'ready' || state === 'loading') {
      applyView('diagram');
      return;
    }
    if (state === 'error') state = 'idle';
    void render();
  });
  sourceBtn.addEventListener('click', () => applyView('source'));
  copyBtn.addEventListener('click', () => {
    options.copy(source);
    copyBtn.textContent = '已复制';
    window.setTimeout(() => {
      if (copyBtn.isConnected) copyBtn.textContent = '复制';
    }, 1500);
  });
}

/** Enhances every uninitialized Mermaid fenced block under `root`. */
export function enhanceMermaidBlocks(root: HTMLElement, options: MermaidSetupOptions): void {
  const blocks = root.querySelectorAll<HTMLPreElement>('pre:not([data-render="html"])');
  for (const pre of blocks) {
    if (pre.dataset.rtMermaid === '1') continue;
    const code = pre.querySelector('code');
    if (!code || detectLanguage(code) !== 'mermaid') continue;
    setupBlock(pre, code.textContent ?? '', options);
  }
}
