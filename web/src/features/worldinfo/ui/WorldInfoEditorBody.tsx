import { BookOpen, Plus } from 'lucide-react';
import { Button, Spinner } from '@/shared/ui/Button';
import { EmptyState } from '@/shared/ui/EmptyState';
import { GlassCard } from '@/shared/ui/GlassCard';
import { ListRow } from '@/shared/ui/ListRow';
import { Pill } from '@/shared/ui/Pill';
import { splitKeywords, WorldInfoEntryEditor, type DraftWorldInfoEntry } from './WorldInfoEntryEditor';

export interface WorldInfoEditorBodyProps {
  draft: DraftWorldInfoEntry[] | null;
  selectedUid: number | null;
  loading: boolean;
  isError: boolean;
  loadError: string;
  onRetry: () => void;
  onSelectUid: (uid: number) => void;
  onChange: (next: DraftWorldInfoEntry) => void;
  onDelete: (uid: number) => void;
  onAdd?: () => void;
}

/** Shared WorldInfo editor content used both in desktop Master-Detail and mobile Drawer. */
export function WorldInfoEditorBody({
  draft,
  selectedUid,
  loading,
  isError,
  loadError,
  onRetry,
  onSelectUid,
  onChange,
  onDelete,
  onAdd,
}: WorldInfoEditorBodyProps) {
  const selected = draft?.find((entry) => entry.uid === selectedUid) ?? null;

  if (isError) {
    return (
      <div className="flex flex-col items-center gap-3 px-4 py-14 text-center" role="alert">
        <p className="text-sm text-danger">加载世界书失败：{loadError}</p>
        <Button size="sm" variant="secondary" onClick={onRetry}>重试</Button>
      </div>
    );
  }
  if (loading) {
    return (
      <div className="grid place-items-center py-16">
        <Spinner className="size-6 text-fg-muted" />
      </div>
    );
  }
  if (draft === null) return null;

  return (
    <div className="space-y-3 px-1 pb-2">
      <div className="flex items-center justify-between gap-2 px-1 pt-1">
        <span className="text-xs text-fg-muted">共 {draft.length} 个条目</span>
        {onAdd ? (
          <Button variant="secondary" size="sm" onClick={onAdd}>
            <Plus size={14} aria-hidden="true" />
            添加条目
          </Button>
        ) : (
          <span className="text-[0.6875rem] text-fg-faint">点击条目编辑</span>
        )}
      </div>

      {draft.length === 0 ? (
        <EmptyState
          icon={<BookOpen size={20} aria-hidden="true" />}
          title="还没有条目"
          description="点击「添加条目」，为这本世界书写入第一条设定。"
        />
      ) : (
        <GlassCard className="divide-y divide-line overflow-hidden">
          {draft.map((entry) => (
            <ListRow
              key={entry.uid}
              onClick={() => onSelectUid(entry.uid)}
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
                <Pill size="xs" tone={entry.disable ? 'neutral' : entry.constant ? 'accent' : 'success'}>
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
          onChange={onChange}
          onDelete={() => onDelete(selected.uid)}
        />
      ) : null}
    </div>
  );
}
