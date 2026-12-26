/**
 * Global `/api/v1/events` subscription for multi-client live sync. Mounted in
 * `App` so every page (characters, studio, connections, settings, chat) hears
 * `resource_changed` frames from other tabs/devices.
 */
import { useEffect } from 'react';
import { useQueryClient, type QueryClient } from '@tanstack/react-query';
import { buildUrl, getClientId, subscribeEvents } from '@/shared/api';
import {
  dispatchRemoteResourceChanged,
  normalizeRemoteResource,
  type RemoteResource,
} from '@/shared/lib/remoteSync';

const RESOURCE_QUERY_KEYS: Record<RemoteResource, readonly (readonly string[])[]> = {
  character: [['characters'], ['chat']],
  chat: [['chat'], ['backups']],
  preset: [['presets'], ['settings']],
  worldinfo: [['worldinfo']],
  settings: [['settings']],
  connections: [['connections'], ['settings']],
  extensions: [['extensions']],
  groups: [['groups']],
  backup: [['backups'], ['chat']],
};

export function invalidateRemoteResource(queryClient: QueryClient, resource: RemoteResource): Promise<void> {
  const keys = RESOURCE_QUERY_KEYS[resource];
  return Promise.all(
    keys.map((queryKey) => queryClient.invalidateQueries({ queryKey })),
  ).then(() => undefined);
}

function parsePayload(data: string): Record<string, unknown> | null {
  try {
    const parsed: unknown = JSON.parse(data);
    return parsed !== null && typeof parsed === 'object' && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

export function useGlobalSyncEvents(): void {
  const queryClient = useQueryClient();
  useEffect(() => {
    const dispose = subscribeEvents(buildUrl('/events'), (message) => {
      if (message.event !== 'resource_changed') return;
      const payload = parsePayload(message.data);
      if (!payload) return;
      // Our own mutation frames were already applied optimistically locally.
      const ownId = getClientId();
      if (payload.origin_client_id === ownId || payload.client_id === ownId) return;
      const resource = normalizeRemoteResource(payload.resource ?? payload.kind);
      if (!resource) return;
      void invalidateRemoteResource(queryClient, resource);
      dispatchRemoteResourceChanged({ resource, payload, receivedAt: Date.now() });
    });
    return dispose;
  }, [queryClient]);
}
