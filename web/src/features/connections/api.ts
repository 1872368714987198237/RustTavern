import { get, patch } from '@/shared/api';
import type { RequestOptions } from '@/shared/api';
import type { SettingsResponse } from './types';

export function getSettings(options?: RequestOptions): Promise<SettingsResponse> {
  return get<SettingsResponse>('/settings', options);
}

export function patchSettings(patchBody: Record<string, unknown>): Promise<SettingsResponse> {
  return patch<SettingsResponse>('/settings', { patch: patchBody });
}
