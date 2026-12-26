/** `/api/v1/extensions/*` endpoint wrappers; HTTP goes through `@/shared/api`. */

import { del, get, patch, pathSegment, post, put } from '@/shared/api';
import type {
  PiExtensionCreateInput,
  PiExtensionDeleteResult,
  PiExtensionDetail,
  PiExtensionSummary,
  PiExtensionUpdateInput,
} from './model/types';

const BASE = '/extensions';

export function listExtensions(signal?: AbortSignal): Promise<PiExtensionSummary[]> {
  return get<PiExtensionSummary[]>(BASE, { signal });
}

export function getExtension(id: string, signal?: AbortSignal): Promise<PiExtensionDetail> {
  return get<PiExtensionDetail>(`${BASE}/${pathSegment(id)}`, { signal });
}

export function createExtension(input: PiExtensionCreateInput): Promise<PiExtensionDetail> {
  return post<PiExtensionDetail>(BASE, input);
}

export function updateExtension(id: string, input: PiExtensionUpdateInput): Promise<PiExtensionDetail> {
  return put<PiExtensionDetail>(`${BASE}/${pathSegment(id)}`, input);
}

export function patchExtension(id: string, input: { enabled: boolean }): Promise<PiExtensionDetail> {
  return patch<PiExtensionDetail>(`${BASE}/${pathSegment(id)}`, input);
}

export function deleteExtension(id: string): Promise<PiExtensionDeleteResult> {
  return del<PiExtensionDeleteResult>(`${BASE}/${pathSegment(id)}`);
}
