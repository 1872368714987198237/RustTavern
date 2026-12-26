/** Resource endpoints of `/api/v1` used by the Tavern-Helper resource APIs. */

import {
  INVOKE_HEADER,
  INVOKE_VALUE,
  buildUrl,
  del,
  get,
  post,
  put,
  toApiError,
  type RequestOptions,
} from '@/shared/api/client';
import type { JsonObject, TavernRegex, WorldbookEntry } from './lib/types';
import type {
  GenerationResultDto,
  PersonaSummary,
  PresetDto,
  WorldInfoSummary,
} from './apiTypes';

/* ── World info ────────────────────────────────────────────────────────── */

export const listWorldinfoApi = (): Promise<WorldInfoSummary[]> => get<WorldInfoSummary[]>('/worldinfo');

export const getWorldinfoApi = (name: string): Promise<JsonObject> =>
  get<JsonObject>(`/worldinfo/${encodeURIComponent(name)}`);

export const createWorldinfoApi = (name: string, entries: unknown[]): Promise<void> =>
  post<void>('/worldinfo', { name, entries });

export const replaceWorldinfoApi = (name: string, data: JsonObject): Promise<void> =>
  put<void>(`/worldinfo/${encodeURIComponent(name)}`, data);

export const deleteWorldinfoApi = (name: string): Promise<void> =>
  del<void>(`/worldinfo/${encodeURIComponent(name)}`);

export const getWorldinfoSettingsApi = (): Promise<JsonObject> => get<JsonObject>('/worldinfo/settings');

export const updateWorldinfoSettingsApi = (settings: JsonObject): Promise<void> =>
  put<void>('/worldinfo/settings', settings);

export const rebindGlobalWorldbooksApi = (names: string[]): Promise<void> =>
  put<void>('/worldinfo/bindings/global', { worldbook_names: names });

export const rebindCharWorldbooksApi = (
  character: string,
  bindings: { primary: string | null; additional: string[] },
): Promise<void> => put<void>(`/worldinfo/bindings/character/${encodeURIComponent(character)}`, bindings);

export const rebindChatWorldbookApi = (
  character: string,
  fileName: string,
  worldbookName: string,
): Promise<void> =>
  put<void>(`/worldinfo/bindings/chat/${encodeURIComponent(character)}/${encodeURIComponent(fileName)}`, {
    worldbook_name: worldbookName,
  });

export const getWorldbookEntriesApi = (name: string): Promise<WorldbookEntry[]> =>
  get<WorldbookEntry[]>(`/worldinfo/${encodeURIComponent(name)}/entries`);

export const replaceWorldbookEntriesApi = (name: string, entries: JsonObject[]): Promise<WorldbookEntry[]> =>
  put<WorldbookEntry[]>(`/worldinfo/${encodeURIComponent(name)}/entries`, { entries });

/* ── Presets ───────────────────────────────────────────────────────────── */

export const listPresetsApi = (presetType: string): Promise<string[]> =>
  get<string[]>(`/presets/${encodeURIComponent(presetType)}`);

export const getPresetApi = (presetType: string, name: string): Promise<PresetDto> =>
  get<PresetDto>(`/presets/${encodeURIComponent(presetType)}/${encodeURIComponent(name)}`);

export const createPresetApi = (presetType: string, name: string, preset: JsonObject): Promise<void> =>
  post<void>(`/presets/${encodeURIComponent(presetType)}`, { name, preset });

export const replacePresetApi = (presetType: string, name: string, preset: JsonObject): Promise<void> =>
  put<void>(`/presets/${encodeURIComponent(presetType)}/${encodeURIComponent(name)}`, preset);

export const deletePresetApi = (presetType: string, name: string): Promise<void> =>
  del<void>(`/presets/${encodeURIComponent(presetType)}/${encodeURIComponent(name)}`);

export const renamePresetApi = (presetType: string, name: string, newName: string): Promise<void> =>
  post<void>(`/presets/${encodeURIComponent(presetType)}/${encodeURIComponent(name)}/rename`, {
    new_name: newName,
  });

export const loadPresetApi = (presetType: string, name: string): Promise<void> =>
  post<void>(`/presets/${encodeURIComponent(presetType)}/${encodeURIComponent(name)}/load`, {});

/* ── Personas ──────────────────────────────────────────────────────────── */

export const listPersonasApi = (): Promise<PersonaSummary[]> => get<PersonaSummary[]>('/personas');

export const getPersonaApi = (id: string): Promise<JsonObject> =>
  get<JsonObject>(`/personas/${encodeURIComponent(id)}`);

export const savePersonaApi = (id: string, persona: JsonObject): Promise<void> =>
  put<void>(`/personas/${encodeURIComponent(id)}`, persona);

export const deletePersonaApi = (id: string): Promise<void> =>
  del<void>(`/personas/${encodeURIComponent(id)}`);

/* ── Generation ────────────────────────────────────────────────────────── */

export const generateApi = (payload: JsonObject, options?: RequestOptions): Promise<GenerationResultDto | string> =>
  post<GenerationResultDto | string>('/generation/generate', payload, options);

export const generateRawApi = (payload: JsonObject, options?: RequestOptions): Promise<GenerationResultDto | string> =>
  post<GenerationResultDto | string>('/generation/generate-raw', payload, options);

export const stopGenerationApi = (generationId?: string): Promise<{ stopped: boolean }> =>
  post<{ stopped: boolean }>('/generation/stop', generationId === undefined ? {} : { generation_id: generationId });

export const getModelListApi = async (customApi: { apiurl: string; key?: string }): Promise<string[]> => {
  const response = await post<{ models: string[] } | string[]>('/generation/models', customApi);
  return Array.isArray(response) ? response : response.models;
};

export const getProxyPresetNamesApi = async (): Promise<string[]> => {
  const response = await get<{ names: string[] } | string[]>('/generation/proxy-presets');
  return Array.isArray(response) ? response : response.names;
};

/* ── Regex scripts / Luau script trees / raw imports ───────────────────── */

export const getRegexScriptsApi = (
  type: 'global' | 'character' | 'preset',
  name?: string,
): Promise<TavernRegex[]> => get<TavernRegex[]>('/regex/scripts', { query: { type, name } });

export const replaceRegexScriptsApi = (
  type: 'global' | 'character' | 'preset',
  name: string | undefined,
  regexes: TavernRegex[],
): Promise<void> => put<void>('/regex/scripts', { type, name, regexes });

export const getScriptTreesApi = (type: 'global' | 'preset' | 'character'): Promise<JsonObject[]> =>
  get<JsonObject[]>('/scripts', { query: { type } });

export const replaceScriptTreesApi = (type: 'global' | 'preset' | 'character', trees: JsonObject[]): Promise<void> =>
  put<void>('/scripts', { type, trees });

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
