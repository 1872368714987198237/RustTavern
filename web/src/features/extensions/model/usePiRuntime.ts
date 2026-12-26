import { useSyncExternalStore } from 'react';
import { piRuntime } from '../lib/piRuntime';
import type { PiExtensionSnapshot } from '../lib/piTypes';

/** Reactive view of registered extensions, tools and commands. */
export function usePiRuntimeSnapshot(): PiExtensionSnapshot {
  return useSyncExternalStore(piRuntime.subscribe, piRuntime.getSnapshot, piRuntime.getSnapshot);
}
