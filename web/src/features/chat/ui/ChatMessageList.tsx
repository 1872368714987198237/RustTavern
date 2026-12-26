import { useEffect, useRef, type ReactNode } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import type { ChatMessage } from '@/entities/chat';
import { cn } from '@/shared/lib/cn';
import { EmptyState } from '@/shared/ui';
import { useChatStore } from '../model/chatStore';
import {
  ChatMessageItem,
  type MessageActionHandlers,
  type RenderHtmlBlock,
} from './ChatMessageItem';
import { StreamingMessageRow } from './StreamingMessageRow';

export type { HtmlBlockRenderProps, RenderHtmlBlock } from './ChatMessageItem';
export type { MessageActionHandlers } from './ChatMessageItem';

export interface ChatMessageListProps {
  character: string;
  chatFileName: string;
  messages: readonly ChatMessage[];
  userName?: string | null;
  preset?: string | null;
  renderHtmlBlock?: RenderHtmlBlock;
  actions?: MessageActionHandlers;
  actionsDisabled?: boolean;
  emptyState?: ReactNode;
  className?: string;
  /** True when older messages exist before the loaded window. */
  hasMore?: boolean;
  /** How many older messages remain before the loaded window. */
  remainingCount?: number;
  loadingEarlier?: boolean;
  onLoadEarlier?: () => void | Promise<void>;
}

function messageItemKey(message: ChatMessage | undefined, index: number): string {
  const rawId = message?.message_id ?? message?.extra?.message_id;
  return typeof rawId === 'string' || typeof rawId === 'number' ? String(rawId) : `index-${index}`;
}

/**
 * Virtualized message list (`@tanstack/react-virtual`). Streaming deltas never
 * re-render this component: only the trailing `StreamingMessageRow` subscribes
 * to the streaming text/html slices.
 */
export function ChatMessageList({
  character,
  chatFileName,
  messages,
  userName,
  preset,
  renderHtmlBlock,
  actions,
  actionsDisabled = false,
  emptyState,
  className,
  hasMore = false,
  remainingCount = 0,
  loadingEarlier = false,
  onLoadEarlier,
}: ChatMessageListProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const streamingActive = useChatStore((state) => state.streaming !== null);
  const streamingTargetIndex = useChatStore((state) => state.streaming?.targetIndex ?? -1);
  const streamingReplaceExisting = useChatStore((state) => state.streaming?.replaceExisting ?? false);
  const streamingReplaces =
    streamingActive && streamingReplaceExisting && streamingTargetIndex < messages.length;
  const showStreamingRow = streamingActive && !streamingReplaces;
  const baseCount = messages.length + (showStreamingRow ? 1 : 0);
  const count = streamingActive ? Math.max(baseCount, streamingTargetIndex + 1) : baseCount;

  let lastActiveIndex = -1;
  let lastAssistantIndex = -1;
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index];
    if (!message) continue;
    if (lastActiveIndex < 0 && !message.is_system) lastActiveIndex = index;
    if (lastAssistantIndex < 0 && !message.is_user) lastAssistantIndex = index;
    if (lastActiveIndex >= 0 && lastAssistantIndex >= 0) break;
  }

  const virtualizer = useVirtualizer({
    count,
    getScrollElement: () => scrollRef.current,
    getItemKey: (index) => {
      const message = messages[index];
      return message ? messageItemKey(message, index) : `stream-${index}`;
    },
    estimateSize: () => 112,
    overscan: 6,
    // jsdom/hidden containers report 0 height; a fallback keeps rows mounted.
    observeElementRect: (instance, cb) => {
      const element = instance.scrollElement;
      if (!element) return;
      const update = () => {
        const rect = element.getBoundingClientRect();
        cb({
          width: Math.round(rect.width) || 600,
          height: Math.round(rect.height) || 640,
        });
      };
      update();
      if (typeof ResizeObserver === 'undefined') return;
      const observer = new ResizeObserver(update);
      observer.observe(element);
      return () => observer.disconnect();
    },
  });

  useEffect(() => {
    const element = scrollRef.current;
    if (!element || count === 0 || element.scrollHeight <= element.clientHeight) return;
    try {
      virtualizer.scrollToIndex(count - 1, { align: 'end' });
    } catch {
      // Scrolling is best-effort; never break message rendering over it.
    }
  }, [count, virtualizer]);

  if (count === 0) {
    return (
      <div className={cn('flex min-h-0 flex-1 items-center justify-center overflow-y-auto', className)}>
        {emptyState ?? (
          <EmptyState title="还没有消息" description="在下方输入框说点什么，开始这段对话。" />
        )}
      </div>
    );
  }

  return (
    <div
      ref={scrollRef}
      role="log"
      aria-label="消息列表"
      className={cn('min-h-0 flex-1 overflow-y-auto overscroll-contain', className)}
    >
      {hasMore && onLoadEarlier ? (
        <div className="flex justify-center py-2">
          <button
            type="button"
            disabled={loadingEarlier}
            onClick={() => void onLoadEarlier()}
            className="glass rounded-full border border-line px-3 py-1 text-xs text-fg-muted transition-colors hover:text-fg disabled:opacity-50"
          >
            {loadingEarlier ? '正在加载更早消息…' : `加载更早消息（还有 ${remainingCount} 条）`}
          </button>
        </div>
      ) : null}
      <div className="relative w-full" style={{ height: `${virtualizer.getTotalSize()}px` }}>
        {virtualizer.getVirtualItems().map((item) => {
          const message = messages[item.index];
          let content: ReactNode = null;
          if (streamingActive && item.index === streamingTargetIndex) {
            content = (
              <StreamingMessageRow
                character={character}
                userName={userName}
                renderHtmlBlock={renderHtmlBlock}
                messageId={item.index}
              />
            );
          } else if (message) {
            content = (
              <ChatMessageItem
                character={character}
                chatFileName={chatFileName}
                index={item.index}
                message={message}
                isFirst={item.index === 0}
                depth={lastActiveIndex >= 0 ? Math.max(lastActiveIndex - item.index, 0) : undefined}
                userName={userName}
                preset={preset}
                isLastAssistant={item.index === lastAssistantIndex}
                renderHtmlBlock={renderHtmlBlock}
                actions={actions}
                actionsDisabled={actionsDisabled}
              />
            );
          }
          return (
            <div
              key={item.key}
              data-index={item.index}
              ref={virtualizer.measureElement}
              className="absolute top-0 left-0 w-full pb-3.5"
              style={{ transform: `translateY(${item.start}px)` }}
            >
              {content}
            </div>
          );
        })}
      </div>
    </div>
  );
}
