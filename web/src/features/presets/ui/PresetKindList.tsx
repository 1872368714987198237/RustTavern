import type { MouseEvent as ReactMouseEvent } from 'react';
import { Plus, SlidersHorizontal, Trash2 } from 'lucide-react';
import { Button, Spinner } from '@/shared/ui/Button';
import { EmptyState } from '@/shared/ui/EmptyState';
import { GlassCard } from '@/shared/ui/GlassCard';
import { IconButton } from '@/shared/ui/IconButton';
import { ListRow } from '@/shared/ui/ListRow';
import { SegmentedNav, type SegmentedItem } from '@/shared/ui/SegmentedNav';
import type { PresetType } from '../types';

export interface PresetKindListProps {
  kind: PresetType;
  presets: readonly string[];
  loading: boolean;
  error: string | null;
  kindItems: readonly SegmentedItem[];
  onKindClick: (event: ReactMouseEvent<HTMLDivElement>) => void;
  onRefetch: () => void;
  onNew: () => void;
  onDelete: (name: string) => void;
  onOpen: (name: string) => void;
}

/** Kind tabs and the presets of the selected kind. */
export function PresetKindList({
  kind,
  presets,
  loading,
  error,
  kindItems,
  onKindClick,
  onRefetch,
  onNew,
  onDelete,
  onOpen,
}: PresetKindListProps) {
  return (
    <>
      <div className="mb-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="min-w-0">
            <h2 className="text-sm font-semibold text-fg">预设 · {kind}</h2>
            <p className="text-xs text-fg-muted">{!loading && !error ? `共 ${presets.length} 个预设` : '正在加载预设…'}</p>
          </div>
          <Button size="sm" onClick={onNew}>
            <Plus size={15} aria-hidden="true" />
            新建预设
          </Button>
        </div>
        <div onClickCapture={onKindClick}>
          <SegmentedNav items={kindItems} label="预设类型" />
        </div>
      </div>

      {loading ? (
        <GlassCard className="grid place-items-center py-14">
          <Spinner className="size-6 text-fg-muted" />
        </GlassCard>
      ) : error !== null ? (
        <GlassCard className="flex flex-col items-center gap-3 px-6 py-12 text-center" role="alert">
          <p className="text-sm text-danger">加载预设失败：{error}</p>
          <Button size="sm" variant="secondary" onClick={onRefetch}>重试</Button>
        </GlassCard>
      ) : presets.length === 0 ? (
        <EmptyState
          icon={<SlidersHorizontal size={22} aria-hidden="true" />}
          title="还没有预设"
          description="这个分类下还没有预设，点击新建开始编辑。"
        />
      ) : (
        <GlassCard className="divide-y divide-line overflow-hidden">
          {presets.map((name) => (
            <div key={name} className="flex items-center gap-1 pr-2">
              <ListRow
                className="flex-1"
                onClick={() => onOpen(name)}
                leading={<SlidersHorizontal size={18} className="shrink-0 text-accent-hover" aria-hidden="true" />}
                title={name}
                description={kind}
                trailing={<span className="text-xs text-fg-faint">编辑</span>}
              />
              <IconButton label={`删除 ${name}`} size="sm" tone="ghost" onClick={() => onDelete(name)}>
                <Trash2 size={16} aria-hidden="true" />
              </IconButton>
            </div>
          ))}
        </GlassCard>
      )}
    </>
  );
}
