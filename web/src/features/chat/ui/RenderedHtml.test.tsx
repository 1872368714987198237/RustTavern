import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { RenderedHtml } from './RenderedHtml';

const mermaidMocks = vi.hoisted(() => ({
  initialize: vi.fn<(config: unknown) => void>(),
  render: vi.fn<(id: string, source: string) => Promise<{ svg: string }>>(async () => ({
    svg: '<svg data-testid="mermaid-svg" viewBox="0 0 10 10"></svg>',
  })),
}));

vi.mock('mermaid', () => ({ default: mermaidMocks }));

describe('RenderedHtml', () => {
  it('renders KaTeX math in non-code text without touching code blocks', async () => {
    const { container } = render(
      <RenderedHtml html="<p>Formula $E=mc^2$</p><pre><code>$not_math$</code></pre>" />,
    );

    await waitFor(() => expect(container.querySelector('.katex')).not.toBeNull());
    expect(container.querySelector('pre code')?.textContent).toBe('$not_math$');
    expect(container.querySelector('pre code .katex')).toBeNull();
    expect(container.querySelector('button[data-code-copy]')).not.toBeNull();
  });

  it('renders both \\[...\\] and $$...$$ display math delimiters', async () => {
    const { container } = render(<RenderedHtml html={'<p>\\[x^2\\]</p><p>$$y^2$$</p>'} />);

    await waitFor(() => expect(container.querySelectorAll('.katex-display')).toHaveLength(2));
  });

  it('highlights fenced code blocks with a language bar and copy button', () => {
    const { container } = render(
      <RenderedHtml html={'<pre><code class="language-ts">const n = 42; // note</code></pre>'} />,
    );

    const block = container.querySelector('[data-code-block]');
    expect(block?.querySelector('.rt-code-lang')?.textContent).toBe('ts');
    expect(block?.querySelector('button[data-code-copy]')).not.toBeNull();
    expect(block?.querySelector('code .rt-tok-kw')?.textContent).toBe('const');
    expect(block?.querySelector('code .rt-tok-num')?.textContent).toBe('42');
    expect(block?.querySelector('code .rt-tok-com')?.textContent).toBe('// note');
    expect(block?.querySelector('code')?.textContent).toBe('const n = 42; // note');
  });

  it('renders mermaid diagrams on demand without loading mermaid up front', async () => {
    const { container } = render(
      <RenderedHtml html={'<pre><code class="language-mermaid">graph TD; A--&gt;B;</code></pre>'} />,
    );
    const source = container.querySelector('pre');
    expect(source?.textContent).toBe('graph TD; A-->B;');
    expect(container.querySelector('[data-mermaid-diagram] svg')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: '图表' }));
    await waitFor(() => expect(container.querySelector('[data-mermaid-diagram] svg')).not.toBeNull());
    expect(mermaidMocks.initialize).toHaveBeenCalledWith(
      expect.objectContaining({ startOnLoad: false, securityLevel: 'strict', theme: 'dark' }),
    );
    expect(mermaidMocks.render).toHaveBeenCalledWith(expect.stringMatching(/^rt-mermaid-/), 'graph TD; A-->B;');
    expect(source?.hidden).toBe(true);

    fireEvent.click(screen.getByRole('button', { name: '源码' }));
    expect(source?.hidden).toBe(false);
  });

  it('falls back to the source view when mermaid syntax is invalid', async () => {
    mermaidMocks.render.mockRejectedValueOnce(new Error('bad diagram'));
    const { container } = render(
      <RenderedHtml html={'<pre><code class="language-mermaid">not a diagram</code></pre>'} />,
    );

    fireEvent.click(screen.getByRole('button', { name: '图表' }));
    await waitFor(() => expect(container.querySelector<HTMLElement>('[data-mermaid-error]')?.hidden).toBe(false));
    expect(container.querySelector('[data-mermaid-error]')?.textContent).toContain('bad diagram');
    expect(container.querySelector('pre')?.hidden).toBe(false);
    expect(screen.getByRole('button', { name: '源码' })).toHaveAttribute('aria-pressed', 'true');
  });
});
