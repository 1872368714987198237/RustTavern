import { getHostState } from '../../model/hostContext';

/** Resolve `'current'` against the live host snapshot. */
export function resolveCharacterRef(nameOrId: string): string {
  if (nameOrId === 'current') {
    const current = getHostState().currentCharacter;
    if (!current) throw new Error('当前没有打开的角色卡');
    return current;
  }
  if (typeof nameOrId !== 'string' || nameOrId.trim() === '') {
    throw new TypeError('character_name_or_id 必须是非空字符串');
  }
  return nameOrId;
}

export function requireCurrentCharacter(): string {
  const current = getHostState().currentCharacter;
  if (!current) throw new Error('当前没有打开的角色卡');
  return current;
}

export function characterDisplayNameFromId(id: string): string {
  const host = getHostState();
  const index = host.characterIds.indexOf(id);
  return index >= 0 ? host.characterNames[index] ?? id.replace(/\.png$/i, '') : id.replace(/\.png$/i, '');
}

export function avatarIdForName(name: string): string {
  const host = getHostState();
  const index = host.characterNames.indexOf(name);
  return index >= 0 ? host.characterIds[index] ?? `${name}.png` : `${name}.png`;
}

export function cloneJson<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}
