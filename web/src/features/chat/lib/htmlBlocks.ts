/**
 * Splits the backend's sanitized message HTML (`POST /api/v1/render`) into
 * plain HTML segments and statusbar blocks.
 *
 * The backend marks fenced HTML documents with `<pre … data-render="html">`.
 * We never run a Markdown or regex engine in the browser: `DOMParser` only
 * locates those blocks and decodes their `<code>` textContent into the raw
 * HTML document handed to the statusbar runtime.
 */

export type HtmlSegment =
  | { kind: 'html'; content: string }
  | { kind: 'statusbar'; html: string; blockIndex: number };

const VOID_TAGS: Record<string, true> = {
  area: true,
  base: true,
  br: true,
  col: true,
  embed: true,
  hr: true,
  img: true,
  input: true,
  link: true,
  meta: true,
  param: true,
  source: true,
  track: true,
  wbr: true,
};

interface BuildState {
  doc: Document;
  segments: HtmlSegment[];
  html: string;
  openTags: { name: string; open: string }[];
  nextBlockIndex: number;
}

function serializeNode(doc: Document, node: Node): string {
  const box = doc.createElement('div');
  box.appendChild(node.cloneNode(true));
  return box.innerHTML;
}

function openTagOf(doc: Document, element: Element): string {
  const box = doc.createElement('div');
  box.appendChild(element.cloneNode(false));
  const serialized = box.innerHTML;
  const close = `</${element.tagName.toLowerCase()}>`;
  return serialized.endsWith(close) ? serialized.slice(0, -close.length) : serialized;
}

function isStatusbarBlock(element: Element): boolean {
  return element.tagName === 'PRE' && element.getAttribute('data-render') === 'html';
}

function extractStatusbarHtml(element: Element): string {
  const code = element.querySelector('code');
  return (code ?? element).textContent ?? '';
}

function flushHtml(state: BuildState): void {
  if (state.html.length > 0) {
    state.segments.push({ kind: 'html', content: state.html });
    state.html = '';
  }
}

function visit(state: BuildState, node: Node): void {
  if (node.nodeType === 1) {
    const element = node as Element;
    if (isStatusbarBlock(element)) {
      // Close ancestors before the block and reopen them afterwards so every
      // HTML segment is a balanced fragment even inside blockquotes/lists.
      for (let i = state.openTags.length - 1; i >= 0; i -= 1) {
        state.html += `</${state.openTags[i]?.name ?? ''}>`;
      }
      flushHtml(state);
      state.segments.push({
        kind: 'statusbar',
        html: extractStatusbarHtml(element),
        blockIndex: state.nextBlockIndex,
      });
      state.nextBlockIndex += 1;
      for (const entry of state.openTags) state.html += entry.open;
      return;
    }
    const name = element.tagName.toLowerCase();
    if (VOID_TAGS[name]) {
      state.html += serializeNode(state.doc, element);
      return;
    }
    const open = openTagOf(state.doc, element);
    state.openTags.push({ name, open });
    state.html += open;
    for (const child of Array.from(element.childNodes)) visit(state, child);
    state.html += `</${name}>`;
    state.openTags.pop();
    return;
  }

  if (node.nodeType === 3) {
    const parent = node.parentElement;
    if (parent && (parent.tagName === 'STYLE' || parent.tagName === 'SCRIPT')) {
      state.html += node.textContent ?? '';
      return;
    }
  }
  state.html += serializeNode(state.doc, node);
}

/**
 * Locates every `<pre … data-render="html">` in document order and returns
 * ordered segments. With no statusbar blocks the original HTML string is
 * returned untouched.
 */
export function splitRenderedHtml(html: string): HtmlSegment[] {
  if (html.length === 0) return [];
  if (!html.includes('data-render')) return [{ kind: 'html', content: html }];

  const doc = new DOMParser().parseFromString(html, 'text/html');
  const state: BuildState = {
    doc,
    segments: [],
    html: '',
    openTags: [],
    nextBlockIndex: 0,
  };
  for (const child of Array.from(doc.body.childNodes)) visit(state, child);
  if (state.nextBlockIndex === 0) return [{ kind: 'html', content: html }];
  flushHtml(state);
  return state.segments;
}

/** Number of statusbar blocks in a rendered HTML payload. */
export function countStatusbarBlocks(html: string): number {
  return splitRenderedHtml(html).filter((segment) => segment.kind === 'statusbar').length;
}
