import { Fragment } from 'react';
import { MessageBubble } from '@/shared/ui';
import { splitRenderedHtml } from '../lib/htmlBlocks';
import { useChatStore } from '../model/chatStore';
import type { RenderHtmlBlock } from './ChatMessageItem';
import { ReasoningPanel } from './ReasoningPanel';
import { RenderedHtml } from './RenderedHtml';
import { ToolRunList } from './ToolRunList';

/** Streaming bubble: subscribes only to the streaming slice of the store. */
export function StreamingMessageRow({
  character,
  userName,
  renderHtmlBlock,
  messageId,
}: {
  character: string;
  userName?: string | null;
  renderHtmlBlock?: RenderHtmlBlock;
  messageId: number;
}) {
  const operation = useChatStore((state) => state.streaming?.operation ?? 'normal');
  const html = useChatStore((state) => state.streaming?.html ?? '');
  const text = useChatStore((state) => state.streaming?.text ?? '');
  const reasoning = useChatStore((state) => state.streaming?.reasoning ?? '');
  const error = useChatStore((state) => state.streaming?.error ?? null);
  const toolRuns = useChatStore((state) => state.streamingToolRuns);
  const side = operation === 'impersonate' ? 'right' : 'left';
  const name = side === 'right' ? (userName ?? '你') : character;
  const segments = html ? splitRenderedHtml(html) : null;

  return (
    <div aria-live="polite" aria-busy={error ? undefined : true}>
      <MessageBubble side={side} name={name} tag={error ? '失败' : '生成中'}>
        {!error && toolRuns.length > 0 ? <ToolRunList runs={toolRuns} className="mb-2" /> : null}
        {error ? (
          <p role="alert" className="text-sm text-danger">
            {error.message}
          </p>
        ) : segments ? (
          segments.map((segment, index) =>
            segment.kind === 'statusbar' ? (
              renderHtmlBlock ? (
                <Fragment key={`sb-${segment.blockIndex}-${index}`}>
                  {renderHtmlBlock({
                    html: segment.html,
                    messageId,
                    blockIndex: segment.blockIndex,
                  })}
                </Fragment>
              ) : (
                <pre
                  key={`sb-${segment.blockIndex}-${index}`}
                  className="my-2 overflow-x-auto rounded-xl border border-line p-3 text-xs"
                >
                  <code>{segment.html}</code>
                </pre>
              )
            ) : (
              <RenderedHtml key={`html-${index}`} className="contents" html={segment.content} />
            ),
          )
        ) : text || toolRuns.length === 0 ? (
          <p className="whitespace-pre-wrap">{text || (reasoning ? '思考中…' : '…')}</p>
        ) : null}
        {reasoning && !error ? (
          <ReasoningPanel reasoning={reasoning} open className="mt-2" />
        ) : null}
      </MessageBubble>
    </div>
  );
}
