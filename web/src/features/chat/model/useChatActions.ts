/**
 * Chat mutations and command orchestration: message edits/deletes/hide,
 * swipes, branching, checkpoints, slash commands and new chats. Kept separate
 * from `ChatWorkspace` so the component stays a thin composition layer.
 */
import { useCallback } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import {
  withMessageSwipe,
  withMessageText,
  type ChatMessage,
  type ChatMetadata,
} from '@/entities/chat';
import type { ChatAttachment } from '@/generated';
import { toast } from '@/shared/model/uiStore';
import { branchChat, checkpointChat, errorMessage, type ChatDetail } from '../api';
import { useChatStore } from './chatStore';
import { useChatSave, type ChatConflictState, type ConflictResolution } from './useChatSave';
import { useChatSend } from './useChatSend';
import { chatKeys, useCreateChat } from './useChatQueries';
import type { StartGenerationInput } from './useGenerationStream';

export interface UseChatActionsOptions {
  character: string | null;
  fileName: string | null;
  chat: ChatDetail | null;
  userName?: string | null;
  preset?: string | null;
  onChatSelected?: (fileName: string) => void;
  onCustomSlashCommand?: (raw: string) => Promise<boolean>;
  startGeneration: (input: StartGenerationInput) => Promise<unknown>;
}

export interface ChatActions {
  isSaving: boolean;
  conflict: ChatConflictState | null;
  resolveConflict: (action: ConflictResolution) => Promise<void>;
  dismissConflict: () => void;
  saveMessage: (index: number, message: ChatMessage) => Promise<void>;
  deleteMessage: (index: number) => Promise<void>;
  toggleHidden: (index: number, message: ChatMessage) => Promise<void>;
  selectSwipe: (index: number, swipeId: number) => Promise<void>;
  generateSwipe: () => Promise<void>;
  branchAt: (upto?: number, swipeId?: number) => Promise<void>;
  checkpointAt: (index: number) => Promise<void>;
  saveMetadata: (metadata: ChatMetadata) => Promise<boolean>;
  sendText: (text: string, attachments?: readonly ChatAttachment[]) => Promise<void>;
  newChat: () => Promise<void>;
}

export function useChatActions(options: UseChatActionsOptions): ChatActions {
  const {
    character,
    fileName,
    chat,
    userName,
    preset,
    onChatSelected,
    onCustomSlashCommand,
    startGeneration,
  } = options;
  const queryClient = useQueryClient();
  const saver = useChatSave({ character, fileName, chat, onChatSelected });
  const createMutation = useCreateChat();
  const save = saver.save;
  const createChatAsync = createMutation.mutateAsync;

  const saveMessages = useCallback(
    async (messages: ChatMessage[]): Promise<boolean> => {
      const saved = await save({ messages });
      if (saved) void queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] });
      return saved;
    },
    [save, queryClient],
  );

  const saveMessage = useCallback(
    async (index: number, message: ChatMessage) => {
      if (!chat) return;
      const current = chat.messages[index];
      if (!current) return;
      const next = withMessageText(current, message.mes);
      await saveMessages(chat.messages.map((item, itemIndex) => (itemIndex === index ? next : item)));
    },
    [chat, saveMessages],
  );

  const deleteMessage = useCallback(
    async (index: number) => {
      if (!chat) return;
      const saved = await saveMessages(
        chat.messages.filter((_item, itemIndex) => itemIndex !== index),
      );
      if (saved) toast.info('已删除消息');
    },
    [chat, saveMessages],
  );

  const toggleHidden = useCallback(
    async (index: number, message: ChatMessage) => {
      if (!chat) return;
      await saveMessages(
        chat.messages.map((item, itemIndex) =>
          itemIndex === index ? { ...item, is_system: message.is_system } : item,
        ),
      );
    },
    [chat, saveMessages],
  );

  const selectSwipe = useCallback(
    async (index: number, swipeId: number) => {
      if (!chat) return;
      const current = chat.messages[index];
      if (!current) return;
      const next = withMessageSwipe(current, swipeId);
      await saveMessages(chat.messages.map((item, itemIndex) => (itemIndex === index ? next : item)));
    },
    [chat, saveMessages],
  );

  const generateSwipe = useCallback(async () => {
    await startGeneration({ operation: 'swipe' });
  }, [startGeneration]);

  const branchAt = useCallback(
    async (upto?: number, swipeId?: number) => {
      if (!character || !fileName) {
        toast.error('无法创建分支', { description: '尚未选择聊天。' });
        return;
      }
      try {
        const result = await branchChat({
          character,
          chat: fileName,
          ...(upto !== undefined ? { upto } : {}),
          ...(swipeId !== undefined ? { swipe_id: swipeId } : {}),
        });
        toast.success('已创建分支', { description: result.chat });
        useChatStore.getState().selectChat(character, result.chat);
        onChatSelected?.(result.chat);
        await queryClient.invalidateQueries({ queryKey: chatKeys.lists() });
      } catch (error) {
        toast.error('创建分支失败', { description: errorMessage(error) });
      }
    },
    [character, fileName, onChatSelected, queryClient],
  );

  const checkpointAt = useCallback(
    async (index: number) => {
      if (!character || !fileName) {
        toast.error('无法回档', { description: '尚未选择聊天。' });
        return;
      }
      try {
        const result = await checkpointChat({
          character,
          chat_file: fileName,
          keep_until_index: index,
          save_branch: true,
        });
        toast.success(
          '已回档到此并存分支',
          result.branch_file
            ? { description: `后续历史已保存为 ${result.branch_file}` }
            : undefined,
        );
        await Promise.all([
          queryClient.invalidateQueries({ queryKey: chatKeys.detail(character, fileName) }),
          queryClient.invalidateQueries({ queryKey: chatKeys.lists() }),
          queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] }),
        ]);
      } catch (error) {
        toast.error('回档失败', { description: errorMessage(error) });
      }
    },
    [character, fileName, queryClient],
  );

  const saveMetadata = useCallback(
    async (metadata: ChatMetadata) => {
      const saved = await save({ chatMetadata: metadata });
      if (saved) void queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] });
      return saved;
    },
    [save, queryClient],
  );

  const sendText = useChatSend({
    character,
    fileName,
    userName,
    preset,
    onCustomSlashCommand,
    startGeneration,
  });

  const newChat = useCallback(async () => {
    if (!character) {
      toast.error('新建对话失败', { description: '尚未选择角色。' });
      return;
    }
    try {
      const result = await createChatAsync({ character });
      queryClient.setQueryData(chatKeys.detail(character, result.file_name), result.chat);
      useChatStore.getState().selectChat(character, result.file_name);
      onChatSelected?.(result.file_name);
      toast.success('已新建对话', { description: result.file_name });
    } catch (error) {
      toast.error('新建对话失败', { description: errorMessage(error) });
    }
  }, [character, createChatAsync, onChatSelected, queryClient]);

  return {
    isSaving: saver.isSaving || createMutation.isPending,
    conflict: saver.conflict,
    resolveConflict: saver.resolveConflict,
    dismissConflict: saver.dismissConflict,
    saveMessage,
    deleteMessage,
    toggleHidden,
    selectSwipe,
    generateSwipe,
    branchAt,
    checkpointAt,
    saveMetadata,
    sendText,
    newChat,
  };
}
