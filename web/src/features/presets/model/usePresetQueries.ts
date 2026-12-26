import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { deletePreset, getPreset, listPresets, savePreset } from '../api';
import type { PresetData, PresetType } from '../types';

export const presetKeys = {
  all: ['presets'] as const,
  list: (presetType: PresetType) => [...presetKeys.all, 'list', presetType] as const,
  detail: (presetType: PresetType, name: string) => [...presetKeys.all, 'detail', presetType, name] as const,
};

export function usePresetList(presetType: PresetType) {
  return useQuery({
    queryKey: presetKeys.list(presetType),
    queryFn: ({ signal }) => listPresets(presetType, signal),
  });
}

export function usePresetDocument(presetType: PresetType, name: string | null) {
  return useQuery({
    queryKey: presetKeys.detail(presetType, name ?? ''),
    queryFn: ({ signal }) => {
      if (name === null || name === '') throw new Error('缺少预设名称');
      return getPreset(presetType, name, signal);
    },
    enabled: name !== null && name !== '',
  });
}

export interface SavePresetVariables {
  presetType: PresetType;
  name: string;
  data: PresetData;
}

export function useSavePreset() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ presetType, name, data }: SavePresetVariables) => savePreset(presetType, name, data),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: presetKeys.list(variables.presetType) });
      void queryClient.invalidateQueries({ queryKey: presetKeys.detail(variables.presetType, variables.name) });
    },
  });
}

export function useDeletePreset() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ presetType, name }: { presetType: PresetType; name: string }) =>
      deletePreset(presetType, name),
    onSuccess: (_data, variables) => {
      void queryClient.invalidateQueries({ queryKey: presetKeys.list(variables.presetType) });
      queryClient.removeQueries({ queryKey: presetKeys.detail(variables.presetType, variables.name) });
    },
  });
}
