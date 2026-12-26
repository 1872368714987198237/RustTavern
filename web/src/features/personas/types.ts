import { z } from 'zod';
import { isApiError } from '@/shared/api';
import type {
  PersonaSummary as GeneratedPersonaSummary,
  SettingsResponse as GeneratedSettingsResponse,
} from '@/generated';

export type PersonaSummary = GeneratedPersonaSummary;

export type SettingsResponse = Omit<GeneratedSettingsResponse, 'rusttavern' | 'sillytavern'> & {
  rusttavern: Record<string, unknown>;
  sillytavern: unknown;
};

export interface PersonaDescriptor {
  description: string;
  position?: number;
  depth?: number;
  role?: number;
  lorebook?: string;
}

export interface PersonaSnapshot {
  activeAvatar: string;
  userName: string;
  description: string;
  personas: Record<string, string>;
  descriptors: Record<string, PersonaDescriptor>;
}

const descriptorSchema = z.object({
  description: z.string().nullish(),
  position: z.number().nullish(),
  depth: z.number().nullish(),
  role: z.number().nullish(),
  lorebook: z.string().nullish(),
});

const personaDocumentSchema = z.object({
  name1: z.string().nullish(),
  username: z.string().nullish(),
  user_avatar: z.string().nullish(),
  persona_description: z.string().nullish(),
  power_user: z
    .object({
      persona_description: z.string().nullish(),
      personas: z.record(z.string(), z.unknown()).optional(),
      persona_descriptions: z.record(z.string(), z.unknown()).optional(),
    })
    .optional(),
});

type PersonaDocument = z.infer<typeof personaDocumentSchema>;

export function parsePersonaSnapshot(sillytavern: unknown): PersonaSnapshot {
  const parsed = personaDocumentSchema.safeParse(sillytavern);
  const document: PersonaDocument = parsed.success ? parsed.data : {};
  const powerUser = document.power_user;

  const personas: Record<string, string> = {};
  for (const [key, value] of Object.entries(powerUser?.personas ?? {})) {
    if (typeof value === 'string') personas[key] = value;
  }

  const descriptors: Record<string, PersonaDescriptor> = {};
  for (const [key, value] of Object.entries(powerUser?.persona_descriptions ?? {})) {
    const parsedDescriptor = descriptorSchema.safeParse(value);
    if (!parsedDescriptor.success) continue;
    const data = parsedDescriptor.data;
    const descriptor: PersonaDescriptor = { description: data.description ?? '' };
    if (typeof data.position === 'number') descriptor.position = data.position;
    if (typeof data.depth === 'number') descriptor.depth = data.depth;
    if (typeof data.role === 'number') descriptor.role = data.role;
    if (typeof data.lorebook === 'string') descriptor.lorebook = data.lorebook;
    descriptors[key] = descriptor;
  }

  return {
    activeAvatar: document.user_avatar ?? '',
    userName: document.name1 || document.username || '',
    description: powerUser?.persona_description || document.persona_description || '',
    personas,
    descriptors,
  };
}

export function displayUserName(snapshot: PersonaSnapshot): string {
  return snapshot.userName.trim() || 'User';
}

export function displayNameFor(snapshot: PersonaSnapshot, persona: PersonaSummary): string {
  return snapshot.personas[persona.avatar]?.trim() || persona.name.trim() || '未命名';
}

export function avatarUrl(avatar: string): string {
  return `/User Avatars/${encodeURIComponent(avatar)}`;
}

/** Selects a persona the way the legacy frontend does: avatar, name, and descriptor fields. */
export function buildPersonaSwitchPatch(sillytavern: unknown, avatar: string): Record<string, unknown> {
  const snapshot = parsePersonaSnapshot(sillytavern);
  const patch: Record<string, unknown> = { user_avatar: avatar };
  const name = snapshot.personas[avatar]?.trim();
  if (name) {
    patch.name1 = name;
    patch.username = name;
  }
  const descriptor = snapshot.descriptors[avatar];
  const powerUser: Record<string, unknown> = { persona_description: descriptor?.description ?? '' };
  if (descriptor?.position !== undefined) powerUser.persona_description_position = descriptor.position;
  if (descriptor?.depth !== undefined) powerUser.persona_description_depth = descriptor.depth;
  if (descriptor?.role !== undefined) powerUser.persona_description_role = descriptor.role;
  if (descriptor?.lorebook !== undefined) powerUser.persona_description_lorebook = descriptor.lorebook;
  patch.power_user = powerUser;
  return patch;
}

/** Updates both the active description and the active avatar's own descriptor entry. */
export function buildDescriptionPatch(avatar: string, description: string): Record<string, unknown> {
  const powerUser: Record<string, unknown> = { persona_description: description };
  if (avatar) powerUser.persona_descriptions = { [avatar]: { description } };
  return { power_user: powerUser };
}

export function errorMessage(error: unknown): string {
  if (isApiError(error)) return error.message;
  if (error instanceof Error) return error.message;
  return '未知错误';
}
