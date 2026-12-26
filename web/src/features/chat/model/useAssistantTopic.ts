/**
 * Quick Assistant topic mutations: `POST /api/v1/assistant/ensure` creates the
 * built-in assistant card (or fetches it) and a fresh topic chat; `PATCH
 * /api/v1/assistant/topic` edits the active topic's title and system prompt.
 */
import { useCallback } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import type { AssistantEnsureRequest, AssistantTopicPatchRequest } from '@/generated';
import { toast } from '@/shared/model/uiStore';
import { ensureAssistant, errorMessage, patchAssistantTopic } from '../api';
import { useChatStore } from './chatStore';
import { chatKeys } from './useChatQueries';

export function useEnsureAssistantTopic() {
  const queryClient = useQueryClient();
  const mutation = useMutation({
    mutationFn: (request: AssistantEnsureRequest) => ensureAssistant(request),
    onSuccess: (result) => {
      useChatStore.getState().selectChat(result.character.name, result.chat ?? null);
      void queryClient.invalidateQueries({ queryKey: chatKeys.lists() });
      void queryClient.invalidateQueries({ queryKey: ['characters'] });
    },
  });
  const createTopic = useCallback(
    async (request: { title?: string; systemPrompt?: string } = {}) => {
      try {
        const result = await mutation.mutateAsync({
          create_chat: true,
          ...(request.title ? { title: request.title } : {}),
          ...(request.systemPrompt ? { system_prompt: request.systemPrompt } : {}),
        });
        toast.success('已创建纯助手话题', { description: result.chat ?? undefined });
        return result;
      } catch (error) {
        toast.error('创建纯助手话题失败', { description: errorMessage(error) });
        return null;
      }
    },
    [mutation],
  );
  return { createTopic, pending: mutation.isPending };
}

export function usePatchAssistantTopic() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (request: AssistantTopicPatchRequest) => patchAssistantTopic(request),
    onSuccess: (result) => {
      void queryClient.invalidateQueries({
        queryKey: chatKeys.detail(result.character, result.chat),
      });
      void queryClient.invalidateQueries({ queryKey: chatKeys.lists() });
      void queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] });
    },
  });
}
