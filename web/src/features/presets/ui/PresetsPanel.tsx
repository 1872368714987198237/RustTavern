import { useState, type MouseEvent as ReactMouseEvent } from 'react';
import { toast } from '@/shared/model/uiStore';
import { Button } from '@/shared/ui/Button';
import { Modal } from '@/shared/ui/Modal';
import type { SegmentedItem } from '@/shared/ui/SegmentedNav';
import { defaultPresetData } from '../model/presetDefaults';
import { useDeletePreset, usePresetList, useSavePreset } from '../model/usePresetQueries';
import { PRESET_TYPES, PRESET_TYPE_LABELS, type PresetType } from '../types';
import { PresetCreateModal } from './PresetCreateModal';
import { PresetEditorDrawer } from './PresetEditorDrawer';
import { PresetKindList } from './PresetKindList';
import { StudioShell } from './studio/StudioShell';

interface EditorTarget {
  name: string;
  type: PresetType;
  isNew: boolean;
}

interface DeleteTarget {
  name: string;
  type: PresetType;
}

export function PresetsPanel() {
  const [kind, setKind] = useState<PresetType>('chat_completion');
  const listQuery = usePresetList(kind);
  const deleteMutation = useDeletePreset();
  const saveMutation = useSavePreset();

  const [studio, setStudio] = useState<string | null>(null);
  const [editor, setEditor] = useState<EditorTarget | null>(null);
  const [createOpen, setCreateOpen] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<DeleteTarget | null>(null);

  const presets = listQuery.data ?? [];
  const loadError = listQuery.error instanceof Error ? listQuery.error.message : '请求失败';
  const chatPresets = usePresetList('chat_completion').data ?? [];

  const kindItems: SegmentedItem[] = PRESET_TYPES.map((type) => ({
    href: `#${type}`,
    label: type,
    active: type === kind,
  }));

  const handleKindClick = (event: ReactMouseEvent<HTMLDivElement>) => {
    if (!(event.target instanceof Element)) return;
    const href = event.target.closest('a')?.getAttribute('href');
    const next = PRESET_TYPES.find((type) => `#${type}` === href);
    if (!next) return;
    event.preventDefault();
    setKind(next);
  };

  const handleCreate = async (name: string) => {
    setCreateOpen(false);
    // Chat-completion presets are authored in the auto-save studio; it starts from the defaults.
    if (kind === 'chat_completion') {
      try {
        await saveMutation.mutateAsync({
          presetType: kind,
          name,
          data: defaultPresetData(kind, name),
        });
        setStudio(name);
      } catch (error) {
        toast.error('创建预设失败', { description: error instanceof Error ? error.message : '请求失败' });
      }
      return;
    }
    setEditor({ name, type: kind, isNew: true });
  };

  const handleDelete = async () => {
    if (deleteTarget === null) return;
    const target = deleteTarget;
    try {
      await deleteMutation.mutateAsync({ presetType: target.type, name: target.name });
      toast.success('预设已删除', { description: target.name });
      setDeleteTarget(null);
      if (studio === target.name) setStudio(null);
    } catch (error) {
      toast.error('删除预设失败', { description: error instanceof Error ? error.message : '请求失败' });
    }
  };

  return (
    <section aria-label="预设">
      <PresetCreateModal
        open={createOpen}
        description={`分类：${kind}（${PRESET_TYPE_LABELS[kind]}）`}
        presets={presets}
        onClose={() => setCreateOpen(false)}
        onCreate={(name) => void handleCreate(name)}
      />
      <Modal
        open={deleteTarget !== null}
        onClose={() => setDeleteTarget(null)}
        title="删除预设"
        description={deleteTarget ? `确定删除「${deleteTarget.name}」吗？（${deleteTarget.type}）` : undefined}
        footer={
          <>
            <Button variant="secondary" size="sm" onClick={() => setDeleteTarget(null)}>取消</Button>
            <Button variant="danger" size="sm" pending={deleteMutation.isPending} onClick={() => void handleDelete()}>删除</Button>
          </>
        }
      >
        <p>删除后文件会从服务器移除，此操作不可撤销。</p>
      </Modal>
      <PresetEditorDrawer
        open={editor !== null}
        presetType={editor?.type ?? kind}
        name={editor?.name ?? null}
        isNew={editor?.isNew ?? false}
        onClose={() => setEditor(null)}
      />
      {studio !== null ? (
        <StudioShell
          name={studio}
          presets={chatPresets}
          onSelect={setStudio}
          onClose={() => setStudio(null)}
          onNew={() => setCreateOpen(true)}
          onDelete={() => setDeleteTarget({ name: studio, type: 'chat_completion' })}
        />
      ) : (
        <PresetKindList
          kind={kind}
          presets={presets}
          loading={listQuery.isPending}
          error={listQuery.isError ? loadError : null}
          kindItems={kindItems}
          onKindClick={handleKindClick}
          onRefetch={() => void listQuery.refetch()}
          onNew={() => setCreateOpen(true)}
          onDelete={(name) => setDeleteTarget({ name, type: kind })}
          onOpen={(name) =>
            kind === 'chat_completion' ? setStudio(name) : setEditor({ name, type: kind, isNew: false })
          }
        />
      )}
    </section>
  );
}

export default PresetsPanel;
