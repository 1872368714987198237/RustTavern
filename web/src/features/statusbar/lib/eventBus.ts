/**
 * Tavern-Helper event bus.
 *
 * Listeners registered from an iframe are tagged with the iframe's owner name
 * and removed when that iframe unmounts (or its `unload` fires). Event names
 * come from `iframe_events` / `tavern_events` or are arbitrary strings.
 */

import { notifyError } from './notify';
import type { EventOnReturn } from './types';

type Listener = (...args: never[]) => unknown;

interface ListenerEntry {
  listener: Listener;
  owner: string | null;
  once: boolean;
}

const listeners = new Map<string, ListenerEntry[]>();

export type EventListener = (...args: never[]) => unknown;

function asListener(listener: (...args: never[]) => unknown): Listener {
  return listener as Listener;
}

function call(entry: ListenerEntry, data: readonly unknown[]): unknown {
  return (entry.listener as unknown as (...args: unknown[]) => unknown)(...data);
}

function entriesOf(eventType: string): ListenerEntry[] {
  let list = listeners.get(eventType);
  if (!list) {
    list = [];
    listeners.set(eventType, list);
  }
  return list;
}

function findEntry(eventType: string, listener: Listener, owner: string | null): ListenerEntry | undefined {
  return listeners.get(eventType)?.find((entry) => entry.listener === listener && entry.owner === owner);
}

function addListener(
  eventType: string,
  listener: Listener,
  owner: string | null,
  placement: 'on' | 'once' | 'first' | 'last',
): EventOnReturn {
  const list = entriesOf(eventType);
  const existing = findEntry(eventType, listener, owner);
  if (existing) {
    if (placement === 'first' || placement === 'last') {
      list.splice(list.indexOf(existing), 1);
      if (placement === 'first') list.unshift(existing);
      else list.push(existing);
    }
    return { stop: () => removeListener(eventType, listener, owner) };
  }
  const entry: ListenerEntry = { listener, owner, once: placement === 'once' };
  if (placement === 'first') list.unshift(entry);
  else list.push(entry);
  return { stop: () => removeListener(eventType, listener, owner) };
}

function removeListener(eventType: string, listener: Listener, owner: string | null): void {
  const list = listeners.get(eventType);
  if (!list) return;
  const next = list.filter((entry) => !(entry.listener === listener && entry.owner === owner));
  if (next.length === 0) listeners.delete(eventType);
  else listeners.set(eventType, next);
}

function snapshot(eventType: string): ListenerEntry[] {
  const list = listeners.get(eventType);
  if (!list) return [];
  const entries = list.slice();
  // `once` listeners are removed before invocation so nested emits do not repeat them.
  for (const entry of entries) {
    if (entry.once) removeListener(eventType, entry.listener, entry.owner);
  }
  return entries;
}

export function eventOn(event_type: string, listener: EventListener): EventOnReturn {
  return addListener(event_type, asListener(listener), null, 'on');
}

export function eventOnce(event_type: string, listener: EventListener): EventOnReturn {
  return addListener(event_type, asListener(listener), null, 'once');
}

export function eventMakeFirst(event_type: string, listener: EventListener): EventOnReturn {
  return addListener(event_type, asListener(listener), null, 'first');
}

export function eventMakeLast(event_type: string, listener: EventListener): EventOnReturn {
  return addListener(event_type, asListener(listener), null, 'last');
}

export function eventEmit(event_type: string, ...data: unknown[]): Promise<void> {
  const entries = snapshot(event_type);
  return (async () => {
    for (const entry of entries) await call(entry, data);
  })();
}

/** Synchronous listeners run before returning; async failures are reported, never swallowed. */
export function eventEmitAndWait(event_type: string, ...data: unknown[]): void {
  for (const entry of snapshot(event_type)) {
    try {
      const result = call(entry, data);
      if (result instanceof Promise) void result.catch((error: unknown) => notifyError('事件监听器出错', error));
    } catch (error) {
      notifyError('事件监听器出错', error);
    }
  }
}

export function eventRemoveListener(event_type: string, listener: EventListener): void {
  removeListener(event_type, asListener(listener), null);
}

export function eventClearEvent(event_type: string): void {
  listeners.delete(event_type);
}

export function eventClearListener(listener: EventListener): void {
  const target = asListener(listener);
  for (const [eventType, list] of [...listeners.entries()]) {
    const next = list.filter((entry) => entry.listener !== target);
    if (next.length === 0) listeners.delete(eventType);
    else listeners.set(eventType, next);
  }
}

export function eventClearAll(): void {
  listeners.clear();
}

/** Legacy Tavern-Helper alias: `eventOnButton(type, listener)` listens once like `eventOn` (returns void). */
export function eventOnButton(event_type: string, listener: EventListener): void {
  addListener(event_type, asListener(listener), null, 'on');
}

/* ── Owner-scoped API used by the iframe prelude ───────────────────────── */

export function eventOnForOwner(
  owner: string,
  event_type: string,
  listener: EventListener,
  placement: 'on' | 'once' | 'first' | 'last' = 'on',
): EventOnReturn {
  return addListener(event_type, asListener(listener), owner, placement);
}

export function eventRemoveListenerForOwner(owner: string, event_type: string, listener: EventListener): void {
  removeListener(event_type, asListener(listener), owner);
}

export function eventClearEventForOwner(owner: string, event_type: string): void {
  const list = listeners.get(event_type);
  if (!list) return;
  const next = list.filter((entry) => entry.owner !== owner);
  if (next.length === 0) listeners.delete(event_type);
  else listeners.set(event_type, next);
}

export function eventClearListenerForOwner(owner: string, listener: EventListener): void {
  const target = asListener(listener);
  for (const [eventType, list] of [...listeners.entries()]) {
    const next = list.filter((entry) => !(entry.owner === owner && entry.listener === target));
    if (next.length === 0) listeners.delete(eventType);
    else listeners.set(eventType, next);
  }
}

export function disposeIframeListeners(owner: string): void {
  for (const [eventType, list] of [...listeners.entries()]) {
    const next = list.filter((entry) => entry.owner !== owner);
    if (next.length === 0) listeners.delete(eventType);
    else listeners.set(eventType, next);
  }
}

/** Number of registered listeners (`event_type` optional) — for tests and diagnostics. */
export function listenerCount(event_type?: string): number {
  if (event_type !== undefined) return listeners.get(event_type)?.length ?? 0;
  let total = 0;
  for (const list of listeners.values()) total += list.length;
  return total;
}

export function resetEventBusForTests(): void {
  listeners.clear();
}
