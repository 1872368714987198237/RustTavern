import { useMemo } from 'react';
import { useQuery } from '@tanstack/react-query';
import type { ActiveConnectionSummary } from '@/generated';
import { useConnectionsOverview } from '@/features/connections';
import { getSettings } from '@/features/settings/api';

export interface ChatShellSettings {
  userName: string;
  model: string;
  preset: string;
  reasoningEffort: string;
  showThoughts: boolean;
  maxContext: number | null;
  loaded: boolean;
}

type JsonRecord = Record<string, unknown>;

function asRecord(value: unknown): JsonRecord {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? (value as JsonRecord)
    : {};
}

/** SillyTavern keeps a few keys top-level and the rest under `oai_settings`. */
function readSetting(document: JsonRecord, key: string): unknown {
  const top = document[key];
  if (top !== undefined && top !== null) return top;
  return asRecord(document.oai_settings)[key];
}

function readText(value: unknown): string {
  return typeof value === 'string' ? value.trim() : '';
}

function readPositiveNumber(value: unknown): number | null {
  return typeof value === 'number' && Number.isFinite(value) && value > 0 ? value : null;
}

function readFlag(value: unknown, fallback: boolean): boolean {
  if (typeof value === 'boolean') return value;
  if (typeof value === 'number') return value !== 0;
  if (typeof value === 'string') {
    const normalized = value.trim().toLowerCase();
    if (normalized === 'true' || normalized === '1') return true;
    if (normalized === 'false' || normalized === '0' || normalized === '') return false;
  }
  return fallback;
}

export function parseChatShellSettings(
  sillytavern: unknown,
): Omit<ChatShellSettings, 'loaded'> {
  const document = asRecord(sillytavern);
  const name1 = readText(document.name1);
  const fallbackName = readText(document.username);
  return {
    userName: name1 || fallbackName,
    model: readText(readSetting(document, 'custom_model')),
    preset: readText(readSetting(document, 'preset_settings_openai')),
    reasoningEffort: readText(readSetting(document, 'reasoning_effort')),
    showThoughts: readFlag(readSetting(document, 'show_thoughts'), true),
    maxContext: readPositiveNumber(readSetting(document, 'openai_max_context')),
  };
}

/** Prefers the backend's active connection summary, falling back to legacy settings fields. */
export function mergeActiveConnection(
  base: Omit<ChatShellSettings, 'loaded'>,
  active: ActiveConnectionSummary | null | undefined,
): Omit<ChatShellSettings, 'loaded'> {
  if (!active) return base;
  return {
    ...base,
    model: active.model.trim() || base.model,
    preset: active.preset?.trim() || base.preset,
    reasoningEffort: active.reasoning_effort?.trim() || base.reasoningEffort,
    showThoughts: active.show_thoughts ?? base.showThoughts,
  };
}

/** Active model/preset/user name from the connection overview plus `GET /api/v1/settings`. */
export function useChatShellSettings(): ChatShellSettings {
  const settingsQuery = useQuery({
    queryKey: ['settings', 'chat-shell'],
    queryFn: ({ signal }) => getSettings({ signal }),
    staleTime: 60_000,
  });
  const overviewQuery = useConnectionsOverview();

  return useMemo(() => {
    const base = parseChatShellSettings(settingsQuery.data?.sillytavern);
    const merged = mergeActiveConnection(base, overviewQuery.data?.active);
    return {
      ...merged,
      loaded: settingsQuery.data !== undefined || overviewQuery.data !== undefined,
    };
  }, [settingsQuery.data, overviewQuery.data]);
}
