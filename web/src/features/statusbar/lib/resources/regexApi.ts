/** Tavern-Helper tavern-regex APIs (`/api/v1/regex/scripts` + live host cache). */

import { getRegexScriptsApi, replaceRegexScriptsApi } from '../../api';
import { getHostState, useHostContextStore } from '../../model/hostContext';
import { toast } from '@/shared/model/uiStore';
import type { TavernRegex, TavernRegexOption, TavernRegexUpdater } from '../types';

function resolveRegexScope(option: TavernRegexOption): { type: 'global' | 'character' | 'preset'; name?: string } {
  if (!option || typeof option !== 'object') throw new TypeError('tavern regex option 必须是对象');
  if (option.type === 'global') return { type: 'global' };
  if (option.type === 'character') {
    const host = getHostState();
    const name = option.name && option.name !== 'current' ? option.name : host.currentCharacter ?? undefined;
    if (!name) throw new Error('当前没有打开的角色卡，无法读取角色正则');
    return { type: 'character', name };
  }
  if (option.type === 'preset') {
    const host = getHostState();
    const name = option.name && option.name !== 'in_use' ? option.name : host.loadedPreset || undefined;
    if (!name) throw new Error('当前没有加载预设，无法读取预设正则');
    return { type: 'preset', name };
  }
  throw new TypeError('未知的正则类型');
}

export function getTavernRegexes(option: TavernRegexOption): TavernRegex[] {
  const scope = resolveRegexScope(option);
  const list = getHostState().tavernRegexes[scope.type] ?? [];
  return JSON.parse(JSON.stringify(list)) as TavernRegex[];
}

export async function replaceTavernRegexes(regexes: TavernRegex[], option: TavernRegexOption): Promise<void> {
  if (!Array.isArray(regexes)) throw new TypeError('replaceTavernRegexes: regexes 必须是数组');
  const scope = resolveRegexScope(option);
  const copy = JSON.parse(JSON.stringify(regexes)) as TavernRegex[];
  await replaceRegexScriptsApi(scope.type, scope.name, copy);
  useHostContextStore.getState().setTavernRegexes(scope.type, copy);
}

export async function updateTavernRegexesWith(
  updater: TavernRegexUpdater,
  option: TavernRegexOption,
): Promise<TavernRegex[]> {
  const current = getTavernRegexes(option);
  const next = await updater(current);
  await replaceTavernRegexes(next, option);
  return getTavernRegexes(option);
}

export function isCharacterTavernRegexesEnabled(): boolean {
  const host = getHostState();
  const name = host.currentCharacter;
  if (!name) return true;
  const card = host.characters[name];
  const extensions = card?.extensions && typeof card.extensions === 'object' ? (card.extensions as Record<string, unknown>) : {};
  const flag = extensions.regex_scripts_enabled;
  return typeof flag === 'boolean' ? flag : true;
}

/** Hydrate the synchronous cache from the backend (called by host sync / UI). */
export async function loadTavernRegexes(option: TavernRegexOption): Promise<TavernRegex[]> {
  const scope = resolveRegexScope(option);
  try {
    const regexes = await getRegexScriptsApi(scope.type, scope.name);
    useHostContextStore.getState().setTavernRegexes(scope.type, regexes);
    return JSON.parse(JSON.stringify(regexes)) as TavernRegex[];
  } catch (error) {
    toast.warning('正则缓存未加载', { description: error instanceof Error ? error.message : String(error) });
    return getTavernRegexes(option);
  }
}
