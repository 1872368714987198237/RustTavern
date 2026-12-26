import { z } from 'zod';
import type { PromptAssembleResult } from '@/entities/chat';

/** Why an entry did not reach the prompt. Backend codes the UI knows; others are shown verbatim. */
const INACTIVE_REASONS: Record<string, string> = {
  disabled: '已禁用',
  empty: '内容为空',
  budget: '预算裁剪',
  marker: 'Marker 占位',
  no_match: '未命中关键词',
  no_keywords: '未命中关键词',
  probability: '概率未触发',
  cooldown: '冷却中',
  delay: '尚未到触发时机',
  recursion: '递归层级已满',
};

const text = z.string().catch('');
const optionalText = z.string().optional().catch(undefined);

/** One entry as the assembler saw it. Alternative spellings are tolerated until the payload settles. */
const entryBase = z.object({
  identifier: text,
  name: text,
  enabled: z.boolean().catch(true),
  active: z.boolean().catch(false),
  reason: optionalText,
  tokens: z.number().catch(0),
  token_count: z.number().optional().catch(undefined),
  before: optionalText,
  after: optionalText,
  raw: optionalText,
  rendered: optionalText,
  prompt_name: optionalText,
  comment: optionalText,
});

function normalizeEntry(entry: z.output<typeof entryBase>) {
  return {
    identifier: entry.identifier,
    name: entry.name || entry.prompt_name || entry.comment || entry.identifier || '（未命名条目）',
    enabled: entry.enabled,
    active: entry.active,
    reason: entry.active ? '已激活' : (INACTIVE_REASONS[entry.reason ?? ''] ?? entry.reason ?? '未激活'),
    tokens: entry.token_count ?? entry.tokens,
    before: entry.before ?? entry.raw ?? '',
    after: entry.after ?? entry.rendered ?? '',
  };
}

export const inspectorEntrySchema = entryBase.transform(normalizeEntry);

export const worldEntrySchema = entryBase
  .extend({
    book: text,
    keys: z.array(z.string()).catch([]),
    matched_keys: z.array(z.string()).optional().catch(undefined),
    constant: z.boolean().catch(false),
    position: optionalText,
  })
  .transform((entry) => ({
    ...normalizeEntry(entry),
    title: entry.comment || entry.name || entry.identifier,
    book: entry.book || '未知世界书',
    keys: entry.matched_keys ?? entry.keys,
    constant: entry.constant,
    position: entry.position ?? '',
  }));

export const macroEffectSchema = z
  .object({ name: text, macro: optionalText, before: text, after: text })
  .transform((effect) => ({ name: effect.name || effect.macro || '宏', before: effect.before, after: effect.after }));

export const regexEffectSchema = z
  .object({ id: text, name: text, hits: z.number().catch(0), count: z.number().optional().catch(undefined) })
  .transform((effect) => ({ id: effect.id, name: effect.name || effect.id || '未命名脚本', hits: effect.count ?? effect.hits }));

/** The optional inspector fields of `/prompt/assemble`; each degrades to "absent" on older backends. */
export const inspectorDataSchema = z
  .object({
    preset_entries: z.array(inspectorEntrySchema).catch([]),
    world_info_entries: z.array(worldEntrySchema).catch([]),
    macro_effects: z.array(macroEffectSchema).catch([]),
    regex_effects: z.array(regexEffectSchema).catch([]),
    wire_payload_preview: z.unknown().optional().catch(undefined),
  })
  .transform((data) => ({ ...data, hasPayload: data.wire_payload_preview !== undefined }));

export type InspectorEntry = z.infer<typeof inspectorEntrySchema>;
export type InspectorWorldEntry = z.infer<typeof worldEntrySchema>;
export type MacroEffect = z.infer<typeof macroEffectSchema>;
export type RegexEffect = z.infer<typeof regexEffectSchema>;
export type InspectorData = z.infer<typeof inspectorDataSchema>;

export function readInspectorData(result: PromptAssembleResult): InspectorData {
  return inspectorDataSchema.parse(result);
}

/** `max_context` of the token breakdown; 0 when the backend sent none (disables the progress bar). */
export function maxContextOf(result: PromptAssembleResult): number {
  return result.breakdown?.max_context ?? 0;
}

/** Share of the context budget used, clamped to [0, 1]. */
export function progressOf(result: PromptAssembleResult): number {
  const max = maxContextOf(result);
  return max <= 0 ? 0 : Math.min(1, result.total_tokens / max);
}

/** Case-insensitive containment over any of the haystacks; an empty query matches everything. */
export function matchesInspectorQuery(query: string, ...haystack: string[]): boolean {
  const needle = query.trim().toLowerCase();
  return needle === '' || haystack.some((value) => value.toLowerCase().includes(needle));
}
