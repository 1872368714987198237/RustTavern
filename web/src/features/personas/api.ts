import { get, patch } from '@/shared/api';
import type { RequestOptions } from '@/shared/api';
import type { PersonaSummary, SettingsResponse } from './types';

export function listPersonas(options?: RequestOptions): Promise<PersonaSummary[]> {
  return get<PersonaSummary[]>('/personas', options);
}

export function getSettings(options?: RequestOptions): Promise<SettingsResponse> {
  return get<SettingsResponse>('/settings', options);
}

export function patchSettings(patchBody: Record<string, unknown>): Promise<SettingsResponse> {
  return patch<SettingsResponse>('/settings', { patch: patchBody });
}
