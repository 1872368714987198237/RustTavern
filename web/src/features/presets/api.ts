import { z } from 'zod';
import { del, get, pathSegment, put } from '@/shared/api';
import type {
  PresetData,
  PresetDeleteResponse,
  PresetDocument,
  PresetSaveResponse,
  PresetType,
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

export async function deletePreset(presetType: PresetType, name: string): Promise<PresetDeleteResponse> {
  const payload = await del<unknown>(`/presets/${pathSegment(presetType)}/${pathSegment(name)}`);
  deleteResponseSchema.parse(payload);
  return { deleted: true };
}
