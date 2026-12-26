/** `RawCharacter` class and raw-character helpers (Tavern-Helper `raw_character.d.ts`). */

import { getChatApi, listChatsApi } from '../../api';
import { getHostState, useHostContextStore } from '../../model/hostContext';
import type { JsonObject } from '../types';
import { avatarIdForName, cloneJson, resolveCharacterRef } from './shared';

function text(value: unknown, fallback = ''): string {
  return typeof value === 'string' ? value : fallback;
}

function buildV1CharData(name: string, card: JsonObject): JsonObject {
  const data = card.data && typeof card.data === 'object' ? (card.data as JsonObject) : card;
  return {
    name: text(card.name, name),
    description: text(card.description, text(data.description)),
    personality: text(card.personality, text(data.personality)),
    scenario: text(card.scenario, text(data.scenario)),
    first_mes: text(card.first_mes, text(data.first_mes)),
    mes_example: text(card.mes_example, text(data.mes_example)),
    creatorcomment: text(card.creatorcomment, text(card.creator_notes)),
    tags: Array.isArray(card.tags) ? card.tags : [],
    talkativeness: typeof card.talkativeness === 'number' ? card.talkativeness : 0.5,
    fav: Boolean(card.fav),
    create_date: text(card.create_date),
    data: cloneJson(data),
    chat: text(card.chat, name),
    avatar: text(card.avatar, avatarIdForName(name)),
    json_data: text(card.json_data, JSON.stringify(card)),
    shallow: false,
  };
}

function findCard(nameOrId: string): { name: string; card: JsonObject } | null {
  const host = getHostState();
  if (host.characters[nameOrId]) {
    const index = host.characterIds.indexOf(nameOrId);
    return { name: index >= 0 ? host.characterNames[index] ?? nameOrId : text(host.characters[nameOrId]?.name, nameOrId), card: host.characters[nameOrId] };
  }
  const index = host.characterNames.indexOf(nameOrId);
  if (index >= 0) {
    const id = host.characterIds[index] ?? `${nameOrId}.png`;
    const card = host.characters[id] ?? host.characters[nameOrId];
    if (card) return { name: nameOrId, card };
  }
  return null;
}

export class RawCharacter {
  constructor(private readonly characterData: JsonObject) {}

  static find(options: { name?: string } = {}): JsonObject | null {
    const ref = options.name ?? 'current';
    if (ref === 'current') {
      const host = getHostState();
      if (!host.currentCharacter) return null;
      return getCharData(host.currentCharacter);
    }
    return getCharData(ref);
  }

  static findIndex(name: string): number {
    return getHostState().characterNames.indexOf(name);
  }

  static async getChatsFromFiles(data: JsonObject[], isGroupChat = false): Promise<Record<string, JsonObject>> {
    const host = getHostState();
    const result: Record<string, JsonObject> = {};
    for (const item of data) {
      const fileName = text(item.file_name);
      if (!fileName) continue;
      const character = text(item.character_name, host.currentCharacter ?? '');
      if (!character) throw new Error('getChatsFromFiles: 缺少 character_name');
      result[isGroupChat ? `${character}/${fileName}` : fileName] = (await getChatApi(character, fileName)) as unknown as JsonObject;
    }
    return result;
  }

  getCardData(): JsonObject {
    return cloneJson(this.characterData);
  }

  getAvatarId(): string {
    const host = getHostState();
    const name = text(this.characterData.name);
    if (name && host.characterNames.includes(name)) {
      const id = host.characterIds[host.characterNames.indexOf(name)];
      if (id) return id;
    }
    return text(this.characterData.avatar, `${name}.png`);
  }

  getRegexScripts(): JsonObject[] {
    const nested = this.characterData.data && typeof this.characterData.data === 'object'
      ? (this.characterData.data as JsonObject).extensions
      : undefined;
    const extensions = this.characterData.extensions ?? nested;
    if (!extensions || typeof extensions !== 'object') return [];
    const scripts = (extensions as JsonObject).regex_scripts;
    return Array.isArray(scripts) ? scripts.filter((item): item is JsonObject => Boolean(item) && typeof item === 'object') : [];
  }

  getCharacterBook(): JsonObject | null {
    const nested = this.characterData.data && typeof this.characterData.data === 'object'
      ? (this.characterData.data as JsonObject).character_book
      : undefined;
    const book = this.characterData.character_book ?? nested;
    return book && typeof book === 'object' ? (book as JsonObject) : null;
  }

  getWorldName(): string {
    const nested = this.characterData.data && typeof this.characterData.data === 'object'
      ? (this.characterData.data as JsonObject).extensions
      : undefined;
    const extensions = this.characterData.extensions ?? nested;
    if (!extensions || typeof extensions !== 'object') return '';
    return text((extensions as JsonObject).world);
  }
}

export function getCharData(name: string): JsonObject | null {
  const ref = name === 'current' ? getHostState().currentCharacter : name;
  if (!ref) return null;
  const found = findCard(ref);
  if (!found) return null;
  return buildV1CharData(found.name, found.card);
}

export function getCharAvatarPath(name: string): string | null {
  const ref = name === 'current' ? getHostState().currentCharacter : name;
  if (!ref) return null;
  const host = getHostState();
  const index = host.characterNames.indexOf(ref);
  const avatarId = index >= 0 ? host.characterIds[index] : ref;
  if (!avatarId) return null;
  return `/thumbnail?type=avatar&file=${encodeURIComponent(avatarId)}`;
}

export async function getChatHistoryBrief(name: string, _allowAvatar = false): Promise<JsonObject[] | null> {
  const character = resolveCharacterRef(name);
  const summaries = await listChatsApi({ character });
  return summaries.map((item) => cloneJson(item));
}

export async function getChatHistoryDetail(
  data: JsonObject[],
  _isGroupChat = false,
): Promise<Record<string, JsonObject> | null> {
  if (!Array.isArray(data) || data.length === 0) return null;
  const host = getHostState();
  const result: Record<string, JsonObject> = {};
  for (const item of data) {
    const fileName = text(item.file_name);
    if (!fileName) continue;
    const character = text(item.character_name, host.currentCharacter ?? '');
    if (!character) throw new Error('getChatHistoryDetail: 缺少 character_name');
    result[fileName] = (await getChatApi(character, fileName)) as unknown as JsonObject;
  }
  return result;
}

export function cacheCharacterCard(name: string, card: JsonObject): void {
  useHostContextStore.getState().setCharacterCard(name, card);
  if (typeof card.avatar === 'string') useHostContextStore.getState().setCharacterCard(card.avatar, card);
}
