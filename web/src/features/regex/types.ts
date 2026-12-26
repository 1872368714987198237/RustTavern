import { z } from 'zod';
import { isApiError } from '@/shared/api';

export type RegexPlacement = 'ai_output' | 'user_input' | 'slash_command' | 'world_info' | 'reasoning';
export type RegexTarget = 'display' | 'prompt' | 'edit';

export interface RegexApplyRequest {
  text: string;
  placement: RegexPlacement;
  target: RegexTarget;
  depth?: number;
  streaming?: boolean;
  character?: string;
  user_name?: string;
  preset?: string;
}

export interface RegexSourceCounts {
  global: number;
  preset: number;
  character: number;
}

interface ScriptRunBase {
  id?: string;
  name: string;
}

export type ScriptRun =
  | (ScriptRunBase & { state: 'applied'; detail: { replacements: number } })
  | (ScriptRunBase & { state: 'unmatched' })
  | (ScriptRunBase & { state: 'not_active'; detail: { reason: string } })
  | (ScriptRunBase & { state: 'failed'; detail: { message: string } });

export interface RegexApplyResponse {
  text: string;
  changed: boolean;
  runs: ScriptRun[];
  sources: RegexSourceCounts;
  malformed: number;
}

export interface SettingsResponse {
  rusttavern: Record<string, unknown>;
  sillytavern: Record<string, unknown>;
  revision: { hash_algorithm: string; settings_hash: string };
}

/** Metadata of one stored global regex script; pattern and replacement text stay on the server. */
export interface RegexRuleSummary {
  index: number;
  name: string;
  id: string;
  disabled: boolean;
  display: boolean;
  prompt: boolean;
  runOnEdit: boolean;
  stage: 'text' | 'html';
  placements: string[];
  depth: string;
  readable: boolean;
}

export type RunTone = 'success' | 'neutral' | 'warning' | 'danger';

export interface RunSummary {
  label: string;
  tone: RunTone;
  detail: string;
}

const PLACEMENT_LABELS: Record<number, string> = {
  0: '显示',
  1: '用户输入',
  2: 'AI 输出',
  3: '斜杠命令',
  5: '世界书',
  6: '思维链',
};

const INACTIVE_REASONS: Record<string, string> = {
  disabled: '规则已停用',
  no_pattern: '缺少匹配模式',
  other_target: '目标不匹配（显示 / 提示词 / 编辑）',
  not_on_edit: '编辑消息时不运行',
  other_stage: '阶段不匹配（文本 / HTML）',
  not_while_streaming: '流式输出期间不运行',
  outside_depth: '超出深度范围',
  other_placement: '来源位置不匹配',
};

const recordSchema = z.record(z.string(), z.unknown());
const settingsExtensionSchema = z.object({
  extension_settings: z.object({ regex: z.array(z.unknown()) }).optional(),
});
const depthSchema = z.union([z.number(), z.string()]).nullish();
const ruleEntrySchema = z.object({
  id: z.union([z.string(), z.number()]).nullish(),
  scriptName: z.string().nullish(),
  disabled: z.boolean().nullish(),
  markdownOnly: z.boolean().nullish(),
  promptOnly: z.boolean().nullish(),
  runOnEdit: z.boolean().nullish(),
  placement: z.union([z.number(), z.string(), z.array(z.union([z.number(), z.string()]))]).nullish(),
  minDepth: depthSchema,
  maxDepth: depthSchema,
  xTauritavern: z.object({ stage: z.string().nullish() }).nullish(),
});
type RuleEntry = z.infer<typeof ruleEntrySchema>;

function parsePlacements(value: RuleEntry['placement']): string[] {
  const items =
    value === null || value === undefined
      ? []
      : Array.isArray(value)
        ? value
        : typeof value === 'string'
          ? value.split(',')
          : [value];
  const codes: number[] = [];
  for (const item of items) {
    if (typeof item === 'string' && item.trim() === '') continue;
    const code = typeof item === 'number' ? item : Number(String(item).trim());
    if (Number.isInteger(code)) codes.push(code);
  }
  return codes.map((code) => PLACEMENT_LABELS[code] ?? `位置 ${code}`);
}

function formatDepth(minValue: RuleEntry['minDepth'], maxValue: RuleEntry['maxDepth']): string {
  const toNumber = (value: RuleEntry['minDepth']): number | undefined => {
    if (typeof value === 'number' && Number.isFinite(value)) return value;
    if (typeof value === 'string' && value.trim() !== '') {
      const parsed = Number(value.trim());
      if (Number.isFinite(parsed)) return parsed;
    }
    return undefined;
  };
  const min = toNumber(minValue);
  const max = toNumber(maxValue);
  const minActive = min !== undefined && min >= 0 ? min : undefined;
  const maxActive = max !== undefined && max >= 0 ? max : undefined;
  if (minActive !== undefined && maxActive !== undefined) return `${minActive}–${maxActive}`;
  if (minActive !== undefined) return `≥ ${minActive}`;
  if (maxActive !== undefined) return `≤ ${maxActive}`;
  return '不限';
}

/** The raw stored array at `extension_settings.regex`; anything else is empty. */
export function rawGlobalRegex(sillytavern: unknown): unknown[] {
  const parsed = settingsExtensionSchema.safeParse(sillytavern);
  if (!parsed.success) return [];
  return parsed.data.extension_settings?.regex ?? [];
}

/** Summarises stored global rules without exposing their patterns or replacements. */
export function summarizeGlobalRules(sillytavern: unknown): RegexRuleSummary[] {
  return rawGlobalRegex(sillytavern).map((entry, index) => {
    const record = recordSchema.safeParse(entry);
    const parsedRule = record.success ? ruleEntrySchema.safeParse(record.data) : null;
    if (!parsedRule?.success) {
      return {
        index,
        name: `规则 #${index + 1}`,
        id: '',
        disabled: true,
        display: false,
        prompt: false,
        runOnEdit: false,
        stage: 'text',
        placements: [],
        depth: '不限',
        readable: false,
      };
    }
    const rule = parsedRule.data;
    return {
      index,
      name: rule.scriptName?.trim() || `规则 #${index + 1}`,
      id: rule.id === null || rule.id === undefined ? '' : String(rule.id),
      disabled: rule.disabled === true,
      display: rule.markdownOnly === true,
      prompt: rule.promptOnly === true,
      runOnEdit: rule.runOnEdit === true,
      stage: rule.xTauritavern?.stage === 'html' ? 'html' : 'text',
      placements: parsePlacements(rule.placement),
      depth: formatDepth(rule.minDepth, rule.maxDepth),
      readable: true,
    };
  });
}

/** Returns a copy of the stored global rules with one entry's `disabled` flag flipped. */
export function toggleGlobalRule(sillytavern: unknown, index: number, disabled: boolean): unknown[] {
  const next = [...rawGlobalRegex(sillytavern)];
  const parsed = recordSchema.safeParse(next[index]);
  if (parsed.success) next[index] = { ...parsed.data, disabled };
  return next;
}

/** Human-readable result of one script run reported by `POST /api/v1/regex/apply`. */
export function summarizeRun(run: ScriptRun): RunSummary {
  switch (run.state) {
    case 'applied':
      return { label: `命中 ${run.detail.replacements} 处`, tone: 'success', detail: '' };
    case 'unmatched':
      return { label: '未匹配', tone: 'neutral', detail: '' };
    case 'not_active':
      return { label: '未生效', tone: 'warning', detail: INACTIVE_REASONS[run.detail.reason] ?? run.detail.reason };
    case 'failed':
      return { label: '失败', tone: 'danger', detail: run.detail.message };
    default:
      return { label: '未知状态', tone: 'neutral', detail: '' };
  }
}

export function errorMessage(error: unknown): string {
  if (isApiError(error)) return error.message;
  if (error instanceof Error) return error.message;
  return '未知错误';
}
