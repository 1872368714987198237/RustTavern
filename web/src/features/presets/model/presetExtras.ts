import type { SamplingKey } from './presetDefaults';

/** Cards of the sampling tab. Core keys and optional keys both declare one. */
export type SamplingGroup = 'limits' | 'sampling' | 'penalties' | 'reasoning' | 'post';

export const SAMPLING_GROUP_LABELS: Record<SamplingGroup, string> = {
  limits: '上下文与输出上限',
  sampling: 'Temperature / Top-P / Top-K / Min-P',
  penalties: '惩罚项',
  reasoning: '推理与思考过程',
  post: 'Prompt 后处理',
};

export const SAMPLING_GROUP_ORDER: readonly SamplingGroup[] = ['limits', 'sampling', 'penalties', 'reasoning', 'post'];

export const SAMPLING_LABELS: Record<SamplingKey, string> = {
  openai_max_context: '最大上下文 (tokens)',
  openai_max_tokens: '最大回复 (tokens)',
  temperature: 'Temperature',
  top_p: 'Top-P',
  frequency_penalty: 'Frequency Penalty',
  presence_penalty: 'Presence Penalty',
};

export const SAMPLING_GROUP: Record<SamplingKey, SamplingGroup> = {
  openai_max_context: 'limits',
  openai_max_tokens: 'limits',
  temperature: 'sampling',
  top_p: 'sampling',
  frequency_penalty: 'penalties',
  presence_penalty: 'penalties',
};

/** Sampling keys the core six do not cover. Absent keys are written only once the user touches them. */
export interface ExtraField {
  key: string;
  label: string;
  group: SamplingGroup;
  kind: 'number' | 'select' | 'switch';
  step?: string;
  options?: readonly string[];
}

export const EXTRA_FIELDS: readonly ExtraField[] = [
  { key: 'top_k', label: 'Top-K', group: 'sampling', kind: 'number', step: '1' },
  { key: 'min_p', label: 'Min-P', group: 'sampling', kind: 'number', step: '0.01' },
  {
    key: 'reasoning_effort',
    label: 'Reasoning Effort',
    group: 'reasoning',
    kind: 'select',
    options: ['auto', 'minimal', 'low', 'medium', 'high'],
  },
  { key: 'show_thoughts', label: '显示思考过程', group: 'reasoning', kind: 'switch' },
  { key: 'squash_system_messages', label: '合并连续的系统消息', group: 'post', kind: 'switch' },
];

/** Missing keys read as `''`; untouched fields are not written back. */
export function readExtras(raw: Record<string, unknown>): Record<string, string> {
  const extras: Record<string, string> = {};
  for (const field of EXTRA_FIELDS) {
    const value = raw[field.key];
    if (value === undefined || value === null) continue;
    extras[field.key] = field.kind === 'switch' ? String(value === true) : String(value);
  }
  return extras;
}

export type ExtraValues = Record<string, number | string | boolean>;

/** `null` when a touched number field is not a valid number (the save is refused, never guessed). */
export function parseExtras(extras: Record<string, string>): ExtraValues | null {
  const values: ExtraValues = {};
  for (const field of EXTRA_FIELDS) {
    if (!(field.key in extras)) continue;
    const text = extras[field.key] ?? '';
    if (field.kind === 'switch') {
      values[field.key] = text === 'true';
    } else if (field.kind === 'number') {
      if (text.trim() === '') return null;
      const number = Number(text);
      if (!Number.isFinite(number)) return null;
      values[field.key] = number;
    } else {
      values[field.key] = text;
    }
  }
  return values;
}
