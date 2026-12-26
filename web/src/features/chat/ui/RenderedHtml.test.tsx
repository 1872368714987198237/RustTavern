import { render, waitFor } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { RenderedHtml } from './RenderedHtml';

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
});
