import { z } from 'zod';
import type { PromptAssembleResult } from '@/entities/chat';

/** Why an entry did not reach the prompt. Backend codes the UI knows; others are shown verbatim. */
const INACTIVE_REASONS: Record<string, string> = {
  disabled: '已禁用',
  'disabled in prompt order': '已禁用',
  'generation type mismatch': '生成类型不匹配',
  'generation type filtered': '生成类型不匹配',
  empty: '内容为空',
  'empty content': '内容为空',
  budget: '预算裁剪',
  'trimmed by context budget': '预算裁剪',
  'world info budget exceeded': '预算裁剪',
  'budget or group filter': '预算或分组过滤',
  marker: 'Marker 占位',
  'marker placeholder without content': 'Marker 占位',
  'prompt definition missing': '缺少提示词定义',
  no_match: '未命中关键词',
  no_keywords: '未命中关键词',
  'keys not matched': '未命中关键词',
  'no keys': '没有关键词',
  'secondary keys not satisfied': '次要关键词未满足',
  probability: '概率未触发',
  'probability missed': '概率未触发',
  cooldown: '冷却中',
  delay: '尚未到触发时机',
  'delay not reached': '尚未到触发时机',
  recursion: '递归层级已满',
  'awaiting recursion': '等待递归',
  'character filter': '角色过滤未通过',
  '@@dont_activate': '@@dont_activate',
};

const text = z.string().catch('');
const optionalText = z.string().optional().catch(undefined);
const optionalBool = z.boolean().optional().catch(undefined);
const optionalNumber = z.number().optional().catch(undefined);

/** One entry as the assembler saw it; legacy aliases stay readable for older backends. */
const entryBase = z.object({
  identifier: text,
  name: text,
  enabled: z.boolean().catch(true),
  active: optionalBool,
  activated: optionalBool,
  reason: optionalText,
  skip_reason: optionalText,
  tokens: z.number().catch(0),
  token_count: optionalNumber,
  before: optionalText,
  after: optionalText,
  raw: optionalText,
  rendered: optionalText,
  preview: optionalText,
  content_preview: optionalText,
  prompt_name: optionalText,
  comment: optionalText,
  role: optionalText,
  injection_position: optionalNumber,
  injection_depth: optionalNumber,
});

function normalizeEntry(entry: z.output<typeof entryBase>) {
  const active = entry.activated ?? entry.active ?? false;
  const reason = entry.skip_reason ?? entry.reason;
  const preview = entry.content_preview ?? entry.preview;
  return {
    identifier: entry.identifier,
    name: entry.name || entry.prompt_name || entry.comment || entry.identifier || '（未命名条目）',
    enabled: entry.enabled,
    active,
    reason: active ? '已激活' : (INACTIVE_REASONS[reason ?? ''] ?? reason ?? '未激活'),
    tokens: entry.token_count ?? entry.tokens,
    before: entry.before ?? entry.raw ?? preview ?? '',
    after: entry.after ?? entry.rendered ?? preview ?? '',
  };
}

export const inspectorEntrySchema = entryBase.transform(normalizeEntry);

export const worldEntrySchema = entryBase
  .extend({
    uid: optionalNumber,
    world: optionalText,
    book: text.optional().catch(undefined),
    keys: z.array(z.string()).catch([]),
    matched_keys: z.array(z.string()).optional().catch(undefined),
    constant: optionalBool,
    position: optionalText,
    depth: optionalNumber,
  })
  .transform((entry) => {
    const identifier = entry.identifier || (entry.uid !== undefined ? String(entry.uid) : '');
    return {
      ...normalizeEntry(entry),
      identifier,
      title: entry.comment || entry.name || identifier,
      book: entry.world ?? entry.book ?? '未知世界书',
      keys: entry.matched_keys ?? entry.keys,
      constant: entry.constant ?? false,
      position: entry.position ?? '',
    };
  });

export const macroEffectSchema = z
  .object({
    name: optionalText,
    macro_name: optionalText,
    macro: optionalText,
    before: optionalText,
    after: optionalText,
    raw: optionalText,
    resolved: optionalText,
    changed: optionalBool,
  })
  .transform((effect) => ({
    name: effect.name || effect.macro_name || effect.macro || '宏',
    before: effect.before ?? effect.raw ?? '',
    after: effect.after ?? effect.resolved ?? '',
  }));

export const regexEffectSchema = z
  .object({
    id: optionalText,
    name: optionalText,
    hits: optionalNumber,
    count: optionalNumber,
    script_name: optionalText,
    placement: optionalText,
    matched: optionalBool,
    before_preview: optionalText,
    after_preview: optionalText,
  })
  .transform((effect) => ({
    id: effect.id ?? effect.script_name ?? effect.name ?? '',
    name: effect.name ?? effect.script_name ?? effect.id ?? '未命名脚本',
    hits: effect.count ?? effect.hits ?? (effect.matched ? 1 : 0),
  }));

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
