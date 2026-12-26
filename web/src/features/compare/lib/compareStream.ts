/**
 * Pure parsing and live metrics for comparison streams. Frames come from
 * `GET /api/v1/stream/{id}`; unknown or malformed frames are ignored.
 */

import {
  discriminatedUnion,
  literal,
  nullable,
  number,
  object,
  optional,
  prefault,
  safeParse,
  string,
} from 'zod/mini';
import type { TokenUsage } from '@/generated';

export type CompareStatus = 'idle' | 'streaming' | 'done' | 'error' | 'stopped';

export interface CompareColumnState {
  profileId: string;
  profileName: string;
  model: string;
  status: CompareStatus;
  text: string;
  reasoning: string;
  error: string | null;
  /** Time to first streamed token in milliseconds. */
  ttftMs: number | null;
  tokens: number;
  /** Tokens per second since the first token. */
  speed: number | null;
}

export type CompareFrame =
  | { type: 'delta'; text: string; reasoning: string }
  | { type: 'html'; text: string }
  | { type: 'usage'; completion_tokens: number }
  | { type: 'done'; status: string; text: string; reasoning: string; usage: TokenUsage | null }
  | { type: 'error'; message: string };

const usageSchema = object({
  prompt_tokens: prefault(number(), 0),
  completion_tokens: prefault(number(), 0),
});

const frameSchema = discriminatedUnion('type', [
  object({
    type: literal('delta'),
    delta: optional(string()),
    text: optional(string()),
    reasoning: optional(string()),
  }),
  object({
    type: literal('html'),
    text: prefault(string(), ''),
  }),
  object({
    type: literal('usage'),
    completion_tokens: prefault(number(), 0),
  }),
  object({
    type: literal('done'),
    status: prefault(string(), 'finished'),
    text: prefault(string(), ''),
    reasoning: prefault(string(), ''),
    usage: optional(nullable(usageSchema)),
  }),
  object({
    type: literal('error'),
    message: prefault(string(), '生成失败'),
  }),
]);

/** One `data:` frame of a comparison stream; `null` for unparseable/unknown frames. */
export function parseCompareFrame(data: string): CompareFrame | null {
  let raw: unknown;
  try {
    raw = JSON.parse(data);
  } catch {
    return null;
  }
  const result = safeParse(frameSchema, raw);
  if (!result.success) return null;
  const frame = result.data;
  switch (frame.type) {
    case 'delta':
      return {
        type: 'delta',
        text: frame.text ?? frame.delta ?? '',
        reasoning: frame.reasoning ?? '',
      };
    case 'html':
      return { type: 'html', text: frame.text };
    case 'usage':
      return { type: 'usage', completion_tokens: Math.max(0, Math.floor(frame.completion_tokens)) };
    case 'done':
      return {
        type: 'done',
        status: frame.status || 'finished',
        text: frame.text,
        reasoning: frame.reasoning,
        usage: frame.usage
          ? {
              prompt_tokens: Math.max(0, Math.floor(frame.usage.prompt_tokens)),
              completion_tokens: Math.max(0, Math.floor(frame.usage.completion_tokens)),
            }
          : null,
      };
    case 'error':
      return { type: 'error', message: frame.message || '生成失败' };
  }
}

/** Rough live estimate until the provider reports real `completion_tokens`. */
export function estimateTokens(text: string, reasoning: string): number {
  const chars = text.length + reasoning.length;
  return chars === 0 ? 0 : Math.ceil(chars / 4);
}

/** Tokens per second since the first token; `null` until tokens exist. */
export function tokensPerSecond(tokens: number, elapsedMs: number): number | null {
  if (tokens <= 0) return null;
  return tokens / (Math.max(elapsedMs, 1) / 1000);
}
