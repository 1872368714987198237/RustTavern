/**
 * Cross-feature remote-sync event contract. The app-level SSE hook dispatches
 * `rusttavern:remote-resource-changed` when another device mutates a resource;
 * open drawers/editors listen through `subscribeRemoteResourceChanged`.
 */

export const REMOTE_RESOURCE_EVENT = 'rusttavern:remote-resource-changed';

export type RemoteResource =
  | 'character'
  | 'chat'
  | 'preset'
  | 'worldinfo'
  | 'settings'
  | 'connections'
  | 'extensions'
  | 'groups'
  | 'backup';

const RESOURCE_ALIASES: Record<string, RemoteResource> = {
  character: 'character',
  characters: 'character',
  chat: 'chat',
  chats: 'chat',
  preset: 'preset',
  presets: 'preset',
  worldinfo: 'worldinfo',
  world_info: 'worldinfo',
  worlds: 'worldinfo',
  settings: 'settings',
  setting: 'settings',
  connections: 'connections',
  connection: 'connections',
  extensions: 'extensions',
  extension: 'extensions',
  groups: 'groups',
  group: 'groups',
  backup: 'backup',
  backups: 'backup',
};

export interface RemoteResourceChangedDetail {
  resource: RemoteResource;
  payload: Record<string, unknown>;
  receivedAt: number;
}

/** Maps backend resource names (singular or plural) onto the frontend union. */
export function normalizeRemoteResource(value: unknown): RemoteResource | null {
  if (typeof value !== 'string') return null;
  return Object.prototype.hasOwnProperty.call(RESOURCE_ALIASES, value)
    ? RESOURCE_ALIASES[value]!
    : null;
}

export function isRemoteResource(value: unknown): value is RemoteResource {
  return normalizeRemoteResource(value) === value;
}

export function dispatchRemoteResourceChanged(detail: RemoteResourceChangedDetail): void {
  if (typeof window === 'undefined') return;
  window.dispatchEvent(
    new CustomEvent<RemoteResourceChangedDetail>(REMOTE_RESOURCE_EVENT, { detail }),
  );
}

export function subscribeRemoteResourceChanged(
  listener: (detail: RemoteResourceChangedDetail) => void,
): () => void {
  if (typeof window === 'undefined') return () => undefined;
  const handler = (event: Event) => {
    const detail = (event as CustomEvent<RemoteResourceChangedDetail>).detail;
    if (detail && typeof detail === 'object' && isRemoteResource(detail.resource)) {
      listener(detail);
    }
  };
  window.addEventListener(REMOTE_RESOURCE_EVENT, handler);
  return () => window.removeEventListener(REMOTE_RESOURCE_EVENT, handler);
}
