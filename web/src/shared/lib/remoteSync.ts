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
  | 'backup'
  | 'variables'
  | 'quick_replies';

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
  variables: 'variables',
  variable: 'variables',
  quick_replies: 'quick_replies',
  quick_reply: 'quick_replies',
  quickReplies: 'quick_replies',
  'quick-replies': 'quick_replies',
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

/** Splits a `resource_changed` target of the form `"{character}/{file}"`. */
export function parseChatTarget(target: unknown): { character: string; chatFile: string } | null {
  if (typeof target !== 'string') return null;
  const slash = target.indexOf('/');
  if (slash <= 0 || slash === target.length - 1) return null;
  return { character: target.slice(0, slash), chatFile: target.slice(slash + 1) };
}

export const REMOTE_GENERATION_EVENT = 'rusttavern:remote-generation-started';

export interface RemoteGenerationStartedDetail {
  character: string;
  chatFile: string;
  generationId: string;
  originClientId: string | null;
  payload: Record<string, unknown>;
  receivedAt: number;
}

export function dispatchRemoteGenerationStarted(detail: RemoteGenerationStartedDetail): void {
  if (typeof window === 'undefined') return;
  window.dispatchEvent(
    new CustomEvent<RemoteGenerationStartedDetail>(REMOTE_GENERATION_EVENT, { detail }),
  );
}

export function subscribeRemoteGenerationStarted(
  listener: (detail: RemoteGenerationStartedDetail) => void,
): () => void {
  if (typeof window === 'undefined') return () => undefined;
  const handler = (event: Event) => {
    const detail = (event as CustomEvent<RemoteGenerationStartedDetail>).detail;
    if (detail && typeof detail === 'object' && typeof detail.generationId === 'string') {
      listener(detail);
    }
  };
  window.addEventListener(REMOTE_GENERATION_EVENT, handler);
  return () => window.removeEventListener(REMOTE_GENERATION_EVENT, handler);
}

export const REMOTE_RESYNC_EVENT = 'rusttavern:remote-resync';

export interface RemoteResyncDetail {
  reason: 'resync' | 'reconnect';
  receivedAt: number;
}

export function dispatchRemoteResync(detail: RemoteResyncDetail): void {
  if (typeof window === 'undefined') return;
  window.dispatchEvent(new CustomEvent<RemoteResyncDetail>(REMOTE_RESYNC_EVENT, { detail }));
}

export function subscribeRemoteResync(listener: (detail: RemoteResyncDetail) => void): () => void {
  if (typeof window === 'undefined') return () => undefined;
  const handler = (event: Event) => {
    const detail = (event as CustomEvent<RemoteResyncDetail>).detail;
    if (detail && typeof detail === 'object' && typeof detail.reason === 'string') {
      listener(detail);
    }
  };
  window.addEventListener(REMOTE_RESYNC_EVENT, handler);
  return () => window.removeEventListener(REMOTE_RESYNC_EVENT, handler);
}
