import { useId, useState, type MouseEvent as ReactMouseEvent } from 'react';
import { Plus, SlidersHorizontal, Trash2 } from 'lucide-react';
import { toast } from '@/shared/model/uiStore';
import { Button, Spinner } from '@/shared/ui/Button';
import { EmptyState } from '@/shared/ui/EmptyState';
import { GlassCard } from '@/shared/ui/GlassCard';
import { IconButton } from '@/shared/ui/IconButton';
import { ListRow } from '@/shared/ui/ListRow';
import { Modal } from '@/shared/ui/Modal';
import { SegmentedNav, type SegmentedItem } from '@/shared/ui/SegmentedNav';
import { useDeletePreset, usePresetList } from '../model/usePresetQueries';
import { PRESET_TYPES, PRESET_TYPE_LABELS, type PresetType } from '../types';
import { PresetEditorDrawer } from './PresetEditorDrawer';

interface EditorTarget {
  name: string;
  type: PresetType;
  isNew: boolean;
}

interface DeleteTarget {
  name: string;
  type: PresetType;
}

const FIELD =
  'w-full rounded-xl border border-line bg-white/5 px-3 py-2 text-sm text-fg placeholder:text-fg-faint outline-none transition-colors focus:border-accent/60 focus:bg-white/8';

export function PresetsPanel() {
  const createInputId = useId();
  const [kind, setKind] = useState<PresetType>('chat_completion');
  const listQuery = usePresetList(kind);
  const deleteMutation = useDeletePreset();

  const [editor, setEditor] = useState<EditorTarget | null>(null);
  const [createOpen, setCreateOpen] = useState(false);
  const [newName, setNewName] = useState('');
  const [createError, setCreateError] = useState('');
  const [deleteTarget, setDeleteTarget] = useState<DeleteTarget | null>(null);

  const presets = listQuery.data ?? [];
  const loadError = listQuery.error instanceof Error ? listQuery.error.message : '请求失败';

  const kindItems: SegmentedItem[] = PRESET_TYPES.map((type) => ({
    href: `#${type}`,
    label: type,
    active: type === kind,
  }));

  const handleKindClick = (event: ReactMouseEvent<HTMLDivElement>) => {
    if (!(event.target instanceof Element)) return;
    const anchor = event.target.closest('a');
    if (!anchor) return;
    const href = anchor.getAttribute('href');
    const next = PRESET_TYPES.find((type) => `#${type}` === href);
    if (!next) return;
    event.preventDefault();
    setKind(next);
  };

  const openCreate = () => {
    setNewName('');
    setCreateError('');
    setCreateOpen(true);
  };

  const closeCreate = () => {
    setCreateOpen(false);
    setCreateError('');
  };

  const handleCreate = () => {
    const name = newName.trim();
    if (name === '') {
      setCreateError('请输入预设名称');
      return;
    }
    if (presets.some((preset) => preset === name)) {
      setCreateError('当前分类已存在同名预设');
      return;
    }
    setCreateOpen(false);
    setNewName('');
    setCreateError('');
    setEditor({ name, type: kind, isNew: true });
  };

  const handleDelete = async () => {
    if (deleteTarget === null) return;
    const target = deleteTarget;
    try {
      await deleteMutation.mutateAsync({ presetType: target.type, name: target.name });
      toast.success('预设已删除', { description: target.name });
      setDeleteTarget(null);
    } catch (error) {
      toast.error('删除预设失败', { description: error instanceof Error ? error.message : '请求失败' });
    }
  };

  return (
    <section aria-label="预设">
      <div className="mb-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="min-w-0">
            <h2 className="text-sm font-semibold text-fg">预设 · {PRESET_TYPE_LABELS[kind]}</h2>
            <p className="text-xs text-fg-muted">
              {listQuery.data ? `共 ${presets.length} 个预设` : '正在加载预设…'}
            </p>
          </div>
          <Button size="sm" onClick={openCreate}>
            <Plus size={15} aria-hidden="true" />
            新建预设
          </Button>
        </div>
        <div onClickCapture={handleKindClick}>
          <SegmentedNav items={kindItems} label="预设类型" />
        </div>
      </div>

      {listQuery.isPending ? (
        <GlassCard className="grid place-items-center py-14">
          <Spinner className="size-6 text-fg-muted" />
        </GlassCard>
      ) : listQuery.isError ? (
        <GlassCard className="flex flex-col items-center gap-3 px-6 py-12 text-center" role="alert">
          <p className="text-sm text-danger">加载预设失败：{loadError}</p>
          <Button size="sm" variant="secondary" onClick={() => void listQuery.refetch()}>
            重试
          </Button>
        </GlassCard>
      ) : presets.length === 0 ? (
        <EmptyState
          icon={<SlidersHorizontal size={22} aria-hidden="true" />}
          title="还没有预设"
          description={`「${PRESET_TYPE_LABELS[kind]}」分类下还没有预设，点击新建开始编辑。`}
        />
      ) : (
        <GlassCard className="divide-y divide-line overflow-hidden">
          {presets.map((name) => (
            <div key={name} className="flex items-center gap-1 pr-2">
              <ListRow
                className="flex-1"
                onClick={() => setEditor({ name, type: kind, isNew: false })}
                leading={<SlidersHorizontal size={18} className="shrink-0 text-accent-hover" aria-hidden="true" />}
                title={name}
                description={kind}
                trailing={<span className="text-xs text-fg-faint">编辑</span>}
              />
              <IconButton
                label={`删除 ${name}`}
                size="sm"
                tone="ghost"
                onClick={() => setDeleteTarget({ name, type: kind })}
              >
                <Trash2 size={16} aria-hidden="true" />
              </IconButton>
            </div>
          ))}
        </GlassCard>
      )}

      <Modal
        open={createOpen}
        onClose={closeCreate}
        title="新建预设"
        description={`分类：${kind}（${PRESET_TYPE_LABELS[kind]}）`}
        footer={
          <>
            <Button variant="secondary" size="sm" onClick={closeCreate}>
              取消
            </Button>
            <Button size="sm" onClick={handleCreate}>
              创建
            </Button>
          </>
        }
      >
        <div className="space-y-2">
          <label htmlFor={createInputId} className="block text-xs font-medium text-fg-muted">
            预设名称
          </label>
          <input
            id={createInputId}
            value={newName}
            onChange={(event) => {
              setNewName(event.target.value);
              if (createError) setCreateError('');
            }}
            onKeyDown={(event) => {
              if (event.key === 'Enter') {
                event.preventDefault();
                handleCreate();
              }
            }}
            className={FIELD}
            placeholder="例如：深夜叙事"
            autoFocus
          />
          {createError ? (
            <p role="alert" className="text-xs text-danger">
              {createError}
            </p>
          ) : null}
        </div>
      </Modal>

      <Modal
        open={deleteTarget !== null}
        onClose={() => setDeleteTarget(null)}
        title="删除预设"
        description={
          deleteTarget !== null
            ? `确定删除「${deleteTarget.name}」吗？（${deleteTarget.type}）`
            : undefined
        }
        footer={
          <>
            <Button variant="secondary" size="sm" onClick={() => setDeleteTarget(null)}>
              取消
            </Button>
            <Button variant="danger" size="sm" pending={deleteMutation.isPending} onClick={() => void handleDelete()}>
              删除
            </Button>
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
    </section>
  );
}

export default PresetsPanel;
