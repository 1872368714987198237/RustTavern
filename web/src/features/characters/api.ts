import { API_BASE, del, get, pathSegment, post, put } from '@/shared/api';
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

export interface CharacterCreatePayload {
  name: string;
  description: string;
  personality: string;
  scenario: string;
  first_mes: string;
  mes_example: string;
  tags: string[];
  alternate_greetings: string[];
  system_prompt: string;
}

export type CharacterExportFormat = 'json' | 'png';

export function createCharacter(payload: CharacterCreatePayload): Promise<Character> {
  return post<Character>('/characters', payload);
}

/** Download URL for a card export; the browser fetches it directly from the host. */
export function exportCharacterUrl(name: string, format: CharacterExportFormat): string {
  return `${API_BASE}/characters/${encodeURIComponent(name)}/export?format=${format}`;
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
