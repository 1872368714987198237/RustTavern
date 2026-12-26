/**
 * Consumes `GET /api/v1/stream/{id}` frames into the chat store. Shared by
 * local generations and read-only remote stream follow (`readOnly: true`).
 */
import { useCallback } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { sseMessages } from '@/shared/api';
import { toast } from '@/shared/model/uiStore';
import { errorMessage, streamUrl } from '../api';
import { computeStreamMetrics } from '../lib/streamMetrics';
import { parseGenerationFrame, type TokenUsage } from '../lib/streamFrames';
import { applyToolResultFrame } from '../lib/toolRunFrames';
import { useChatStore } from './chatStore';
import { handleToolCallFrame } from './streamToolHandler';
import type { DelegatedToolHandler } from './generationStreamTypes';
import { chatKeys } from './useChatQueries';

export interface ConsumeGenerationOptions {
  readOnly?: boolean;
  onDelegatedToolCall?: DelegatedToolHandler;
}

export function useGenerationConsumer() {
  const queryClient = useQueryClient();

  const invalidate = useCallback(
    async (targetCharacter: string, targetChat: string | null) => {
      const work = [
        queryClient.invalidateQueries({ queryKey: chatKeys.lists() }),
        queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] }),
      ];
      if (targetChat) {
        work.push(
          queryClient.invalidateQueries({ queryKey: chatKeys.detail(targetCharacter, targetChat) }),
        );
      }
      await Promise.all(work);
    },
    [queryClient],
  );

  return useCallback(
    async (
      streamId: string,
      generationId: string,
      controller: AbortController,
      targetCharacter: string,
      targetChat: string | null,
      startedAt: number,
      options: ConsumeGenerationOptions = {},
    ) => {
      let lastUsage: TokenUsage | null = null;
      let firstTokenAt: number | null = null;
      const markFirstToken = () => {
        const now = Date.now();
        firstTokenAt = now;
        useChatStore
          .getState()
          .setLastStreamMetrics({ ttftMs: Math.max(0, now - startedAt), tokensPerSec: null });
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
            if (!options.readOnly) {
              handleToolCallFrame(generationId, frame, options.onDelegatedToolCall);
            }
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
      }
    },
    [invalidate],
  );
}
