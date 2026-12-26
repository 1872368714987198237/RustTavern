/**
 * Typed parser for `GET /api/v1/stream/{id}` SSE frames.
 * Uses `zod/mini` (tree-shakeable) at the boundary; unknown frame shapes are ignored.
 */

import {
  array,
  boolean,
  discriminatedUnion,
  enum as zodEnum,
  extend,
  literal,
  nullable,
  number,
  object,
  optional,
  prefault,
  safeParse,
  string,
  unknown,
} from 'zod/mini';
import type { output } from 'zod/mini';

const operationSchema = zodEnum(['normal', 'swipe', 'continue', 'impersonate', 'regenerate']);

const usageSchema = object({
  prompt_tokens: prefault(number(), 0),
  completion_tokens: prefault(number(), 0),
  cached_tokens: optional(number()),
});

const toolCallSchema = object({
  index: prefault(number(), 0),
  id: prefault(string(), ''),
  name: prefault(string(), ''),
  arguments: prefault(string(), ''),
});

const frameSchema = discriminatedUnion('type', [
  object({
    type: literal('started'),
    generation_id: prefault(string(), ''),
    operation: optional(operationSchema),
  }),
  object({
    type: literal('delta'),
    delta: optional(string()),
    text: optional(string()),
    reasoning: optional(string()),
  }),
  object({
    type: literal('html'),
    html: prefault(string(), ''),
    text: prefault(string(), ''),
    is_final: prefault(boolean(), false),
  }),
  extend(toolCallSchema, { type: literal('tool_call') }),
  object({
    type: literal('tool_call_request'),
    call_id: prefault(string(), ''),
    name: prefault(string(), ''),
    arguments: prefault(string(), ''),
    delegated: prefault(boolean(), false),
  }),
  object({
    type: literal('tool_result'),
    call_id: prefault(string(), ''),
    name: prefault(string(), ''),
    ok: prefault(boolean(), false),
    content: prefault(string(), ''),
    data: optional(unknown()),
    card_kind: optional(nullable(string())),
  }),
  extend(usageSchema, { type: literal('usage') }),
  object({
    type: literal('done'),
    generation_id: optional(string()),
    status: prefault(string(), 'finished'),
    operation: optional(operationSchema),
    text: prefault(string(), ''),
    reasoning: prefault(string(), ''),
    tool_calls: optional(array(toolCallSchema)),
    usage: optional(nullable(usageSchema)),
    message_index: optional(nullable(number())),
    swipe_id: optional(nullable(number())),
    persisted: prefault(boolean(), false),
    message_text: optional(nullable(string())),
  }),
  object({
    type: literal('retry_scheduled'),
    attempt: prefault(number(), 1),
    max_retries: prefault(number(), 0),
    reason: prefault(string(), ''),
    delay_ms: prefault(number(), 0),
  }),
  object({
    type: literal('error'),
    code: optional(string()),
    message: prefault(string(), '生成失败'),
  }),
]);

export type GenerationFrame = output<typeof frameSchema>;
export type TokenUsage = output<typeof usageSchema>;
export type GenerationToolCall = output<typeof toolCallSchema>;
export type GenerationDoneFrame = Extract<GenerationFrame, { type: 'done' }>;
export type GenerationToolCallRequestFrame = Extract<GenerationFrame, { type: 'tool_call_request' }>;
export type GenerationToolResultFrame = Extract<GenerationFrame, { type: 'tool_result' }>;
export type GenerationRetryScheduledFrame = Extract<GenerationFrame, { type: 'retry_scheduled' }>;

/** One `data:` frame of a generation stream; `null` for unparseable/unknown frames. */
export function parseGenerationFrame(data: string): GenerationFrame | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(data);
  } catch {
    return null;
  }
  const result = safeParse(frameSchema, parsed);
  return result.success ? result.data : null;
}
