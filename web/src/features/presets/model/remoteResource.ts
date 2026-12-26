/** Broadcast on `window` by the resource sync layer when another device changed a server resource. */
export const REMOTE_RESOURCE_EVENT = 'rusttavern:remote-resource-changed';

export interface RemoteResourceChange {
  resource: string;
  /** Set when a single item changed; absent when the whole resource was replaced. */
  name?: string;
}

/** `true` only for events about the given preset (or all presets); malformed events are ignored. */
export function isRemotePresetChange(event: Event, presetName: string): boolean {
  const detail = (event as CustomEvent<RemoteResourceChange | undefined>).detail;
  if (!detail || typeof detail !== 'object' || detail.resource !== 'preset') return false;
  return typeof detail.name !== 'string' || detail.name === presetName;
}
