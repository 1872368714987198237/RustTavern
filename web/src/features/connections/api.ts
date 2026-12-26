import { del, get, pathSegment, post, put } from '@/shared/api';
import type { RequestOptions } from '@/shared/api';
import type {
  ConnectionModelsRequest,
  ConnectionModelsResponse,
  ConnectionProfileResponse,
  ConnectionProfileUpsertRequest,
  ConnectionsOverviewResponse,
  QuickSwitchRequest,
  SecretCreateRequest,
  SecretCreateResponse,
  SecretDeleteResponse,
  SecretsListResponse,
} from '@/generated';
import type { SettingsResponse } from './types';

export const CUSTOM_SECRET_KEY = 'api_key_custom';

export function getSettings(options?: RequestOptions): Promise<SettingsResponse> {
  return get<SettingsResponse>('/settings', options);
}

export function getConnectionsOverview(options?: RequestOptions): Promise<ConnectionsOverviewResponse> {
  return get<ConnectionsOverviewResponse>('/connections', options);
}

export function upsertConnectionProfile(
  body: ConnectionProfileUpsertRequest,
): Promise<ConnectionProfileResponse> {
  return post<ConnectionProfileResponse>('/connections/profiles', body);
}

export function updateConnectionProfile(
  id: string,
  body: ConnectionProfileUpsertRequest,
): Promise<ConnectionProfileResponse> {
  return put<ConnectionProfileResponse>(`/connections/profiles/${pathSegment(id)}`, body);
}

export function deleteConnectionProfile(id: string): Promise<ConnectionsOverviewResponse> {
  return del<ConnectionsOverviewResponse>(`/connections/profiles/${pathSegment(id)}`);
}

export function activateConnectionProfile(id: string): Promise<ConnectionsOverviewResponse> {
  return post<ConnectionsOverviewResponse>(`/connections/profiles/${pathSegment(id)}/activate`);
}

export function quickSwitchConnection(body: QuickSwitchRequest): Promise<ConnectionsOverviewResponse> {
  return post<ConnectionsOverviewResponse>('/connections/quick-switch', body);
}

export function fetchConnectionModels(body: ConnectionModelsRequest): Promise<ConnectionModelsResponse> {
  return post<ConnectionModelsResponse>('/connections/models', body);
}

export function listSecrets(
  key: string = CUSTOM_SECRET_KEY,
  options?: RequestOptions,
): Promise<SecretsListResponse> {
  return get<SecretsListResponse>('/secrets', {
    ...options,
    query: { ...options?.query, key },
  });
}

export function createSecret(body: SecretCreateRequest): Promise<SecretCreateResponse> {
  return post<SecretCreateResponse>('/secrets', body);
}

export function deleteSecret(key: string, id: string): Promise<SecretDeleteResponse> {
  return del<SecretDeleteResponse>(`/secrets/${pathSegment(key)}/${pathSegment(id)}`);
}
