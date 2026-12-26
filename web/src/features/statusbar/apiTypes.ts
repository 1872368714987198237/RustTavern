/** Request/response shapes of the `/api/v1` calls used by the status-bar bridge. */

import type { JsonObject } from './lib/types';

export type { RequestOptions } from '@/shared/api/client';

export interface ChatScopeQuery {
  character?: string;
  user_name?: string;
  preset?: string;
  chat?: string;
}

export interface VariablesResponse {
  local: JsonObject;
  global: JsonObject;
}

export interface ExpandMacrosRequest extends ChatScopeQuery {
  text: string;
}

export interface ExpandMacrosResponse {
  text: string;
  variables: VariablesResponse;
}

export type RegexPlacement = 'user_input' | 'ai_output' | 'slash_command' | 'world_info' | 'reasoning';

export interface RegexApplyRequest extends ChatScopeQuery {
  text: string;
  placement: RegexPlacement;
  target?: 'display' | 'prompt' | 'edit';
  depth?: number;
  streaming?: boolean;
}

export interface RegexApplyResponse {
  text: string;
  changed: boolean;
  runs: unknown[];
  sources: Record<string, number>;
  malformed: number;
}

export interface RenderMessageRequest extends ChatScopeQuery {
  text: string;
  placement: RegexPlacement;
  author_name?: string;
  depth?: number;
  is_first?: boolean;
  is_system?: boolean;
  streaming?: boolean;
}

export interface RenderMessageResponse extends RegexApplyResponse {
  html: string;
  rules_applied: boolean;
}

export interface SaveVariablesRequest {
  scope: string;
  variables: JsonObject;
  character?: string;
  chat?: string;
  preset?: string;
  message_id?: number;
  script_id?: string;
  extension_id?: string;
}

export interface ChatMessageDto {
  name: string;
  is_user: boolean;
  is_system: boolean;
  mes: string;
  send_date?: string;
  extra?: JsonObject;
  variables?: unknown;
  is_hidden?: boolean;
  swipe_id?: number;
  swipes?: string[];
  swipes_info?: JsonObject[];
  [key: string]: unknown;
}

export interface ChatDto {
  character_name: string;
  user_name: string;
  file_name: string;
  create_date?: string;
  chat_metadata?: JsonObject;
  messages: ChatMessageDto[];
  message_count?: number;
}

export interface CharacterDto extends JsonObject {
  name: string;
  avatar: string;
}

export interface WorldInfoSummary {
  name: string;
}

export interface PresetDto extends JsonObject {}

export interface SlashExecuteRequest extends ChatScopeQuery {
  command: string;
}

export interface GenerationResultDto {
  content: string;
  reasoning?: string;
  reasoning_signature?: string;
  tool_calls?: unknown[];
}

export interface PersonaSummary {
  avatar: string;
  name: string;
}
