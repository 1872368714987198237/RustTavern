import { describe, expect, it } from 'vitest';
import { countStatusbarBlocks, splitRenderedHtml } from './htmlBlocks';

describe('splitRenderedHtml', () => {
  it('returns the original HTML when there are no statusbar blocks', () => {
    const html = '<p>plain <strong>html</strong></p>';
    expect(splitRenderedHtml(html)).toEqual([{ kind: 'html', content: html }]);
    expect(splitRenderedHtml('')).toEqual([]);
  });

  it('decodes the statusbar code block textContent and keeps surrounding HTML', () => {
    const raw = '<html><body><div id="bar">HP 10</div><script>window.x = 1</script></body></html>';
    const escaped = raw.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;');
    const html = `<p>before</p><pre data-render="html"><code>${escaped}</code></pre><p>after</p>`;

    const segments = splitRenderedHtml(html);

    expect(segments).toEqual([
      { kind: 'html', content: '<p>before</p>' },
      { kind: 'statusbar', html: raw, blockIndex: 0 },
      { kind: 'html', content: '<p>after</p>' },
    ]);
  });

  it('indexes multiple blocks in order and leaves plain pre blocks inside HTML', () => {
    const html = [
      '<p>a</p>',
      '<pre><code>plain code</code></pre>',
      '<pre data-render="html"><code>&lt;div&gt;one&lt;/div&gt;</code></pre>',
      '<p>middle</p>',
      '<pre data-render="html"><code>&lt;div&gt;two&lt;/div&gt;</code></pre>',
    ].join('');

    const segments = splitRenderedHtml(html);

    expect(segments.filter((segment) => segment.kind === 'statusbar')).toEqual([
      { kind: 'statusbar', html: '<div>one</div>', blockIndex: 0 },
      { kind: 'statusbar', html: '<div>two</div>', blockIndex: 1 },
    ]);
    const htmlContent = segments
      .filter((segment) => segment.kind === 'html')
      .map((segment) => segment.content)
      .join('');
    expect(htmlContent).toContain('<pre><code>plain code</code></pre>');
    expect(countStatusbarBlocks(html)).toBe(2);
  });

  it('keeps every HTML segment balanced when a block is nested in a blockquote', () => {
    const html =
      '<blockquote><p>quote</p><pre data-render="html"><code>&lt;b&gt;x&lt;/b&gt;</code></pre><p>tail</p></blockquote>';

    const segments = splitRenderedHtml(html);

    expect(segments).toEqual([
      { kind: 'html', content: '<blockquote><p>quote</p></blockquote>' },
      { kind: 'statusbar', html: '<b>x</b>', blockIndex: 0 },
      { kind: 'html', content: '<blockquote><p>tail</p></blockquote>' },
    ]);
  });

  it('counts zero statusbar blocks when only data-render appears in text', () => {
    const html = '<p>mentions data-render="html" inline</p>';
    expect(countStatusbarBlocks(html)).toBe(0);
    expect(splitRenderedHtml(html)).toEqual([{ kind: 'html', content: html }]);
  });
});
