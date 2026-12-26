import { RefreshCw } from 'lucide-react';
import type { PromptGenerationType } from '@/entities/chat';
import { Button, Drawer, EmptyState, Pill, Spinner } from '@/shared/ui';
import { errorMessage } from '../api';
import { usePromptAssemble } from '../model/useChatQueries';

export interface PromptInspectDrawerProps {
  open: boolean;
  onClose: () => void;
  character: string | null;
  chat: string | null;
  userName?: string | null;
  preset?: string | null;
  generationType?: PromptGenerationType;
}

const ROLE_TONE = {
  system: 'warning',
  user: 'accent',
  assistant: 'success',
} as const;

function roleTone(role: string): 'warning' | 'accent' | 'success' | 'neutral' {
  if (role === 'system') return ROLE_TONE.system;
  if (role === 'user') return ROLE_TONE.user;
  if (role === 'assistant') return ROLE_TONE.assistant;
  return 'neutral';
}

/** Slide-over showing the exact prompt `POST /api/v1/prompt/assemble` returns. */
export function PromptInspectDrawer({
  open,
  onClose,
  character,
  chat,
  userName,
  preset,
  generationType = 'normal',
}: PromptInspectDrawerProps) {
  const query = usePromptAssemble({
    character,
    chat,
    userName,
    preset,
    generationType,
    enabled: open,
  });
  const data = query.data;

  return (
    <Drawer
      open={open}
      onClose={onClose}
      title="提示词检查"
      description={`${generationType}${preset ? ` · ${preset}` : ''}`}
      variant="side"
    >
      {!character ? (
        <EmptyState title="尚未选择角色" description="打开一个聊天后才能查看组装的提示词。" />
      ) : query.isPending ? (
        <div className="flex items-center justify-center gap-2 py-12 text-sm text-fg-muted">
          <Spinner />
          正在组装提示词…
        </div>
      ) : query.isError ? (
        <EmptyState
          title="提示词组装失败"
          description={errorMessage(query.error)}
          action={
            <Button size="sm" variant="secondary" onClick={() => void query.refetch()}>
              <RefreshCw size={14} aria-hidden="true" />
              重试
            </Button>
          }
        />
      ) : data ? (
        <div className="flex flex-col gap-3 px-2 pb-4">
          <div className="flex flex-wrap gap-1.5">
            <Pill tone="accent">{data.total_tokens} tokens</Pill>
            <Pill>预算剩余 {data.budget_left}</Pill>
            {data.counting ? <Pill>计数：{data.counting}</Pill> : null}
            {data.preset ? <Pill>{data.preset}</Pill> : null}
          </div>
          {data.history_sent !== undefined || data.history_dropped !== undefined ? (
            <p className="px-1 text-xs text-fg-muted">
              历史消息：发送 {data.history_sent ?? 0} 条
              {data.history_dropped ? ` · 丢弃 ${data.history_dropped} 条` : ''}
            </p>
          ) : null}
          {data.messages.length === 0 ? (
            <EmptyState title="没有消息" description="当前预算下没有组装出任何提示词消息。" />
          ) : (
            <ol className="flex flex-col gap-2" aria-label="提示词消息">
              {data.messages.map((message, index) => (
                <li
                  key={`${index}-${message.role}-${message.name ?? ''}`}
                  className="rounded-2xl border border-line bg-white/3 p-3"
                >
                  <div className="mb-1.5 flex flex-wrap items-center gap-1.5">
                    <Pill size="xs" tone={roleTone(message.role)}>
                      {message.role}
                    </Pill>
                    {message.name ? (
                      <span className="truncate text-xs text-fg-muted">{message.name}</span>
                    ) : null}
                    {message.source ? (
                      <span className="ml-auto text-[0.6875rem] text-fg-faint">{message.source}</span>
                    ) : null}
                  </div>
                  <pre className="max-h-64 overflow-y-auto font-sans text-xs leading-relaxed whitespace-pre-wrap text-fg">
                    {message.content}
                  </pre>
                </li>
              ))}
            </ol>
          )}
        </div>
      ) : null}
    </Drawer>
  );
}
