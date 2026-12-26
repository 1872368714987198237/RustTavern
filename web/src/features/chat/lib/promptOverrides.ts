/**
 * Per-chat preset entry overrides stored under
 * `chat_metadata.extensions.rusttavern.prompt_overrides`.
 *
 * Pure helpers: they never mutate the incoming metadata object so callers can
 * pass the result straight into `saveChat`.
 */
import { array, boolean, object, safeParse, string } from 'zod/mini';
import type { ChatMetadata } from '@/entities/chat';

export interface PromptOverrideEntry {
  identifier: string;
  enabled: boolean;
}

const overridesSchema = array(object({ identifier: string(), enabled: boolean() }));

function rusttavernExtensions(metadata: ChatMetadata | undefined): Record<string, unknown> | null {
  if (metadata === null || metadata === undefined || typeof metadata !== 'object' || Array.isArray(metadata)) {
    return null;
  }
  const extensions = (metadata as Record<string, unknown>).extensions;
  if (extensions === null || typeof extensions !== 'object' || Array.isArray(extensions)) return null;
  const rusttavern = (extensions as Record<string, unknown>).rusttavern;
  if (rusttavern === null || typeof rusttavern !== 'object' || Array.isArray(rusttavern)) return null;
  return rusttavern as Record<string, unknown>;
}

function plainRecord(value: unknown): Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? { ...(value as Record<string, unknown>) }
    : {};
}

/** Reads the overrides list; malformed metadata yields an empty list. */
export function readPromptOverrides(metadata: ChatMetadata | undefined): PromptOverrideEntry[] {
  const rusttavern = rusttavernExtensions(metadata);
  if (!rusttavern) return [];
  const parsed = safeParse(overridesSchema, rusttavern.prompt_overrides);
  return parsed.success ? parsed.data : [];
}

/** Returns a copy of metadata with `prompt_overrides` replaced. */
export function writePromptOverrides(
  metadata: ChatMetadata | undefined,
  overrides: readonly PromptOverrideEntry[],
): ChatMetadata {
  const base = plainRecord(metadata);
  const extensions = plainRecord(base.extensions);
  const rusttavern = plainRecord(extensions.rusttavern);
  rusttavern.prompt_overrides = overrides.map((entry) => ({
    identifier: entry.identifier,
    enabled: entry.enabled,
  }));
  extensions.rusttavern = rusttavern;
  base.extensions = extensions;
  return base as unknown as ChatMetadata;
}

/** Toggles (or appends) one preset entry override. */
export function setPromptOverride(
  metadata: ChatMetadata | undefined,
  identifier: string,
  enabled: boolean,
): ChatMetadata {
  const next = readPromptOverrides(metadata).filter((entry) => entry.identifier !== identifier);
  next.push({ identifier, enabled });
  return writePromptOverrides(metadata, next);
}

/** Removes one override so the global preset value applies again. */
export function removePromptOverride(
  metadata: ChatMetadata | undefined,
  identifier: string,
): ChatMetadata {
  const next = readPromptOverrides(metadata).filter((entry) => entry.identifier !== identifier);
  return writePromptOverrides(metadata, next);
}
