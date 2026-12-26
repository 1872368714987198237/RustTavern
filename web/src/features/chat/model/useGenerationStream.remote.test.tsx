import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { dispatchRemoteGenerationStarted } from '@/shared/lib/remoteSync';
import { useChatStore } from './chatStore';
import { useGenerationStream } from './useGenerationStream';

const fetchMock = vi.fn<typeof fetch>();

function wrapperFor(client: QueryClient) {
  return function Wrapper({ children }: { children: ReactNode }) {
    return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
  };
}

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
  useChatStore.setState({
    activeCharacter: null,
    activeChatFile: null,
    activeChat: null,
    streaming: null,
    streamingToolRuns: [],
  });
});

afterEach(() => vi.unstubAllGlobals());

describe('useGenerationStream remote follow', () => {
  it('attaches read-only to a remote generation on the active chat and can abort it', async () => {
    const gate = Promise.withResolvers<void>();
    const encoder = new TextEncoder();
    const encode = (frame: unknown) => encoder.encode(`data: ${JSON.stringify(frame)}\n\n`);
    fetchMock.mockImplementation(async (input, init) => {
      const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      const method = init?.method ?? 'GET';
      if (method === 'GET' && url === '/api/v1/stream/gen-remote') {
        return new Response(
          new ReadableStream({
            start(controller) {
              controller.enqueue(encode({ type: 'delta', text: 'remote live' }));
              void gate.promise.then(() => {
                controller.enqueue(
                  encode({
                    type: 'done',
                    generation_id: 'gen-remote',
                    status: 'aborted',
                    operation: 'normal',
                    text: 'remote live',
                    reasoning: '',
                    tool_calls: [],
                    usage: null,
                    message_index: null,
                    swipe_id: null,
                    persisted: false,
                    calibration: null,
                  }),
                );
                controller.close();
              });
            },
          }),
          { status: 200, headers: { 'Content-Type': 'text/event-stream' } },
        );
      }
      if (method === 'POST' && url === '/api/v1/generation/abort') {
        return new Response(JSON.stringify({ aborted: true, generation_id: 'gen-remote' }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        });
      }
      return new Response(JSON.stringify({ error: { code: 'not_found', message: url } }), {
        status: 404,
        headers: { 'Content-Type': 'application/json' },
      });
    });

    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const { result, unmount } = renderHook(
      () =>
        useGenerationStream({
          character: 'Alice',
          chat: 'Story.jsonl',
          messages: [],
        }),
      { wrapper: wrapperFor(client) },
    );

    // A remote generation on another chat must not attach.
    act(() => {
      dispatchRemoteGenerationStarted({
        character: 'Alice',
        chatFile: 'Other.jsonl',
        generationId: 'gen-other',
        originClientId: 'other-device',
        payload: { operation: 'normal' },
        receivedAt: Date.now(),
      });
    });
    expect(useChatStore.getState().streaming).toBeNull();

    act(() => {
      dispatchRemoteGenerationStarted({
        character: 'Alice',
        chatFile: 'Story.jsonl',
        generationId: 'gen-remote',
        originClientId: 'other-device',
        payload: { operation: 'normal' },
        receivedAt: Date.now(),
      });
    });

    await waitFor(() => expect(useChatStore.getState().streaming?.text).toBe('remote live'));
    expect(useChatStore.getState().streaming).toMatchObject({
      generationId: 'gen-remote',
      remote: true,
      operation: 'normal',
    });
    expect(fetchMock.mock.calls.some(([input]) => input === '/api/v1/stream/gen-remote')).toBe(true);

    await act(async () => {
      await result.current.abort();
    });
    const abortCall = fetchMock.mock.calls.find(([input]) => input === '/api/v1/generation/abort');
    expect(abortCall).toBeTruthy();
    expect(JSON.parse(String(abortCall?.[1]?.body))).toEqual({ generation_id: 'gen-remote' });

    gate.resolve();
    await waitFor(() => expect(useChatStore.getState().streaming).toBeNull());
    unmount();
  });
});
