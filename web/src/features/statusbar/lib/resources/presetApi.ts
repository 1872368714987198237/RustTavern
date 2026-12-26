/** Tavern-Helper chat-completion preset APIs wrapped over `/api/v1/presets`. */

import { cloneDeep, merge } from 'lodash-es';
import {
  createPresetApi,
  deletePresetApi,
  getPresetApi,
  listPresetsApi,
  loadPresetApi,
  renamePresetApi,
  replacePresetApi,
} from '../../api';
import { getHostState, useHostContextStore } from '../../model/hostContext';
import { notifyError } from '../notify';
import type { DeepPartial, JsonObject, Preset, PresetNormalPrompt, PresetPrompt, PresetUpdater, ReplacePresetOptions } from '../types';

const PRESET_TYPE = 'chat_completion';
const SYSTEM_PROMPT_IDS: Record<string, true> = { main: true, nsfw: true, jailbreak: true, enhanceDefinitions: true, enhance_definitions: true };
const PLACEHOLDER_PROMPT_IDS: Record<string, true> = {
  worldInfoBefore: true, personaDescription: true, charDescription: true, charPersonality: true,
  scenario: true, worldInfoAfter: true, dialogueExamples: true, chatHistory: true,
};

export function isPresetNormalPrompt(prompt: PresetPrompt): prompt is PresetNormalPrompt {
  return !SYSTEM_PROMPT_IDS[prompt.id] && !PLACEHOLDER_PROMPT_IDS[prompt.id];
}

export function isPresetSystemPrompt(prompt: PresetPrompt): boolean {
  return Boolean(SYSTEM_PROMPT_IDS[prompt.id]);
}

export function isPresetPlaceholderPrompt(prompt: PresetPrompt): boolean {
  return Boolean(PLACEHOLDER_PROMPT_IDS[prompt.id]);
}

export const default_preset: Preset = {
  settings: {
    max_context: 4096,
    max_completion_tokens: 512,
    reply_count: 1,
    should_stream: true,
    temperature: 1,
    frequency_penalty: 0,
    presence_penalty: 0,
    top_p: 1,
    repetition_penalty: 1,
    min_p: 0,
    top_k: 0,
    top_a: 0,
    seed: -1,
    squash_system_messages: true,
    reasoning_effort: 'auto',
    request_thoughts: false,
    request_images: false,
    enable_function_calling: false,
    enable_web_search: false,
    allow_sending_images: 'auto',
    allow_sending_videos: false,
    character_name_prefix: 'default',
    wrap_user_messages_in_quotes: false,
  },
  prompts: [
    { id: 'main', name: 'Main Prompt', enabled: true, role: 'system', content: '' },
    { id: 'worldInfoBefore', name: 'World Info (before)', enabled: true, position: { type: 'relative' }, role: 'system' },
    { id: 'charDescription', name: 'Char Description', enabled: true, position: { type: 'relative' }, role: 'system' },
    { id: 'charPersonality', name: 'Char Personality', enabled: true, position: { type: 'relative' }, role: 'system' },
    { id: 'scenario', name: 'Scenario', enabled: true, position: { type: 'relative' }, role: 'system' },
    { id: 'worldInfoAfter', name: 'World Info (after)', enabled: true, position: { type: 'relative' }, role: 'system' },
    { id: 'dialogueExamples', name: 'Dialogue Examples', enabled: true, position: { type: 'relative' }, role: 'system' },
    { id: 'chatHistory', name: 'Chat History', enabled: true, position: { type: 'relative' }, role: 'system' },
    { id: 'jailbreak', name: 'Jailbreak', enabled: true, role: 'system', content: '' },
  ],
  prompts_unused: [
    { id: 'nsfw', name: 'NSFW Prompt', enabled: false, role: 'system', content: '' },
    { id: 'enhanceDefinitions', name: 'Enhance Definitions', enabled: false, role: 'system', content: '' },
  ],
  extensions: {},
};

function assertPreset(preset: Preset): void {
  if (!preset || typeof preset !== 'object' || !Array.isArray(preset.prompts)) {
    throw new TypeError('预设内容不合法：缺少 prompts 数组');
  }
  const seen = new Set<string>();
  for (const prompt of [...preset.prompts, ...(preset.prompts_unused ?? [])]) {
    if (!prompt || typeof prompt.id !== 'string') throw new TypeError('预设提示词缺少 id');
    if (SYSTEM_PROMPT_IDS[prompt.id] || PLACEHOLDER_PROMPT_IDS[prompt.id]) {
      if (seen.has(prompt.id)) throw new Error(`预设中存在重复的系统/占位提示词: ${prompt.id}`);
      seen.add(prompt.id);
    }
  }
}

function resolvePresetName(name: string): string {
  if (name === 'in_use') {
    const loaded = getHostState().loadedPreset;
    if (!loaded) throw new Error("没有正在使用的预设 ('in_use')");
    return loaded;
  }
  return name;
}

export function getPresetNames(): string[] {
  return getHostState().presetNames.slice();
}

export function getLoadedPresetName(): string {
  return getHostState().loadedPreset;
}

export function loadPreset(preset_name: string): boolean {
  if (preset_name === 'in_use') return false;
  const host = getHostState();
  if (!host.presetNames.includes(preset_name)) return false;
  useHostContextStore.getState().setPresetInfo(host.presetNames, preset_name);
  void loadPresetApi(PRESET_TYPE, preset_name).catch((error: unknown) => notifyError('加载预设失败', error));
  return true;
}

export function getPreset(preset_name: string): Preset {
  const name = resolvePresetName(preset_name);
  const preset = getHostState().presets[name];
  if (!preset) throw new Error(`预设不存在: ${name}`);
  return cloneDeep(preset);
}

export async function createPreset(preset_name: string, preset: Preset = cloneDeep(default_preset)): Promise<boolean> {
  if (preset_name === 'in_use') return false;
  const host = getHostState();
  if (host.presetNames.includes(preset_name)) return false;
  assertPreset(preset);
  await createPresetApi(PRESET_TYPE, preset_name, preset as unknown as JsonObject);
  useHostContextStore.getState().setPresetInfo([...host.presetNames, preset_name]);
  useHostContextStore.getState().setPreset(preset_name, cloneDeep(preset));
  return true;
}

export async function createOrReplacePreset(
  preset_name: string,
  preset: Preset = cloneDeep(default_preset),
  _options: ReplacePresetOptions = {},
): Promise<boolean> {
  const name = resolvePresetName(preset_name);
  const existed = getHostState().presetNames.includes(name);
  assertPreset(preset);
  await replacePresetApi(PRESET_TYPE, name, preset as unknown as JsonObject);
  const host = getHostState();
  useHostContextStore.getState().setPresetInfo(
    existed ? host.presetNames : [...host.presetNames, name],
    name,
  );
  useHostContextStore.getState().setPreset(name, cloneDeep(preset));
  return !existed;
}

export async function deletePreset(preset_name: string): Promise<boolean> {
  const host = getHostState();
  if (preset_name === 'in_use' || !host.presetNames.includes(preset_name)) return false;
  await deletePresetApi(PRESET_TYPE, preset_name);
  useHostContextStore.getState().setPresetInfo(
    host.presetNames.filter((item) => item !== preset_name),
    host.loadedPreset === preset_name ? '' : host.loadedPreset,
  );
  return true;
}

export async function renamePreset(preset_name: string, new_name: string): Promise<boolean> {
  const host = getHostState();
  if (preset_name === 'in_use' || !host.presetNames.includes(preset_name)) return false;
  if (host.presetNames.includes(new_name)) return false;
  await renamePresetApi(PRESET_TYPE, preset_name, new_name);
  const names = host.presetNames.map((item) => (item === preset_name ? new_name : item));
  useHostContextStore.getState().setPresetInfo(names, host.loadedPreset === preset_name ? new_name : host.loadedPreset);
  const existing = host.presets[preset_name];
  if (existing) useHostContextStore.getState().setPreset(new_name, existing);
  return true;
}

export async function replacePreset(
  preset_name: string,
  preset: Preset,
  _options: ReplacePresetOptions = {},
): Promise<void> {
  const name = resolvePresetName(preset_name);
  assertPreset(preset);
  await replacePresetApi(PRESET_TYPE, name, preset as unknown as JsonObject);
  useHostContextStore.getState().setPreset(name, cloneDeep(preset));
}

export async function updatePresetWith(
  preset_name: string,
  updater: PresetUpdater,
  options: ReplacePresetOptions = {},
): Promise<Preset> {
  const current = getPreset(preset_name);
  const next = await updater(current);
  await replacePreset(preset_name, next, options);
  return cloneDeep(next);
}

export async function setPreset(
  preset_name: string,
  preset: DeepPartial<Preset>,
  options: ReplacePresetOptions = {},
): Promise<Preset> {
  const next = merge(getPreset(preset_name), cloneDeep(preset)) as Preset;
  await replacePreset(preset_name, next, options);
  return cloneDeep(next);
}

export async function refreshPreset(preset_name: string): Promise<Preset> {
  const name = resolvePresetName(preset_name);
  const dto = await getPresetApi(PRESET_TYPE, name);
  const preset = dto as unknown as Preset;
  useHostContextStore.getState().setPreset(name, cloneDeep(preset));
  return cloneDeep(preset);
}

export async function refreshPresetNames(): Promise<void> {
  const names = await listPresetsApi(PRESET_TYPE);
  useHostContextStore.getState().setPresetInfo(names);
}
