/**
 * Cold backup / rollback endpoint wrappers (`/api/v1/backups`).
 * HTTP goes through `@/shared/api`; the preview response is normalised so the
 * drawer tolerates both legacy string messages and SillyTavern message objects.
 */
import { del, get, pathSegment, post } from '@/shared/api';

export type BackupScope = 'all' | 'chat' | 'character' | 'settings';

export interface BackupItem {
  id: string;
  scope: string;
  target: string;
  character?: string;
  chat_file?: string;
  created_at: string;
  size_bytes: number;
  reason?: string;
  /** Optional list enrichment when the backend provides preview metadata. */
  message_count?: number;
  snippet?: string;
}

export interface BackupsListResponse {
  backups: BackupItem[];
}

export interface BackupCreateRequest {
  scope: 'chat' | 'character' | 'settings';
  target?: string;
  character?: string;
  chat_file?: string;
  reason?: string;
}

export interface BackupRestoreRequest {
  backup_id: string;
  safety_backup?: boolean;
}

export interface BackupRestoreResponse {
  restored: boolean;
  backup_id: string;
  safety_backup_id?: string;
  target: string;
}

export interface BackupDeleteResponse {
  deleted: boolean;
  backup_id: string;
}

export interface BackupPreviewMessage {
  name: string;
  isUser: boolean;
  text: string;
  sendDate?: string;
}

export interface BackupPreview {
  backupId: string;
  messageCount: number;
  messages: BackupPreviewMessage[];
  snippet: string;
}

export const backupKeys = {
  all: ['backups'] as const,
  list: (character: string | null, fileName: string | null) =>
    [...backupKeys.all, 'list', character ?? null, fileName ?? null] as const,
  preview: (backupId: string) => [...backupKeys.all, 'preview', backupId] as const,
};

export function listBackups(
  query: { scope?: BackupScope } = {},
  signal?: AbortSignal,
): Promise<BackupsListResponse> {
  return get<BackupsListResponse>('/backups', { query: { scope: query.scope }, signal });
}

export function createBackup(body: BackupCreateRequest): Promise<BackupItem> {
  return post<BackupItem>('/backups/create', body);
}

export function restoreBackup(body: BackupRestoreRequest): Promise<BackupRestoreResponse> {
  return post<BackupRestoreResponse>('/backups/restore', body);
}

export function deleteBackup(backupId: string): Promise<BackupDeleteResponse> {
  return del<BackupDeleteResponse>(`/backups/${pathSegment(backupId)}`);
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function toPreviewMessage(raw: unknown): BackupPreviewMessage | null {
  if (typeof raw === 'string') return { name: '', isUser: false, text: raw };
  const record = asRecord(raw);
  if (!record) return null;
  const role = typeof record.role === 'string' ? record.role : '';
  const text =
    typeof record.mes === 'string'
      ? record.mes
      : typeof record.text === 'string'
        ? record.text
        : typeof record.content === 'string'
          ? record.content
          : '';
  const name =
    typeof record.name === 'string'
      ? record.name
      : typeof record.character_name === 'string'
        ? record.character_name
        : '';
  const sendDate =
    typeof record.send_date === 'string'
      ? record.send_date
      : typeof record.created_at === 'string'
        ? record.created_at
        : undefined;
  return {
    name,
    isUser: typeof record.is_user === 'boolean' ? record.is_user : role === 'user',
    text,
    ...(sendDate ? { sendDate } : {}),
  };
}

/** `GET /api/v1/backups/preview?backup_id=…` with tolerant response decoding. */
export async function previewBackup(backupId: string, signal?: AbortSignal): Promise<BackupPreview> {
  const raw = await get<unknown>('/backups/preview', { query: { backup_id: backupId }, signal });
  const record = asRecord(raw);
  const rawMessages = Array.isArray(raw)
    ? raw
    : record
      ? (record.messages ?? record.items ?? record.recent ?? [])
      : [];
  const messages = (Array.isArray(rawMessages) ? rawMessages : [])
    .map(toPreviewMessage)
    .filter((message): message is BackupPreviewMessage => message !== null);
  const countCandidate = record ? (record.message_count ?? record.total ?? record.count) : undefined;
  const messageCount = typeof countCandidate === 'number' ? countCandidate : messages.length;
  const snippetCandidate = record?.snippet;
  const snippet =
    typeof snippetCandidate === 'string'
      ? snippetCandidate
      : (messages.map((message) => message.text).find((text) => text.trim().length > 0) ?? '').slice(0, 120);
  return { backupId, messageCount, messages, snippet };
}
