/** Tavern-Helper persona APIs (`/api/v1/personas` + live host snapshot). */

import { deletePersonaApi, listPersonasApi, savePersonaApi } from '../../api';
import { getHostState, useHostContextStore } from '../../model/hostContext';
import { cloneDeep } from 'lodash-es';
import type { DeepPartial, JsonObject, Persona } from '../types';

function resolvePersonaId(persona_id?: string): string {
  if (!persona_id || persona_id === 'current') {
    const current = getHostState().currentPersona;
    if (!current) throw new Error('当前没有选择角色身份');
    return current;
  }
  return persona_id;
}

function personaToPayload(id: string, persona: DeepPartial<Persona>): JsonObject {
  const payload: JsonObject = { ...(persona as unknown as JsonObject) };
  delete payload.avatar;
  return { ...payload, id };
}

function minimalPersona(id: string, name: string): Persona {
  return {
    avatar_id: id,
    avatar: id,
    name,
    title: '',
    description: '',
    position: 0,
    depth: 2,
    role: 0,
    lorebook: '',
    connections: [],
    is_default: false,
  };
}

export function getPersonaNames(): string[] {
  return getHostState().personaNames.slice();
}

export function getPersonaIds(): string[] {
  return getHostState().personaIds.slice();
}

export function getCurrentPersonaName(): string | null {
  return getHostState().currentPersona;
}

export function getCurrentPersonaId(): string | null {
  const current = getHostState().currentPersona;
  if (!current) return null;
  const index = getHostState().personaNames.indexOf(current);
  return index >= 0 ? getHostState().personaIds[index] ?? current : current;
}

export function getPersonaAvatarPath(persona_id?: string): string | null {
  let id: string;
  try {
    id = resolvePersonaId(persona_id);
  } catch {
    return null;
  }
  const host = getHostState();
  const index = host.personaIds.indexOf(id);
  const fileName = host.personaNames[index] ?? host.personas[id]?.avatar_id ?? id;
  return fileName ? `/User%20Avatars/${encodeURIComponent(fileName)}` : null;
}

export function getPersona(persona_id?: string): Persona {
  const id = resolvePersonaId(persona_id);
  const host = getHostState();
  const cached = host.personas[id];
  if (cached) return cloneDeep(cached);
  const index = host.personaIds.indexOf(id);
  const name = index >= 0 ? host.personaNames[index] : undefined;
  if (name) return minimalPersona(id, name);
  throw new Error(`角色身份不存在: ${id}`);
}

export async function createPersona(
  persona_name: string,
  persona?: DeepPartial<Persona>,
  _options?: { render?: 'debounced' | 'immediate' | 'none' },
): Promise<boolean> {
  if (persona_name === 'current') return false;
  const host = getHostState();
  if (host.personaNames.includes(persona_name)) return false;
  const id = `${persona_name}.png`;
  await savePersonaApi(id, personaToPayload(id, persona ?? {}));
  useHostContextStore.getState().setPersonaLists([...host.personaNames, persona_name], [...host.personaIds, id]);
  useHostContextStore.getState().setPersona(id, minimalPersona(id, persona_name));
  return true;
}

export async function createOrReplacePersona(
  persona_name: string,
  persona?: DeepPartial<Persona>,
  _options?: { render?: 'debounced' | 'immediate' | 'none' },
): Promise<boolean> {
  if (persona_name === 'current') return false;
  const host = getHostState();
  const existed = host.personaNames.includes(persona_name);
  const index = host.personaNames.indexOf(persona_name);
  const id = index >= 0 ? host.personaIds[index] ?? `${persona_name}.png` : `${persona_name}.png`;
  await savePersonaApi(id, personaToPayload(id, persona ?? {}));
  useHostContextStore.getState().setPersonaLists(
    existed ? host.personaNames : [...host.personaNames, persona_name],
    existed ? host.personaIds : [...host.personaIds, id],
  );
  return !existed;
}

export async function deletePersona(persona_id: string): Promise<boolean> {
  const id = resolvePersonaId(persona_id);
  const host = getHostState();
  const index = host.personaIds.indexOf(id);
  if (index < 0 && !host.personas[id]) return false;
  await deletePersonaApi(id);
  const name = index >= 0 ? host.personaNames[index] : undefined;
  useHostContextStore.getState().setPersonaLists(
    host.personaNames.filter((_, i) => i !== index),
    host.personaIds.filter((item) => item !== id),
    host.currentPersona === name ? null : host.currentPersona,
  );
  return true;
}

export async function replacePersona(
  persona_id: string,
  persona: DeepPartial<Persona>,
  _options?: { render?: 'debounced' | 'immediate' | 'none' },
): Promise<void> {
  const id = resolvePersonaId(persona_id);
  await savePersonaApi(id, personaToPayload(id, persona));
  const existing = getHostState().personas[id];
  useHostContextStore.getState().setPersona(id, { ...minimalPersona(id, id), ...existing, ...persona } as Persona);
}

export async function updatePersonaWith(
  persona_id: string,
  updater: (persona: Persona) => Persona | Promise<Persona>,
  options?: { render?: 'debounced' | 'immediate' | 'none' },
): Promise<Persona> {
  const id = resolvePersonaId(persona_id);
  const current = getPersona(id);
  const next = await updater(current);
  await replacePersona(id, next, options);
  return next;
}

export async function refreshPersonas(): Promise<void> {
  const list = await listPersonasApi();
  const names = list.map((item) => item.name);
  const ids = list.map((item) => item.avatar);
  useHostContextStore.getState().setPersonaLists(names, ids);
}
