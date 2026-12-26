/** Fine-grained Zustand store for the extensions manager and runtime sync. */

import { create } from 'zustand';
import {
  createExtension,
  deleteExtension,
  getExtension,
  listExtensions,
  patchExtension,
  updateExtension,
} from '../api';
import { piRuntime } from '../lib/piRuntime';
import type { PiRuntimeExtensionInput } from '../lib/piTypes';
import {
  extensionErrorMessage,
  type PiExtensionCreateInput,
  type PiExtensionDetail,
  type PiExtensionSummary,
  type PiExtensionUpdateInput,
} from './types';

interface ExtensionsState {
  items: PiExtensionSummary[];
  loading: boolean;
  loaded: boolean;
  loadError: string | null;
  busyId: string | null;
  refresh: () => Promise<void>;
  toggle: (id: string, enabled: boolean) => Promise<void>;
  remove: (id: string) => Promise<void>;
  create: (input: PiExtensionCreateInput) => Promise<PiExtensionDetail>;
  update: (id: string, input: PiExtensionUpdateInput) => Promise<PiExtensionDetail>;
  openDetail: (id: string) => Promise<PiExtensionDetail>;
  reset: () => void;
}

function toSummary(detail: PiExtensionDetail): PiExtensionSummary {
  const { source: _source, ...summary } = detail;
  return summary;
}

function runtimeInputs(
  items: readonly PiExtensionSummary[],
  override?: PiExtensionDetail,
): PiRuntimeExtensionInput[] {
  return items.map((item) => (override && item.id === override.id ? override : item));
}

const INITIAL = {
  items: [] as PiExtensionSummary[],
  loading: false,
  loaded: false,
  loadError: null as string | null,
  busyId: null as string | null,
};

export const useExtensionsStore = create<ExtensionsState>((set, get) => ({
  ...INITIAL,
  refresh: async () => {
    set({ loading: true, loadError: null });
    try {
      const summaries = await listExtensions();
      const inputs: PiRuntimeExtensionInput[] = [];
      for (const summary of summaries) {
        if (!summary.enabled) {
          inputs.push(summary);
          continue;
        }
        try {
          inputs.push(await getExtension(summary.id));
        } catch (error) {
          inputs.push({ ...summary, last_error: summary.last_error ?? extensionErrorMessage(error) });
        }
      }
      await piRuntime.syncFromServer(inputs);
      set({ items: summaries, loading: false, loaded: true });
    } catch (error) {
      set({ loading: false, loaded: true, loadError: extensionErrorMessage(error) });
    }
  },
  toggle: async (id, enabled) => {
    set({ busyId: id });
    try {
      const detail = await patchExtension(id, { enabled });
      const items = get().items.map((item) => (item.id === id ? toSummary(detail) : item));
      await piRuntime.syncFromServer(runtimeInputs(items, detail));
      set({ items });
    } finally {
      set({ busyId: null });
    }
  },
  remove: async (id) => {
    set({ busyId: id });
    try {
      await deleteExtension(id);
      const items = get().items.filter((item) => item.id !== id);
      await piRuntime.syncFromServer(items);
      set({ items });
    } finally {
      set({ busyId: null });
    }
  },
  create: async (input) => {
    const detail = await createExtension(input);
    const previous = get().items;
    const items = [...previous.filter((item) => item.id !== detail.id), toSummary(detail)];
    await piRuntime.syncFromServer(runtimeInputs(items, detail));
    set({ items });
    return detail;
  },
  update: async (id, input) => {
    const detail = await updateExtension(id, input);
    const previous = get().items;
    const exists = previous.some((item) => item.id === id);
    const items = exists
      ? previous.map((item) => (item.id === id ? toSummary(detail) : item))
      : [...previous, toSummary(detail)];
    await piRuntime.syncFromServer(runtimeInputs(items, detail));
    set({ items });
    return detail;
  },
  openDetail: (id) => getExtension(id),
  reset: () => set({ ...INITIAL }),
}));
