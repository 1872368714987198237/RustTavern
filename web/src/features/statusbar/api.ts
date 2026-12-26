/**
 * Backend calls for the status-bar bridge (`/api/v1`).
 *
 * Every network request of `features/statusbar` goes through this module:
 * slash execution, variables, macros, regex, renderer, chats and characters.
 * Resource endpoints (world info, presets, personas, generation, imports)
 * are re-exported from `apiResources.ts`.
 */

import {
  INVOKE_HEADER,
  INVOKE_VALUE,
  buildUrl,
  del,
  get,
  patch,
  pathSegment,
  post,
  put,
  toApiError,
  type RequestOptions,
} from '@/shared/api/client';
import type { JsonObject } from './lib/types';
import type {
  CharacterDto,
  ChatDto,
  ChatMessageDto,
  ChatScopeQuery,
  ExpandMacrosRequest,
  ExpandMacrosResponse,
  RegexApplyRequest,
  RegexApplyResponse,
  RenderMessageRequest,
  RenderMessageResponse,
  SaveVariablesRequest,
  SlashExecuteRequest,
  VariablesResponse,
} from './apiTypes';

export * from './apiTypes';
export * from './apiResources';

/* ── Status-bar bridge endpoints ───────────────────────────────────────── */

export const getVariablesFromApi = (query: ChatScopeQuery = {}): Promise<VariablesResponse> =>
  get<VariablesResponse>('/variables', { query: { character: query.character, user_name: query.user_name, preset: query.preset, chat: query.chat } });

export const saveVariablesToApi = (payload: SaveVariablesRequest): Promise<VariablesResponse> =>
  put<VariablesResponse>('/variables', payload);

export const expandMacros = (payload: ExpandMacrosRequest): Promise<ExpandMacrosResponse> =>
  post<ExpandMacrosResponse>('/macros/expand', payload);

export const applyRegex = (payload: RegexApplyRequest): Promise<RegexApplyResponse> =>
  post<RegexApplyResponse>('/regex/apply', payload);

export const renderMessage = (payload: RenderMessageRequest): Promise<RenderMessageResponse> =>
  post<RenderMessageResponse>('/render', payload);

export const executeSlash = async (payload: SlashExecuteRequest): Promise<string> => {
  const response = await post<{ result?: string; output?: string; text?: string } | string>('/slash/execute', payload);
  if (typeof response === 'string') return response;
  return response.result ?? response.output ?? response.text ?? '';
};

/* ── Chats ─────────────────────────────────────────────────────────────── */

export const listChatsApi = (query: { character?: string; metadata?: boolean } = {}): Promise<JsonObject[]> =>
  get<JsonObject[]>('/chats', { query: { character: query.character, metadata: query.metadata ? 1 : undefined } });

export const getChatApi = (character: string, fileName: string): Promise<ChatDto> =>
  get<ChatDto>(`/chats/${pathSegment(character)}/${pathSegment(fileName)}`);

export const saveChatApi = (character: string, fileName: string, chat: ChatDto): Promise<void> =>
  put<void>(`/chats/${pathSegment(character)}/${pathSegment(fileName)}`, chat);

export const createChatApi = (character: string, payload: JsonObject): Promise<JsonObject> =>
  post<JsonObject>(`/chats/${pathSegment(character)}`, payload);

export const createChatMessagesApi = (
  character: string,
  fileName: string,
  messages: JsonObject[],
  insertBefore?: number | 'end',
): Promise<void> =>
  post<void>(`/chats/${pathSegment(character)}/${pathSegment(fileName)}/messages`, {
    messages,
    insert_before: insertBefore,
  });

export const patchChatMessagesApi = (
  character: string,
  fileName: string,
  updates: JsonObject[],
): Promise<void> =>
  patch<void>(`/chats/${pathSegment(character)}/${pathSegment(fileName)}/messages`, { updates });

export const deleteChatMessagesApi = (
  character: string,
  fileName: string,
  messageIds: number[],
): Promise<void> =>
  post<void>(`/chats/${pathSegment(character)}/${pathSegment(fileName)}/messages/delete`, {
    message_ids: messageIds,
  });

export const rotateChatMessagesApi = (
  character: string,
  fileName: string,
  begin: number,
  middle: number,
  end: number,
): Promise<void> =>
  post<void>(`/chats/${pathSegment(character)}/${pathSegment(fileName)}/messages/rotate`, { begin, middle, end });

/* ── Characters ────────────────────────────────────────────────────────── */

export const listCharactersApi = (full = false): Promise<CharacterDto[]> =>
  get<CharacterDto[]>('/characters', { query: { full: full ? 1 : undefined } });

export const getCharacterApi = (name: string): Promise<CharacterDto> =>
  get<CharacterDto>(`/characters/${pathSegment(name)}`, { query: { full: 1 } });

export const createCharacterApi = (payload: JsonObject): Promise<CharacterDto> =>
  post<CharacterDto>('/characters', payload);

export const replaceCharacterApi = (name: string, payload: JsonObject): Promise<CharacterDto> =>
  put<CharacterDto>(`/characters/${pathSegment(name)}`, payload);

export const deleteCharacterApi = (name: string, deleteChats = false): Promise<void> =>
  del<void>(`/characters/${pathSegment(name)}`, { query: { delete_chats: deleteChats ? 1 : undefined } });

/* ── Form uploads (raw character/chat/preset/worldbook/regex imports) ───── */

async function postForm(path: string, form: FormData): Promise<Response> {
  const response = await fetch(buildUrl(path), {
    method: 'POST',
    headers: { [INVOKE_HEADER]: INVOKE_VALUE },
    body: form,
  });
  if (!response.ok) throw await toApiError(response);
  return response;
}

function textForm(filename: string, content: string): FormData {
  const form = new FormData();
  form.set('filename', filename);
  form.set('content', content);
  return form;
}

export const importRawCharacterApi = (filename: string, content: Blob): Promise<Response> => {
  const form = new FormData();
  form.set('filename', filename);
  form.set('file', content, filename);
  return postForm('/import/character', form);
};

export const importRawChatApi = (filename: string, content: string): Promise<Response> =>
  postForm('/import/chat', textForm(filename, content));

export const importRawPresetApi = (filename: string, content: string): Promise<Response> =>
  postForm('/import/preset', textForm(filename, content));

export const importRawWorldbookApi = (filename: string, content: string): Promise<Response> =>
  postForm('/import/worldbook', textForm(filename, content));

export const importRawTavernRegexApi = (filename: string, content: string): Promise<Response> =>
  postForm('/import/regex', textForm(filename, content));

export type { RequestOptions, ChatMessageDto, ChatDto };
