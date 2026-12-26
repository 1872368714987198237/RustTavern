/** Deprecated lorebook / lorebook_entry aliases kept for Tavern-Helper compatibility. */

import { updateWorldinfoSettingsApi } from '../../api';
import { getHostState, useHostContextStore } from '../../model/hostContext';
import { notifyError } from '../notify';
import type {
  CharWorldbooks,
  DeepPartial,
  LorebookEntry,
  LorebookSettings,
  WorldbookEntry,
} from '../types';
import {
  createWorldbook,
  createWorldbookEntries,
  deleteWorldbook,
  getChatWorldbookName,
  getCharWorldbookNames,
  getWorldbook,
  getWorldbookNames,
  rebindCharWorldbooks,
  rebindChatWorldbook,
  replaceWorldbook,
  getOrCreateChatWorldbook,
} from './worldbookApi';

export function getLorebookSettings(): LorebookSettings {
  return { ...getHostState().lorebookSettings, selected_global_lorebooks: getHostState().lorebookSettings.selected_global_lorebooks.slice() };
}

export function setLorebookSettings(settings: Partial<LorebookSettings>): void {
  useHostContextStore.getState().setLorebookSettings(settings);
  const merged = getHostState().lorebookSettings;
  void updateWorldinfoSettingsApi(merged as unknown as Record<string, unknown>).catch((error: unknown) =>
    notifyError('保存世界书设置失败', error),
  );
}

export function getLorebooks(): string[] {
  return getWorldbookNames();
}

export function deleteLorebook(lorebook: string): Promise<boolean> {
  return deleteWorldbook(lorebook);
}

export function createLorebook(lorebook: string): Promise<boolean> {
  return createWorldbook(lorebook);
}

export function getCharLorebooks(
  options: { name?: string; type?: 'all' | 'primary' | 'additional' } = {},
): CharWorldbooks {
  const all = getCharWorldbookNames(options.name ?? 'current');
  if (options.type === 'primary') return { primary: all.primary, additional: [] };
  if (options.type === 'additional') return { primary: null, additional: all.additional };
  return all;
}

export function getCurrentCharPrimaryLorebook(): string | null {
  return getCharWorldbookNames('current').primary;
}

export async function setCurrentCharLorebooks(lorebooks: Partial<CharWorldbooks>): Promise<void> {
  const current = getCharWorldbookNames('current');
  await rebindCharWorldbooks('current', {
    primary: lorebooks.primary !== undefined ? lorebooks.primary : current.primary,
    additional: lorebooks.additional !== undefined ? lorebooks.additional : current.additional,
  });
}

export function getChatLorebook(): string | null {
  return getChatWorldbookName('current');
}

export async function setChatLorebook(lorebook: string | null): Promise<void> {
  await rebindChatWorldbook('current', lorebook ?? '');
}

export function getOrCreateChatLorebook(lorebook?: string): Promise<string> {
  return getOrCreateChatWorldbook('current', lorebook);
}

const POSITION_MAP: Record<LorebookEntry['position'], WorldbookEntry['position']['type']> = {
  before_character_definition: 'before_character_definition',
  after_character_definition: 'after_character_definition',
  before_example_messages: 'before_example_messages',
  after_example_messages: 'after_example_messages',
  before_author_note: 'before_author_note',
  after_author_note: 'after_author_note',
  at_depth_as_system: 'at_depth',
  at_depth_as_assistant: 'at_depth',
  at_depth_as_user: 'at_depth',
  at_depth: 'at_depth',
  outlet: 'outlet',
};

function toLorebookEntry(entry: WorldbookEntry, index: number): LorebookEntry {
  return {
    uid: entry.uid,
    display_index: index,
    comment: entry.name,
    enabled: entry.enabled,
    type: entry.strategy.type,
    position: entry.position.type,
    depth: entry.position.type === 'at_depth' ? entry.position.depth : null,
    order: entry.position.order,
    probability: entry.probability,
    keys: entry.strategy.keys.map(String),
    logic: entry.strategy.keys_secondary.logic,
    filters: entry.strategy.keys_secondary.keys.map(String),
    scan_depth: entry.strategy.scan_depth,
    case_sensitive: 'same_as_global',
    match_whole_words: 'same_as_global',
    use_group_scoring: 'same_as_global',
    automation_id: null,
    exclude_recursion: entry.recursion.prevent_incoming,
    prevent_recursion: entry.recursion.prevent_outgoing,
    delay_until_recursion: entry.recursion.delay_until ?? false,
    content: entry.content,
    group: '',
    group_prioritized: false,
    group_weight: 100,
    sticky: entry.effect.sticky,
    cooldown: entry.effect.cooldown,
    delay: entry.effect.delay,
  };
}

function fromLorebookEntry(entry: Partial<LorebookEntry>): DeepPartial<WorldbookEntry> {
  const positionType = entry.position ? POSITION_MAP[entry.position] : 'before_character_definition';
  const role = entry.position === 'at_depth_as_user' ? 'user' : entry.position === 'at_depth_as_assistant' ? 'assistant' : 'system';
  return {
    uid: entry.uid,
    name: entry.comment ?? '',
    enabled: entry.enabled ?? true,
    strategy: {
      type: entry.type ?? 'selective',
      keys: entry.keys ?? [],
      keys_secondary: { logic: entry.logic ?? 'and_any', keys: entry.filters ?? [] },
      scan_depth: entry.scan_depth ?? 'same_as_global',
    },
    position: {
      type: positionType,
      role,
      depth: entry.depth ?? 0,
      order: entry.order ?? 100,
    },
    content: entry.content ?? '',
    probability: entry.probability ?? 100,
    recursion: {
      prevent_incoming: entry.exclude_recursion ?? false,
      prevent_outgoing: entry.prevent_recursion ?? false,
      delay_until: typeof entry.delay_until_recursion === 'number' ? entry.delay_until_recursion : null,
    },
    effect: { sticky: entry.sticky ?? null, cooldown: entry.cooldown ?? null, delay: entry.delay ?? null },
  };
}

async function readEntries(lorebook: string): Promise<LorebookEntry[]> {
  return (await getWorldbook(lorebook)).map(toLorebookEntry);
}

export function getLorebookEntries(lorebook: string): Promise<LorebookEntry[]> {
  return readEntries(lorebook);
}

export async function replaceLorebookEntries(lorebook: string, entries: Partial<LorebookEntry>[]): Promise<void> {
  await replaceWorldbook(lorebook, entries.map(fromLorebookEntry));
}

export async function updateLorebookEntriesWith(
  lorebook: string,
  updater: (entries: LorebookEntry[]) => Partial<LorebookEntry>[] | Promise<Partial<LorebookEntry>[]>,
): Promise<LorebookEntry[]> {
  const current = await readEntries(lorebook);
  const next = await updater(current);
  await replaceLorebookEntries(lorebook, next);
  return readEntries(lorebook);
}

export async function setLorebookEntries(
  lorebook: string,
  entries: Array<Pick<LorebookEntry, 'uid'> & Partial<LorebookEntry>>,
): Promise<LorebookEntry[]> {
  const current = await readEntries(lorebook);
  const byUid = new Map(entries.map((entry) => [entry.uid, entry]));
  const next = current.map((entry) => ({ ...entry, ...(byUid.get(entry.uid) ?? {}) }));
  await replaceLorebookEntries(lorebook, next);
  return readEntries(lorebook);
}

export async function createLorebookEntries(
  lorebook: string,
  entries: Partial<LorebookEntry>[],
): Promise<{ entries: LorebookEntry[]; new_uids: number[] }> {
  const created = await createWorldbookEntries(lorebook, entries.map(fromLorebookEntry));
  return { entries: await readEntries(lorebook), new_uids: created.new_entries.map((entry) => entry.uid) };
}

export async function deleteLorebookEntries(
  lorebook: string,
  uids: number[],
): Promise<{ entries: LorebookEntry[]; delete_occurred: boolean }> {
  const current = await readEntries(lorebook);
  const remove = new Set(uids);
  const kept = current.filter((entry) => !remove.has(entry.uid));
  const deleteOccurred = kept.length !== current.length;
  if (deleteOccurred) await replaceLorebookEntries(lorebook, kept);
  return { entries: await readEntries(lorebook), delete_occurred: deleteOccurred };
}
