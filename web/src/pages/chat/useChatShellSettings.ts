import { useMemo } from 'react';
import { useQuery } from '@tanstack/react-query';
import { getSettings } from '@/features/settings/api';

export interface ChatShellSettings {
  userName: string;
  model: string;
  preset: string;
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
    maxContext: readPositiveNumber(readSetting(document, 'openai_max_context')),
  };
}

/** Active Custom model + preset + user name from `GET /api/v1/settings`. */
export function useChatShellSettings(): ChatShellSettings {
  const query = useQuery({
    queryKey: ['settings', 'chat-shell'],
    queryFn: ({ signal }) => getSettings({ signal }),
    staleTime: 60_000,
  });

  return useMemo(
    () => ({
      ...parseChatShellSettings(query.data?.sillytavern),
      loaded: query.data !== undefined,
    }),
    [query.data],
  );
}
