import type { Audio, AudioChannel, AudioSettings, JsonObject } from './types';

const STORAGE_KEY = 'rusttavern.statusbar.audio';

export interface StoredChannel {
  list: Audio[];
  settings: AudioSettings;
}

export type StoredAudio = Partial<Record<AudioChannel, StoredChannel>>;

export function readAudioStorage(): StoredAudio {
  try {
    if (typeof localStorage === 'undefined') return {};
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    return parsed && typeof parsed === 'object' ? (parsed as StoredAudio) : {};
  } catch {
    return {};
  }
}

export function writeAudioStorage(channels: Record<AudioChannel, { list: Audio[]; settings: AudioSettings }>): void {
  try {
    if (typeof localStorage === 'undefined') return;
    const payload: Record<string, JsonObject> = {};
    for (const type of ['bgm', 'ambient'] as const) {
      payload[type] = { list: channels[type].list, settings: channels[type].settings };
    }
    localStorage.setItem(STORAGE_KEY, JSON.stringify(payload));
  } catch {
    // Private mode / quota: audio still works for this session.
  }
}

export function clearAudioStorage(): void {
  try {
    if (typeof localStorage !== 'undefined') localStorage.removeItem(STORAGE_KEY);
  } catch {
    // ignore
  }
}
