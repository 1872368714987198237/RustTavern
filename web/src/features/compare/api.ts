/**
 * `/api/v1/generation/compare` and stream helpers; HTTP/SSE goes through `@/shared/api`.
 * Wire shapes are local until the Rust ts-rs bindings land.
 */

import { buildUrl, pathSegment, post, sseMessages } from '@/shared/api';
import type { SseMessage } from '@/shared/api';

export interface CompareRequest {
  character: string;
  chat: string;
  text?: string;
  profile_ids: string[];
}

export interface CompareItem {
  profile_id: string;
  profile_name: string;
  model: string;
  generation_id: string;
  stream_id: string;
}

export interface CompareStartResult {
  items: CompareItem[];
}

export function startCompare(body: CompareRequest, signal?: AbortSignal): Promise<CompareStartResult> {
  return post<CompareStartResult>('/generation/compare', body, { signal });
}

/** Best-effort server cancellation for one comparison generation. */
export function abortGeneration(generationId: string): Promise<unknown> {
  return post('/generation/abort', { generation_id: generationId });
}

/** Full `/api/v1/stream/{id}` path for one comparison stream. */
export function streamUrl(streamId: string): string {
  return buildUrl(`/stream/${pathSegment(streamId)}`);
}

/**
 * Streams one comparison generation through the shared SSE client.
 * Wraps `sseMessages` so callers only pass the stream id returned by `startCompare`.
 */
export function openEventStream(streamId: string, signal?: AbortSignal): AsyncGenerator<SseMessage> {
  return sseMessages(streamUrl(streamId), { signal });
}
