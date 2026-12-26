/**
 * Optimistic-lock save orchestration for a chat: passes `base_hash`, turns an
 * HTTP 409 into a visible conflict state and resolves it via reload / overwrite
 * / save-as-new-branch.
 */
import { useCallback, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import type { ChatMessage, ChatMetadata } from '@/entities/chat';
import { toast } from '@/shared/model/uiStore';
import { errorMessage, type ChatDetail } from '../api';
import { parseChatConflict, type ChatConflictPayload } from '../lib/chatConflict';
import { useChatStore } from './chatStore';
import { chatKeys, useCreateChat, useSaveChat } from './useChatQueries';

export interface ChatSavePayload {
  messages?: ChatMessage[];
  chatMetadata?: ChatMetadata;
  baseHash?: string | null;
}

export interface ChatConflictState extends ChatConflictPayload {
  pending: ChatSavePayload;
}

export type ConflictResolution = 'reload' | 'overwrite' | 'branch';

export interface UseChatSaveOptions {
  character: string | null;
  fileName: string | null;
  chat: ChatDetail | null;
  onChatSelected?: (fileName: string) => void;
}

export function useChatSave(options: UseChatSaveOptions) {
  const { character, fileName, chat, onChatSelected } = options;
  const queryClient = useQueryClient();
  const saveMutation = useSaveChat();
  const createMutation = useCreateChat();
  const [conflict, setConflict] = useState<ChatConflictState | null>(null);
  const saveChatAsync = saveMutation.mutateAsync;
  const createChatAsync = createMutation.mutateAsync;

  const save = useCallback(
    async (payload: ChatSavePayload): Promise<boolean> => {
      if (!character || !fileName || !chat) {
        toast.error('保存失败', { description: '尚未选择聊天。' });
        return false;
      }
      try {
        await saveChatAsync({
          character,
          fileName,
          chat,
          ...(payload.messages !== undefined ? { messages: payload.messages } : {}),
          ...(payload.chatMetadata !== undefined ? { chatMetadata: payload.chatMetadata } : {}),
          ...(payload.baseHash !== undefined ? { baseHash: payload.baseHash } : {}),
        });
        setConflict(null);
        void queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] });
        return true;
      } catch (error) {
        const parsed = parseChatConflict(error);
        if (parsed) {
          setConflict({ ...parsed, pending: payload });
          return false;
        }
        toast.error('保存失败', { description: errorMessage(error) });
        return false;
      }
    },
    [character, fileName, chat, saveChatAsync, queryClient],
  );

  const resolveConflict = useCallback(
    async (action: ConflictResolution): Promise<void> => {
      if (!character || !fileName || !chat || !conflict) return;
      if (action === 'reload') {
        setConflict(null);
        await Promise.all([
          queryClient.invalidateQueries({ queryKey: chatKeys.detail(character, fileName) }),
          queryClient.invalidateQueries({ queryKey: chatKeys.lists() }),
          queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] }),
        ]);
        return;
      }
      if (action === 'overwrite') {
        try {
          await saveChatAsync({
            character,
            fileName,
            chat,
            ...(conflict.pending.messages !== undefined
              ? { messages: conflict.pending.messages }
              : {}),
            ...(conflict.pending.chatMetadata !== undefined
              ? { chatMetadata: conflict.pending.chatMetadata }
              : {}),
            baseHash: conflict.currentHash,
          });
          setConflict(null);
          toast.success('已覆盖保存');
          void queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] });
        } catch (error) {
          const again = parseChatConflict(error);
          if (again) setConflict({ ...again, pending: conflict.pending });
          else toast.error('覆盖保存失败', { description: errorMessage(error) });
        }
        return;
      }
      try {
        const result = await createChatAsync({
          character,
          ...(chat.user_name ? { userName: chat.user_name } : {}),
          messages: conflict.pending.messages ?? chat.messages,
        });
        if (conflict.pending.chatMetadata !== undefined) {
          await saveChatAsync({
            character,
            fileName: result.file_name,
            chat: result.chat,
            chatMetadata: conflict.pending.chatMetadata,
          });
        }
        setConflict(null);
        queryClient.setQueryData(chatKeys.detail(character, result.file_name), result.chat);
        useChatStore.getState().selectChat(character, result.file_name);
        onChatSelected?.(result.file_name);
        toast.success('已另存为新分支', { description: result.file_name });
        void queryClient.invalidateQueries({ queryKey: chatKeys.lists() });
      } catch (error) {
        toast.error('另存分支失败', { description: errorMessage(error) });
      }
    },
    [character, fileName, chat, conflict, saveChatAsync, createChatAsync, queryClient, onChatSelected],
  );

  const dismissConflict = useCallback(() => setConflict(null), []);

  return {
    save,
    conflict,
    resolveConflict,
    dismissConflict,
    isSaving: saveMutation.isPending || createMutation.isPending,
  };
}
