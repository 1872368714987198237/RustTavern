/**
 * Character card contracts derived from the Rust `ts-rs` DTOs in
 * `web/src/generated/` (`CharacterDto`, `UpdateCharacterDto`, …).
 *
 * List entries are shallow: the API still returns every DTO field, but the
 * heavy description / greeting strings are empty until the full card is read.
 */

import type {
  CharacterDto,
  DeletedCharacterResponse,
  UpdateCharacterDto,
} from '@/generated';

export type CharacterSummary = Pick<CharacterDto, 'name' | 'avatar' | 'tags'> &
  Partial<Omit<CharacterDto, 'name' | 'avatar' | 'tags'>>;

export type Character = CharacterSummary &
  Pick<
    CharacterDto,
    | 'description'
    | 'personality'
    | 'scenario'
    | 'first_mes'
    | 'mes_example'
    | 'creator_notes'
    | 'system_prompt'
    | 'post_history_instructions'
    | 'alternate_greetings'
    | 'creator'
    | 'character_version'
    | 'extensions'
  >;

/** Editable subset accepted by `PUT /api/v1/characters/{name}`. */
export type CharacterUpdate = UpdateCharacterDto;

/** Body of `POST /api/v1/characters/import`. */
export type CharacterImportPayload =
  | { format: 'json'; file_name: string; card: Record<string, unknown> }
  | { format: 'png'; file_name: string; data_base64: string };

export type CharacterDeleteResult = DeletedCharacterResponse;

/** Character artwork is served by the Rust host under `/characters/{avatar}`. */
export function characterAvatarUrl(avatar: string | null | undefined): string | null {
  const trimmed = avatar?.trim();
  if (!trimmed) return null;
  return `/characters/${encodeURIComponent(trimmed)}`;
}

/** Deterministic gradient hue for a character without artwork. */
export function characterHue(name: string): number {
  let hash = 0;
  for (const char of name) {
    hash = (hash * 31 + (char.codePointAt(0) ?? 0)) % 360;
  }
  return Math.abs(hash);
}

export function characterMonogram(name: string): string {
  return Array.from(name.trim())[0]?.toUpperCase() ?? '?';
}

export function characterSubtitle(
  character: Pick<CharacterSummary, 'creator_notes' | 'creator'>,
): string {
  return character.creator_notes?.trim() || character.creator?.trim() || '尚未填写角色介绍';
}
