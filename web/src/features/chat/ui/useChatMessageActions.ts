import { useMemo } from 'react';
import { messageSwipeId, type ChatMessage } from '@/entities/chat';
import type { ChatActions } from '../model/useChatActions';
import type { MessageActionHandlers } from './ChatMessageItem';

/** Maps chat action callbacks onto the message list's handler contract. */
export function useChatMessageActions(
  actions: ChatActions,
  messages: readonly ChatMessage[],
): MessageActionHandlers {
  return useMemo(
    () => ({
      onSaveMessage: (index, message) => actions.saveMessage(index, message),
      onDeleteMessage: (index) => actions.deleteMessage(index),
      onToggleHidden: (index, message) => actions.toggleHidden(index, message),
      onBranch: (index) => {
        const target = messages[index];
        const swipeId = target && !target.is_user ? messageSwipeId(target) : undefined;
        return actions.branchAt(index, swipeId);
      },
      onCheckpoint: (index) => actions.checkpointAt(index),
      onSelectSwipe: (index, swipeId) => actions.selectSwipe(index, swipeId),
      onGenerateSwipe: () => actions.generateSwipe(),
    }),
    [actions, messages],
  );
}
