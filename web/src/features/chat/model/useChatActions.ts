/**
 * Chat mutations and command orchestration: message edits/deletes/hide,
 * swipes, branching, slash commands and new chats. Kept separate from
 * `ChatWorkspace` so the component stays a thin composition layer.
 */
import { useCallback } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import {
  withMessageSwipe,
  withMessageText,
  type Chat,
  type ChatMessage,
  type SlashEffect,
} from '@/entities/chat';
import type { ChatAttachment } from '@/generated';
import { toast, type ToastKind } from '@/shared/model/uiStore';
import { branchChat, errorMessage, executeSlash } from '../api';
import { useChatStore } from './chatStore';
import { useCreateChat, useSaveChat, chatKeys } from './useChatQueries';
import type { StartGenerationInput } from './useGenerationStream';

export interface UseChatActionsOptions {
  character: string | null;
  fileName: string | null;
  chat: Chat | null;
  userName?: string | null;
  preset?: string | null;
  onChatSelected?: (fileName: string) => void;
  startGeneration: (input: StartGenerationInput) => Promise<unknown>;
}

export interface ChatActions {
  isSaving: boolean;
  saveMessage: (index: number, message: ChatMessage) => Promise<void>;
  deleteMessage: (index: number) => Promise<void>;
  toggleHidden: (index: number, message: ChatMessage) => Promise<void>;
  selectSwipe: (index: number, swipeId: number) => Promise<void>;
  generateSwipe: () => Promise<void>;
  branchAt: (upto?: number, swipeId?: number) => Promise<void>;
  sendText: (text: string, attachments?: readonly ChatAttachment[]) => Promise<void>;
  newChat: () => Promise<void>;
}

function severityKind(severity: string | undefined): ToastKind {
  return severity === 'success' || severity === 'warning' || severity === 'error'
    ? severity
    : 'info';
}

function applySlashEffects(effects: readonly SlashEffect[]): void {
  for (const effect of effects) {
    if (effect.kind !== 'toast') continue;
    const title = effect.title?.trim() || effect.text?.trim() || '命令';
    const description = effect.title && effect.text ? effect.text : undefined;
    toast[severityKind(effect.severity)](title, description ? { description } : undefined);
  }
}

export function useChatActions(options: UseChatActionsOptions): ChatActions {
  const { character, fileName, chat, userName, preset, onChatSelected, startGeneration } = options;
  const queryClient = useQueryClient();
  const saveMutation = useSaveChat();
  const createMutation = useCreateChat();
  const saveChatAsync = saveMutation.mutateAsync;
  const createChatAsync = createMutation.mutateAsync;

  const saveMessages = useCallback(
    async (messages: ChatMessage[]) => {
      if (!character || !fileName || !chat) {
        toast.error('保存失败', { description: '尚未选择聊天。' });
        return;
      }
      try {
        await saveChatAsync({ character, fileName, chat, messages });
        void queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] });
      } catch (error) {
        toast.error('保存失败', { description: errorMessage(error) });
      }
    },
    [character, fileName, chat, saveChatAsync, queryClient],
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
      await saveMessages(chat.messages.filter((_item, itemIndex) => itemIndex !== index));
      toast.info('已删除消息');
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

  const sendText = useCallback(
    async (text: string, attachments: readonly ChatAttachment[] = []) => {
      const trimmed = text.trim();
      if ((!trimmed && attachments.length === 0) || !character) return;
      if (trimmed.startsWith('/')) {
        if (attachments.length > 0) {
          toast.warning('斜杠命令不支持附件', { description: '请先移除附件再执行命令。' });
          return;
        }
        try {
          const response = await executeSlash({
            character,
            ...(fileName ? { chat: fileName } : {}),
            ...(userName ? { user_name: userName } : {}),
            ...(preset ? { preset } : {}),
            command: trimmed,
            source: 'chat_input',
          });
          const { result, chat: updatedChat } = response;
          if (updatedChat && fileName) {
            queryClient.setQueryData(chatKeys.detail(character, fileName), updatedChat);
          }
          applySlashEffects(result.effects ?? []);
          if (result.is_error) {
            toast.error('命令执行失败', {
              description: result.error_message ?? '未知错误',
            });
          } else if (result.is_aborted) {
            toast.info('命令已中止', { description: result.abort_reason ?? undefined });
          }
          const detailKey = fileName
            ? chatKeys.detail(character, fileName)
            : ([...chatKeys.details(), character] as const);
          await Promise.all([
            queryClient.invalidateQueries({ queryKey: detailKey }),
            queryClient.invalidateQueries({ queryKey: chatKeys.lists() }),
            queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] }),
          ]);
        } catch (error) {
          toast.error('命令执行失败', { description: errorMessage(error) });
        }
        return;
      }
      if (!fileName) {
        toast.warning('尚未选择对话', { description: '请先新建或选择一个对话。' });
        return;
      }
      await startGeneration({
        operation: 'normal',
        ...(trimmed ? { text: trimmed } : {}),
        ...(attachments.length > 0 ? { attachments: [...attachments] } : {}),
      });
    },
    [character, fileName, userName, preset, queryClient, startGeneration],
  );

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
    isSaving: saveMutation.isPending || createMutation.isPending,
    saveMessage,
    deleteMessage,
    toggleHidden,
    selectSwipe,
    generateSwipe,
    branchAt,
    sendText,
    newChat,
  };
}
