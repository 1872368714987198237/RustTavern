import { memo, useState, type ReactNode } from 'react';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import { messageSwipeId, messageSwipes, type ChatMessage } from '@/entities/chat';
import { cn } from '@/shared/lib/cn';
import { Button, IconButton, MessageBubble, Pill } from '@/shared/ui';
import { splitRenderedHtml } from '../lib/htmlBlocks';
import { parsePersistedToolRuns } from '../lib/toolRunFrames';
import { useRenderedMessage } from '../model/useChatQueries';
import { MessageActionsMenu } from './MessageActionsMenu';
import { MessageAttachments } from './MessageAttachments';
import { ReasoningPanel } from './ReasoningPanel';
import { RenderedHtml } from './RenderedHtml';
import { StatusbarBlock } from './StatusbarBlock';
import { ToolRunList } from './ToolRunList';

export interface HtmlBlockRenderProps {
  html: string;
  messageId: number;
  blockIndex: number;
}

export type RenderHtmlBlock = (props: HtmlBlockRenderProps) => ReactNode;

export interface MessageActionHandlers {
  onSaveMessage?: (index: number, message: ChatMessage) => void | Promise<void>;
  onDeleteMessage?: (index: number) => void | Promise<void>;
  onToggleHidden?: (index: number, message: ChatMessage) => void | Promise<void>;
  onBranch?: (index: number) => void | Promise<void>;
  onCheckpoint?: (index: number) => void | Promise<void>;
  onSelectSwipe?: (index: number, swipeId: number) => void | Promise<void>;
  onGenerateSwipe?: () => void | Promise<void>;
}

export interface ChatMessageItemProps {
  character: string;
  chatFileName: string;
  index: number;
  message: ChatMessage;
  isFirst: boolean;
  depth?: number;
  userName?: string | null;
  preset?: string | null;
  isLastAssistant?: boolean;
  renderHtmlBlock?: RenderHtmlBlock;
  actions?: MessageActionHandlers;
  actionsDisabled?: boolean;
}

/** One rendered message: backend HTML (with statusbar blocks), swipes and actions. */
export const ChatMessageItem = memo(function ChatMessageItem({
  character,
  chatFileName,
  index,
  message,
  isFirst,
  depth,
  userName,
  preset,
  isLastAssistant = false,
  renderHtmlBlock,
  actions,
  actionsDisabled = false,
}: ChatMessageItemProps) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(message.mes);
  const rendered = useRenderedMessage({ character, chat: chatFileName, index, message, isFirst, depth, userName, preset });

  const side = message.is_user ? 'right' : 'left';
  const swipes = messageSwipes(message);
  const swipeId = messageSwipeId(message);
  const showSwipes = isLastAssistant && !message.is_user && !message.is_system;
  const name = message.name || (message.is_user ? (userName ?? '你') : character);
  const segments = rendered.data?.html ? splitRenderedHtml(rendered.data.html) : null;
  const reasoning = !message.is_user ? message.extra?.reasoning?.trim() : '';
  const tokenCount = message.extra?.token_count;
  const toolRuns = !message.is_user ? parsePersistedToolRuns(message.extra?.tool_runs) : [];

  async function saveEdit() {
    if (!actions?.onSaveMessage) {
      setEditing(false);
      return;
    }
    await actions.onSaveMessage(index, { ...message, mes: draft });
    setEditing(false);
  }

  return (
    <article
      aria-label={`${name} 的消息 ${index + 1}`}
      className={cn(
        'group flex flex-col gap-1',
        side === 'right' ? 'items-end' : 'items-start',
        message.is_system && 'opacity-70',
      )}
    >
      {editing ? (
        <div className="w-full max-w-[84%] rounded-2xl border border-accent/50 bg-glass-strong p-3 sm:max-w-[72%]">
          <textarea
            aria-label="编辑消息"
            value={draft}
            rows={4}
            onChange={(event) => setDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Escape') {
                event.preventDefault();
                setEditing(false);
              } else if ((event.metaKey || event.ctrlKey) && event.key === 'Enter' && !actionsDisabled && draft.trim().length > 0) {
                event.preventDefault();
                void saveEdit();
              }
            }}
            className="w-full resize-y rounded-xl border border-line bg-input p-2.5 text-sm text-fg outline-none focus:border-accent"
          />
          <div className="mt-2 flex items-center justify-between gap-2">
            <span className="hidden text-[0.6875rem] text-fg-faint sm:inline">Ctrl/⌘ + Enter 保存 · Esc 取消</span>
            <div className="ml-auto flex gap-2">
              <Button size="sm" variant="ghost" disabled={actionsDisabled} onClick={() => setEditing(false)}>
                取消
              </Button>
              <Button
                size="sm"
                disabled={actionsDisabled || draft.trim().length === 0}
                onClick={() => void saveEdit()}
              >
                保存
              </Button>
            </div>
          </div>
        </div>
      ) : (
        <MessageBubble
          side={side}
          name={name}
          tag={message.is_system ? '已隐藏' : undefined}
        >
          {reasoning ? <ReasoningPanel reasoning={reasoning} className="mb-2" /> : null}
          <ToolRunList runs={toolRuns} className="mb-2" />
          <MessageAttachments extra={message.extra} />
          {segments ? (
            segments.map((segment, segmentIndex) =>
              segment.kind === 'statusbar' ? (
                <StatusbarBlock
                  key={`sb-${segment.blockIndex}-${segmentIndex}`}
                  segment={segment}
                  messageId={index}
                  renderHtmlBlock={renderHtmlBlock}
                />
              ) : (
                <RenderedHtml
                  key={`html-${segmentIndex}`}
                  className="contents"
                  html={segment.content}
                />
              ),
            )
          ) : (
            <p className="whitespace-pre-wrap">{message.mes || '（空消息）'}</p>
          )}
          {rendered.isError ? (
            <p role="status" className="mt-1 text-xs text-warning">
              渲染失败，已显示原文
            </p>
          ) : null}
        </MessageBubble>
      )}

      {!editing ? (
        <div
          className={cn(
            'flex w-full flex-wrap items-center gap-1 px-1 transition-opacity duration-150',
            side === 'right' ? 'justify-end' : 'justify-start',
            !showSwipes && 'lg:opacity-0 lg:group-hover:opacity-100 lg:group-focus-within:opacity-100',
          )}
        >
          {message.is_system && message.is_user ? (
            <Pill size="xs" tone="rose">
              已隐藏
            </Pill>
          ) : null}
          {typeof tokenCount === 'number' ? (
            <Pill size="xs" tone="neutral">
              {tokenCount} tokens
            </Pill>
          ) : null}
          <MessageActionsMenu
            hidden={message.is_system}
            disabled={actionsDisabled}
            onEdit={() => {
              setDraft(message.mes);
              setEditing(true);
            }}
            onDelete={() => void actions?.onDeleteMessage?.(index)}
            onToggleHidden={() =>
              void actions?.onToggleHidden?.(index, {
                ...message,
                is_system: !message.is_system,
              })
            }
            onBranch={() => void actions?.onBranch?.(index)}
            onCheckpoint={() => void actions?.onCheckpoint?.(index)}
          />
          {showSwipes ? (
            <div className="flex items-center gap-0.5" role="group" aria-label="滑条切换">
              <IconButton
                label="上一滑条"
                size="sm"
                tone="ghost"
                disabled={actionsDisabled || swipeId <= 0}
                onClick={() => void actions?.onSelectSwipe?.(index, swipeId - 1)}
              >
                <ChevronLeft size={16} aria-hidden="true" />
              </IconButton>
              <Pill size="xs" tone="neutral">
                {swipeId + 1} / {swipes.length}
              </Pill>
              <IconButton
                label={swipeId < swipes.length - 1 ? '下一滑条' : '生成新滑条'}
                size="sm"
                tone="ghost"
                disabled={actionsDisabled}
                onClick={() => {
                  if (swipeId < swipes.length - 1) void actions?.onSelectSwipe?.(index, swipeId + 1);
                  else void actions?.onGenerateSwipe?.();
                }}
              >
                <ChevronRight size={16} aria-hidden="true" />
              </IconButton>
            </div>
          ) : null}
        </div>
      ) : null}
    </article>
  );
});
