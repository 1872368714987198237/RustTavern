/**
 * Starts a generation and consumes `GET /api/v1/stream/{id}` through
 * `sseMessages`. Deltas/html frames land in the chat store so only the
 * streaming row re-renders; on `done` the chat queries are invalidated first
 * and the streaming row is cleared once the persisted reply is in cache.
 */
import { useCallback, useEffect, useRef } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import type { ChatMessage } from '@/entities/chat';
import type { ChatAttachment } from '@/generated';
import { sseMessages } from '@/shared/api';
import { toast } from '@/shared/model/uiStore';
import {
  abortGeneration,
  errorMessage,
  startGeneration,
  streamUrl,
  type GenerationOperation,
  type GenerationStartResult,
} from '../api';
import { parseGenerationFrame, type TokenUsage } from '../lib/streamFrames';
import { useChatStore } from './chatStore';
import { chatKeys } from './useChatQueries';

export interface UseGenerationStreamOptions {
  character: string | null;
  chat: string | null;
  messages: readonly ChatMessage[];
  userName?: string | null;
  preset?: string | null;
}

export interface StartGenerationInput {
  operation?: GenerationOperation;
  text?: string;
  quietPrompt?: string;
  attachments?: ChatAttachment[];
}

/** Where the streamed text belongs: a new trailing row or the last reply. */
export function streamTargetFor(
  operation: GenerationOperation,
  messages: readonly ChatMessage[],
  hasUserText: boolean,
): { targetIndex: number; replaceExisting: boolean } {
  if (operation === 'normal') {
    return { targetIndex: messages.length + (hasUserText ? 1 : 0), replaceExisting: false };
  }
  if (operation === 'impersonate') {
    return { targetIndex: messages.length, replaceExisting: false };
  }
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index];
    if (message && !message.is_user && !message.is_system) {
      return { targetIndex: index, replaceExisting: true };
    }
  }
  return { targetIndex: messages.length, replaceExisting: false };
}

export function useGenerationStream(options: UseGenerationStreamOptions) {
  const { character, chat, messages, userName, preset } = options;
  const queryClient = useQueryClient();
  const controllerRef = useRef<AbortController | null>(null);
  const isStreaming = useChatStore((state) => state.streaming !== null);

  useEffect(
    () => () => {
      controllerRef.current?.abort();
      controllerRef.current = null;
      if (useChatStore.getState().streaming) useChatStore.getState().clearStreaming();
    },
    [],
  );

  const invalidate = useCallback(
    async (targetCharacter: string, targetChat: string | null) => {
      const work = [
        queryClient.invalidateQueries({ queryKey: chatKeys.lists() }),
        queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] }),
      ];
      if (targetChat) {
        work.push(
          queryClient.invalidateQueries({
            queryKey: chatKeys.detail(targetCharacter, targetChat),
          }),
        );
      }
      await Promise.all(work);
    },
    [queryClient],
  );

  const consume = useCallback(
    async (
      streamId: string,
      controller: AbortController,
      targetCharacter: string,
      targetChat: string | null,
    ) => {
      let lastUsage: TokenUsage | null = null;
      try {
        for await (const message of sseMessages(streamUrl(streamId), {
          signal: controller.signal,
        })) {
          const frame = parseGenerationFrame(message.data);
          if (!frame) continue;
          const store = useChatStore.getState();
          if (frame.type === 'delta') {
            const textDelta = frame.delta !== undefined ? frame.delta : (frame.text ?? '');
            store.applyDelta(textDelta, frame.reasoning ?? '');
          } else if (frame.type === 'html') {
            store.applyHtml(frame.html, frame.text, frame.is_final);
          } else if (frame.type === 'usage') {
            lastUsage = {
              prompt_tokens: frame.prompt_tokens,
              completion_tokens: frame.completion_tokens,
              ...(frame.cached_tokens !== undefined ? { cached_tokens: frame.cached_tokens } : {}),
            };
            store.applyUsage(lastUsage);
          } else if (frame.type === 'done') {
            store.finishStreaming({
              status: frame.status,
              text: frame.text,
              reasoning: frame.reasoning,
              messageIndex: frame.message_index ?? null,
              swipeId: frame.swipe_id ?? null,
              persisted: frame.persisted ?? false,
              usage: frame.usage ?? lastUsage,
            });
            if (controller.signal.aborted) return;
            await invalidate(targetCharacter, targetChat);
            if (frame.status === 'aborted') toast.info('已停止生成');
            useChatStore.getState().clearStreaming();
            return;
          } else if (frame.type === 'error') {
            store.failStreaming({ code: frame.code, message: frame.message });
            toast.error('生成失败', { description: frame.message });
            await invalidate(targetCharacter, targetChat).catch(() => undefined);
            useChatStore.getState().clearStreaming();
            return;
          }
        }
        // The server closed the stream without a terminal frame: surface it.
        if (!controller.signal.aborted && useChatStore.getState().streaming) {
          const message = '事件流提前结束，生成未完成';
          useChatStore.getState().failStreaming({ message });
          toast.error('生成中断', { description: message });
          await invalidate(targetCharacter, targetChat).catch(() => undefined);
          useChatStore.getState().clearStreaming();
        }
      } catch (error) {
        if (controller.signal.aborted) return;
        const message = errorMessage(error);
        useChatStore.getState().failStreaming({ message });
        toast.error('生成失败', { description: message });
        await invalidate(targetCharacter, targetChat).catch(() => undefined);
        useChatStore.getState().clearStreaming();
      } finally {
        if (controllerRef.current === controller) controllerRef.current = null;
      }
    },
    [invalidate],
  );

  const start = useCallback(
    async (input: StartGenerationInput = {}): Promise<GenerationStartResult | null> => {
      if (useChatStore.getState().streaming) {
        toast.warning('正在生成中', { description: '请等待当前生成结束或先停止生成。' });
        return null;
      }
      if (!character) {
        toast.error('无法生成', { description: '尚未选择角色。' });
        return null;
      }
      const operation = input.operation ?? 'normal';
      const text = input.text;
      const attachments = input.attachments ?? [];
      if (operation !== 'impersonate' && !chat) {
        toast.error('无法生成', { description: '尚未选择聊天。' });
        return null;
      }
      const hasUserContent = Boolean(text && text.trim().length > 0) || attachments.length > 0;
      const target = streamTargetFor(operation, messages, hasUserContent);
      let result: GenerationStartResult;
      try {
        result = await startGeneration({
          character,
          ...(chat ? { chat } : {}),
          ...(userName ? { user_name: userName } : {}),
          ...(preset ? { preset } : {}),
          operation,
          ...(text ? { text } : {}),
          ...(attachments.length > 0 ? { attachments } : {}),
          ...(input.quietPrompt ? { quiet_prompt: input.quietPrompt } : {}),
        });
      } catch (error) {
        toast.error('生成失败', { description: errorMessage(error) });
        return null;
      }
      // `start` persists the user message before returning: refetch so the
      // trailing streaming row lines up after that new message.
      if (operation === 'normal' && chat && hasUserContent) {
        await queryClient
          .refetchQueries({ queryKey: chatKeys.detail(character, chat), exact: true })
          .catch(() => undefined);
      }
      const controller = new AbortController();
      controllerRef.current?.abort();
      controllerRef.current = controller;
      const effectiveOperation = result.operation ?? operation;
      useChatStore.getState().startStreaming({
        generationId: result.generation_id,
        streamId: result.stream_id,
        operation: effectiveOperation,
        character,
        chat,
        targetIndex: target.targetIndex,
        replaceExisting: target.replaceExisting,
      });
      void consume(result.stream_id, controller, character, chat);
      return result;
    },
    [character, chat, messages, userName, preset, queryClient, consume],
  );

  const abort = useCallback(async () => {
    const generationId = useChatStore.getState().streaming?.generationId ?? null;
    try {
      const result = await abortGeneration(generationId);
      if (!result.aborted) toast.info('没有正在进行的生成');
    } catch (error) {
      toast.error('停止失败', { description: errorMessage(error) });
    }
  }, []);

  return { isStreaming, start, abort };
}
