import { Pill } from '@/shared/ui';
import type { HtmlSegment } from '../lib/htmlBlocks';
import type { RenderHtmlBlock } from './ChatMessageItem';

type StatusbarSegment = Extract<HtmlSegment, { kind: 'statusbar' }>;

export interface StatusbarBlockProps {
  segment: StatusbarSegment;
  messageId: number;
  renderHtmlBlock?: RenderHtmlBlock;
}

/** Delegates an HTML code fence to the statusbar runtime, or shows a source preview. */
export function StatusbarBlock({ segment, messageId, renderHtmlBlock }: StatusbarBlockProps) {
  if (renderHtmlBlock) {
    return (
      <>
        {renderHtmlBlock({ html: segment.html, messageId, blockIndex: segment.blockIndex })}
      </>
    );
  }
  return (
    <div className="my-2 overflow-hidden rounded-xl border border-line bg-black/30">
      <div className="flex items-center justify-between gap-2 border-b border-line px-3 py-1.5">
        <Pill size="xs" tone="accent">
          HTML 代码块
        </Pill>
        <span className="text-[0.6875rem] text-fg-faint">状态栏未接管</span>
      </div>
      <pre className="overflow-x-auto p-3 text-xs">
        <code>{segment.html}</code>
      </pre>
    </div>
  );
}
