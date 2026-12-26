import { afterEach, describe, expect, it, vi } from 'vitest';
import { createSseParser, readSse, sseMessages, subscribeEvents, type SseMessage } from './sse';

const encode = (...chunks: string[]): ReadableStream<Uint8Array> =>
  new ReadableStream({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(new TextEncoder().encode(chunk));
      controller.close();
    },
  });

const flush = async () => {
  for (let i = 0; i < 20; i++) await Promise.resolve();
};

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('createSseParser', () => {
  it('joins multi-line data and names events', () => {
    const parser = createSseParser();
    expect(parser.push('event: token\ndata: {"t":1}\ndata: {"t":2}\n\n')).toEqual([
      { event: 'token', data: '{"t":1}\n{"t":2}' },
    ]);
  });

  it('ignores comments (idle ping) and defaults the event to message', () => {
    const parser = createSseParser();
    expect(parser.push(': ping\n\ndata: a\n\n')).toEqual([{ event: 'message', data: 'a' }]);
  });

  it('splits frames inside one chunk and across CR, LF and CRLF', () => {
    const parser = createSseParser();
    expect(parser.push('data: 1\r\n\r\ndata: 2\r\rdata: 3\n\n')).toEqual([
      { event: 'message', data: '1' },
      { event: 'message', data: '2' },
      { event: 'message', data: '3' },
    ]);
    // A frame cut inside a CRLF: nothing is dispatched until the rest arrives.
    const split = createSseParser();
    expect(split.push('data: 4\r')).toEqual([]);
    expect(split.push('\n\n')).toEqual([{ event: 'message', data: '4' }]);
  });

  it('remembers the last id and strips one leading space', () => {
    const parser = createSseParser();
    expect(parser.push('id: 7\ndata: x\n\n')).toEqual([{ event: 'message', data: 'x', id: '7' }]);
  });
});

describe('readSse', () => {
  it('decodes multi-byte characters split across chunks', async () => {
    const bytes = new TextEncoder().encode('data: 你好\n\n');
    const stream = new ReadableStream({
      start(controller) {
        controller.enqueue(bytes.slice(0, 9));
        controller.enqueue(bytes.slice(9));
        controller.close();
      },
    });
    const seen: SseMessage[] = [];
    for await (const message of readSse(stream)) seen.push(message);
    expect(seen).toEqual([{ event: 'message', data: '你好' }]);
  });

  it('cancels the connection when the consumer leaves early', async () => {
    const cancel = vi.fn();
    const stream = new ReadableStream<Uint8Array>({
      start(controller) {
        controller.enqueue(new TextEncoder().encode('data: 1\n\n'));
      },
      cancel,
    });
    for await (const _message of readSse(stream)) break;
    expect(cancel).toHaveBeenCalledTimes(1);
  });
});

describe('subscribeEvents', () => {
  it('sends x-tt-invoke, reconnects after the server closes, resumes by Last-Event-ID, stops on dispose', async () => {
    vi.useFakeTimers();
    const fetchMock = vi.fn<(input: RequestInfo | URL, init?: RequestInit) => Promise<Response>>(async () =>
      new Response(encode('id: 7\ndata: {"n":1}\n\n'), { status: 200 }),
    );
    vi.stubGlobal('fetch', fetchMock);
    const seen: SseMessage[] = [];
    const statuses: string[] = [];
    const reconnects: (string | undefined)[] = [];

    const stop = subscribeEvents('/api/v1/events', (message) => seen.push(message), {
      onStatus: (status) => statuses.push(status),
      onReconnect: (lastEventId) => reconnects.push(lastEventId),
    });
    await flush();

    expect(seen).toEqual([{ event: 'message', data: '{"n":1}', id: '7' }]);
    const firstInit = fetchMock.mock.calls[0]?.[1];
    expect(new Headers(firstInit?.headers).get('x-tt-invoke')).toBe('1');

    await vi.advanceTimersByTimeAsync(1000);
    await flush();
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(fetchMock.mock.calls[1]?.[0]).toBe('/api/v1/events?since_revision=7');
    expect(new Headers(fetchMock.mock.calls[1]?.[1]?.headers).get('Last-Event-ID')).toBe('7');
    expect(statuses.slice(0, 3)).toEqual(['connecting', 'open', 'connecting']);
    expect(reconnects).toEqual(['7']);

    stop();
    await vi.advanceTimersByTimeAsync(120_000);
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });

  it('backs off while the server is unreachable', async () => {
    vi.useFakeTimers();
    const fetchMock = vi.fn(async () => new Response('nope', { status: 503 }));
    vi.stubGlobal('fetch', fetchMock);

    const stop = subscribeEvents('/api/v1/events', () => undefined);
    await flush();
    expect(fetchMock).toHaveBeenCalledTimes(1);

    await vi.advanceTimersByTimeAsync(999);
    expect(fetchMock).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(fetchMock).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(1999);
    expect(fetchMock).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(1);
    expect(fetchMock).toHaveBeenCalledTimes(3);

    stop();
  });

  it('sseMessages ends with the stream and surfaces HTTP failures', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response(encode('data: done\n\n'), { status: 200 })));
    const seen: SseMessage[] = [];
    for await (const message of sseMessages('/api/v1/stream/abc')) seen.push(message);
    expect(seen).toEqual([{ event: 'message', data: 'done' }]);

    vi.stubGlobal('fetch', vi.fn(async () => new Response('{"error":{"code":"not_found","message":"gone"}}', { status: 404 })));
    const failure = await Array.fromAsync(sseMessages('/api/v1/stream/abc')).catch((error: unknown) => error);
    expect(failure).toMatchObject({ name: 'ApiError', status: 404, code: 'not_found' });
  });
});
