import type {
  JsonObject,
  LorebookSettings,
  Persona,
  Preset,
  ScriptTree,
  TavernRegex,
  WorldbookEntry,
} from '../lib/types';

/** One chat message in SillyTavern's stored shape, kept live from the chat page. */
export interface HostChatMessage {
  name: string;
  is_user: boolean;
  is_system: boolean;
  mes: string;
  send_date?: string;
  swipe_id?: number;
  swipes?: string[];
  swipes_data?: JsonObject[];
  swipes_info?: JsonObject[];
  extra?: JsonObject;
  data?: JsonObject;
  variables?: JsonObject[] | Record<string, JsonObject>;
  is_hidden?: boolean;
  role?: string;
}

export interface HostVariables {
  global: JsonObject;
  character: JsonObject;
  chat: JsonObject;
  preset: JsonObject;
  /** Keyed by resolved message id string. */
  messages: Record<string, JsonObject>;
  scripts: Record<string, JsonObject>;
  extensions: Record<string, JsonObject>;
}

export interface HostSettings {
  maxContext: number;
  tavernVersion: string;
  tavernHelperVersion: string;
  allowStatusBarScripts: boolean;
  csrfToken: string;
}

export interface HostSnapshot {
  currentCharacter: string | null;
  currentCharacterId: string | null;
  userName: string;
  chatFileName: string | null;
  messages: HostChatMessage[];
  chatMetadata: JsonObject;
  variables: HostVariables;
  characterNames: string[];
  characterIds: string[];
  worldbookNames: string[];
  globalWorldbookNames: string[];
  presetNames: string[];
  loadedPreset: string;
  personaNames: string[];
  personaIds: string[];
  currentPersona: string | null;
  proxyPresetNames: string[];
  characters: Record<string, JsonObject>;
  worldbooks: Record<string, WorldbookEntry[]>;
  lorebookSettings: LorebookSettings;
  presets: Record<string, Preset>;
  personas: Record<string, Persona>;
  tavernRegexes: Record<'global' | 'character' | 'preset', TavernRegex[]>;
  scriptTrees: Record<'global' | 'preset' | 'character', ScriptTree[]>;
  displayedHtml: Record<string, string>;
  settings: HostSettings;
}

export const EMPTY_LOREBOOK_SETTINGS: LorebookSettings = {
  selected_global_lorebooks: [],
  scan_depth: 2,
  context_percentage: 25,
  budget_cap: 0,
  min_activations: 0,
  max_depth: 0,
  max_recursion_steps: 0,
  insertion_strategy: 'evenly',
  include_names: false,
  recursive: true,
  case_sensitive: false,
  match_whole_words: true,
  use_group_scoring: false,
  overflow_alert: false,
};

export function createEmptyVariables(): HostVariables {
  return { global: {}, character: {}, chat: {}, preset: {}, messages: {}, scripts: {}, extensions: {} };
}

export function createDefaultHostSnapshot(): HostSnapshot {
  return {
    currentCharacter: null,
    currentCharacterId: null,
    userName: 'User',
    chatFileName: null,
    messages: [],
    chatMetadata: {},
    variables: createEmptyVariables(),
    characterNames: [],
    characterIds: [],
    worldbookNames: [],
    globalWorldbookNames: [],
    presetNames: [],
    loadedPreset: '',
    personaNames: [],
    personaIds: [],
    currentPersona: null,
    proxyPresetNames: [],
    characters: {},
    worldbooks: {},
    lorebookSettings: { ...EMPTY_LOREBOOK_SETTINGS },
    presets: {},
    personas: {},
    tavernRegexes: { global: [], character: [], preset: [] },
    scriptTrees: { global: [], preset: [], character: [] },
    displayedHtml: {},
    settings: {
      maxContext: 4096,
      tavernVersion: '1.16.0',
      tavernHelperVersion: '4.9.3',
      allowStatusBarScripts: true,
      csrfToken: '',
    },
  };
}


