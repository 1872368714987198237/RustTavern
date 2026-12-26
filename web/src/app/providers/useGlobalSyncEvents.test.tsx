import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { getClientId } from '@/shared/api';
import type * as SharedApi from '@/shared/api';
import { subscribeRemoteResourceChanged } from '@/shared/lib/remoteSync';
import { useGlobalSyncEvents } from './useGlobalSyncEvents';

let captured: ((message: SharedApi.SseMessage) => void) | null = null;
vi.mock('@/shared/api', async (importOriginal) => {
  const actual = await importOriginal<typeof SharedApi>();
  return {
    ...actual,
    subscribeEvents: (_path: string, onMessage: (message: SharedApi.SseMessage) => void) => {
      captured = onMessage;
      return () => {
        captured = null;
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
});
