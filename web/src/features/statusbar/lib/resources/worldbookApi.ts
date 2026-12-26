/** Tavern-Helper worldbook APIs wrapped over `/api/v1/worldinfo`. */

import {
  createWorldinfoApi,
  deleteWorldinfoApi,
  getWorldinfoApi,
  listWorldinfoApi,
  rebindCharWorldbooksApi,
  rebindChatWorldbookApi,
  rebindGlobalWorldbooksApi,
  replaceWorldinfoApi,
} from '../../api';
import { getHostState, useHostContextStore } from '../../model/hostContext';
import type { CharWorldbooks, DeepPartial, JsonObject, WorldbookEntry } from '../types';
import { requireCurrentCharacter, resolveCharacterRef } from './shared';
import { entriesToRaw, parseWorldbookPayload, toWorldbookEntry, fromWorldbookEntry } from './worldbookConvert';

export function getWorldbookNames(): string[] {
  return getHostState().worldbookNames.slice();
}

export function getGlobalWorldbookNames(): string[] {
  return getHostState().globalWorldbookNames.slice();
}

export async function rebindGlobalWorldbooks(worldbook_names: string[]): Promise<void> {
  await rebindGlobalWorldbooksApi(worldbook_names);
  useHostContextStore.getState().setWorldbookLists(getHostState().worldbookNames, worldbook_names.slice());
}

export function getCharWorldbookNames(character_name_or_id: string): CharWorldbooks {
  const name = resolveCharacterRef(character_name_or_id);
  const card = getHostState().characters[name];
  const primary = typeof card?.worldbook === 'string' && card.worldbook ? card.worldbook : null;
  const extensions = card?.extensions && typeof card.extensions === 'object' ? (card.extensions as JsonObject) : {};
  const additional = Array.isArray(extensions.worldbook_additional)
    ? extensions.worldbook_additional.filter((item): item is string => typeof item === 'string')
    : [];
  return { primary, additional };
}

export async function rebindCharWorldbooks(
  character_name_or_id: string,
  char_worldbooks: CharWorldbooks,
): Promise<void> {
  const name = resolveCharacterRef(character_name_or_id);
  await rebindCharWorldbooksApi(name, char_worldbooks);
}

export function getChatWorldbookName(_chat_name: 'current'): string | null {
  const value = getHostState().chatMetadata.world_info;
  return typeof value === 'string' && value ? value : null;
}

export async function rebindChatWorldbook(_chat_name: 'current', worldbook_name: string): Promise<void> {
  const host = getHostState();
  const character = requireCurrentCharacter();
  if (!host.chatFileName) throw new Error('当前没有打开的聊天');
  await rebindChatWorldbookApi(character, host.chatFileName, worldbook_name);
  useHostContextStore.getState().setChatFile(host.chatFileName, { ...host.chatMetadata, world_info: worldbook_name });
}

export async function getOrCreateChatWorldbook(_chat_name: 'current', worldbook_name?: string): Promise<string> {
  const existing = getChatWorldbookName('current');
  if (existing) return existing;
  const name = worldbook_name ?? `Chat-${new Date().toISOString().slice(0, 10)}`;
  if (!getHostState().worldbookNames.includes(name)) await createWorldbook(name);
  await rebindChatWorldbook('current', name);
  return name;
}

export async function getWorldbook(worldbook_name: string): Promise<WorldbookEntry[]> {
  const payload = await getWorldinfoApi(worldbook_name);
  const entries = parseWorldbookPayload(worldbook_name, payload);
  useHostContextStore.getState().setWorldbook(worldbook_name, entries);
  return entries;
}

export async function createWorldbook(worldbook_name: string, worldbook: DeepPartial<WorldbookEntry>[] = []): Promise<boolean> {
  const host = getHostState();
  if (host.worldbookNames.includes(worldbook_name)) return false;
  await createWorldinfoApi(worldbook_name, [entriesToRaw(worldbook)]);
  const names = [...host.worldbookNames, worldbook_name];
  useHostContextStore.getState().setWorldbookLists(names);
  return true;
}

export async function createOrReplaceWorldbook(
  worldbook_name: string,
  worldbook: DeepPartial<WorldbookEntry>[] = [],
  _options: { render?: 'debounced' | 'immediate' } = {},
): Promise<boolean> {
  const existed = getHostState().worldbookNames.includes(worldbook_name);
  if (existed) await replaceWorldbook(worldbook_name, worldbook);
  else await createWorldbook(worldbook_name, worldbook);
  return !existed;
}

export async function deleteWorldbook(worldbook_name: string): Promise<boolean> {
  const host = getHostState();
  if (!host.worldbookNames.includes(worldbook_name)) return false;
  await deleteWorldinfoApi(worldbook_name);
  useHostContextStore.getState().setWorldbookLists(host.worldbookNames.filter((item) => item !== worldbook_name));
  return true;
}

export async function replaceWorldbook(
  worldbook_name: string,
  worldbook: DeepPartial<WorldbookEntry>[],
  _options: { render?: 'debounced' | 'immediate' } = {},
): Promise<void> {
  await replaceWorldinfoApi(worldbook_name, entriesToRaw(worldbook));
  useHostContextStore.getState().setWorldbook(
    worldbook_name,
    worldbook.map((entry, index) => toWorldbookEntry(fromWorldbookEntry(entry, entry.uid ?? index), index)),
  );
}

export async function updateWorldbookWith(
  worldbook_name: string,
  updater: (worldbook: WorldbookEntry[]) => DeepPartial<WorldbookEntry>[] | Promise<DeepPartial<WorldbookEntry>[]>,
  options: { render?: 'debounced' | 'immediate' } = {},
): Promise<WorldbookEntry[]> {
  const current = await getWorldbook(worldbook_name);
  const next = await updater(current);
  await replaceWorldbook(worldbook_name, next, options);
  return getHostState().worldbooks[worldbook_name] ?? [];
}

export async function createWorldbookEntries(
  worldbook_name: string,
  new_entries: DeepPartial<WorldbookEntry>[],
  options: { render?: 'debounced' | 'immediate' } = {},
): Promise<{ worldbook: WorldbookEntry[]; new_entries: WorldbookEntry[] }> {
  const current = await getWorldbook(worldbook_name);
  const nextUid = current.reduce((max, entry) => Math.max(max, entry.uid), -1) + 1;
  const createdRaw = new_entries.map((entry, offset) => fromWorldbookEntry(entry, nextUid + offset));
  const combined = [...current.map((entry) => ({ ...entry })), ...createdRaw.map((raw, i) => toWorldbookEntry(raw, nextUid + i))];
  await replaceWorldbook(worldbook_name, combined, options);
  return { worldbook: getHostState().worldbooks[worldbook_name] ?? [], new_entries: combined.slice(current.length) };
}

export async function deleteWorldbookEntries(
  worldbook_name: string,
  predicate: (entry: WorldbookEntry) => boolean,
  options: { render?: 'debounced' | 'immediate' } = {},
): Promise<{ worldbook: WorldbookEntry[]; deleted_entries: WorldbookEntry[] }> {
  const current = await getWorldbook(worldbook_name);
  const kept = current.filter((entry) => !predicate(entry));
  const deleted = current.filter((entry) => predicate(entry));
  await replaceWorldbook(worldbook_name, kept, options);
  return { worldbook: getHostState().worldbooks[worldbook_name] ?? kept, deleted_entries: deleted };
}

export async function refreshWorldbookNames(): Promise<void> {
  const list = await listWorldinfoApi();
  useHostContextStore.getState().setWorldbookLists(list.map((item) => item.name));
}
