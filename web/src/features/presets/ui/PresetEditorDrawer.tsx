import { useEffect, useState } from 'react';
import { z } from 'zod';
import { toast } from '@/shared/model/uiStore';
import { Button, Spinner } from '@/shared/ui/Button';
import { Drawer } from '@/shared/ui/Drawer';
import { usePresetDocument, useSavePreset } from '../model/usePresetQueries';
import { defaultPresetData } from '../model/presetDefaults';
import { PRESET_TYPE_LABELS, type PresetData, type PresetType } from '../types';

export interface PresetEditorDrawerProps {
  open: boolean;
  presetType: PresetType;
  name: string | null;
  isNew?: boolean;
  onClose: () => void;
}

const objectSchema = z.record(z.string(), z.unknown());

/** JSON editor for the preset kinds without a prompt list (sysprompt, reasoning, instruct, context). */
export function PresetEditorDrawer({ open, presetType, name, isNew = false, onClose }: PresetEditorDrawerProps) {
  const documentQuery = usePresetDocument(presetType, open && !isNew ? name : null);
  const saveMutation = useSavePreset();
  const [jsonText, setJsonText] = useState('{}');
  const [loadedFrom, setLoadedFrom] = useState<PresetData | null>(null);

  const data = isNew ? defaultPresetData(presetType, name ?? '') : documentQuery.data?.data;
  useEffect(() => {
    if (data && data !== loadedFrom) {
      setLoadedFrom(data);
      setJsonText(JSON.stringify(data, null, 2));
    }
  }, [data, loadedFrom]);

  const loadError = documentQuery.error instanceof Error ? documentQuery.error.message : '请求失败';
  const loading = open && (name === null || (!isNew && (documentQuery.isPending || data === undefined)));

  const handleSave = async () => {
    if (name === null || saveMutation.isPending) return;
    let parsed: unknown;
    try {
      parsed = JSON.parse(jsonText);
    } catch {
      toast.error('无法保存预设', { description: 'JSON 格式无效。' });
      return;
    }
    const object = objectSchema.safeParse(parsed);
    if (!object.success) {
      toast.error('无法保存预设', { description: '预设数据必须是 JSON 对象。' });
      return;
    }
    try {
      await saveMutation.mutateAsync({ presetType, name, data: object.data });
      toast.success('预设已保存', { description: name });
      onClose();
    } catch (error) {
      toast.error('保存预设失败', { description: error instanceof Error ? error.message : '请求失败' });
    }
  };

  return (
    <Drawer
      open={open}
      onClose={onClose}
      variant="side"
      title={name ? `${isNew ? '新建' : '编辑'}预设 · ${name}` : '预设编辑器'}
      description={PRESET_TYPE_LABELS[presetType]}
      onSave={name !== null ? () => void handleSave() : undefined}
      saveLabel={saveMutation.isPending ? '保存中…' : '保存'}
    >
      {documentQuery.isError && open && !isNew ? (
        <div className="flex flex-col items-center gap-3 px-4 py-14 text-center" role="alert">
          <p className="text-sm text-danger">加载预设失败：{loadError}</p>
          <Button size="sm" variant="secondary" onClick={() => void documentQuery.refetch()}>重试</Button>
        </div>
      ) : loading ? (
        <div className="grid place-items-center py-16"><Spinner className="size-6 text-fg-muted" /></div>
      ) : (
        <div className="space-y-2 px-1 pb-2">
          <label htmlFor="preset-json" className="block text-xs font-medium text-fg-muted">预设数据 (JSON)</label>
          <textarea
            id="preset-json"
            rows={20}
            value={jsonText}
            onChange={(event) => setJsonText(event.target.value)}
            spellCheck={false}
            className="w-full rounded-xl border border-line bg-surface px-3 py-2 font-mono text-xs leading-relaxed text-fg outline-none transition-colors focus:border-accent/60 focus:bg-surface-hover"
          />
          <p className="text-xs text-fg-faint">该类型预设没有提示词列表，直接编辑其 JSON 数据对象。</p>
        </div>
      )}
    </Drawer>
  );
}
