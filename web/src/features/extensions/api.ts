/** `/api/v1/extensions/*` endpoint wrappers; HTTP goes through `@/shared/api`. */

import { del, get, patch, pathSegment, post, put } from '@/shared/api';
import type {
  ExtensionsListResponse,
  PiExtensionDetail as WirePiExtensionDetail,
  PiExtensionSummary as WirePiExtensionSummary,
} from '@/generated';
import type {
  PiExtensionCreateInput,
  PiExtensionDeleteResult,
  PiExtensionDetail,
  PiExtensionSummary,
  PiExtensionUpdateInput,
} from './model/types';

const BASE = '/extensions';

interface ExtensionMeta {
  id: string;
  name: string;
  description: string;
  version: string;
  builtin: boolean;
  enabled: boolean;
}

function toSummary(wire: ExtensionMeta): PiExtensionSummary {
  return {
    id: wire.id,
    name: wire.name,
    description: wire.description,
    version: wire.version,
    builtin: wire.builtin,
    enabled: wire.enabled,
  };
}

function toDetail(wire: ExtensionMeta & { code: string }): PiExtensionDetail {
  return { ...toSummary(wire), source: wire.code };
}

export async function listExtensions(signal?: AbortSignal): Promise<PiExtensionSummary[]> {
  const response = await get<ExtensionsListResponse | WirePiExtensionSummary[]>(BASE, { signal });
  const rows = Array.isArray(response) ? response : response.extensions;
  return rows.map(toSummary);
}

export async function getExtension(id: string, signal?: AbortSignal): Promise<PiExtensionDetail> {
  const wire = await get<WirePiExtensionDetail>(`${BASE}/${pathSegment(id)}`, { signal });
  return toDetail(wire);
}

export async function createExtension(input: PiExtensionCreateInput): Promise<PiExtensionDetail> {
  const wire = await post<WirePiExtensionDetail>(BASE, {
    name: input.name,
    ...(input.description !== undefined ? { description: input.description } : {}),
    code: input.source,
  });
  return toDetail(wire);
}

export async function updateExtension(
  id: string,
  input: PiExtensionUpdateInput,
): Promise<PiExtensionDetail> {
  const wire = await put<WirePiExtensionDetail>(`${BASE}/${pathSegment(id)}`, {
    name: input.name ?? '',
    ...(input.description !== undefined ? { description: input.description } : {}),
    ...(input.enabled !== undefined ? { enabled: input.enabled } : {}),
    code: input.source ?? '',
  });
  return toDetail(wire);
}

export async function patchExtension(
  id: string,
  input: { enabled: boolean },
): Promise<PiExtensionDetail> {
  await patch<WirePiExtensionSummary>(`${BASE}/${pathSegment(id)}/toggle`, input);
  return getExtension(id);
}

export function deleteExtension(id: string): Promise<PiExtensionDeleteResult> {
  return del<PiExtensionDeleteResult>(`${BASE}/${pathSegment(id)}`);
}
