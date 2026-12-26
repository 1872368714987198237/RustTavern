import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { isApiError } from '@/shared/api';
import { toast } from '@/shared/model/uiStore';
import type { Character, CharacterImportPayload, CharacterSummary, CharacterUpdate } from '@/entities/character';
import {
  characterKeys,
  createCharacter,
  deleteCharacter,
  getCharacter,
  importCharacter,
  listCharacters,
  updateCharacter,
  type CharacterCreatePayload,
} from '../api';

export function useCharacters(options: { enabled?: boolean } = {}) {
  return useQuery({
    queryKey: characterKeys.list(),
    queryFn: ({ signal }) => listCharacters(signal),
    enabled: options.enabled ?? true,
  });
}

export function useCharacterDetail(name: string | null, enabled = true) {
  return useQuery({
    queryKey: characterKeys.detail(name ?? ''),
    queryFn: ({ signal }) => {
      if (name === null) throw new Error('角色名不能为空');
      return getCharacter(name, signal);
    },
    enabled: enabled && name !== null && name.length > 0,
  });
}

export function useImportCharacter() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (payload: CharacterImportPayload) => importCharacter(payload),
    onSuccess: (character) => {
      queryClient.setQueryData(characterKeys.detail(character.name), character);
      void queryClient.invalidateQueries({ queryKey: characterKeys.list() });
      toast.success('已导入角色卡', { description: character.name });
    },
  });
}

export function useCreateCharacter() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (payload: CharacterCreatePayload) => createCharacter(payload),
    onSuccess: (character) => {
      queryClient.setQueryData(characterKeys.detail(character.name), character);
      void queryClient.invalidateQueries({ queryKey: characterKeys.list() });
      toast.success('已创建角色', { description: character.name });
    },
  });
}

export interface UpdateCharacterVariables {
  name: string;
  patch: CharacterUpdate;
}

export function useUpdateCharacter() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ name, patch }: UpdateCharacterVariables) => updateCharacter(name, patch),
    onSuccess: (updated, { name }) => {
      queryClient.setQueryData(characterKeys.detail(updated.name), updated);
      if (updated.name !== name) queryClient.removeQueries({ queryKey: characterKeys.detail(name) });
      void queryClient.invalidateQueries({ queryKey: characterKeys.list() });
      toast.success('角色已保存', { description: updated.name });
    },
  });
}

export interface DeleteCharacterVariables {
  name: string;
  deleteChats: boolean;
}

export function useDeleteCharacter() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ name, deleteChats }: DeleteCharacterVariables) => deleteCharacter(name, deleteChats),
    onSuccess: (_, { name }) => {
      queryClient.removeQueries({ queryKey: characterKeys.detail(name) });
      void queryClient.invalidateQueries({ queryKey: characterKeys.list() });
      toast.success('已删除角色', { description: name });
    },
  });
}

/** Human-readable failure text for API, validation and unexpected errors. */
export function describeError(error: unknown): string {
  if (isApiError(error)) return error.message;
  if (error instanceof Error) return error.message;
  return '操作失败，请稍后再试';
}

/** Editable form state for one character card. */
export interface CharacterDraft {
  name: string;
  description: string;
  personality: string;
  scenario: string;
  first_mes: string;
  alternate_greetings: string[];
  system_prompt: string;
  creator_notes: string;
  tagsText: string;
}

export function toCharacterDraft(character: Character): CharacterDraft {
  return {
    name: character.name,
    description: character.description ?? '',
    personality: character.personality ?? '',
    scenario: character.scenario ?? '',
    first_mes: character.first_mes ?? '',
    alternate_greetings: [...(character.alternate_greetings ?? [])],
    system_prompt: character.system_prompt ?? '',
    creator_notes: character.creator_notes ?? '',
    tagsText: character.tags.join('，'),
  };
}

/** Drop blank alternate greetings while preserving the remaining text verbatim. */
export function cleanGreetings(greetings: readonly string[]): string[] {
  return greetings.filter((greeting) => greeting.trim().length > 0);
}

export function parseTagList(value: string): string[] {
  const seen = new Set<string>();
  const tags: string[] = [];
  for (const raw of value.split(/[,，、\n]/)) {
    const tag = raw.trim();
    if (tag && !seen.has(tag)) {
      seen.add(tag);
      tags.push(tag);
    }
  }
  return tags;
}

export function characterDraftToUpdate(draft: CharacterDraft): CharacterUpdate {
  return {
    name: draft.name.trim(),
    description: draft.description,
    personality: draft.personality,
    scenario: draft.scenario,
    first_mes: draft.first_mes,
    alternate_greetings: cleanGreetings(draft.alternate_greetings),
    system_prompt: draft.system_prompt,
    creator_notes: draft.creator_notes,
    tags: parseTagList(draft.tagsText),
  };
}

export interface CharacterFilter {
  query: string;
  tag: string | null;
}

/** Unique non-empty tags in first-seen order. */
export function collectTags(characters: readonly CharacterSummary[]): string[] {
  const seen = new Set<string>();
  for (const character of characters) {
    for (const tag of character.tags) {
      const trimmed = tag.trim();
      if (trimmed) seen.add(trimmed);
    }
  }
  return Array.from(seen);
}

export function filterCharacters(
  characters: readonly CharacterSummary[],
  { query, tag }: CharacterFilter,
): CharacterSummary[] {
  const needle = query.trim().toLocaleLowerCase();
  return characters.filter((character) => {
    if (tag !== null && !character.tags.some((item) => item.trim() === tag)) return false;
    if (!needle) return true;
    const haystack = [
      character.name,
      character.creator ?? '',
      character.creator_notes ?? '',
      character.description ?? '',
      ...character.tags,
    ]
      .join('\n')
      .toLocaleLowerCase();
    return haystack.includes(needle);
  });
}
