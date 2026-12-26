/**
 * Paginated "load earlier messages" for the active chat. Fetches the window
 * immediately before `chat.offset` and prepends it to the cached detail.
 */
import { useCallback, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { toast } from '@/shared/model/uiStore';
import { errorMessage, getChat, type ChatDetail } from '../api';
import { chatKeys } from './useChatQueries';

export interface UseChatPaginationOptions {
  character: string | null;
  fileName: string | null;
  chat: ChatDetail | null;
  pageSize?: number;
}

export function useChatPagination(options: UseChatPaginationOptions) {
  const { character, fileName, chat, pageSize = 60 } = options;
  const queryClient = useQueryClient();
  const [loadingEarlier, setLoadingEarlier] = useState(false);

  const loadEarlier = useCallback(async () => {
    if (!character || !fileName || !chat || loadingEarlier) return;
    if (!chat.has_more || (chat.offset ?? 0) <= 0) return;
    setLoadingEarlier(true);
    try {
      const page = await getChat(character, fileName, {
        tail: pageSize,
        before: chat.offset ?? 0,
      });
      const latest =
        queryClient.getQueryData<ChatDetail>(chatKeys.detail(character, fileName)) ?? chat;
      const merged: ChatDetail = {
        ...latest,
        ...page,
        messages: [...page.messages, ...latest.messages],
      };
      queryClient.setQueryData(chatKeys.detail(character, fileName), merged);
    } catch (error) {
      toast.error('加载更早消息失败', { description: errorMessage(error) });
    } finally {
      setLoadingEarlier(false);
    }
  }, [character, fileName, chat, loadingEarlier, pageSize, queryClient]);

  return { loadEarlier, loadingEarlier };
}
