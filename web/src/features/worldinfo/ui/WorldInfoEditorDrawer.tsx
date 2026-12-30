import { useEffect, useState } from 'react';
import { Plus, Save, X } from 'lucide-react';
import { toast } from '@/shared/model/uiStore';
import { Button } from '@/shared/ui/Button';
import { Drawer } from '@/shared/ui/Drawer';
import { GlassCard } from '@/shared/ui/GlassCard';
import { IconButton } from '@/shared/ui/IconButton';
import { useSaveWorldInfo, useWorldInfoBook } from '../model/useWorldInfoQueries';
import type { WorldInfoEntry } from '../types';
import { createDraftEntry, fromDraftEntry, toDraftEntry, type DraftWorldInfoEntry } from './WorldInfoEntryEditor';
import { WorldInfoEditorBody } from './WorldInfoEditorBody';

export interface WorldInfoEditorDrawerProps {
  open: boolean;
  name: string | null;
  isNew?: boolean;
  inline?: boolean;
  onClose: () => void;
}

export function WorldInfoEditorDrawer({ open, name, isNew = false, inline = false, onClose }: WorldInfoEditorDrawerProps) {
  const bookQuery = useWorldInfoBook(open && !isNew ? name : null);
  const saveMutation = useSaveWorldInfo();
  const [draft, setDraft] = useState<DraftWorldInfoEntry[] | null>(null);
  const [selectedUid, setSelectedUid] = useState<number | null>(null);

  useEffect(() => {
    if (!open || name === null) return;
    if (isNew) {
      setDraft([]);
      setSelectedUid(null);
      return;
    }
    if (!bookQuery.data) return;
    const next = bookQuery.data.entries.map(toDraftEntry);
    setDraft(next);
    setSelectedUid(next[0]?.uid ?? null);
  }, [open, name, isNew, bookQuery.data]);

  const saving = saveMutation.isPending;
  const handleChange = (next: DraftWorldInfoEntry) =>
    setDraft((prev) => (prev ? prev.map((e) => (e.uid === next.uid ? next : e)) : prev));

  const handleAdd = () => {
    const base = draft ?? [];
    const nextUid = base.reduce((max, e) => Math.max(max, e.uid), -1) + 1;
    setDraft([...base, createDraftEntry(nextUid)]);
    setSelectedUid(nextUid);
  };

  const handleDelete = (uid: number) => {
    if (!draft) return;
    const next = draft.filter((e) => e.uid !== uid);
    setDraft(next);
    if (selectedUid === uid) setSelectedUid(next[0]?.uid ?? null);
  };

  const handleSave = async () => {
    if (name === null || draft === null || saving) return;
    const entries: WorldInfoEntry[] = [];
    for (const entry of draft) {
      const parsed = fromDraftEntry(entry);
      if (!parsed) {
        toast.error('无法保存世界书', { description: '顺序与深度必须是有效数字。' });
        return;
      }
      entries.push(parsed);
    }
    try {
      await saveMutation.mutateAsync({ name, entries });
      toast.success('世界书已保存', { description: name });
      if (!inline) onClose();
    } catch (error) {
      toast.error('保存世界书失败', { description: error instanceof Error ? error.message : '请求失败' });
    }
  };

  const loading = open && (name === null || (isNew ? draft === null : bookQuery.isPending || draft === null));
  const loadError = bookQuery.error instanceof Error ? bookQuery.error.message : '请求失败';
  const title = name ? `${isNew ? '新建' : '编辑'}世界书 · ${name}` : '世界书编辑器';

  const body = (
    <WorldInfoEditorBody
      draft={draft}
      selectedUid={selectedUid}
      loading={loading}
      isError={bookQuery.isError && open}
      loadError={loadError}
      onRetry={() => void bookQuery.refetch()}
      onSelectUid={setSelectedUid}
      onChange={handleChange}
      onDelete={handleDelete}
      onAdd={inline ? handleAdd : undefined}
    />
  );

  if (inline) {
    if (!open) return null;
    return (
      <GlassCard className="overflow-hidden">
        <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
          <div className="min-w-0">
            <h3 className="truncate text-sm font-semibold text-fg">{title}</h3>
            {draft ? <p className="text-xs text-fg-muted">{draft.length} 个条目</p> : null}
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            <Button size="sm" pending={saving} onClick={() => void handleSave()}>
              <Save size={14} aria-hidden="true" />
              {saving ? '保存中…' : '保存'}
            </Button>
            <IconButton label="关闭编辑器" size="sm" onClick={onClose}>
              <X size={16} aria-hidden="true" />
            </IconButton>
          </div>
        </header>
        <div className="p-3">{body}</div>
      </GlassCard>
    );
  }

  return (
    <Drawer
      open={open}
      onClose={onClose}
      variant="side"
      title={title}
      description={draft ? `${draft.length} 个条目` : undefined}
      onSave={name !== null ? () => void handleSave() : undefined}
      saveLabel={saving ? '保存中…' : '保存'}
      footer={
        draft !== null ? (
          <Button variant="secondary" size="sm" className="w-full" onClick={handleAdd}>
            <Plus size={16} aria-hidden="true" />
            添加条目
          </Button>
        ) : undefined
      }
    >
      {body}
    </Drawer>
  );
}
