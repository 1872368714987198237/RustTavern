/**
 * Character card contracts mirroring `/api/v1/characters` (snake_case Rust DTOs).
 *
 * List entries are shallow: they carry name, avatar, tags and creator notes but
 * omit the heavy description / greeting fields until the full card is fetched.
 */

export interface CharacterSummary {
  name: string;
  avatar: string;
  tags: string[];
  creator?: string;
  creator_notes?: string;
  first_mes?: string;
  description?: string;
  character_version?: string;
  fav?: boolean;
  shallow?: boolean;
}

export interface Character extends CharacterSummary {
  description: string;
  personality: string;
  scenario: string;
  first_mes: string;
  mes_example: string;
  creator_notes: string;
  system_prompt: string;
  post_history_instructions: string;
  alternate_greetings: string[];
  creator: string;
  character_version: string;
  extensions: Record<string, unknown> | null;
}

/** Editable subset accepted by `PUT /api/v1/characters/{name}`. */
export interface CharacterUpdate {
  name?: string;
  description?: string;
  personality?: string;
  scenario?: string;
  first_mes?: string;
  creator_notes?: string;
  tags?: string[];
}

/** Body of `POST /api/v1/characters/import`. */
export type CharacterImportPayload =
  | { format: 'json'; file_name: string; card: Record<string, unknown> }
  | { format: 'png'; file_name: string; data_base64: string };

export interface CharacterDeleteResult {
  deleted: boolean;
}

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
