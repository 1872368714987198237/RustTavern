/**
 * Global `/api/v1/events` subscription for multi-client live sync. Mounted in
 * `App` so every page (characters, studio, connections, settings, chat) hears
 * `resource_changed` frames from other tabs/devices.
 */
import { useEffect } from 'react';
import { useQueryClient, type QueryClient } from '@tanstack/react-query';
import { buildUrl, getClientId, subscribeEvents } from '@/shared/api';
import {
  dispatchRemoteGenerationStarted,
  dispatchRemoteResync,
  dispatchRemoteResourceChanged,
  normalizeRemoteResource,
  parseChatTarget,
  type RemoteResource,
} from '@/shared/lib/remoteSync';

const RESOURCE_QUERY_KEYS: Record<RemoteResource, readonly (readonly string[])[]> = {
  character: [['characters'], ['chat']],
  chat: [['chat']],
  preset: [['presets'], ['settings']],
  worldinfo: [['worldinfo']],
  settings: [['settings']],
  connections: [['connections'], ['settings']],
  extensions: [['extensions']],
  groups: [['groups']],
  backup: [['backups'], ['chat']],
  variables: [['variables']],
  quick_replies: [['chat', 'quick-replies'], ['quick-replies']],
};

const ALL_REMOTE_KEYS: readonly (readonly string[])[] = [
  ['characters'],
  ['chat'],
  ['presets'],
  ['settings'],
  ['worldinfo'],
  ['connections'],
  ['extensions'],
  ['groups'],
  ['backups'],
  ['variables'],
];

/**
 * Invalidates the queries affected by a remote change. Chat changes carry a
 * `"{character}/{file}"` target and only refresh that chat + its character's
 * list (never backups or unrelated chats).
 */
export function invalidateRemoteResource(
  queryClient: QueryClient,
  resource: RemoteResource,
  target?: unknown,
): Promise<void> {
  if (resource === 'chat') {
    const parsed = parseChatTarget(target);
    if (parsed) {
      return Promise.all([
        queryClient.invalidateQueries({
          queryKey: ['chat', 'detail', parsed.character, parsed.chatFile],
        }),
        queryClient.invalidateQueries({ queryKey: ['chat', 'list', parsed.character] }),
        queryClient.invalidateQueries({
          queryKey: ['chat', 'prompt', parsed.character, parsed.chatFile],
        }),
      ]).then(() => undefined);
    }
    return queryClient.invalidateQueries({ queryKey: ['chat'] }).then(() => undefined);
  }
  const keys = RESOURCE_QUERY_KEYS[resource];
  return Promise.all(
    keys.map((queryKey) => queryClient.invalidateQueries({ queryKey })),
  ).then(() => undefined);
}

export function invalidateAllRemoteResources(queryClient: QueryClient): Promise<void> {
  return Promise.all(
    ALL_REMOTE_KEYS.map((queryKey) => queryClient.invalidateQueries({ queryKey })),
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
    const dispose = subscribeEvents(
      buildUrl('/events'),
      (message) => {
        if (message.event === 'resync') {
          void invalidateAllRemoteResources(queryClient);
          dispatchRemoteResync({ reason: 'resync', receivedAt: Date.now() });
          return;
        }
        if (message.event !== 'resource_changed') return;
        const payload = parsePayload(message.data);
        if (!payload) return;
        // Our own mutation frames were already applied optimistically locally.
        const ownId = getClientId();
        if (payload.origin_client_id === ownId || payload.client_id === ownId) return;
        const resource = normalizeRemoteResource(payload.resource ?? payload.kind);
        if (!resource) return;
        const action = typeof payload.action === 'string' ? payload.action : '';
        if (action === 'generation_started') {
          const generationId = typeof payload.generation_id === 'string' ? payload.generation_id : '';
          const target = parseChatTarget(payload.target);
          if (generationId && target) {
            dispatchRemoteGenerationStarted({
              character: target.character,
              chatFile: target.chatFile,
              generationId,
              originClientId:
                typeof payload.origin_client_id === 'string' ? payload.origin_client_id : null,
              payload,
              receivedAt: Date.now(),
            });
          }
          return;
        }
        void invalidateRemoteResource(queryClient, resource, payload.target);
        dispatchRemoteResourceChanged({ resource, payload, receivedAt: Date.now() });
      },
      {
        onReconnect: () => {
          void invalidateAllRemoteResources(queryClient);
          dispatchRemoteResync({ reason: 'reconnect', receivedAt: Date.now() });
        },
      },
    );
    return dispose;
  }, [queryClient]);
}
