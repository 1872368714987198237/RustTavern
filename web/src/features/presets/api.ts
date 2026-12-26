import { z } from 'zod';
import { API_BASE, ApiError, CLIENT_ID_HEADER, del, get, getClientId, pathSegment, post, put } from '@/shared/api';
import { estimateTokens } from './model/presetEntry';
import type {
  PresetData,
  PresetDeleteResponse,
  PresetDocument,
  PresetSaveResponse,
  PresetType,
  WorldInfoPreview,
} from './types';

const listSchema = z.array(z.string());
const documentSchema = z.object({
  name: z.string().optional(),
  preset_type: z.string().optional(),
  data: z.record(z.string(), z.unknown()),
});
const saveResponseSchema = z.object({
  saved: z.boolean(),
  name: z.string().optional(),
});
const deleteResponseSchema = z.object({ deleted: z.literal(true) });

/** `EntryPosition` as it is on the wire (`web/src/generated/EntryPosition.ts`). */
const POSITION_NAMES = [
  'before',
  'after',
  'author_note_top',
  'author_note_bottom',
  'at_depth',
  'example_messages_top',
  'example_messages_bottom',
  'outlet',
] as const;

/** `ActivateResponse`, reduced to what the studio preview lists. */
const activateResponseSchema = z.object({
  entries_in_scope: z.number(),
  budget_overflowed: z.boolean(),
  activated: z.array(z.object({ world: z.string(), uid: z.number(), content: z.string() })),
  entry_reports: z.array(
    z.object({
      world: z.string(),
      uid: z.number(),
      comment: z.string(),
      keys: z.array(z.string()),
      constant: z.boolean(),
      activated: z.boolean(),
      skip_reason: z.string().nullable(),
      matched_keys: z.array(z.string()),
      position: z.enum(POSITION_NAMES),
      depth: z.number(),
      content: z.string(),
    }),
  ),
});

const errorEnvelopeSchema = z.object({ error: z.object({ code: z.string(), message: z.string() }) });

export function parsePresetList(payload: unknown): string[] {
  return listSchema.parse(payload);
}

export function parsePresetDocument(presetType: PresetType, name: string, payload: unknown): PresetDocument {
  const document = documentSchema.parse(payload);
  return {
    name: document.name !== undefined && document.name.length > 0 ? document.name : name,
    presetType,
    data: document.data,
  };
}

export async function listPresets(presetType: PresetType, signal?: AbortSignal): Promise<string[]> {
  const payload = await get<unknown>(`/presets/${pathSegment(presetType)}`, signal ? { signal } : undefined);
  return parsePresetList(payload);
}

export async function getPreset(
  presetType: PresetType,
  name: string,
  signal?: AbortSignal,
): Promise<PresetDocument> {
  const payload = await get<unknown>(
    `/presets/${pathSegment(presetType)}/${pathSegment(name)}`,
    signal ? { signal } : undefined,
  );
  return parsePresetDocument(presetType, name, payload);
}

export async function savePreset(
  presetType: PresetType,
  name: string,
  data: PresetData,
): Promise<PresetSaveResponse> {
  const payload = await put<unknown>(`/presets/${pathSegment(presetType)}/${pathSegment(name)}`, data);
  const response = saveResponseSchema.parse(payload);
  return { saved: response.saved, name: response.name ?? name };
}

/**
 * The write of `savePreset` as a `keepalive` request: the browser finishes it after the page is
 * hidden or closed, when a plain request could still be dropped. Used for edits that are pending
 * at that moment; it cannot report back to a page that is gone.
 */
export async function savePresetKeepalive(
  presetType: PresetType,
  name: string,
  data: PresetData,
): Promise<PresetSaveResponse> {
  let response: Response;
  try {
    response = await fetch(`${API_BASE}/presets/${pathSegment(presetType)}/${pathSegment(name)}`, {
      method: 'PUT',
      keepalive: true,
      headers: { 'Content-Type': 'application/json', 'x-tt-invoke': '1', [CLIENT_ID_HEADER]: getClientId() },
      body: JSON.stringify(data),
    });
  } catch {
    throw new ApiError(0, 'network_error', '无法连接到服务器：网络错误或服务器未启动');
  }
  if (!response.ok) {
    const envelope = errorEnvelopeSchema.safeParse(await response.json().catch(() => null));
    throw new ApiError(
      response.status,
      envelope.success ? envelope.data.error.code : 'http_error',
      envelope.success ? envelope.data.error.message : `保存失败（HTTP ${response.status}）`,
    );
  }
  const saved = saveResponseSchema.parse(await response.json());
  return { saved: saved.saved, name: saved.name ?? name };
}

export async function deletePreset(presetType: PresetType, name: string): Promise<PresetDeleteResponse> {
  const payload = await del<unknown>(`/presets/${pathSegment(presetType)}/${pathSegment(name)}`);
  deleteResponseSchema.parse(payload);
  return { deleted: true };
}

/**
 * Which world-info entries the sample text fires (`POST /worldinfo/activate`, a dry-run scan:
 * nothing is stored). Token counts are estimates of the entry text as it would be sent.
 */
export async function previewWorldInfoActivation(sampleText: string, maxContext?: number): Promise<WorldInfoPreview> {
  const payload = await post<unknown>('/worldinfo/activate', { messages: [sampleText], max_context: maxContext });
  const response = activateResponseSchema.parse(payload);
  const sent = new Map(response.activated.map((entry) => [`${entry.world}:${entry.uid}`, entry.content]));
  return {
    entriesInScope: response.entries_in_scope,
    budgetOverflowed: response.budget_overflowed,
    activatedTokens: response.activated.reduce((sum, entry) => sum + estimateTokens(entry.content), 0),
    reports: response.entry_reports.map((report) => ({
      world: report.world,
      uid: report.uid,
      comment: report.comment,
      keys: report.keys,
      constant: report.constant,
      activated: report.activated,
      skipReason: report.skip_reason,
      matchedKeys: report.matched_keys,
      position: report.position,
      depth: report.depth,
      content: report.content,
      tokens: estimateTokens(sent.get(`${report.world}:${report.uid}`) ?? report.content),
    })),
  };
}
