/**
 * Consumes one comparison stream frame by frame. Pure async loop: the hook
 * supplies identity + state callbacks so stale runs can be ignored safely.
 */

import { openEventStream } from '../api';
import {
  estimateTokens,
  parseCompareFrame,
  tokensPerSecond,
  type CompareColumnState,
  type CompareStatus,
} from '../lib/compareStream';

export interface RunCompareStreamOptions {
  streamId: string;
  profileId: string;
  generationId: string;
  controller: AbortController;
  /** False once the session was restarted/reset/stopped. */
  isCurrent: () => boolean;
  update: (profileId: string, update: (column: CompareColumnState) => CompareColumnState) => void;
  onSettled: (generationId: string) => void;
}

function describeError(error: unknown): string {
  return error instanceof Error ? error.message : '未知错误';
}

export async function runCompareStream({
  streamId,
  profileId,
  generationId,
  controller,
  isCurrent,
  update,
  onSettled,
}: RunCompareStreamOptions): Promise<void> {
  const startedAt = Date.now();
  let firstTokenAt: number | null = null;
  let receivedText = '';
  let receivedReasoning = '';
  let terminal = false;

  try {
    for await (const message of openEventStream(streamId, controller.signal)) {
      if (!isCurrent()) return;
      const frame = parseCompareFrame(message.data);
      if (!frame) continue;
      const now = Date.now();

      if (frame.type === 'delta') {
        if (!frame.text && !frame.reasoning) continue;
        receivedText += frame.text;
        receivedReasoning += frame.reasoning;
        if (firstTokenAt === null) firstTokenAt = now;
        const firstAt = firstTokenAt;
        const tokens = estimateTokens(receivedText, receivedReasoning);
        update(profileId, (column) => ({
          ...column,
          text: receivedText,
          reasoning: receivedReasoning,
          ttftMs: firstAt - startedAt,
          tokens,
          speed: tokensPerSecond(tokens, now - firstAt),
        }));
      } else if (frame.type === 'html') {
        if (!frame.text) continue;
        receivedText = frame.text;
        if (firstTokenAt === null) firstTokenAt = now;
        const firstAt = firstTokenAt;
        const tokens = estimateTokens(receivedText, receivedReasoning);
        update(profileId, (column) => ({
          ...column,
          text: receivedText,
          ttftMs: firstAt - startedAt,
          tokens,
          speed: tokensPerSecond(tokens, now - firstAt),
        }));
      } else if (frame.type === 'usage') {
        const elapsed = now - (firstTokenAt ?? startedAt);
        update(profileId, (column) => ({
          ...column,
          tokens: frame.completion_tokens,
          speed: tokensPerSecond(frame.completion_tokens, elapsed),
        }));
      } else if (frame.type === 'done') {
        terminal = true;
        onSettled(generationId);
        const finalText = frame.text || receivedText;
        const finalReasoning = frame.reasoning || receivedReasoning;
        const tokens = frame.usage?.completion_tokens || estimateTokens(finalText, finalReasoning);
        const elapsed = now - (firstTokenAt ?? startedAt);
        const status: CompareStatus =
          frame.status === 'failed' ? 'error' : frame.status === 'aborted' ? 'stopped' : 'done';
        update(profileId, (column) => ({
          ...column,
          text: finalText,
          reasoning: finalReasoning,
          status,
          error: status === 'error' ? '生成失败' : column.error,
          ttftMs: column.ttftMs ?? (firstTokenAt !== null ? firstTokenAt - startedAt : null),
          tokens,
          speed: tokensPerSecond(tokens, elapsed),
        }));
        return;
      } else if (frame.type === 'error') {
        terminal = true;
        onSettled(generationId);
        update(profileId, (column) => ({ ...column, status: 'error', error: frame.message }));
        return;
      }
    }
    if (!isCurrent() || controller.signal.aborted || terminal) return;
    onSettled(generationId);
    update(profileId, (column) => ({
      ...column,
      status: 'error',
      error: '事件流提前结束，生成未完成',
    }));
  } catch (error) {
    if (!isCurrent()) return;
    onSettled(generationId);
    if (controller.signal.aborted) {
      update(profileId, (column) => ({ ...column, status: 'stopped' }));
    } else {
      update(profileId, (column) => ({
        ...column,
        status: 'error',
        error: describeError(error),
      }));
    }
  }
}
