import type { ChatRole, JsonObject } from './typesBase';

/* ── Generation & injection ────────────────────────────────────────────── */

export interface InjectionPrompt {
  id: string;
  position: 'in_chat' | 'none';
  depth: number;
  role: ChatRole;
  content: string;
  filter?: (() => boolean) | (() => Promise<boolean>);
  should_scan?: boolean;
}
export interface InjectPromptsOptions { once?: boolean }

export type PlaceholderPrompt =
  | 'world_info_before' | 'persona_description' | 'char_description'
  | 'char_personality' | 'scenario' | 'world_info_after'
  | 'dialogue_examples' | 'chat_history' | 'user_input';
export interface RolePrompt { role: ChatRole; content: string; image?: File | string | (File | string)[] }
export interface Overrides {
  world_info_before?: string;
  persona_description?: string;
  char_description?: string;
  char_personality?: string;
  scenario?: string;
  world_info_after?: string;
  dialogue_examples?: string;
  chat_history?: { with_depth_entries?: boolean; author_note?: string; prompts?: RolePrompt[] };
}
export interface CustomApiConfig {
  proxy_preset?: string;
  apiurl?: string;
  key?: string;
  model?: string;
  source?: string;
  max_tokens?: 'same_as_preset' | 'unset' | number;
  temperature?: 'same_as_preset' | 'unset' | number;
  frequency_penalty?: 'same_as_preset' | 'unset' | number;
  presence_penalty?: 'same_as_preset' | 'unset' | number;
  top_p?: 'same_as_preset' | 'unset' | number;
  top_k?: 'same_as_preset' | 'unset' | number;
  custom_include_body?: JsonObject;
  custom_exclude_body?: string[];
  custom_include_headers?: JsonObject;
}
export interface JsonSchema { name: string; description?: string; value: JsonObject; strict?: boolean }
export interface ToolFunction { name: string; description?: string; parameters?: JsonObject }
export interface ToolDefinition { type: 'function'; function: ToolFunction }
export type ToolChoice = 'auto' | 'required' | 'none' | 'any' | { type: 'function'; function: { name: string } };
export interface GenerateConfig {
  preset_name?: 'in_use' | string;
  generation_id?: string;
  user_input?: string;
  image?: File | string | (File | string)[];
  should_stream?: boolean;
  should_return_reasoning?: boolean;
  should_silence?: boolean;
  overrides?: Overrides;
  injects?: Omit<InjectionPrompt, 'id'>[];
  max_chat_history?: 'all' | number;
  custom_api?: CustomApiConfig;
  tools?: ToolDefinition[];
  json_schema?: JsonSchema;
  tool_choice?: ToolChoice;
}
export interface GenerateRawConfig extends GenerateConfig {
  ordered_prompts?: (PlaceholderPrompt | RolePrompt)[];
}
export interface GenerateToolCall {
  id: string;
  type: 'function';
  function: { name: string; arguments: string };
  thought_signature?: string;
}
export interface GenerateDetailedResult {
  content: string;
  reasoning?: string;
  reasoning_signature?: string;
  tool_calls?: GenerateToolCall[];
}

/* ── Misc ──────────────────────────────────────────────────────────────── */

export interface FormatAsTavernRegexedStringOption { depth?: number; character_name?: string }
export type RegexSource = 'user_input' | 'ai_output' | 'slash_command' | 'world_info' | 'reasoning';
export interface FormatAsDisplayedMessageOption { message_id?: 'last' | 'last_user' | 'last_char' | number }
export interface MacroLikeContext { message_id?: number; role?: ChatRole }
export interface RegisterMacroLikeReturn { unregister: () => void }
export interface ExtensionInstallationInfo {
  current_branch_name: string;
  current_commit_hash: string;
  is_up_to_date: boolean;
  remote_url: string;
}
export interface ScriptButtonEventReturn { stop: () => void }
