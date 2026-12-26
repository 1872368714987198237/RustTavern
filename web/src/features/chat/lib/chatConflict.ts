/**
 * Parses the structured payload of an HTTP 409 `conflict` response from
 * `PUT /api/v1/chats/{character}/{file}`.
 */
import type { ChatMessage, ChatMetadata } from '@/entities/chat';
import { isApiError } from '@/shared/api';

export interface ChatConflictPayload {
  currentHash: string;
  latestMessages: ChatMessage[] | null;
  latestMetadata: ChatMetadata | null;
}

export function parseChatConflict(error: unknown): ChatConflictPayload | null {
  if (!isApiError(error)) return null;
  if (error.status !== 409 && error.code !== 'conflict') return null;
  const details = error.details;
  if (details === null || typeof details !== 'object' || Array.isArray(details)) {
    return { currentHash: '', latestMessages: null, latestMetadata: null };
  }
  const record = details as Record<string, unknown>;
  return {
    currentHash: typeof record.current_hash === 'string' ? record.current_hash : '',
    latestMessages: Array.isArray(record.latest_messages)
      ? (record.latest_messages as ChatMessage[])
      : null,
    latestMetadata: (record.latest_metadata as ChatMetadata | undefined) ?? null,
  };
}
