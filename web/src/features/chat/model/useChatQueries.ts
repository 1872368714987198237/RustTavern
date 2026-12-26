/**
 * TanStack Query hooks for chat server state. Server-rendered message HTML is
 * cached by `[character, chat, index, mes, is_first, is_system]`.
 */
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import type { ChatMessage, ChatMetadata, PromptGenerationType } from '@/entities/chat';
import {
  assemblePrompt,
  createChat,
  deleteChat,
  getChat,
  listChats,
  renderMessage,
  saveChat,
  type ChatDetail,
  type RenderPlacement,
} from '../api';

export const chatKeys = {
  all: ['chat'] as const,
  lists: () => [...chatKeys.all, 'list'] as const,
  list: (character: string | null | undefined) => [...chatKeys.lists(), character ?? null] as const,
  details: () => [...chatKeys.all, 'detail'] as const,
  detail: (character: string | null | undefined, fileName: string | null | undefined) =>
    [...chatKeys.details(), character ?? null, fileName ?? null] as const,
  render: (
    character: string | null | undefined,
    chat: string | null | undefined,
    index: number,
    mes: string,
    isFirst: boolean,
    isSystem: boolean,
  ) => ['chat', 'render', character ?? null, chat ?? null, index, mes, isFirst, isSystem] as const,
  prompt: (
    character: string | null | undefined,
    chat: string | null | undefined,
    generationType: PromptGenerationType,
    userName: string | null | undefined,
    preset: string | null | undefined,
  ) => ['chat', 'prompt', character ?? null, chat ?? null, generationType, userName ?? null, preset ?? null] as const,
};

export function useChatList(
  character: string | null | undefined,
  options: { enabled?: boolean } = {},
) {
  return useQuery({
    queryKey: chatKeys.list(character),
    queryFn: ({ signal }) => listChats(character ?? undefined, signal),
    enabled: options.enabled ?? Boolean(character),
  });
}

export function useChatDetails(
  character: string | null | undefined,
  fileName: string | null | undefined,
  options: { tail?: number; before?: number } = {},
) {
  return useQuery({
    queryKey: chatKeys.detail(character, fileName),
    queryFn: ({ signal }) => {
      if (!character || !fileName) throw new Error('未选择聊天');
      return getChat(character, fileName, {
        signal,
        ...(options.tail !== undefined ? { tail: options.tail } : {}),
        ...(options.before !== undefined ? { before: options.before } : {}),
      });
    },
    enabled: Boolean(character && fileName),
  });
}

export interface RenderMessageOptions {
  character?: string | null;
  chat?: string | null;
  index: number;
  message: ChatMessage;
  isFirst: boolean;
  depth?: number;
  userName?: string | null;
  preset?: string | null;
  authorName?: string | null;
  enabled?: boolean;
}

export function useRenderedMessage(options: RenderMessageOptions) {
  const { character, chat, index, message, isFirst, depth, userName, preset, authorName, enabled = true } = options;
  const placement: RenderPlacement = message.is_user ? 'user_input' : 'ai_output';
  return useQuery({
    queryKey: chatKeys.render(character, chat, index, message.mes, isFirst, message.is_system),
    queryFn: ({ signal }) =>
      renderMessage(
        {
          text: message.mes,
          placement,
          ...(message.is_system || depth === undefined ? {} : { depth }),
          character: character ?? undefined,
          chat: chat ?? undefined,
          user_name: userName ?? undefined,
          preset: preset ?? undefined,
          author_name:
            authorName ?? (message.is_user ? (userName ?? undefined) : (character ?? undefined)),
          is_first: isFirst,
          is_system: message.is_system,
        },
        signal,
      ),
    enabled: enabled && message.mes.length > 0,
    staleTime: 5 * 60_000,
  });
}

export interface CreateChatVariables {
  character: string;
  userName?: string;
  greeting?: string;
  fileName?: string;
  messages?: ChatMessage[];
}

export function useCreateChat() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (variables: CreateChatVariables) =>
      createChat(variables.character, {
        ...(variables.fileName ? { file_name: variables.fileName } : {}),
         ...(variables.userName ? { user_name: variables.userName } : {}),
         ...(variables.greeting !== undefined ? { greeting: variables.greeting } : {}),
         ...(variables.messages !== undefined ? { messages: variables.messages } : {}),
       }),
    onSuccess: (result, variables) => {
      queryClient.setQueryData(chatKeys.detail(variables.character, result.file_name), result.chat);
      void queryClient.invalidateQueries({ queryKey: chatKeys.lists() });
    },
  });
}

export interface SaveChatVariables {
  character: string;
  fileName: string;
  chat: ChatDetail;
  messages?: ChatMessage[];
  chatMetadata?: ChatMetadata;
  /** Optimistic lock hash from the last read; omit to save unconditionally. */
  baseHash?: string | null;
}

export function useSaveChat() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (variables: SaveChatVariables) => {
      const baseHash = variables.baseHash !== undefined ? variables.baseHash : variables.chat.chat_hash;
      return saveChat(variables.character, variables.fileName, {
        user_name: variables.chat.user_name,
        create_date: variables.chat.create_date,
        chat_metadata: variables.chatMetadata ?? variables.chat.chat_metadata,
        messages: variables.messages ?? variables.chat.messages,
        ...(baseHash !== undefined && baseHash !== null ? { base_hash: baseHash } : {}),
      });
    },
    onSuccess: (result, variables) => {
      const messages = variables.messages ?? variables.chat.messages;
      const chatMetadata = variables.chatMetadata ?? variables.chat.chat_metadata;
      const next: ChatDetail = {
        ...variables.chat,
        file_name: result.file_name,
        chat_metadata: chatMetadata,
        messages,
        ...(result.chat_hash ? { chat_hash: result.chat_hash } : {}),
      };
      queryClient.setQueryData(chatKeys.detail(variables.character, result.file_name), next);
      if (result.file_name !== variables.fileName) {
        queryClient.setQueryData(chatKeys.detail(variables.character, variables.fileName), next);
      }
      void queryClient.invalidateQueries({ queryKey: chatKeys.lists() });
    },
  });
}

export function useDeleteChat() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (variables: { character: string; fileName: string }) =>
      deleteChat(variables.character, variables.fileName),
    onSuccess: (_result, variables) => {
      queryClient.removeQueries({ queryKey: chatKeys.detail(variables.character, variables.fileName) });
      void queryClient.invalidateQueries({ queryKey: chatKeys.lists() });
    },
  });
}

export interface PromptAssembleOptions {
  character: string | null | undefined;
  chat: string | null | undefined;
  userName?: string | null;
  preset?: string | null;
  generationType?: PromptGenerationType;
  enabled?: boolean;
}

export function usePromptAssemble(options: PromptAssembleOptions) {
  const generationType = options.generationType ?? 'normal';
  return useQuery({
    queryKey: chatKeys.prompt(
      options.character,
      options.chat,
      generationType,
      options.userName,
      options.preset,
    ),
    queryFn: ({ signal }) =>
      assemblePrompt(
        {
          character: options.character ?? undefined,
          chat: options.chat ?? undefined,
          user_name: options.userName ?? undefined,
          preset: options.preset ?? undefined,
          generation_type: generationType,
        },
        signal,
      ),
    enabled: Boolean(options.character) && (options.enabled ?? true),
  });
}
