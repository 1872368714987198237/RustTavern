import { MessageSquare } from 'lucide-react';
import { Button, EmptyState, Spinner } from '@/shared/ui';
import { errorMessage } from '../api';
import { NewAssistantTopicButton } from './NewAssistantTopicButton';

export interface ChatEmptyStatesProps {
  character: string | null;
  activeFileName: string | null;
  listPending: boolean;
  chatPending: boolean;
  chatError: unknown;
  saving: boolean;
  onNewChat: () => void;
  onRetry: () => void;
}

/** Empty, loading and error states for the chat stage (no character / no chat / loading / failed). */
export function ChatEmptyStates({
  character,
  activeFileName,
  listPending,
  chatPending,
  chatError,
  saving,
  onNewChat,
  onRetry,
}: ChatEmptyStatesProps) {
  if (!character) {
    return (
      <div className="flex flex-1 items-center justify-center">
        <EmptyState
          title="尚未选择角色"
          description="选择一个角色后即可开始对话，或直接开启纯助手话题。"
          action={<NewAssistantTopicButton />}
        />
      </div>
    );
  }
  if (!activeFileName) {
    if (listPending) {
      return (
        <div className="flex flex-1 items-center justify-center" aria-label="正在加载聊天列表">
          <Spinner className="size-5 text-fg-muted" />
        </div>
      );
    }
    return (
      <div className="flex flex-1 items-center justify-center">
        <EmptyState
          icon={<MessageSquare size={22} aria-hidden="true" />}
          title="还没有对话"
          description="新建一段对话，角色卡的开场白会自动写入；也可以直接开启纯助手话题。"
          action={
            <div className="flex flex-wrap justify-center gap-2">
              <Button pending={saving} onClick={onNewChat}>
                新建对话
              </Button>
              <NewAssistantTopicButton variant="secondary" />
            </div>
          }
        />
      </div>
    );
  }
  if (chatPending) {
    return (
      <div className="flex flex-1 items-center justify-center" aria-label="正在加载聊天">
        <Spinner className="size-5 text-fg-muted" />
      </div>
    );
  }
  return (
    <div className="flex flex-1 items-center justify-center">
      <EmptyState
        title="聊天加载失败"
        description={errorMessage(chatError)}
        action={
          <Button size="sm" variant="secondary" onClick={onRetry}>
            重试
          </Button>
        }
      />
    </div>
  );
}
