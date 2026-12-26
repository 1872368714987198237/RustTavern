/** Tavern-Helper character CRUD wrapped over `/api/v1/characters`. */

import {
  createCharacterApi,
  deleteCharacterApi,
  getCharacterApi,
  listCharactersApi,
  replaceCharacterApi,
} from '../../api';
import { getHostState, useHostContextStore } from '../../model/hostContext';
import type { Character, DeepPartial, JsonObject, ReplaceCharacterOptions } from '../types';
import { avatarIdForName, resolveCharacterRef } from './shared';

export function getCharacterNames(): string[] {
  return getHostState().characterNames.slice();
}

export function getCharacterIds(): string[] {
  return getHostState().characterIds.slice();
}

export function getCurrentCharacterName(): string | null {
  return getHostState().currentCharacter;
}

export function getCurrentCharacterId(): string | null {
  return getHostState().currentCharacterId;
}

function stringField(record: JsonObject, key: string, fallback = ''): string {
  const value = record[key];
  return typeof value === 'string' ? value : fallback;
}

function toCharacter(dto: JsonObject): Character {
  const firstMessage = stringField(dto, 'first_mes');
  const alternates = Array.isArray(dto.alternate_greetings)
    ? dto.alternate_greetings.filter((item): item is string => typeof item === 'string')
    : [];
  const extensions = dto.extensions && typeof dto.extensions === 'object' ? (dto.extensions as JsonObject) : {};
  const characterBook = typeof dto.character_book === 'string' ? dto.character_book : null;
  return {
    avatar: stringField(dto, 'avatar'),
    version: stringField(dto, 'character_version'),
    creator: stringField(dto, 'creator'),
    creator_notes: stringField(dto, 'creator_notes'),
    worldbook: characterBook,
    description: stringField(dto, 'description'),
    first_messages: [firstMessage, ...alternates],
    extensions,
  };
}

function toCharacterPayload(name: string, character: DeepPartial<Character> = {}): JsonObject {
  const firstMessages = character.first_messages ?? [];
  const payload: JsonObject = {
    name,
    description: character.description ?? '',
    personality: '',
    scenario: '',
    first_mes: firstMessages[0] ?? '',
    mes_example: '',
    alternate_greetings: firstMessages.slice(1),
    creator: character.creator ?? '',
    creator_notes: character.creator_notes ?? '',
    character_version: character.version ?? '',
    extensions: character.extensions ?? {},
  };
  return payload;
}

function applyCreatedCard(name: string, avatar: string | undefined, card: JsonObject): void {
  const host = getHostState();
  const id = avatar || avatarIdForName(name);
  const names = host.characterNames.includes(name) ? host.characterNames.slice() : [...host.characterNames, name];
  const ids = host.characterIds.includes(id) ? host.characterIds.slice() : [...host.characterIds, id];
  useHostContextStore.getState().setCharacterLists(names, ids);
  useHostContextStore.getState().setCharacterCard(name, card);
  useHostContextStore.getState().setCharacterCard(id, card);
}

export async function createCharacter(
  character_name_or_id: string,
  character?: DeepPartial<Character>,
): Promise<boolean> {
  const name = resolveCharacterRef(character_name_or_id);
  const host = getHostState();
  if (host.characterNames.includes(name) || host.characterIds.includes(name)) return false;
  const payload = toCharacterPayload(name, character);
  const created = await createCharacterApi(payload);
  applyCreatedCard(name, typeof created.avatar === 'string' ? created.avatar : undefined, created);
  return true;
}

export async function createOrReplaceCharacter(
  character_name_or_id: string,
  character?: DeepPartial<Character>,
  _options?: ReplaceCharacterOptions,
): Promise<boolean> {
  const name = resolveCharacterRef(character_name_or_id);
  const existed = getHostState().characterNames.includes(name);
  const payload = toCharacterPayload(name, character);
  const saved = await replaceCharacterApi(name, payload);
  applyCreatedCard(name, typeof saved.avatar === 'string' ? saved.avatar : undefined, saved);
  return !existed;
}

export async function deleteCharacter(
  character_name_or_id: string,
  options: { delete_chats?: boolean } = {},
): Promise<boolean> {
  const name = resolveCharacterRef(character_name_or_id);
  const host = getHostState();
  const index = host.characterNames.indexOf(name);
  if (index < 0 && !host.characterIds.includes(name)) return false;
  const id = index >= 0 ? host.characterIds[index] ?? name : name;
  await deleteCharacterApi(name, Boolean(options.delete_chats));
  const names = host.characterNames.filter((item) => item !== name);
  const ids = host.characterIds.filter((item) => item !== id && item !== name);
  useHostContextStore.getState().setCharacterLists(names, ids);
  if (host.currentCharacter === name) useHostContextStore.getState().setCharacter(null, null);
  return true;
}

export async function getCharacter(
  character_name_or_id: string,
): Promise<Character> {
  const name = resolveCharacterRef(character_name_or_id);
  const dto = await getCharacterApi(name);
  const character = toCharacter(dto);
  useHostContextStore.getState().setCharacterCard(name, dto);
  if (typeof dto.avatar === 'string') useHostContextStore.getState().setCharacterCard(dto.avatar, dto);
  return character;
}

export async function replaceCharacter(
  character_name_or_id: string,
  character: DeepPartial<Character>,
  _options?: ReplaceCharacterOptions,
): Promise<void> {
  const name = resolveCharacterRef(character_name_or_id);
  const payload = toCharacterPayload(name, character);
  const saved = await replaceCharacterApi(name, payload);
  applyCreatedCard(name, typeof saved.avatar === 'string' ? saved.avatar : undefined, saved);
}

export async function updateCharacterWith(
  character_name_or_id: string,
  updater: (character: Character) => Character | Promise<Character>,
): Promise<Character> {
  const name = resolveCharacterRef(character_name_or_id);
  const current = await getCharacter(name);
  const next = await updater(current);
  await replaceCharacter(name, next);
  return next;
}

export async function refreshCharacterNames(): Promise<void> {
  const list = await listCharactersApi(false);
  const names = list.map((item) => item.name);
  const ids = list.map((item) => item.avatar);
  useHostContextStore.getState().setCharacterLists(names, ids);
}
