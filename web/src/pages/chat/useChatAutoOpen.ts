import { useEffect, useRef } from 'react';
import {
  errorMessage,
  useChatList,
  useChatStore,
  useCreateChat,
} from '@/features/chat';
import { toast } from '@/shared/model/uiStore';

/**
 * When a character is opened without a selected chat:
 * - existing chats: select the most recent one (backend sorts newest first);
 * - no chats yet: create one through `POST /api/v1/chats/{character}` (which
 *   seeds the card's `first_mes`, e.g. 黑杰克's Blackjack table) and open it.
 */
export function useChatAutoOpen(character: string | null, activeFileName: string | null): void {
  const listQuery = useChatList(character, { enabled: Boolean(character) && !activeFileName });
  const createMutation = useCreateChat();
  const creatingRef = useRef(new Set<string>());
  const createAsyncRef = useRef(createMutation.mutateAsync);
  createAsyncRef.current = createMutation.mutateAsync;

  useEffect(() => {
    if (!character || activeFileName || !listQuery.isSuccess) return;
    const rows = listQuery.data ?? [];
    const first = rows[0];
    const store = useChatStore.getState();
    if (first) {
      if (store.activeCharacter === character && !store.activeChatFile) {
        store.selectChat(character, first.file_name);
      }
      return;
    }
    if (creatingRef.current.has(character)) return;
    creatingRef.current.add(character);
    void createAsyncRef
      .current({ character })
      .then((result) => {
        const current = useChatStore.getState();
        if (current.activeCharacter === character) {
          current.selectChat(character, result.file_name);
        }
      })
      .catch((error: unknown) => {
        toast.error('无法创建聊天', { description: errorMessage(error) });
      })
      .finally(() => {
        creatingRef.current.delete(character);
      });
  }, [character, activeFileName, listQuery.isSuccess, listQuery.data]);
}
