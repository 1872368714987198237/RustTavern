/** Extension, raw import, global registry, version and macro-like APIs. */

import { replaceRegexScriptsApi, importRawCharacterApi, importRawChatApi, importRawPresetApi, importRawTavernRegexApi, importRawWorldbookApi } from '../../api';
import { getHostState, useHostContextStore } from '../../model/hostContext';
import { notifyError } from '../notify';
import type {
  ExtensionInstallationInfo,
  JsonObject,
  MacroLikeContext,
  PlaceholderPrompt,
  RegisterMacroLikeReturn,
  TavernRegex,
} from '../types';

/* ── Extension ─────────────────────────────────────────────────────────── */

const TAVERN_HELPER_EXTENSION_ID = 'JS-Slash-Runner';
const TAVERN_HELPER_REMOTE = 'https://github.com/N0VI028/JS-Slash-Runner';

export function isAdmin(): boolean {
  return false;
}

export function getTavernHelperExtensionId(): string {
  return TAVERN_HELPER_EXTENSION_ID;
}

export function getExtensionType(extension_id: string): 'local' | 'global' | 'system' | null {
  if (extension_id === TAVERN_HELPER_EXTENSION_ID || extension_id === 'RustTavern') return 'system';
  return null;
}

export async function getExtensionInstallationInfo(extension_id: string): Promise<ExtensionInstallationInfo | null> {
  if (extension_id !== TAVERN_HELPER_EXTENSION_ID) return null;
  return {
    current_branch_name: 'builtin',
    current_commit_hash: '',
    is_up_to_date: true,
    remote_url: TAVERN_HELPER_REMOTE,
  };
}

export function isInstalledExtension(extension_id: string): boolean {
  return extension_id === TAVERN_HELPER_EXTENSION_ID || extension_id === 'RustTavern';
}

function unsupportedInstaller(action: string, target: string): never {
  throw new Error(
    `${action}(${target}) 不可用：RustTavern 不再运行酒馆助手的旧扩展安装器，扩展由宿主的扩展管理提供`,
  );
}

export async function installExtension(url: string, type: 'local' | 'global'): Promise<Response> {
  unsupportedInstaller('installExtension', `${url} → ${type}`);
}

export async function uninstallExtension(extension_id: string): Promise<Response> {
  unsupportedInstaller('uninstallExtension', extension_id);
}

export async function reinstallExtension(extension_id: string): Promise<Response> {
  unsupportedInstaller('reinstallExtension', extension_id);
}

export async function updateExtension(extension_id: string): Promise<Response> {
  unsupportedInstaller('updateExtension', extension_id);
}

/* ── Raw imports ───────────────────────────────────────────────────────── */

export function importRawCharacter(filename: string, content: Blob): Promise<Response> {
  return importRawCharacterApi(filename, content);
}

export function importRawChat(filename: string, content: string): Promise<Response> {
  return importRawChatApi(filename, content);
}

export async function importRawPreset(filename: string, content: string): Promise<boolean> {
  const response = await importRawPresetApi(filename, content);
  return response.ok;
}

export function importRawWorldbook(filename: string, content: string): Promise<Response> {
  return importRawWorldbookApi(filename, content);
}

export function importRawTavernRegex(filename: string, content: string): boolean {
  let parsed: unknown;
  try {
    parsed = JSON.parse(content);
  } catch (error) {
    throw new Error(`importRawTavernRegex(${filename}): 内容不是合法 JSON`, { cause: error });
  }
  let list: unknown[];
  if (Array.isArray(parsed)) list = parsed;
  else if (parsed && typeof parsed === 'object' && 'regexes' in parsed && Array.isArray(parsed.regexes)) list = parsed.regexes;
  else list = [parsed];
  if (list.length === 0) throw new Error(`importRawTavernRegex(${filename}): 没有正则脚本`);
  const regexes = list.map((item, index) => validateRegex(item, filename, index));
  const host = getHostState();
  const next = [...host.tavernRegexes.global, ...regexes];
  useHostContextStore.getState().setTavernRegexes('global', next);
  void importRawTavernRegexApi(filename, content).catch((error: unknown) =>
    notifyError('导入正则失败', error),
  );
  void replaceRegexScriptsApi('global', undefined, next).catch((error: unknown) =>
    notifyError('保存正则失败', error),
  );
  return true;
}

function validateRegex(value: unknown, filename: string, index: number): TavernRegex {
  if (!value || typeof value !== 'object') {
    throw new Error(`importRawTavernRegex(${filename}): 第 ${index + 1} 条不是对象`);
  }
  const record = value as JsonObject;
  if (typeof record.script_name !== 'string' || typeof record.find_regex !== 'string') {
    throw new Error(`importRawTavernRegex(${filename}): 第 ${index + 1} 条缺少 script_name / find_regex`);
  }
  return record as unknown as TavernRegex;
}

/* ── Global registry ───────────────────────────────────────────────────── */

const globals = new Map<string, unknown>();
const globalWaiters = new Map<string, Array<(value: unknown) => void>>();

function assertSupportedGlobal(name: string): void {
  if (name === 'Mvu' || name === 'MvuData') {
    throw new Error('MVU 未适配：RustTavern 不提供 Mvu / MvuData');
  }
}

export function initializeGlobal(global: string, value: unknown): void {
  assertSupportedGlobal(global);
  globals.set(global, value);
  for (const resolve of globalWaiters.get(global) ?? []) resolve(value);
  globalWaiters.delete(global);
}

export function waitGlobalInitialized<T>(global: string): Promise<T> {
  try {
    assertSupportedGlobal(global);
  } catch (error) {
    return Promise.reject(error);
  }
  if (globals.has(global)) return Promise.resolve(globals.get(global) as T);
  return new Promise<T>((resolve) => {
    const list = globalWaiters.get(global) ?? [];
    list.push((value) => resolve(value as T));
    globalWaiters.set(global, list);
  });
}

/* ── Version ───────────────────────────────────────────────────────────── */

export function getTavernHelperVersion(): string {
  return '4.9.3';
}

export function getTavernVersion(): string {
  return getHostState().settings.tavernVersion || '1.16.0';
}

/* ── Macro-like ────────────────────────────────────────────────────────── */

interface MacroLikeRule {
  regex: RegExp;
  replace: (context: MacroLikeContext, substring: string, ...args: string[]) => string;
}

const macroLikes: MacroLikeRule[] = [];

export function registerMacroLike(
  regex: RegExp,
  replace: (context: MacroLikeContext, substring: string, ...args: string[]) => string,
): RegisterMacroLikeReturn {
  if (!(regex instanceof RegExp)) throw new TypeError('registerMacroLike: regex 必须是 RegExp');
  macroLikes.push({ regex, replace });
  return { unregister: () => unregisterMacroLike(regex) };
}

export function unregisterMacroLike(regex: RegExp): void {
  const index = macroLikes.findIndex((rule) => rule.regex === regex);
  if (index >= 0) macroLikes.splice(index, 1);
}

export function applyRegisteredMacroLikes(text: string, context: MacroLikeContext = {}): string {
  let result = text;
  for (const rule of macroLikes) {
    result = result.replace(rule.regex, (substring: string, ...rest: unknown[]) => {
      const groups = rest.filter((item): item is string => typeof item === 'string');
      return rule.replace(context, substring, ...groups);
    });
  }
  return result;
}

/* ── Prompt order constants ────────────────────────────────────────────── */

export const placeholder_prompt_default_order: PlaceholderPrompt[] = [
  'world_info_before',
  'persona_description',
  'char_description',
  'char_personality',
  'scenario',
  'world_info_after',
  'dialogue_examples',
  'chat_history',
  'user_input',
];

export const builtin_prompt_default_order: PlaceholderPrompt[] = [...placeholder_prompt_default_order];
