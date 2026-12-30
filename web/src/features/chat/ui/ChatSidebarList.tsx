import type { ReactNode } from 'react';
import { MessageSquare, Plus } from 'lucide-react';
import { chatDisplayName, chatSummaryPreview, type ChatSummary } from '@/entities/chat';
import { cn } from '@/shared/lib/cn';
import { Button, EmptyState, IconButton, ListRow, Pill, Spinner } from '@/shared/ui';
import { errorMessage } from '../api';
import { useChatList } from '../model/useChatQueries';

export interface ChatSidebarListProps {
  character: string | null;
  activeFileName?: string | null;
  onSelect: (fileName: string) => void;
  onNewChat?: () => void;
  className?: string;
}

function ChatRows({
  rows,
  activeFileName,
  onSelect,
}: {
  rows: readonly ChatSummary[];
  activeFileName?: string | null;
  onSelect: (fileName: string) => void;
}) {
  return (
    <ul className="flex flex-col gap-0.5">
      {rows.map((summary) => {
        const active = summary.file_name === activeFileName;
        return (
          <li key={summary.file_name}>
            <ListRow
              onClick={() => onSelect(summary.file_name)}
              className={cn('rounded-xl', active && 'bg-accent-soft/80 ring-1 ring-accent/20')}
              leading={
                <span className={cn('grid size-9 shrink-0 place-items-center rounded-full', active ? 'bg-accent-soft text-accent-hover' : 'bg-surface text-fg-muted')}>
                  <MessageSquare size={16} aria-hidden="true" />
                </span>
              }
              title={chatDisplayName(summary.file_name)}
              description={chatSummaryPreview(summary) || '（空对话）'}
              trailing={
                <Pill size="xs" tone={active ? 'accent' : 'neutral'}>
                  {summary.message_count} 条
                </Pill>
              }
            />
          </li>
        );
      })}
    </ul>
  );
}

/** Chat history list for one character (middle column / history drawer). */
export function ChatSidebarList({
  character,
  activeFileName,
  onSelect,
  onNewChat,
  className,
}: ChatSidebarListProps) {
  const query = useChatList(character);
  const rows = query.data ?? [];

  let body: ReactNode;
  if (!character) {
    body = <EmptyState title="尚未选择角色" description="选择角色后，这里会列出它的全部聊天。" />;
  } else if (query.isPending) {
    body = (
      <div className="flex justify-center py-10 text-fg-muted" aria-label="正在加载聊天列表">
        <Spinner className="size-5" />
      </div>
    );
  } else if (query.isError) {
    body = (
      <EmptyState
        title="聊天列表加载失败"
        description={errorMessage(query.error)}
        action={
          <Button size="sm" variant="secondary" onClick={() => void query.refetch()}>
            重试
          </Button>
        }
      />
    );
  } else if (rows.length === 0) {
    body = (
      <EmptyState
        icon={<MessageSquare size={22} aria-hidden="true" />}
        title="还没有聊天"
        description="新建一段对话，角色卡的开场白会自动写入。"
        action={
          onNewChat ? (
            <Button size="sm" onClick={onNewChat}>
              <Plus size={16} aria-hidden="true" />
              新建对话
            </Button>
          ) : undefined
        }
      />
    );
  } else {
    body = <ChatRows rows={rows} activeFileName={activeFileName} onSelect={onSelect} />;
  }

  return (
    <div className={cn('flex h-full min-h-0 flex-col', className)}>
      <div className="flex items-center justify-between px-4 pt-3 pb-2">
        <h2 className="text-base font-semibold text-fg">聊天历史</h2>
        {onNewChat ? (
          <IconButton label="新建对话" size="sm" onClick={onNewChat} disabled={!character}>
            <Plus size={18} aria-hidden="true" />
          </IconButton>
        ) : null}
      </div>
      <nav aria-label="聊天列表" className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
        {body}
      </nav>
    </div>
  );
}
