import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { getClientId } from '@/shared/api';
import type * as SharedApi from '@/shared/api';
import {
  subscribeRemoteGenerationStarted,
  subscribeRemoteResync,
  subscribeRemoteResourceChanged,
} from '@/shared/lib/remoteSync';
import { useGlobalSyncEvents } from './useGlobalSyncEvents';

let captured: ((message: SharedApi.SseMessage) => void) | null = null;
let capturedReconnect: ((lastEventId: string | undefined) => void) | null = null;
vi.mock('@/shared/api', async (importOriginal) => {
  const actual = await importOriginal<typeof SharedApi>();
  return {
    ...actual,
    subscribeEvents: (
      _path: string,
      onMessage: (message: SharedApi.SseMessage) => void,
      options?: SharedApi.SubscribeOptions,
    ) => {
      captured = onMessage;
      capturedReconnect = options?.onReconnect ?? null;
      return () => {
        captured = null;
        capturedReconnect = null;
      };
    },
  };
});

function wrapperFor(client: QueryClient) {
  return function Wrapper({ children }: { children: ReactNode }) {
    return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
  };
}

describe('useGlobalSyncEvents', () => {
  it('ignores own client frames, invalidates remote keys and dispatches the typed event', () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const invalidate = vi.spyOn(client, 'invalidateQueries');
    const listener = vi.fn();
    const unsubscribe = subscribeRemoteResourceChanged(listener);
    renderHook(() => useGlobalSyncEvents(), { wrapper: wrapperFor(client) });

    expect(captured).not.toBeNull();
    // Own write: ignored entirely.
    captured!({
      event: 'resource_changed',
      data: JSON.stringify({ resource: 'character', origin_client_id: getClientId() }),
    });
    expect(invalidate).not.toHaveBeenCalled();
    expect(listener).not.toHaveBeenCalled();

    // Another device's write: invalidate + typed CustomEvent (plural alias too).
    captured!({
      event: 'resource_changed',
      data: JSON.stringify({ resource: 'characters', origin_client_id: 'other-device' }),
    });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ['characters'] });
    expect(listener).toHaveBeenCalledWith(
      expect.objectContaining({
        resource: 'character',
        payload: expect.objectContaining({ origin_client_id: 'other-device' }),
      }),
    );

    // Unrelated frames are ignored.
    captured!({ event: 'generation_done', data: '{"resource":"character"}' });
    expect(listener).toHaveBeenCalledTimes(1);

    unsubscribe();
  });

  it('scopes chat invalidation to the changed chat + its character list (never backups)', () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const invalidate = vi.spyOn(client, 'invalidateQueries');
    renderHook(() => useGlobalSyncEvents(), { wrapper: wrapperFor(client) });

    captured!({
      event: 'resource_changed',
      data: JSON.stringify({
        resource: 'chat',
        action: 'updated',
        target: 'Alice/Story.jsonl',
        origin_client_id: 'other-device',
      }),
    });

    const keys = invalidate.mock.calls.map(([arg]) => JSON.stringify(arg?.queryKey));
    expect(keys).toContain(JSON.stringify(['chat', 'detail', 'Alice', 'Story.jsonl']));
    expect(keys).toContain(JSON.stringify(['chat', 'list', 'Alice']));
    expect(keys).not.toContain(JSON.stringify(['backups']));
    expect(keys).not.toContain(JSON.stringify(['chat', 'detail', 'Bob', 'Other.jsonl']));
  });

  it('invalidates active lists on resync and reconnect', () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const invalidate = vi.spyOn(client, 'invalidateQueries');
    const resync = vi.fn();
    const unsubscribe = subscribeRemoteResync(resync);
    renderHook(() => useGlobalSyncEvents(), { wrapper: wrapperFor(client) });

    captured!({ event: 'resync', data: '{}' });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ['characters'] });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ['chat'] });
    expect(resync).toHaveBeenLastCalledWith(expect.objectContaining({ reason: 'resync' }));

    invalidate.mockClear();
    capturedReconnect?.('7');
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ['characters'] });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ['chat'] });
    expect(resync).toHaveBeenLastCalledWith(expect.objectContaining({ reason: 'reconnect' }));

    unsubscribe();
  });

  it('dispatches typed remote generation_started events without invalidating chats', () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const invalidate = vi.spyOn(client, 'invalidateQueries');
    const started = vi.fn();
    const unsubscribe = subscribeRemoteGenerationStarted(started);
    renderHook(() => useGlobalSyncEvents(), { wrapper: wrapperFor(client) });

    captured!({
      event: 'resource_changed',
      data: JSON.stringify({
        resource: 'chat',
        action: 'generation_started',
        target: 'Alice/Story.jsonl',
        generation_id: 'gen-9',
        origin_client_id: 'other-device',
      }),
    });

    expect(invalidate).not.toHaveBeenCalled();
    expect(started).toHaveBeenCalledWith(
      expect.objectContaining({
        character: 'Alice',
        chatFile: 'Story.jsonl',
        generationId: 'gen-9',
        originClientId: 'other-device',
      }),
    );

    // Own generation frames are ignored.
    started.mockClear();
    captured!({
      event: 'resource_changed',
      data: JSON.stringify({
        resource: 'chat',
        action: 'generation_started',
        target: 'Alice/Story.jsonl',
        generation_id: 'gen-10',
        origin_client_id: getClientId(),
      }),
    });
    expect(started).not.toHaveBeenCalled();

    unsubscribe();
  });
});
