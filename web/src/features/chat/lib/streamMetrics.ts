/**
 * Pure timing/metrics helpers for one generation stream.
 */
import type { TokenUsage } from './streamFrames';

export interface StreamMetrics {
  /** Time to first streamed token/character in milliseconds. */
  ttftMs: number | null;
  /** Completion tokens per second since the first token. */
  tokensPerSec: number | null;
}

export interface ComputeStreamMetricsInput {
  startedAt: number;
  firstTokenAt: number | null;
  finishedAt: number;
  usage: TokenUsage | null;
  text: string;
  reasoning?: string;
}

function estimateCompletionTokens(text: string, reasoning: string): number {
  const chars = text.length + reasoning.length;
  return chars > 0 ? Math.max(1, Math.ceil(chars / 4)) : 0;
}

/** `ttftMs` from request start; `tokensPerSec` from usage or a char estimate. */
export function computeStreamMetrics(input: ComputeStreamMetricsInput): StreamMetrics {
  const { startedAt, firstTokenAt, finishedAt, usage, text, reasoning = '' } = input;
  const ttftMs = firstTokenAt !== null ? Math.max(0, firstTokenAt - startedAt) : null;
  const reported = usage?.completion_tokens;
  const tokens =
    typeof reported === 'number' && Number.isFinite(reported) && reported > 0
      ? reported
      : estimateCompletionTokens(text, reasoning);
  if (tokens <= 0) return { ttftMs, tokensPerSec: null };
  const elapsedMs = finishedAt - (firstTokenAt ?? startedAt);
  if (!(elapsedMs > 0)) return { ttftMs, tokensPerSec: null };
  return { ttftMs, tokensPerSec: tokens / (elapsedMs / 1000) };
}
