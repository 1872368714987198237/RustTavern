import { buildUrl, get, patch, post, put } from '@/shared/api';
import type { RequestOptions } from '@/shared/api';
import type { SettingsResponse, VariablesResponse } from './types';

export interface CherryImportRequest {
  /** Parsed Cherry Studio export object (or raw JSON string). */
  data: unknown;
  dry_run?: boolean;
  /** Optional override mapping every topic under one character (e.g. 「助手」). */
  target_character?: string | null;
  topic_ids?: string[] | null;
}

export interface CherryImportItem {
  assistant_name: string;
  character_name: string;
  chat_file: string;
  message_count: number;
}

export interface CherryImportResponse {
  dry_run: boolean;
  assistants_imported: number;
  chats_imported: number;
  messages_imported: number;
  warnings: string[];
  items: CherryImportItem[];
}

/** `POST /api/v1/import/cherry-studio` — dry-run preview or actual import. */
export function importCherryStudio(body: CherryImportRequest): Promise<CherryImportResponse> {
  return post<CherryImportResponse>('/import/cherry-studio', body);
}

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
