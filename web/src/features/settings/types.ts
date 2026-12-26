import { z } from 'zod';
import { isApiError } from '@/shared/api';
import type {
  SettingsResponse as GeneratedSettingsResponse,
  VariablesResponse as GeneratedVariablesResponse,
} from '@/generated';

export type SettingsResponse = Omit<GeneratedSettingsResponse, 'rusttavern' | 'sillytavern'> & {
  rusttavern: Record<string, unknown>;
  sillytavern: unknown;
};

export type VariablesResponse = GeneratedVariablesResponse;

export const DEFAULT_CONTINUE_NUDGE_PROMPT =
  '[Continue your last message without repeating its original content.]';

export interface ServerSettingsSnapshot {
  userName: string;
  showThoughts: boolean;
  messageTokenCountEnabled: boolean;
  continueNudgePrompt: string;
}

export type VariablesParseResult =
  | { ok: true; value: Record<string, unknown> }
  | { ok: false; error: string };

const boolLikeSchema = z.union([z.boolean(), z.number(), z.string()]).nullish();

const serverDocumentSchema = z.object({
  name1: z.string().nullish(),
  username: z.string().nullish(),
  oai_settings: z
    .object({
      show_thoughts: boolLikeSchema,
      continue_nudge_prompt: z.string().nullish(),
    })
    .optional(),
  power_user: z
    .object({
      message_token_count_enabled: boolLikeSchema,
    })
    .optional(),
});

const variablesObjectSchema = z.record(z.string(), z.unknown());

function readFlag(value: boolean | number | string | null | undefined, fallback: boolean): boolean {
  if (typeof value === 'boolean') return value;
  if (typeof value === 'number') return value !== 0;
  if (typeof value === 'string') {
    const normalized = value.trim().toLowerCase();
    if (normalized === 'true' || normalized === '1') return true;
    if (normalized === 'false' || normalized === '0' || normalized === '') return false;
  }
  return fallback;
}

export function parseServerSettings(sillytavern: unknown): ServerSettingsSnapshot {
  const parsed = serverDocumentSchema.safeParse(sillytavern);
  const document = parsed.success ? parsed.data : {};
  const oai = document.oai_settings;
  const powerUser = document.power_user;
  return {
    userName: (document.name1 || document.username || '').trim(),
    showThoughts: readFlag(oai?.show_thoughts, true),
    messageTokenCountEnabled: readFlag(powerUser?.message_token_count_enabled, false),
    continueNudgePrompt:
      typeof oai?.continue_nudge_prompt === 'string'
        ? oai.continue_nudge_prompt
        : DEFAULT_CONTINUE_NUDGE_PROMPT,
  };
}

export function patchShowThoughts(value: boolean): Record<string, unknown> {
  return { oai_settings: { show_thoughts: value } };
}

export function patchMessageTokenCount(value: boolean): Record<string, unknown> {
  return { power_user: { message_token_count_enabled: value } };
}

export function patchContinueNudgePrompt(value: string): Record<string, unknown> {
  return { oai_settings: { continue_nudge_prompt: value } };
}

export function patchUserName(value: string): Record<string, unknown> {
  return { name1: value, username: value };
}

/** The global variables editor stores a JSON object; anything else is rejected before PUT. */
export function parseVariablesJson(text: string): VariablesParseResult {
  const trimmed = text.trim();
  if (trimmed === '') return { ok: false, error: '请输入 JSON 对象，例如 {}。' };
  let parsed: unknown;
  try {
    parsed = JSON.parse(trimmed);
  } catch (cause) {
    return {
      ok: false,
      error: cause instanceof Error ? `JSON 解析失败：${cause.message}` : 'JSON 解析失败',
    };
  }
  const result = variablesObjectSchema.safeParse(parsed);
  if (!result.success) {
    return { ok: false, error: '全局变量必须是一个 JSON 对象（不能是数组、字符串或 null）。' };
  }
  return { ok: true, value: result.data };
}

export function errorMessage(error: unknown): string {
  if (isApiError(error)) return error.message;
  if (error instanceof Error) return error.message;
  return '未知错误';
}
