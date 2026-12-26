import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { activateWorldInfo, deleteWorldInfo, getWorldInfo, listWorldInfo, saveWorldInfo } from '../api';
import type { WorldInfoActivateRequest, WorldInfoEntry } from '../types';

export const worldInfoKeys = {
  all: ['worldinfo'] as const,
  list: () => [...worldInfoKeys.all, 'list'] as const,
  detail: (name: string) => [...worldInfoKeys.all, 'detail', name] as const,
};

export function useWorldInfoList() {
  return useQuery({
    queryKey: worldInfoKeys.list(),
    queryFn: ({ signal }) => listWorldInfo(signal),
  });
}

export function useWorldInfoBook(name: string | null) {
  return useQuery({
    queryKey: worldInfoKeys.detail(name ?? ''),
    queryFn: ({ signal }) => {
      if (name === null || name === '') throw new Error('缺少世界书名称');
      return getWorldInfo(name, signal);
    },
    enabled: name !== null && name !== '',
  });
}

export interface SaveWorldInfoVariables {
  name: string;
  entries: readonly WorldInfoEntry[];
}

export function useSaveWorldInfo() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ name, entries }: SaveWorldInfoVariables) => saveWorldInfo(name, entries),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: worldInfoKeys.list() });
      void queryClient.invalidateQueries({ queryKey: worldInfoKeys.detail(variables.name) });
    },
  });
}

export function useDeleteWorldInfo() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (name: string) => deleteWorldInfo(name),
    onSuccess: (_data, name) => {
      void queryClient.invalidateQueries({ queryKey: worldInfoKeys.list() });
      queryClient.removeQueries({ queryKey: worldInfoKeys.detail(name) });
    },
  });
}

export function useActivateWorldInfo() {
  return useMutation({
    mutationFn: (request: WorldInfoActivateRequest) => activateWorldInfo(request),
  });
}
