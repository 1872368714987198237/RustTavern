import { del, get, pathSegment, post, put } from '@/shared/api';
import type {
  Character,
  CharacterDeleteResult,
  CharacterImportPayload,
  CharacterSummary,
  CharacterUpdate,
} from '@/entities/character';

/** Query keys owned by the characters feature. */
export const characterKeys = {
  all: ['characters'] as const,
  list: () => [...characterKeys.all, 'list'] as const,
  detail: (name: string) => [...characterKeys.all, 'detail', name] as const,
};

export function listCharacters(signal?: AbortSignal): Promise<CharacterSummary[]> {
  return get<CharacterSummary[]>('/characters', { signal });
}

export function getCharacter(name: string, signal?: AbortSignal): Promise<Character> {
  return get<Character>(`/characters/${pathSegment(name)}`, { signal });
}

export function importCharacter(payload: CharacterImportPayload): Promise<Character> {
  return post<Character>('/characters/import', payload);
}

export function updateCharacter(name: string, patch: CharacterUpdate): Promise<Character> {
  return put<Character>(`/characters/${pathSegment(name)}`, patch);
}

export function deleteCharacter(name: string, deleteChats = false): Promise<CharacterDeleteResult> {
  return del<CharacterDeleteResult>(`/characters/${pathSegment(name)}`, {
    query: { delete_chats: deleteChats },
  });
}
