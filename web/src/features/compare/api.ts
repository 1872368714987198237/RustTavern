/**
 * `/api/v1/generation/compare` and stream helpers; HTTP/SSE goes through `@/shared/api`.
 * Wire shapes come from the Rust `ts-rs` exports (`@/generated`).
 */

import { buildUrl, pathSegment, post, sseMessages } from '@/shared/api';
import type { SseMessage } from '@/shared/api';
import type {
  CompareStartRequest,
  CompareStartResponse,
  CompareStreamItem,
  GenerationAbortResponse,
} from '@/generated';

export type CompareRequest = CompareStartRequest;
export type CompareItem = CompareStreamItem;
export type CompareStartResult = CompareStartResponse;

export function startCompare(
  body: CompareStartRequest,
  signal?: AbortSignal,
): Promise<CompareStartResponse> {
  return post<CompareStartResponse>('/generation/compare', body, { signal });
}

/** Best-effort server cancellation for one comparison generation. */
export function abortGeneration(generationId: string): Promise<GenerationAbortResponse> {
  return post<GenerationAbortResponse>('/generation/abort', { generation_id: generationId });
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
