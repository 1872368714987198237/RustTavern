/**
 * Starts a generation and consumes `GET /api/v1/stream/{id}` through
 * `sseMessages`. Also follows another client's `generation_started` event
 * read-only while this workspace is idle on the same `(character, chat)`.
 */
import { useCallback, useEffect, useRef } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import type { ChatMessage } from '@/entities/chat';
import { subscribeRemoteGenerationStarted } from '@/shared/lib/remoteSync';
import { toast } from '@/shared/model/uiStore';
import {
  abortGeneration,
  errorMessage,
  startGeneration,
  type GenerationOperation,
  type GenerationStartResult,
} from '../api';
import { buildGenerationStartRequest } from '../lib/generationRequest';
import { streamTargetFor } from '../lib/streamTarget';
import { useChatStore } from './chatStore';
import type {
  ChatStreamControls,
  DelegatedToolHandler,
  GenerationStreamControls,
  StartGenerationInput,
} from './generationStreamTypes';
import { chatKeys } from './useChatQueries';
import { useGenerationConsumer } from './useGenerationConsumer';

export { streamTargetFor };
export type { ChatStreamControls, DelegatedToolHandler, StartGenerationInput };

const OPERATIONS: readonly GenerationOperation[] = [
  'normal',
  'continue',
  'impersonate',
  'swipe',
  'regenerate',
  'quiet',
];

function toOperation(value: unknown): GenerationOperation {
  return typeof value === 'string' && (OPERATIONS as readonly string[]).includes(value)
    ? (value as GenerationOperation)
    : 'normal';
}

export interface UseGenerationStreamOptions {
  character: string | null;
  chat: string | null;
  messages: readonly ChatMessage[];
  userName?: string | null;
  preset?: string | null;
  delegatedTools?: readonly unknown[];
  onDelegatedToolCall?: DelegatedToolHandler;
}

export function useGenerationStream(options: UseGenerationStreamOptions): GenerationStreamControls {
  const { character, chat, messages, userName, preset, delegatedTools } = options;
  const queryClient = useQueryClient();
  const controllerRef = useRef<AbortController | null>(null);
  const onDelegatedRef = useRef(options.onDelegatedToolCall);
  onDelegatedRef.current = options.onDelegatedToolCall;
  const messagesRef = useRef(messages);
  messagesRef.current = messages;
  const isStreaming = useChatStore((state) => state.streaming !== null);
  const consume = useGenerationConsumer();

  useEffect(() => () => {
    controllerRef.current?.abort();
    controllerRef.current = null;
    if (useChatStore.getState().streaming) useChatStore.getState().clearStreaming();
  }, []);

  // Cross-device follow: attach read-only to a remote generation on this chat.
  useEffect(() => {
    if (!character || !chat) return;
    return subscribeRemoteGenerationStarted((detail) => {
      if (detail.character !== character || detail.chatFile !== chat) return;
      if (useChatStore.getState().streaming) return;
      const controller = new AbortController();
      controllerRef.current?.abort();
      controllerRef.current = controller;
      const startedAt = Date.now();
      useChatStore.getState().startStreaming({
        generationId: detail.generationId,
        streamId: detail.generationId,
        operation: toOperation(detail.payload.operation),
        character,
        chat,
        targetIndex: messagesRef.current.length,
        replaceExisting: false,
        remote: true,
      });
      void consume(detail.generationId, detail.generationId, controller, character, chat, startedAt, {
        readOnly: true,
      }).finally(() => {
        if (controllerRef.current === controller) controllerRef.current = null;
      });
    });
  }, [character, chat, consume]);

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
      void consume(result.stream_id, result.generation_id, controller, character, chat, startedAt, {
        onDelegatedToolCall: onDelegatedRef.current,
      }).finally(() => {
        if (controllerRef.current === controller) controllerRef.current = null;
      });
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

  /** Stops following locally without aborting the remote generation. */
  const detach = useCallback(() => {
    controllerRef.current?.abort();
    controllerRef.current = null;
  }, []);

  return { isStreaming, start, abort, detach };
}
