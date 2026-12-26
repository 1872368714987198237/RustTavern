import type { ChatRole, DeepPartial, JsonObject } from './typesBase';

/* ── Worldbook / lorebook ──────────────────────────────────────────────── */

export interface CharWorldbooks { primary: string | null; additional: string[] }
export interface WorldbookStrategy {
  type: 'constant' | 'selective' | 'vectorized';
  keys: (string | RegExp)[];
  keys_secondary: { logic: 'and_any' | 'and_all' | 'not_all' | 'not_any'; keys: (string | RegExp)[] };
  scan_depth: 'same_as_global' | number;
}
export interface WorldbookPosition {
  type:
    | 'before_character_definition' | 'after_character_definition'
    | 'before_example_messages' | 'after_example_messages'
    | 'before_author_note' | 'after_author_note' | 'at_depth' | 'outlet';
  role: ChatRole;
  depth: number;
  order: number;
}
export interface WorldbookEntry {
  uid: number;
  name: string;
  enabled: boolean;
  strategy: WorldbookStrategy;
  position: WorldbookPosition;
  content: string;
  probability: number;
  recursion: { prevent_incoming: boolean; prevent_outgoing: boolean; delay_until: null | number };
  effect: { sticky: null | number; cooldown: null | number; delay: null | number };
  extra?: JsonObject;
}
export interface ReplaceWorldbookOptions { render?: 'debounced' | 'immediate' }
export type WorldbookUpdater =
  | ((worldbook: WorldbookEntry[]) => DeepPartial<WorldbookEntry>[])
  | ((worldbook: WorldbookEntry[]) => Promise<DeepPartial<WorldbookEntry>[]>);

export interface LorebookSettings {
  selected_global_lorebooks: string[];
  scan_depth: number;
  context_percentage: number;
  budget_cap: number;
  min_activations: number;
  max_depth: number;
  max_recursion_steps: number;
  insertion_strategy: 'evenly' | 'character_first' | 'global_first';
  include_names: boolean;
  recursive: boolean;
  case_sensitive: boolean;
  match_whole_words: boolean;
  use_group_scoring: boolean;
  overflow_alert: boolean;
}

export interface LorebookEntry {
  uid: number;
  display_index: number;
  comment: string;
  enabled: boolean;
  type: 'constant' | 'selective' | 'vectorized';
  position: WorldbookPosition['type'] | 'at_depth_as_system' | 'at_depth_as_assistant' | 'at_depth_as_user';
  depth: number | null;
  order: number;
  probability: number;
  keys: string[];
  logic: 'and_any' | 'and_all' | 'not_all' | 'not_any';
  filters: string[];
  scan_depth: 'same_as_global' | number;
  case_sensitive: 'same_as_global' | boolean;
  match_whole_words: 'same_as_global' | boolean;
  use_group_scoring: 'same_as_global' | boolean;
  automation_id: string | null;
  exclude_recursion: boolean;
  prevent_recursion: boolean;
  delay_until_recursion: boolean | number;
  content: string;
  group: string;
  group_prioritized: boolean;
  group_weight: number;
  sticky: number | null;
  cooldown: number | null;
  delay: number | null;
}

/* ── Presets ───────────────────────────────────────────────────────────── */

export interface PresetPrompt {
  id: string;
  name: string;
  enabled: boolean;
  position?:
    | { type: 'relative'; depth?: never; order?: never }
    | { type: 'in_chat'; depth: number; order: number };
  role: ChatRole;
  content?: string;
  extra?: JsonObject;
}
export type PresetNormalPrompt = PresetPrompt & { position: NonNullable<PresetPrompt['position']>; content: string };
export interface Preset {
  settings: {
    max_context: number;
    max_completion_tokens: number;
    reply_count: number;
    should_stream: boolean;
    temperature: number;
    frequency_penalty: number;
    presence_penalty: number;
    top_p: number;
    repetition_penalty: number;
    min_p: number;
    top_k: number;
    top_a: number;
    seed: number;
    squash_system_messages: boolean;
    reasoning_effort: 'auto' | 'min' | 'low' | 'medium' | 'high' | 'max';
    request_thoughts: boolean;
    request_images: boolean;
    enable_function_calling: boolean;
    enable_web_search: boolean;
    allow_sending_images: 'disabled' | 'auto' | 'low' | 'high';
    allow_sending_videos: boolean;
    character_name_prefix: 'none' | 'default' | 'content' | 'completion';
    wrap_user_messages_in_quotes: boolean;
  };
  prompts: PresetPrompt[];
  prompts_unused: PresetPrompt[];
  extensions: JsonObject & {
    regex_scripts?: TavernRegex[];
    tavern_helper?: { scripts?: ScriptTree[]; variales?: JsonObject };
  };
}
export interface ReplacePresetOptions { render?: 'debounced' | 'immediate' | 'none' }
export type PresetUpdater = ((preset: Preset) => Preset) | ((preset: Preset) => Promise<Preset>);

/* ── Tavern regex & scripts ────────────────────────────────────────────── */

export interface TavernRegex {
  id: string;
  script_name: string;
  enabled: boolean;
  scope?: 'global' | 'character';
  find_regex: string;
  replace_string: string;
  trim_strings: string[];
  source: { user_input: boolean; ai_output: boolean; slash_command: boolean; world_info: boolean; reasoning: boolean };
  destination: { display: boolean; prompt: boolean };
  run_on_edit: boolean;
  min_depth: number | null;
  max_depth: number | null;
}
export type TavernRegexOption =
  | { type: 'global' }
  | { type: 'character'; name?: string }
  | { type: 'preset'; name?: string };
export type TavernRegexUpdater =
  | ((regexes: TavernRegex[]) => TavernRegex[])
  | ((regexes: TavernRegex[]) => Promise<TavernRegex[]>);

export interface ScriptButton { name: string; visible: boolean }
export interface Script {
  type: 'script';
  enabled: boolean;
  name: string;
  id: string;
  content: string;
  info: string;
  button: { enabled: boolean; buttons: ScriptButton[] };
  data: JsonObject;
  export_with: { data: boolean; button: boolean };
}
export interface ScriptFolder {
  type: 'folder';
  enabled: boolean;
  name: string;
  id: string;
  icon: string;
  color: string;
  scripts: Script[];
}
export type ScriptTree = Script | ScriptFolder;
export interface ScriptTreesOptions { type: 'global' | 'preset' | 'character' }

export interface Character {
  avatar: string | Blob;
  version: string;
  creator: string;
  creator_notes: string;
  worldbook: string | null;
  description: string;
  first_messages: string[];
  extensions: JsonObject & {
    regex_scripts?: TavernRegex[];
    tavern_helper?: { scripts?: ScriptTree[]; variables?: JsonObject };
  };
}

export interface ReplaceCharacterOptions { render?: 'debounced' | 'immediate' | 'none' }
