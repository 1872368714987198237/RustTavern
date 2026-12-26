import { useEffect, useId, useState } from 'react';
import { z } from 'zod';
import { toast } from '@/shared/model/uiStore';
import { Button, Spinner } from '@/shared/ui/Button';
import { Drawer } from '@/shared/ui/Drawer';
import { usePresetDocument, useSavePreset } from '../model/usePresetQueries';
import { defaultPresetData } from '../model/presetDefaults';
import {
  parsePresetDraft,
  parseSamplingInputs,
  samplingInputs,
  serializePresetDraft,
  type ChatPresetDraft,
  type PromptDraft,
  type SamplingInputs,
  type SamplingKey,
} from '../model/presetDraft';
import { PRESET_TYPE_LABELS, type PresetData, type PresetType } from '../types';
import { PresetPromptEditor } from './PresetPromptEditor';
import { PresetSamplingFields } from './PresetSamplingFields';

export interface PresetEditorDrawerProps {
  open: boolean;
  presetType: PresetType;
  name: string | null;
  isNew?: boolean;
  onClose: () => void;
}

export function PresetEditorDrawer({
  open,
  presetType,
  name,
  isNew = false,
  onClose,
}: PresetEditorDrawerProps) {
  const jsonId = useId();
  const documentQuery = usePresetDocument(presetType, open && !isNew ? name : null);
  const saveMutation = useSavePreset();

  const [draft, setDraft] = useState<ChatPresetDraft | null>(null);
  const [samplingText, setSamplingText] = useState<SamplingInputs>(() => samplingInputs(parsePresetDraft({}).sampling));
  const [selectedPromptId, setSelectedPromptId] = useState<string | null>(null);
  const [jsonText, setJsonText] = useState('{}');

  useEffect(() => {
    if (!open || name === null) return;
    let data: Record<string, unknown> | undefined;
    if (isNew) {
      data = defaultPresetData(presetType, name);
    } else if (documentQuery.data) {
      data = documentQuery.data.data;
    }
    if (!data) return;

    if (presetType === 'chat_completion') {
      const next = parsePresetDraft(data);
      setDraft(next);
      setSamplingText(samplingInputs(next.sampling));
      setSelectedPromptId(next.prompts[0]?.identifier ?? null);
    } else {
      setDraft(null);
      setJsonText(JSON.stringify(data, null, 2));
    }
  }, [open, name, presetType, isNew, documentQuery.data]);

  const saving = saveMutation.isPending;

  const updatePrompt = (identifier: string, patch: (prompt: PromptDraft) => PromptDraft) => {
    setDraft((previous) =>
      previous
        ? {
            ...previous,
            prompts: previous.prompts.map((prompt) =>
              prompt.identifier === identifier ? patch(prompt) : prompt,
            ),
          }
        : previous,
    );
  };

  const handleToggle = (identifier: string, enabled: boolean) => {
    updatePrompt(identifier, (prompt) => ({ ...prompt, enabled }));
  };

  const handleContentChange = (identifier: string, content: string) => {
    updatePrompt(identifier, (prompt) => ({ ...prompt, content }));
  };

  const handleMove = (identifier: string, direction: -1 | 1) => {
    setDraft((previous) => {
      if (!previous) return previous;
      const index = previous.prompts.findIndex((prompt) => prompt.identifier === identifier);
      const target = index + direction;
      if (index < 0 || target < 0 || target >= previous.prompts.length) return previous;
      const prompts = [...previous.prompts];
      const moved = prompts.splice(index, 1)[0];
      if (!moved) return previous;
      prompts.splice(target, 0, moved);
      return { ...previous, prompts };
    });
  };

  const handleSave = async () => {
    if (name === null || saving) return;
    let data: PresetData;

    if (presetType === 'chat_completion') {
      if (!draft) return;
      const sampling = parseSamplingInputs(samplingText);
      if (!sampling) {
        toast.error('无法保存预设', { description: '采样参数必须是有效数字。' });
        return;
      }
      data = serializePresetDraft(draft, sampling);
    } else {
      let parsed: unknown;
      try {
        parsed = JSON.parse(jsonText);
      } catch {
        toast.error('无法保存预设', { description: 'JSON 格式无效。' });
        return;
      }
      const objectResult = z.record(z.string(), z.unknown()).safeParse(parsed);
      if (!objectResult.success) {
        toast.error('无法保存预设', { description: '预设数据必须是 JSON 对象。' });
        return;
      }
      data = objectResult.data;
    }

    try {
      await saveMutation.mutateAsync({ presetType, name, data });
      toast.success('预设已保存', { description: name });
      onClose();
    } catch (error) {
      toast.error('保存预设失败', { description: error instanceof Error ? error.message : '请求失败' });
    }
  };

  const loading =
    open &&
    (name === null ||
      (!isNew && (documentQuery.isPending || documentQuery.data === undefined)) ||
      (presetType === 'chat_completion' && draft === null));
  const loadError = documentQuery.error instanceof Error ? documentQuery.error.message : '请求失败';

  return (
    <Drawer
      open={open}
      onClose={onClose}
      variant="side"
      title={name ? `${isNew ? '新建' : '编辑'}预设 · ${name}` : '预设编辑器'}
      description={PRESET_TYPE_LABELS[presetType]}
      onSave={name !== null ? () => void handleSave() : undefined}
      saveLabel={saving ? '保存中…' : '保存'}
    >
      {documentQuery.isError && open && !isNew ? (
        <div className="flex flex-col items-center gap-3 px-4 py-14 text-center" role="alert">
          <p className="text-sm text-danger">加载预设失败：{loadError}</p>
          <Button size="sm" variant="secondary" onClick={() => void documentQuery.refetch()}>
            重试
          </Button>
        </div>
      ) : loading ? (
        <div className="grid place-items-center py-16">
          <Spinner className="size-6 text-fg-muted" />
        </div>
      ) : presetType === 'chat_completion' && draft ? (
        <div className="space-y-4 px-1 pb-2">
          <section className="space-y-2">
            <div className="flex items-center justify-between px-1">
              <h3 className="text-sm font-semibold text-fg">提示词条目</h3>
              <span className="text-xs text-fg-faint">{draft.prompts.length} 条</span>
            </div>
            <PresetPromptEditor
              prompts={draft.prompts}
              selectedId={selectedPromptId}
              onSelect={setSelectedPromptId}
              onToggle={handleToggle}
              onMove={handleMove}
              onContentChange={handleContentChange}
            />
          </section>
          <section className="space-y-2">
            <h3 className="px-1 text-sm font-semibold text-fg">采样参数</h3>
            <PresetSamplingFields
              values={samplingText}
              onChange={(key: SamplingKey, value: string) =>
                setSamplingText((previous) => ({ ...previous, [key]: value }))
              }
            />
          </section>
        </div>
      ) : presetType !== 'chat_completion' ? (
        <div className="space-y-2 px-1 pb-2">
          <label htmlFor={jsonId} className="block text-xs font-medium text-fg-muted">
            预设数据 (JSON)
          </label>
          <textarea
            id={jsonId}
            rows={16}
            value={jsonText}
            onChange={(event) => setJsonText(event.target.value)}
            spellCheck={false}
            className="w-full rounded-xl border border-line bg-white/5 px-3 py-2 font-mono text-xs leading-relaxed text-fg outline-none transition-colors focus:border-accent/60 focus:bg-white/8"
          />
          <p className="text-xs text-fg-faint">该类型预设没有提示词列表，直接编辑其 JSON 数据对象。</p>
        </div>
      ) : null}
    </Drawer>
  );
}
