import { useEffect, useState } from 'react';
import { BookOpen, Plus } from 'lucide-react';
import { toast } from '@/shared/model/uiStore';
import { Button, Spinner } from '@/shared/ui/Button';
import { Drawer } from '@/shared/ui/Drawer';
import { EmptyState } from '@/shared/ui/EmptyState';
import { GlassCard } from '@/shared/ui/GlassCard';
import { ListRow } from '@/shared/ui/ListRow';
import { Pill } from '@/shared/ui/Pill';
import { useSaveWorldInfo, useWorldInfoBook } from '../model/useWorldInfoQueries';
import type { WorldInfoEntry } from '../types';
import {
  createDraftEntry,
  fromDraftEntry,
  splitKeywords,
  toDraftEntry,
  WorldInfoEntryEditor,
  type DraftWorldInfoEntry,
} from './WorldInfoEntryEditor';

export interface WorldInfoEditorDrawerProps {
  open: boolean;
  name: string | null;
  isNew?: boolean;
  onClose: () => void;
}

export function WorldInfoEditorDrawer({ open, name, isNew = false, onClose }: WorldInfoEditorDrawerProps) {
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

  const handleChange = (next: DraftWorldInfoEntry) => {
    setDraft((previous) => (previous ? previous.map((entry) => (entry.uid === next.uid ? next : entry)) : previous));
  };

  const handleAdd = () => {
    const base = draft ?? [];
    const nextUid = base.reduce((max, entry) => Math.max(max, entry.uid), -1) + 1;
    setDraft([...base, createDraftEntry(nextUid)]);
    setSelectedUid(nextUid);
  };

  const handleDelete = (uid: number) => {
    if (!draft) return;
    const next = draft.filter((entry) => entry.uid !== uid);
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
      onClose();
    } catch (error) {
      toast.error('保存世界书失败', { description: error instanceof Error ? error.message : '请求失败' });
    }
  };

  const loading = open && (name === null || (isNew ? draft === null : bookQuery.isPending || draft === null));
  const selected = draft?.find((entry) => entry.uid === selectedUid) ?? null;
  const loadError = bookQuery.error instanceof Error ? bookQuery.error.message : '请求失败';

  return (
    <Drawer
      open={open}
      onClose={onClose}
      variant="side"
      title={name ? `${isNew ? '新建' : '编辑'}世界书 · ${name}` : '世界书编辑器'}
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
      {bookQuery.isError && open ? (
        <div className="flex flex-col items-center gap-3 px-4 py-14 text-center" role="alert">
          <p className="text-sm text-danger">加载世界书失败：{loadError}</p>
          <Button size="sm" variant="secondary" onClick={() => void bookQuery.refetch()}>
            重试
          </Button>
        </div>
      ) : loading ? (
        <div className="grid place-items-center py-16">
          <Spinner className="size-6 text-fg-muted" />
        </div>
      ) : draft !== null ? (
        <div className="space-y-3 px-1 pb-2">
          <div className="flex items-center justify-between px-2 pt-1">
            <span className="text-xs text-fg-muted">共 {draft.length} 个条目</span>
            <span className="text-[0.6875rem] text-fg-faint">点击条目编辑</span>
          </div>

          {draft.length === 0 ? (
            <EmptyState
              icon={<BookOpen size={20} aria-hidden="true" />}
              title="还没有条目"
              description="点击下方「添加条目」，为这本世界书写入第一条设定。"
            />
          ) : (
            <GlassCard className="divide-y divide-line overflow-hidden">
              {draft.map((entry) => (
                <ListRow
                  key={entry.uid}
                  onClick={() => setSelectedUid(entry.uid)}
                  className={entry.uid === selectedUid ? 'bg-accent-soft hover:bg-accent-soft' : undefined}
                  title={entry.comment.trim() || `条目 #${entry.uid}`}
                  description={
                    entry.keyText.trim()
                      ? splitKeywords(entry.keyText).join(' · ')
                      : entry.constant
                        ? '常驻条目'
                        : '未设置关键词'
                  }
                  trailing={
                    <Pill
                      size="xs"
                      tone={entry.disable ? 'neutral' : entry.constant ? 'accent' : 'success'}
                    >
                      {entry.disable ? '已禁用' : entry.constant ? '常驻' : '关键词'}
                    </Pill>
                  }
                />
              ))}
            </GlassCard>
          )}

          {selected ? (
            <WorldInfoEntryEditor
              key={selected.uid}
              entry={selected}
              onChange={handleChange}
              onDelete={() => handleDelete(selected.uid)}
            />
          ) : null}
        </div>
      ) : null}
    </Drawer>
  );
}
