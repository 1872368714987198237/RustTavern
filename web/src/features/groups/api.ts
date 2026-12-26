/** `/api/v1/groups` endpoint wrappers; HTTP goes through `@/shared/api`. */

import { del, get, pathSegment, post, put } from '@/shared/api';
import type { GroupUpdateBody, GroupUpsertBody, GroupWithDescription } from './types';

const BASE = '/groups';

export function listGroups(signal?: AbortSignal): Promise<GroupWithDescription[]> {
  return get<GroupWithDescription[]>(BASE, { signal });
}

export function createGroup(body: GroupUpsertBody): Promise<GroupWithDescription> {
  return post<GroupWithDescription>(BASE, body);
}

export function updateGroup(id: string, body: GroupUpdateBody): Promise<GroupWithDescription> {
  return put<GroupWithDescription>(`${BASE}/${pathSegment(id)}`, body);
}

export function deleteGroup(id: string): Promise<{ id?: string }> {
  return del<{ id?: string }>(`${BASE}/${pathSegment(id)}`);
}
