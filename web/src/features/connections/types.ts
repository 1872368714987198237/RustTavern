import { z } from 'zod';
import { isApiError } from '@/shared/api';
import type { SettingsResponse as GeneratedSettingsResponse } from '@/generated';

export const API_FORMATS = ['openai_compat', 'openai_responses', 'claude_messages', 'gemini_interactions'] as const;
export type ApiFormat = (typeof API_FORMATS)[number];

export interface FormatMeta {
  label: string;
  short: string;
  suffix: string;
  accent: string;
}

export const FORMAT_META: Record<ApiFormat, FormatMeta> = {
  openai_compat: { label: 'OpenAI 兼容', short: 'OA', suffix: '/chat/completions', accent: '#4d6bfe' },
  openai_responses: { label: 'OpenAI Responses', short: 'RS', suffix: '/responses', accent: '#10a37f' },
  claude_messages: { label: 'Claude Messages', short: 'CL', suffix: '/messages', accent: '#d97757' },
  gemini_interactions: { label: 'Gemini Interactions', short: 'GM', suffix: '/interactions', accent: '#34a853' },
};

export type SettingsResponse = Omit<GeneratedSettingsResponse, 'rusttavern' | 'sillytavern'> & {
  rusttavern: Record<string, unknown>;
  sillytavern: unknown;
};

export interface ConnectionSnapshot {
  source: string;
  format: ApiFormat;
  customUrl: string;
  customModel: string;
  showThoughts: boolean;
  claudePromptCaching: boolean;
  reverseProxy: string;
}

export interface ConnectionDraft {
  custom_url: string;
  custom_model: string;
  custom_api_format: ApiFormat;
  show_thoughts: boolean;
  custom_claude_prompt_caching: boolean;
}

export interface CalibrationEntry {
  key: string;
  ratio: number;
  samples: number;
  active: boolean;
}

export type ConnectionStatus = 'ready' | 'incomplete' | 'inactive';

const oaiSettingsSchema = z.object({
  chat_completion_source: z.string().nullish(),
  custom_url: z.string().nullish(),
  custom_model: z.string().nullish(),
  custom_api_format: z.string().nullish(),
  show_thoughts: z.union([z.boolean(), z.number(), z.string()]).nullish(),
  custom_claude_prompt_caching: z.union([z.boolean(), z.number(), z.string()]).nullish(),
  reverse_proxy: z.string().nullish(),
});

const documentSchema = z.object({
  oai_settings: oaiSettingsSchema.optional(),
});

const calibrationEntrySchema = z.object({
  ratio: z.number(),
  samples: z.number(),
});

const calibrationDocumentSchema = z.object({
  xTauritavern: z
    .object({
      tokenCalibration: z.record(z.string(), z.unknown()).optional(),
    })
    .optional(),
});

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

/** Anything outside the locked four formats falls back to OpenAI-compatible. */
export function parseApiFormat(value: unknown): ApiFormat {
  return typeof value === 'string' && (API_FORMATS as readonly string[]).includes(value)
    ? (value as ApiFormat)
    : 'openai_compat';
}

export function parseConnectionSnapshot(sillytavern: unknown): ConnectionSnapshot {
  const parsed = documentSchema.safeParse(sillytavern);
  const oai = parsed.success ? parsed.data.oai_settings : undefined;
  return {
    source: oai?.chat_completion_source ?? '',
    format: parseApiFormat(oai?.custom_api_format),
    customUrl: oai?.custom_url ?? '',
    customModel: oai?.custom_model ?? '',
    showThoughts: readFlag(oai?.show_thoughts, true),
    claudePromptCaching: readFlag(oai?.custom_claude_prompt_caching, false),
    reverseProxy: oai?.reverse_proxy ?? '',
  };
}

export function draftFromSnapshot(snapshot: ConnectionSnapshot, format: ApiFormat = snapshot.format): ConnectionDraft {
  return {
    custom_url: snapshot.customUrl,
    custom_model: snapshot.customModel,
    custom_api_format: format,
    show_thoughts: snapshot.showThoughts,
    custom_claude_prompt_caching: snapshot.claudePromptCaching,
  };
}

export function isActiveFormat(snapshot: ConnectionSnapshot, format: ApiFormat): boolean {
  return snapshot.source === 'custom' && snapshot.format === format;
}

export function isConnectionReady(snapshot: ConnectionSnapshot): boolean {
  const endpoint = snapshot.customUrl.trim() || snapshot.reverseProxy.trim();
  return endpoint.length > 0 && snapshot.customModel.trim().length > 0;
}

export function connectionStatus(snapshot: ConnectionSnapshot, format: ApiFormat): ConnectionStatus {
  if (!isActiveFormat(snapshot, format)) return 'inactive';
  return isConnectionReady(snapshot) ? 'ready' : 'incomplete';
}

export type ConnectionPatch = {
  oai_settings: {
    chat_completion_source: 'custom';
    custom_url: string;
    custom_model: string;
    custom_api_format: ApiFormat;
    show_thoughts: boolean;
    custom_claude_prompt_caching: boolean;
  };
};

/** Patch body sent under `PATCH /api/v1/settings`'s `patch` field. */
export function buildConnectionPatch(draft: ConnectionDraft): ConnectionPatch {
  return {
    oai_settings: {
      chat_completion_source: 'custom',
      custom_url: draft.custom_url.trim(),
      custom_model: draft.custom_model.trim(),
      custom_api_format: draft.custom_api_format,
      show_thoughts: draft.show_thoughts,
      custom_claude_prompt_caching:
        draft.custom_api_format === 'claude_messages' ? draft.custom_claude_prompt_caching : false,
    },
  };
}

export function endpointPreview(rawUrl: string, format: ApiFormat): string {
  let url = rawUrl.trim();
  while (url.endsWith('/')) url = url.slice(0, -1);
  if (url === '') return '未配置端点';
  if (format === 'gemini_interactions') {
    const base = url.endsWith('/v1') || url.endsWith('/v1beta') ? url : `${url}/v1beta`;
    return `${base}/interactions`;
  }
  return `${url}${FORMAT_META[format].suffix}`;
}

export function endpointHint(rawUrl: string, format: ApiFormat): string | null {
  let url = rawUrl.trim();
  while (url.endsWith('/')) url = url.slice(0, -1);
  if (url === '' || url.endsWith('/v1') || url.endsWith('/v1beta')) return null;
  return format === 'gemini_interactions'
    ? '端点末尾没有 /v1beta 时，后端会自动补 /v1beta。'
    : '端点通常以 /v1 结尾；若请求失败，试试在末尾加 /v1。';
}

/** Matches `calibration::connection_key` on the Rust side: `custom|model|url`. */
export function activeConnectionKey(snapshot: ConnectionSnapshot): string {
  const model = snapshot.customModel.trim();
  const url = snapshot.customUrl.trim() || snapshot.reverseProxy.trim();
  return `custom|${model}|${url}`;
}

export function parseCalibrations(sillytavern: unknown, snapshot: ConnectionSnapshot): CalibrationEntry[] {
  const document = calibrationDocumentSchema.safeParse(sillytavern);
  const table = document.success ? document.data.xTauritavern?.tokenCalibration : undefined;
  if (!table) return [];
  const activeKey = activeConnectionKey(snapshot);
  const entries: CalibrationEntry[] = [];
  for (const [key, raw] of Object.entries(table)) {
    const parsed = calibrationEntrySchema.safeParse(raw);
    if (!parsed.success) continue;
    const { ratio, samples } = parsed.data;
    if (!Number.isFinite(ratio) || ratio <= 0 || !Number.isFinite(samples) || samples <= 0) continue;
    entries.push({
      key,
      ratio: Math.min(4, Math.max(0.25, ratio)),
      samples: Math.trunc(samples),
      active: key === activeKey,
    });
  }
  entries.sort((left, right) => Number(right.active) - Number(left.active) || left.key.localeCompare(right.key));
  return entries;
}

export function formatRatio(ratio: number): string {
  return `${ratio.toFixed(2)}×`;
}

export function errorMessage(error: unknown): string {
  if (isApiError(error)) return error.message;
  if (error instanceof Error) return error.message;
  return '未知错误';
}
