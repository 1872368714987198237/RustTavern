import type {
  ActiveConnectionSummary,
  ConnectionModelsRequest,
  ConnectionProfile,
  ConnectionProfileUpsertRequest,
} from '@/generated';
import { parseApiFormat, type ApiFormat, type ConnectionSnapshot } from '../types';

export const REASONING_EFFORTS = ['auto', 'low', 'medium', 'high'] as const;
export type ReasoningEffort = (typeof REASONING_EFFORTS)[number];

export const REASONING_LABELS: Record<ReasoningEffort, string> = {
  auto: '自动',
  low: '低',
  medium: '中',
  high: '高',
};

export interface ConnectionProfileDraft {
  name: string;
  format: ApiFormat;
  url: string;
  reverse_proxy: string;
  model: string;
  /** Write-only: empty means keep the existing profile secret. Never stored in Query cache. */
  api_key: string;
  secret_id: string;
  reasoning_effort: ReasoningEffort;
  show_thoughts: boolean;
  models_cache: string[];
}

export function parseReasoningEffort(value: string | null | undefined): ReasoningEffort {
  const normalized = value?.trim().toLowerCase();
  return normalized && (REASONING_EFFORTS as readonly string[]).includes(normalized)
    ? (normalized as ReasoningEffort)
    : 'auto';
}

export function draftFromProfile(profile: ConnectionProfile | null): ConnectionProfileDraft {
  return {
    name: profile?.name ?? '',
    format: parseApiFormat(profile?.format),
    url: profile?.url ?? '',
    reverse_proxy: profile?.reverse_proxy ?? '',
    model: profile?.model ?? '',
    api_key: '',
    secret_id: profile?.secret_id ?? '',
    reasoning_effort: parseReasoningEffort(profile?.reasoning_effort),
    show_thoughts: profile?.show_thoughts ?? true,
    models_cache: profile?.models_cache ?? [],
  };
}

/** Builds the POST/PUT profile body; `api_key` is only included when typed. */
export function buildUpsertRequest(
  draft: ConnectionProfileDraft,
  profile: ConnectionProfile | null,
  activate: boolean,
): ConnectionProfileUpsertRequest {
  const apiKey = draft.api_key.trim();
  return {
    ...(profile ? { id: profile.id } : {}),
    name: draft.name.trim(),
    format: draft.format,
    url: draft.url.trim(),
    model: draft.model.trim(),
    reverse_proxy: draft.reverse_proxy.trim(),
    secret_id: draft.secret_id,
    ...(apiKey ? { api_key: apiKey } : {}),
    reasoning_effort: draft.reasoning_effort,
    show_thoughts: draft.show_thoughts,
    models_cache: draft.models_cache,
    activate,
  };
}

/** Builds `POST /connections/models`; an inline key overrides any bound secret. */
export function buildModelsRequest(
  draft: ConnectionProfileDraft,
  profileId: string | null,
): ConnectionModelsRequest {
  const apiKey = draft.api_key.trim();
  return {
    profile_id: profileId,
    format: draft.format,
    url: draft.url.trim(),
    reverse_proxy: draft.reverse_proxy.trim(),
    secret_id: apiKey ? '' : draft.secret_id,
    api_key: apiKey || null,
  };
}

export function formatLatency(latencyMs: number): string {
  return `${latencyMs} ms`;
}

/** Adapts the backend active-connection summary to the legacy snapshot used by CalibrationCard. */
export function snapshotFromActive(active: ActiveConnectionSummary): ConnectionSnapshot {
  return {
    source: active.source,
    format: parseApiFormat(active.format),
    customUrl: active.url,
    customModel: active.model,
    showThoughts: active.show_thoughts ?? true,
    claudePromptCaching: false,
    reverseProxy: active.reverse_proxy,
  };
}
