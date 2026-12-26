/**
 * Typed parser for `GET /api/v1/stream/{id}` SSE frames.
 * Parsed once at the boundary with zod; unknown frame shapes are ignored.
 */
import { z } from 'zod';

const operationSchema = z.enum(['normal', 'swipe', 'continue', 'impersonate', 'regenerate']);

const usageSchema = z.object({
  prompt_tokens: z.number().default(0),
  completion_tokens: z.number().default(0),
  cached_tokens: z.number().optional(),
});

const toolCallSchema = z.object({
  index: z.number().default(0),
  id: z.string().default(''),
  name: z.string().default(''),
  arguments: z.string().default(''),
});

const frameSchema = z.discriminatedUnion('type', [
  z.object({
    type: z.literal('started'),
    generation_id: z.string().default(''),
    operation: operationSchema.optional(),
  }),
  z.object({
    type: z.literal('delta'),
    delta: z.string().optional(),
    text: z.string().optional(),
    reasoning: z.string().optional(),
  }),
  z.object({
    type: z.literal('html'),
    html: z.string().default(''),
    text: z.string().default(''),
    is_final: z.boolean().default(false),
  }),
  toolCallSchema.extend({ type: z.literal('tool_call') }),
  usageSchema.extend({ type: z.literal('usage') }),
  z.object({
    type: z.literal('done'),
    generation_id: z.string().optional(),
    status: z.string().default('finished'),
    operation: operationSchema.optional(),
    text: z.string().default(''),
    reasoning: z.string().default(''),
    tool_calls: z.array(toolCallSchema).optional(),
    usage: usageSchema.nullish(),
    message_index: z.number().nullable().optional(),
    swipe_id: z.number().nullable().optional(),
    persisted: z.boolean().default(false),
    message_text: z.string().nullable().optional(),
  }),
  z.object({
    type: z.literal('error'),
    code: z.string().optional(),
    message: z.string().default('生成失败'),
  }),
]);

export type GenerationFrame = z.infer<typeof frameSchema>;
export type TokenUsage = z.infer<typeof usageSchema>;
export type GenerationToolCall = z.infer<typeof toolCallSchema>;
export type GenerationDoneFrame = Extract<GenerationFrame, { type: 'done' }>;

/** One `data:` frame of a generation stream; `null` for unparseable/unknown frames. */
export function parseGenerationFrame(data: string): GenerationFrame | null {
  let parsed: unknown;
  try {
    parsed = JSON.parse(data);
  } catch {
    return null;
  }
  const result = frameSchema.safeParse(parsed);
  return result.success ? result.data : null;
}
