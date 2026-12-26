/**
 * Wave C chat productivity endpoint wrappers: cross-chat search and quick
 * replies. HTTP goes through `@/shared/api`; wire types come from `@/generated`.
 */
import { del, get, pathSegment, post, put } from '@/shared/api';
import type {
  ChatSearchRequest,
  ChatSearchResponse,
  QuickReplyDeleteResponse,
  QuickRepliesListResponse,
  QuickReplySetDto,
  SaveQuickReplySetRequest,
} from '@/generated';

export function searchChats(
  body: ChatSearchRequest,
  signal?: AbortSignal,
): Promise<ChatSearchResponse> {
  return post<ChatSearchResponse>('/search/chats', body, { signal });
}

export function listQuickReplies(signal?: AbortSignal): Promise<QuickRepliesListResponse> {
  return get<QuickRepliesListResponse>('/quick-replies', { signal });
}

export function saveQuickReplySet(
  name: string,
  body: SaveQuickReplySetRequest,
): Promise<QuickReplySetDto> {
  return put<QuickReplySetDto>(`/quick-replies/${pathSegment(name)}`, body);
}

export function deleteQuickReplySet(name: string): Promise<QuickReplyDeleteResponse> {
  return del<QuickReplyDeleteResponse>(`/quick-replies/${pathSegment(name)}`);
}
