/**
 * Browser-side audio player behind Tavern-Helper's `playAudio` /
 * `getAudioList` / `getAudioSettings` family. Two independent channels (BGM,
 * ambient) with HTMLAudioElement playback and localStorage persistence.
 */

import { clearAudioStorage, readAudioStorage, writeAudioStorage } from './audioStorage';
import { notifyError } from './notify';
import type {
  Audio,
  AudioChannel,
  AudioSettings,
  AudioWithOptionalTitle,
  CurrentAudio,
} from './types';

interface ChannelState {
  list: Audio[];
  settings: AudioSettings;
  current: Audio | null;
  playing: boolean;
  progress: number;
  element: HTMLAudioElement | null;
}

function defaultSettings(): AudioSettings {
  return { enabled: true, mode: 'repeat_all', muted: false, volume: 0.5 };
}

function normalizeAudio(audio: AudioWithOptionalTitle): Audio {
  if (!audio || typeof audio.url !== 'string' || audio.url.trim() === '') {
    throw new TypeError('音频条目必须包含非空的 url');
  }
  return { title: audio.title?.trim() || audio.url, url: audio.url };
}

function createChannel(): ChannelState {
  return { list: [], settings: defaultSettings(), current: null, playing: false, progress: 0, element: null };
}

const channels: Record<AudioChannel, ChannelState> = {
  bgm: createChannel(),
  ambient: createChannel(),
};

function persist(): void {
  writeAudioStorage(channels);
}

function loadStored(): void {
  const stored = readAudioStorage();
  for (const type of ['bgm', 'ambient'] as const) {
    const entry = stored[type];
    if (!entry) continue;
    if (Array.isArray(entry.list)) {
      channels[type].list = entry.list.filter((item): item is Audio => Boolean(item) && typeof item.url === 'string');
    }
    if (entry.settings && typeof entry.settings === 'object') {
      channels[type].settings = { ...defaultSettings(), ...entry.settings };
    }
  }
}

loadStored();

function destroyElement(channel: ChannelState): void {
  if (!channel.element) return;
  channel.element.pause();
  channel.element.src = '';
  channel.element = null;
}

function applySettingsToElement(channel: ChannelState): void {
  if (!channel.element) return;
  channel.element.muted = channel.settings.muted;
  channel.element.volume = Math.min(1, Math.max(0, channel.settings.volume));
}

function startPlayback(type: AudioChannel): void {
  const channel = channels[type];
  const current = channel.current;
  if (!current || !channel.settings.enabled) {
    channel.playing = false;
    return;
  }
  if (typeof Audio !== 'function') {
    channel.playing = false;
    return;
  }
  destroyElement(channel);
  const element = new Audio(current.url);
  element.preload = 'auto';
  element.muted = channel.settings.muted;
  element.volume = Math.min(1, Math.max(0, channel.settings.volume));
  element.addEventListener('timeupdate', () => {
    if (channel.element !== element) return;
    channel.progress = Number.isFinite(element.duration) && element.duration > 0
      ? element.currentTime / element.duration
      : 0;
  });
  element.addEventListener('ended', () => {
    if (channel.element !== element) return;
    handleEnded(type);
  });
  element.addEventListener('error', () => {
    if (channel.element !== element) return;
    channel.playing = false;
    notifyError('音频播放失败', new Error(`无法播放 ${current.title}`));
  });
  channel.element = element;
  channel.playing = true;
  channel.progress = 0;
  try {
    void element.play().catch(() => {
      if (channel.element === element) channel.playing = false;
    });
  } catch {
    channel.playing = false;
  }
}

function handleEnded(type: AudioChannel): void {
  const channel = channels[type];
  const { mode } = channel.settings;
  if (mode === 'play_one_and_stop' || channel.list.length === 0) {
    channel.playing = false;
    channel.progress = 0;
    return;
  }
  if (mode === 'repeat_one') {
    startPlayback(type);
    return;
  }
  const index = channel.current ? channel.list.findIndex((item) => item.url === channel.current?.url) : -1;
  let nextIndex = index + 1;
  if (mode === 'shuffle') {
    nextIndex = channel.list.length > 1 ? Math.floor(Math.random() * (channel.list.length - 1)) : 0;
    if (nextIndex >= index && index >= 0) nextIndex += 1;
  }
  const next = channel.list[nextIndex % channel.list.length];
  if (!next) {
    channel.playing = false;
    return;
  }
  channel.current = { ...next };
  startPlayback(type);
}

export function playAudio(type: AudioChannel, audio: AudioWithOptionalTitle): void {
  const channel = channels[type];
  const normalized = normalizeAudio(audio);
  let entry = channel.list.find((item) => item.url === normalized.url || item.title === normalized.title);
  if (!entry) {
    entry = normalized;
    channel.list.push(entry);
    persist();
  }
  channel.current = { ...entry };
  startPlayback(type);
}

export function pauseAudio(type: AudioChannel): void {
  const channel = channels[type];
  if (channel.element) channel.element.pause();
  channel.playing = false;
}

export function getAudioList(type: AudioChannel): Audio[] {
  return channels[type].list.map((item) => ({ ...item }));
}

export function replaceAudioList(type: AudioChannel, audio_list: AudioWithOptionalTitle[]): void {
  const channel = channels[type];
  channel.list = audio_list.map(normalizeAudio);
  if (channel.current && !channel.list.some((item) => item.url === channel.current?.url)) {
    destroyElement(channel);
    channel.current = null;
    channel.playing = false;
    channel.progress = 0;
  }
  persist();
}

export function appendAudioList(type: AudioChannel, audio_list: AudioWithOptionalTitle[]): void {
  const channel = channels[type];
  let changed = false;
  for (const item of audio_list) {
    const normalized = normalizeAudio(item);
    const exists = channel.list.some((entry) => entry.url === normalized.url || entry.title === normalized.title);
    if (!exists) {
      channel.list.push(normalized);
      changed = true;
    }
  }
  if (changed) persist();
}

export function getAudioSettings(type: AudioChannel): AudioSettings {
  return { ...channels[type].settings };
}

export function setAudioSettings(type: AudioChannel, settings: Partial<AudioSettings>): void {
  const channel = channels[type];
  channel.settings = { ...channel.settings, ...settings };
  applySettingsToElement(channel);
  if (!channel.settings.enabled) {
    if (channel.element) channel.element.pause();
    channel.playing = false;
  }
  persist();
}

export function getCurrentAudio(type: AudioChannel): CurrentAudio {
  const channel = channels[type];
  const current = channel.current;
  return {
    src: current?.url ?? '',
    title: current?.title ?? '',
    playing: channel.playing,
    progress: Math.min(1, Math.max(0, channel.progress)),
  };
}

export function disposeAudioPlayersForTests(): void {
  for (const type of ['bgm', 'ambient'] as const) {
    destroyElement(channels[type]);
    channels[type] = createChannel();
  }
  clearAudioStorage();
}
