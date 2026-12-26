/** `/api/v1/groups` endpoint wrappers; HTTP goes through `@/shared/api`. */

import { del, get, pathSegment, post, put } from '@/shared/api';
import type {
  Group,
  GroupCreateRequest,
  GroupDeleteResponse,
  GroupUpdateRequest,
} from '@/generated';

const BASE = '/groups';

export function listGroups(signal?: AbortSignal): Promise<Group[]> {
  return get<Group[]>(BASE, { signal });
}

export function createGroup(body: GroupCreateRequest): Promise<Group> {
  return post<Group>(BASE, body);
}

export function updateGroup(id: string, body: GroupUpdateRequest): Promise<Group> {
  return put<Group>(`${BASE}/${pathSegment(id)}`, body);
}

export function deleteGroup(id: string): Promise<GroupDeleteResponse> {
  return del<GroupDeleteResponse>(`${BASE}/${pathSegment(id)}`);
}
