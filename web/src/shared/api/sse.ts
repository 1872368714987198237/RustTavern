/**
 * Server-sent events over `fetch` + `ReadableStream`, so the `x-tt-invoke`
 * header works on `GET /api/v1/stream/{id}` and `GET /api/v1/events`
 * (the native `EventSource` cannot set headers).
 *
 * - `sseMessages`: one operation stream (`/stream/{id}`); ends with the
 *   server, never retried — a generation stream is not resumable.
 * - `subscribeEvents`: the global `/events` stream with auto-reconnect.
 */

import { ApiError, INVOKE_HEADER, INVOKE_VALUE, toApiError } from './client';

export interface SseMessage {
  /** Event name; `message` when the server did not set one. */
  event: string;
  data: string;
  id?: string;
}

export interface SseOptions {
  signal?: AbortSignal;
  /** Sent as `Last-Event-ID` so the server can replay what was missed. */
  lastEventId?: string;
}

/** Incremental `text/event-stream` parser (WHATWG rules). */
export function createSseParser() {
  let buffer = '';
  let event = '';
  let data: string[] = [];
  let id: string | undefined;

  function consume(line: string, out: SseMessage[]): void {
    if (line === '') {
      if (data.length > 0) out.push({ event: event || 'message', data: data.join('\n'), ...(id ? { id } : {}) });
      data = [];
      event = '';
      return;
    }
    if (line.startsWith(':')) return; // comment, e.g. the idle `: ping` frame
    const colon = line.indexOf(':');
    const field = colon === -1 ? line : line.slice(0, colon);
    let value = colon === -1 ? '' : line.slice(colon + 1);
    if (value.startsWith(' ')) value = value.slice(1);
    if (field === 'event') event = value;
    else if (field === 'data') data.push(value);
    else if (field === 'id' && !value.includes('\0')) id = value;
    // `retry` is owned by `subscribeEvents`' backoff; unknown fields are ignored.
  }

  return {
    /** Feed one decoded chunk; returns the events it completed. */
    push(chunk: string): SseMessage[] {
      buffer += chunk;
      const out: SseMessage[] = [];
      for (;;) {
        const lf = buffer.indexOf('\n');
        const cr = buffer.indexOf('\r');
        const at = lf === -1 ? cr : cr === -1 ? lf : Math.min(cr, lf);
        if (at === -1) break;
        // A lone trailing CR may be the first half of a CRLF split across chunks.
        if (buffer[at] === '\r' && at === buffer.length - 1) break;
        consume(buffer.slice(0, at), out);
        buffer = buffer[at] === '\r' && buffer[at + 1] === '\n' ? buffer.slice(at + 2) : buffer.slice(at + 1);
      }
      return out;
    },
  };
}

async function openStream(path: string, options: SseOptions): Promise<ReadableStream<Uint8Array>> {
  const headers = new Headers({ Accept: 'text/event-stream', [INVOKE_HEADER]: INVOKE_VALUE });
  if (options.lastEventId) headers.set('Last-Event-ID', options.lastEventId);
  const response = await fetch(path, { headers, signal: options.signal, cache: 'no-store' });
  if (!response.ok) throw await toApiError(response);
  if (!response.body) throw new ApiError(response.status, 'network_error', '事件流没有响应体');
  return response.body;
}

export async function* readSse(body: ReadableStream<Uint8Array>): AsyncGenerator<SseMessage> {
  const reader = body.getReader();
  const decoder = new TextDecoder();
  const parser = createSseParser();
  let finished = false;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) {
        finished = true;
        return;
      }
      for (const message of parser.push(decoder.decode(value, { stream: true }))) yield message;
    }
  } finally {
    // Leaving early (break / return / abort) must close the HTTP connection.
    if (!finished) await reader.cancel().catch(() => undefined);
  }
}

/** Frames of one operation stream; abort with `signal`. */
export async function* sseMessages(path: string, options: SseOptions = {}): AsyncGenerator<SseMessage> {
  yield* readSse(await openStream(path, options));
}

export type EventStreamStatus = 'connecting' | 'open' | 'retrying';

export interface SubscribeOptions extends SseOptions {
  /** Visible recovery path: the caller can show “重连中…” instead of guessing. */
  onStatus?: (status: EventStreamStatus) => void;
  /** Called before every reconnect attempt (`attempt > 0`) with the last seen id. */
  onReconnect?: (lastEventId: string | undefined) => void;
  retry?: { baseDelayMs?: number; maxDelayMs?: number };
}

/** Adds the revision cursor as a query parameter so reconnects replay missed frames. */
function reconnectPath(path: string, lastEventId: string | undefined): string {
  if (!lastEventId || !/^\d+$/.test(lastEventId)) return path;
  const separator = path.includes('?') ? '&' : '?';
  return `${path}${separator}since_revision=${encodeURIComponent(lastEventId)}`;
}

/**
 * Keeps a long-lived event stream open, reconnecting with capped exponential
 * backoff (1s → 30s). Returns a disposer.
 */
export function subscribeEvents(
  path: string,
  onMessage: (message: SseMessage) => void,
  options: SubscribeOptions = {},
): () => void {
  const controller = new AbortController();
  const baseDelay = options.retry?.baseDelayMs ?? 1000;
  const maxDelay = options.retry?.maxDelayMs ?? 30000;
  let lastEventId = options.lastEventId;
  let stopped = false;
  let wake: (() => void) | undefined;

  const forwardAbort = () => controller.abort();
  options.signal?.addEventListener('abort', forwardAbort, { once: true });
  if (options.signal?.aborted) controller.abort();

  // Aborting during the backoff wait must not leave the loop suspended.
  function sleep(ms: number) {
    const { promise, resolve } = Promise.withResolvers<void>();
    wake = resolve;
    setTimeout(resolve, ms);
    return promise;
  }

  const run = async () => {
    let attempt = 0;
    let connectedOnce = false;
    while (!stopped) {
      const reconnecting = attempt > 0 || connectedOnce;
      if (reconnecting) options.onReconnect?.(lastEventId);
      options.onStatus?.(attempt === 0 ? 'connecting' : 'retrying');
      try {
        const body = await openStream(reconnectPath(path, lastEventId), {
          signal: controller.signal,
          lastEventId,
        });
        attempt = 0;
        connectedOnce = true;
        options.onStatus?.('open');
        for await (const message of readSse(body)) {
          if (message.id) lastEventId = message.id;
          // A throwing listener is a programming error; it must not look like a dropped connection.
          try {
            onMessage(message);
          } catch (error) {
            console.error('[events] listener failed', error);
          }
        }
      } catch {
        if (controller.signal.aborted) break;
        attempt = Math.min(attempt + 1, 16);
      }
      if (stopped || controller.signal.aborted) break;
      // 1s after a clean close; 2s, 4s … capped while failing; resets after every successful open.
      await sleep(Math.min(maxDelay, baseDelay * 2 ** Math.max(attempt - 1, 0)));
    }
  };

  void run();
  return () => {
    stopped = true;
    options.signal?.removeEventListener('abort', forwardAbort);
    wake?.();
    controller.abort();
  };
}
