import { buildUrl, get, patch, put } from '@/shared/api';
import type { RequestOptions } from '@/shared/api';
import type { SettingsResponse, VariablesResponse } from './types';

export function getSettings(options?: RequestOptions): Promise<SettingsResponse> {
  return get<SettingsResponse>('/settings', options);
}

export function patchSettings(patchBody: Record<string, unknown>): Promise<SettingsResponse> {
  return patch<SettingsResponse>('/settings', { patch: patchBody });
}

export function getVariables(options?: RequestOptions): Promise<VariablesResponse> {
  return get<VariablesResponse>('/variables', options);
}

export function putGlobalVariables(global: Record<string, unknown>): Promise<VariablesResponse> {
  return put<VariablesResponse>('/variables', { global });
}

/** `GET /api/v1/health` answers plain-text `ok`; a failed probe reads as offline, not an error. */
export async function getHealth(signal?: AbortSignal): Promise<boolean> {
  try {
    const response = await fetch(buildUrl('/health'), { method: 'GET', signal });
    if (!response.ok) return false;
    return (await response.text()).trim() === 'ok';
  } catch (error) {
    if (signal?.aborted) throw error;
    return false;
  }
}
