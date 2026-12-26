import { useState } from 'react';
import type { PresetData, PresetDocument } from '../types';
import { useQueryClient } from '@tanstack/react-query';
import { exportPresetJson, importedPresetName, parseImportedPreset } from '../lib/presetTransfer';
import { getPreset, savePreset } from '../api';
import { defaultPresetData } from './presetDefaults';
import { presetKeys, useDeletePreset } from './usePresetQueries';

export interface StudioActions {
  /** Message of the last failed top-bar action; `''` when none. */
  error: string;
  create: (name: string) => void;
  copy: () => void;
  exportJson: () => void;
  importFile: (file: File) => void;
  remove: () => void;
}

/** Create, copy, import, export and delete of the studio top bar. Every write opens its result. */
export function useStudioActions(
  name: string,
  presets: readonly string[],
  onOpen: (preset: string) => void,
  onDeleted: () => void,
): StudioActions {
  const queryClient = useQueryClient();
  const deleteMutation = useDeletePreset();
  const [error, setError] = useState('');

  const write = async (target: string, data: PresetData) => {
    await savePreset('chat_completion', target, data);
    await queryClient.invalidateQueries({ queryKey: presetKeys.list('chat_completion') });
    queryClient.setQueryData<PresetDocument>(presetKeys.detail('chat_completion', target), {
      name: target,
      presetType: 'chat_completion',
      data,
    });
    onOpen(target);
  };

  const uniqueName = (base: string) => {
    let candidate = base;
    for (let index = 2; presets.includes(candidate); index += 1) candidate = `${base} ${index}`;
    return candidate;
  };

  const run = (action: () => Promise<void>) => {
    setError('');
    void action().catch((cause: unknown) => setError(cause instanceof Error ? cause.message : '请求失败'));
  };

  return {
    error,
    create: (newName) => run(() => write(newName, defaultPresetData('chat_completion', newName))),
    copy: () =>
      run(async () => {
        const document = await getPreset('chat_completion', name);
        const copyName = uniqueName(`${name} 副本`);
        await write(copyName, { ...document.data, name: copyName });
      }),
    exportJson: () =>
      run(async () => {
        exportPresetJson(name, (await getPreset('chat_completion', name)).data);
      }),
    importFile: (file) =>
      run(async () => {
        const data = parseImportedPreset(await file.text());
        if (!data) throw new Error('文件不是有效的 JSON 对象。');
        await write(uniqueName(importedPresetName(data, file.name)), data);
      }),
    remove: () =>
      run(async () => {
        await deleteMutation.mutateAsync({ presetType: 'chat_completion', name });
        onDeleted();
      }),
  };
}

