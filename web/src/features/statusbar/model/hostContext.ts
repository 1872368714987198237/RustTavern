/**
 * Fine-grained Zustand store holding the live chat / character / messages /
 * variables / settings snapshot. Synchronous Tavern-Helper APIs read it via
 * `getHostState()` so statusbar scripts never wait on a fetch for host facts.
 */

import { create } from 'zustand';
import type { JsonObject, LorebookSettings, Persona, Preset, ScriptTree, TavernRegex, WorldbookEntry } from '../lib/types';
import {
  createDefaultHostSnapshot,
  createEmptyVariables,
  type HostChatMessage,
  type HostSettings,
  type HostSnapshot,
  type HostVariables,
} from './hostTypes';

interface HostContextActions {
  applySnapshot: (partial: Partial<HostSnapshot>) => void;
  setCharacter: (name: string | null, id?: string | null) => void;
  setUserName: (userName: string) => void;
  setChatFile: (chatFileName: string | null, chatMetadata?: JsonObject) => void;
  setMessages: (messages: HostChatMessage[]) => void;
  updateMessage: (index: number, patch: Partial<HostChatMessage>) => void;
  setVariables: (variables: Partial<HostVariables>) => void;
  setVariableScope: (scope: keyof HostVariables, value: JsonObject, key?: string) => void;
  setCharacterLists: (names: string[], ids: string[]) => void;
  setWorldbookLists: (names: string[], globalNames?: string[]) => void;
  setPresetInfo: (names: string[], loaded?: string) => void;
  setPersonaLists: (names: string[], ids: string[], current?: string | null) => void;
  setProxyPresetNames: (names: string[]) => void;
  setCharacterCard: (key: string, card: JsonObject) => void;
  setWorldbook: (name: string, entries: WorldbookEntry[]) => void;
  setLorebookSettings: (settings: Partial<LorebookSettings>) => void;
  setPreset: (name: string, preset: Preset) => void;
  setPersona: (id: string, persona: Persona) => void;
  setTavernRegexes: (type: 'global' | 'character' | 'preset', regexes: TavernRegex[]) => void;
  setScriptTrees: (type: 'global' | 'preset' | 'character', trees: ScriptTree[]) => void;
  setDisplayedHtml: (messageId: number, html: string) => void;
  setSettings: (settings: Partial<HostSettings>) => void;
  reset: () => void;
}

export type HostContextState = HostSnapshot & HostContextActions;

const initial = createDefaultHostSnapshot();

export const useHostContextStore = create<HostContextState>((set) => ({
  ...initial,
  applySnapshot: (partial) => set((state) => ({ ...state, ...partial })),
  setCharacter: (name, id) =>
    set((state) => ({
      currentCharacter: name,
      currentCharacterId: id !== undefined ? id : name === null ? null : state.currentCharacterId,
    })),
  setUserName: (userName) => set({ userName }),
  setChatFile: (chatFileName, chatMetadata) =>
    set((state) => ({ chatFileName, chatMetadata: chatMetadata ?? state.chatMetadata })),
  setMessages: (messages) => set({ messages }),
  updateMessage: (index, patch) =>
    set((state) => ({
      messages: state.messages.map((message, i) => (i === index ? { ...message, ...patch } : message)),
    })),
  setVariables: (variables) => set((state) => ({ variables: { ...state.variables, ...variables } })),
  setVariableScope: (scope, value, key) =>
    set((state) => {
      const next = { ...state.variables };
      if (scope === 'messages' || scope === 'scripts' || scope === 'extensions') {
        const bucket = { ...next[scope] };
        if (key !== undefined) bucket[key] = value;
        next[scope] = bucket;
      } else {
        next[scope] = value;
      }
      return { variables: next };
    }),
  setCharacterLists: (characterNames, characterIds) => set({ characterNames, characterIds }),
  setWorldbookLists: (worldbookNames, globalWorldbookNames) =>
    set((state) => ({ worldbookNames, globalWorldbookNames: globalWorldbookNames ?? state.globalWorldbookNames })),
  setPresetInfo: (presetNames, loadedPreset) =>
    set((state) => ({ presetNames, loadedPreset: loadedPreset ?? state.loadedPreset })),
  setPersonaLists: (personaNames, personaIds, currentPersona) =>
    set((state) => ({
      personaNames,
      personaIds,
      currentPersona: currentPersona !== undefined ? currentPersona : state.currentPersona,
    })),
  setProxyPresetNames: (proxyPresetNames) => set({ proxyPresetNames }),
  setCharacterCard: (key, card) => set((state) => ({ characters: { ...state.characters, [key]: card } })),
  setWorldbook: (name, entries) => set((state) => ({ worldbooks: { ...state.worldbooks, [name]: entries } })),
  setLorebookSettings: (settings) => set((state) => ({ lorebookSettings: { ...state.lorebookSettings, ...settings } })),
  setPreset: (name, preset) => set((state) => ({ presets: { ...state.presets, [name]: preset } })),
  setPersona: (id, persona) => set((state) => ({ personas: { ...state.personas, [id]: persona } })),
  setTavernRegexes: (type, regexes) =>
    set((state) => ({ tavernRegexes: { ...state.tavernRegexes, [type]: regexes } })),
  setScriptTrees: (type, trees) => set((state) => ({ scriptTrees: { ...state.scriptTrees, [type]: trees } })),
  setDisplayedHtml: (messageId, html) =>
    set((state) => ({ displayedHtml: { ...state.displayedHtml, [String(messageId)]: html } })),
  setSettings: (settings) => set((state) => ({ settings: { ...state.settings, ...settings } })),
  reset: () => set(createDefaultHostSnapshot()),
}));

export function getHostState(): HostSnapshot {
  const state = useHostContextStore.getState();
  return {
    currentCharacter: state.currentCharacter,
    currentCharacterId: state.currentCharacterId,
    userName: state.userName,
    chatFileName: state.chatFileName,
    messages: state.messages,
    chatMetadata: state.chatMetadata,
    variables: state.variables,
    characterNames: state.characterNames,
    characterIds: state.characterIds,
    worldbookNames: state.worldbookNames,
    globalWorldbookNames: state.globalWorldbookNames,
    presetNames: state.presetNames,
    loadedPreset: state.loadedPreset,
    personaNames: state.personaNames,
    personaIds: state.personaIds,
    currentPersona: state.currentPersona,
    proxyPresetNames: state.proxyPresetNames,
    characters: state.characters,
    worldbooks: state.worldbooks,
    lorebookSettings: state.lorebookSettings,
    presets: state.presets,
    personas: state.personas,
    tavernRegexes: state.tavernRegexes,
    scriptTrees: state.scriptTrees,
    displayedHtml: state.displayedHtml,
    settings: state.settings,
  };
}

export function syncHostSnapshot(partial: Partial<HostSnapshot>): void {
  useHostContextStore.getState().applySnapshot(partial);
}

export function resetHostContext(): void {
  useHostContextStore.setState(createDefaultHostSnapshot());
}

export function getLastMessageIdFromHost(): number {
  return useHostContextStore.getState().messages.length - 1;
}

export function getHostMessage(index: number): HostChatMessage | undefined {
  return useHostContextStore.getState().messages[index];
}

export function getHostMessages(): HostChatMessage[] {
  return useHostContextStore.getState().messages;
}

export function resolveHostMessageIndex(messageId: number | 'latest'): number {
  const messages = useHostContextStore.getState().messages;
  const length = messages.length;
  const resolved = messageId === 'latest' ? length - 1 : messageId < 0 ? length + messageId : messageId;
  if (!Number.isInteger(resolved) || resolved < 0 || resolved >= length) {
    throw new RangeError(`消息楼层 ${String(messageId)} 超出范围 [-${length}, ${length - 1}]`);
  }
  return resolved;
}

export { createEmptyVariables };
export type { HostChatMessage, HostSettings, HostSnapshot, HostVariables };
