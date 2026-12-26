import { get, patch, post } from '@/shared/api';
import type { RequestOptions } from '@/shared/api';
import type { RegexApplyRequest, RegexApplyResponse, SettingsResponse } from './types';

export function getSettings(options?: RequestOptions): Promise<SettingsResponse> {
  return get<SettingsResponse>('/settings', options);
}

export function patchSettings(patchBody: Record<string, unknown>): Promise<SettingsResponse> {
  return patch<SettingsResponse>('/settings', { patch: patchBody });
}

export function applyRegex(request: RegexApplyRequest): Promise<RegexApplyResponse> {
  return post<RegexApplyResponse>('/regex/apply', request);
}
