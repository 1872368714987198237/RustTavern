/**
 * Starts a generation and consumes `GET /api/v1/stream/{id}` through
 * `sseMessages`. Deltas/html frames land in the chat store so only the
 * streaming row re-renders; on `done` the chat queries are invalidated first
 * and the streaming row is cleared once the persisted reply is in cache.
 */
import { useCallback, useEffect, useRef } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import type { ChatMessage } from '@/entities/chat';
import { sseMessages } from '@/shared/api';
import { toast } from '@/shared/model/uiStore';
import {
  abortGeneration,
  errorMessage,
  startGeneration,
  streamUrl,
  type GenerationStartResult,
} from '../api';
import { buildGenerationStartRequest } from '../lib/generationRequest';
import { computeStreamMetrics } from '../lib/streamMetrics';
import { parseGenerationFrame, type TokenUsage } from '../lib/streamFrames';
import { applyToolResultFrame } from '../lib/toolRunFrames';
import { streamTargetFor } from '../lib/streamTarget';
import { useChatStore } from './chatStore';
import { handleToolCallFrame } from './streamToolHandler';
import type { ChatStreamControls, DelegatedToolHandler, StartGenerationInput } from './generationStreamTypes';
import { chatKeys } from './useChatQueries';

export { streamTargetFor };
export type { ChatStreamControls, DelegatedToolHandler, StartGenerationInput };

export interface UseGenerationStreamOptions {
  character: string | null;
  chat: string | null;
  messages: readonly ChatMessage[];
  userName?: string | null;
  preset?: string | null;
  delegatedTools?: readonly unknown[];
  onDelegatedToolCall?: DelegatedToolHandler;
}

export function useGenerationStream(options: UseGenerationStreamOptions) {
  const { character, chat, messages, userName, preset, delegatedTools } = options;
  const queryClient = useQueryClient();
  const controllerRef = useRef<AbortController | null>(null);
  const onDelegatedRef = useRef(options.onDelegatedToolCall);
  onDelegatedRef.current = options.onDelegatedToolCall;
  const isStreaming = useChatStore((state) => state.streaming !== null);

  useEffect(() => () => {
    controllerRef.current?.abort();
    controllerRef.current = null;
    if (useChatStore.getState().streaming) useChatStore.getState().clearStreaming();
  }, []);

  const invalidate = useCallback(
    async (targetCharacter: string, targetChat: string | null) => {
      const work = [
        queryClient.invalidateQueries({ queryKey: chatKeys.lists() }),
        queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] }),
      ];
      if (targetChat) {
        work.push(queryClient.invalidateQueries({ queryKey: chatKeys.detail(targetCharacter, targetChat) }));
      }
      await Promise.all(work);
    },
    [queryClient],
  );

  const consume = useCallback(
    async (streamId: string, generationId: string, controller: AbortController, targetCharacter: string, targetChat: string | null, startedAt: number) => {
      let lastUsage: TokenUsage | null = null;
      let firstTokenAt: number | null = null;
      const markFirstToken = () => {
        const now = Date.now();
        firstTokenAt = now;
        useChatStore.getState().setLastStreamMetrics({ ttftMs: Math.max(0, now - startedAt), tokensPerSec: null });
      };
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
            if (firstTokenAt === null && (textDelta || frame.reasoning)) markFirstToken();
          } else if (frame.type === 'html') {
            store.applyHtml(frame.html, frame.text, frame.is_final);
            if (firstTokenAt === null && frame.text) markFirstToken();
          } else if (frame.type === 'tool_call_request') {
            handleToolCallFrame(generationId, frame, onDelegatedRef.current);
          } else if (frame.type === 'tool_result') {
            store.setStreamingToolRuns(
              applyToolResultFrame(useChatStore.getState().streamingToolRuns, frame),
            );
          } else if (frame.type === 'usage') {
            lastUsage = {
              prompt_tokens: frame.prompt_tokens,
              completion_tokens: frame.completion_tokens,
              ...(frame.cached_tokens !== undefined ? { cached_tokens: frame.cached_tokens } : {}),
            };
            store.applyUsage(lastUsage);
          } else if (frame.type === 'retry_scheduled') {
            const { attempt, max_retries, reason, delay_ms } = frame;
            store.setRetryNotice({ attempt, max_retries, reason, delay_ms });
          } else if (frame.type === 'done') {
            const finishedAt = Date.now();
            const usage = frame.usage ?? lastUsage;
            const previous = useChatStore.getState().streaming;
            store.finishStreaming({
              status: frame.status,
              text: frame.text,
              reasoning: frame.reasoning,
              messageIndex: frame.message_index ?? null,
              swipeId: frame.swipe_id ?? null,
              persisted: frame.persisted ?? false,
              usage,
            });
            store.setLastStreamMetrics(
              computeStreamMetrics({
                startedAt,
                firstTokenAt,
                finishedAt,
                usage,
                text: frame.text || previous?.text || '',
                reasoning: frame.reasoning || previous?.reasoning || '',
              }),
            );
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
      const tools = useChatStore.getState();
      const startedAt = Date.now();
      let result: GenerationStartResult;
      try {
        result = await startGeneration(
          buildGenerationStartRequest({
            character,
            chat,
            userName,
            preset,
            operation,
            text,
            attachments,
            quietPrompt: input.quietPrompt,
            toolsEnabled: tools.toolsEnabled,
            enabledTools: tools.enabledBuiltinTools,
            delegatedTools: delegatedTools ?? [],
          }),
        );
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
      void consume(result.stream_id, result.generation_id, controller, character, chat, startedAt);
      return result;
    },
    [character, chat, messages, userName, preset, delegatedTools, queryClient, consume],
  );

  const abort = useCallback(async () => {
    const generationId = useChatStore.getState().streaming?.generationId ?? null;
    useChatStore.getState().setRetryNotice(null);
    try {
      const result = await abortGeneration(generationId);
      if (!result.aborted) toast.info('没有正在进行的生成');
    } catch (error) {
      toast.error('停止失败', { description: errorMessage(error) });
    }
  }, []);

  return { isStreaming, start, abort };
}
