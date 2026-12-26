import { useMutation, useQuery, useQueryClient, type QueryClient } from '@tanstack/react-query';
import type {
  ConnectionModelsRequest,
  ConnectionProfileUpsertRequest,
  ConnectionsOverviewResponse,
  QuickSwitchRequest,
  SecretCreateRequest,
} from '@/generated';
import { toast } from '@/shared/model/uiStore';
import {
  CUSTOM_SECRET_KEY,
  activateConnectionProfile,
  createSecret,
  deleteConnectionProfile,
  deleteSecret,
  fetchConnectionModels,
  getConnectionsOverview,
  getSettings,
  listSecrets,
  quickSwitchConnection,
  updateConnectionProfile,
  upsertConnectionProfile,
} from '../api';
import { errorMessage } from '../types';

export const connectionKeys = {
  all: ['connections'] as const,
  overview: () => [...connectionKeys.all, 'overview'] as const,
  secrets: (key: string) => [...connectionKeys.all, 'secrets', key] as const,
  calibration: () => ['settings', 'connections-calibration'] as const,
};

function syncConnectionData(queryClient: QueryClient, overview?: ConnectionsOverviewResponse): void {
  if (overview) queryClient.setQueryData(connectionKeys.overview(), overview);
  void queryClient.invalidateQueries({ queryKey: connectionKeys.all });
  void queryClient.invalidateQueries({ queryKey: ['settings'] });
}

export function useConnectionsOverview() {
  return useQuery({
    queryKey: connectionKeys.overview(),
    queryFn: ({ signal }) => getConnectionsOverview({ signal }),
    staleTime: 30_000,
  });
}

/** Calibration ratios still live in `sillytavern.xTauritavern.tokenCalibration`. */
export function useConnectionCalibrationSettings() {
  return useQuery({
    queryKey: connectionKeys.calibration(),
    queryFn: ({ signal }) => getSettings({ signal }),
    staleTime: 30_000,
  });
}

export interface SaveConnectionProfileVariables {
  id?: string | null;
  request: ConnectionProfileUpsertRequest;
}

export function useSaveConnectionProfile() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ id, request }: SaveConnectionProfileVariables) =>
      id ? updateConnectionProfile(id, request) : upsertConnectionProfile(request),
    onSuccess: (response) => syncConnectionData(queryClient, response.overview),
  });
}

export function useDeleteConnectionProfile() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => deleteConnectionProfile(id),
    onSuccess: (overview) => syncConnectionData(queryClient, overview),
  });
}

export function useActivateConnectionProfile() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => activateConnectionProfile(id),
    onSuccess: (overview) => syncConnectionData(queryClient, overview),
  });
}

export function useQuickSwitchConnection() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (request: QuickSwitchRequest) => quickSwitchConnection(request),
    onSuccess: (overview) => {
      syncConnectionData(queryClient, overview);
      toast.success('连接已切换');
    },
    onError: (error) => {
      toast.error('切换连接失败', { description: errorMessage(error) });
    },
  });
}

export function useFetchConnectionModels() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (request: ConnectionModelsRequest) => fetchConnectionModels(request),
    onSuccess: (_response, request) => {
      if (request.profile_id) {
        void queryClient.invalidateQueries({ queryKey: connectionKeys.all });
      }
    },
  });
}

export function useConnectionSecrets(key: string = CUSTOM_SECRET_KEY) {
  return useQuery({
    queryKey: connectionKeys.secrets(key),
    queryFn: ({ signal }) => listSecrets(key, { signal }),
    staleTime: 30_000,
  });
}

export function useCreateSecret(key: string = CUSTOM_SECRET_KEY) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (request: SecretCreateRequest) =>
      createSecret({ ...request, key: request.key ?? key }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: connectionKeys.secrets(key) });
      syncConnectionData(queryClient);
    },
  });
}

export function useDeleteSecret(key: string = CUSTOM_SECRET_KEY) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => deleteSecret(key, id),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: connectionKeys.secrets(key) });
      syncConnectionData(queryClient);
    },
  });
}
