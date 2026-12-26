import { useState, type ReactNode } from 'react';
import { Plus, Search } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { Button } from '@/shared/ui/Button';
import { ContextBudgetFooter } from './ContextBudgetFooter';
import { PromptOrderRow } from './PromptOrderRow';
import type { SamplingInputs } from '../../model/presetDefaults';
import type { PromptDraft } from '../../model/presetDraft';
import type { EntryFilter, StudioEdit, StudioView } from '../../model/presetStudio';

export interface PromptOrderPaneProps {
  prompts: readonly PromptDraft[];
  visible: readonly PromptDraft[];
  selectedId: string | null;
  query: string;
  filter: EntryFilter;
  /** Live sampling inputs, for the context budget at the bottom. */
  sampling: SamplingInputs;
  shown: boolean;
  view: (action: StudioView) => void;
  edit: (action: StudioEdit) => void;
}

const FILTERS: readonly { id: EntryFilter; label: string }[] = [
  { id: 'all', label: '全部' },
  { id: 'enabled', label: '已启用' },
  { id: 'disabled', label: '已禁用' },
  { id: 'depth', label: '深度注入' },
];

function filterPill(active: boolean): string {
  return cn(
    'min-h-9 rounded-full border px-3 text-xs font-medium transition-colors',
    active ? 'border-accent/50 bg-accent-soft text-fg' : 'border-line text-fg-muted hover:text-fg',
  );
}

/** Left pane: search, filter pills and the ordered entry list (HTML5 drag-and-drop reorder). */
export function PromptOrderPane({ prompts, visible, selectedId, query, filter, sampling, shown, view, edit }: PromptOrderPaneProps) {
  const [draggedId, setDraggedId] = useState<string | null>(null);

  const dropOn = (target: PromptDraft) => {
    if (draggedId === null || draggedId === target.identifier) return;
    edit({ type: 'move', identifier: draggedId, to: prompts.findIndex((entry) => entry.identifier === target.identifier) });
    setDraggedId(null);
  };

  return (
    <section
      aria-label="提示词顺序"
      className={cn('flex min-h-0 flex-col gap-2 rounded-3xl border border-line bg-white/3 p-3', !shown && 'hidden md:flex')}
    >
      <label className="relative block">
        <Search size={15} className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-fg-faint" aria-hidden="true" />
        <input
          type="search"
          aria-label="搜索条目"
          placeholder="搜索条目名或内容…"
          value={query}
          onChange={(event) => view({ type: 'search', value: event.target.value })}
          className="h-9 w-full rounded-full border border-line bg-white/5 pr-3 pl-9 text-sm text-fg outline-none placeholder:text-fg-faint focus:border-accent/60"
        />
      </label>
      <div className="flex items-center gap-1.5" role="group" aria-label="筛选条目">
        {FILTERS.map((item) => (
          <button
            key={item.id}
            type="button"
            aria-pressed={filter === item.id}
            onClick={() => view({ type: 'filter', value: item.id })}
            className={filterPill(filter === item.id)}
          >
            {item.label}
          </button>
        ))}
        <Button size="sm" variant="secondary" className="ml-auto h-9 px-3" onClick={() => edit({ type: 'add' })}>
          <Plus size={15} aria-hidden="true" />
          新建条目
        </Button>
      </div>
      <EntryList
        prompts={prompts}
        visible={visible}
        selectedId={selectedId}
        query={query}
        view={view}
        edit={edit}
        draggedId={draggedId}
        setDraggedId={setDraggedId}
        dropOn={dropOn}
      />
      <ContextBudgetFooter prompts={prompts} sampling={sampling} />
    </section>
  );
}

type EntryListProps = Omit<PromptOrderPaneProps, 'filter' | 'sampling' | 'shown'> & {
  draggedId: string | null;
  setDraggedId: (id: string | null) => void;
  dropOn: (target: PromptDraft) => void;
};

function EntryList({ prompts, visible, selectedId, query, draggedId, setDraggedId, dropOn, view, edit }: EntryListProps) {
  let empty: ReactNode = null;
  if (prompts.length === 0) empty = <p className="px-2 py-8 text-center text-xs text-fg-muted">这个预设还没有提示词条目。</p>;
  else if (visible.length === 0) empty = <p className="px-2 py-8 text-center text-xs text-fg-muted">没有匹配「{query}」的条目。</p>;

  return (
    <ul className="flex min-h-0 flex-col gap-2 overflow-y-auto">
      {empty}
      {visible.map((entry) => (
        <PromptOrderRow
          key={entry.identifier}
          entry={entry}
          index={prompts.findIndex((item) => item.identifier === entry.identifier)}
          total={prompts.length}
          selected={entry.identifier === selectedId}
          dragging={entry.identifier === draggedId}
          onSelect={() => view({ type: 'select', identifier: entry.identifier })}
          onToggle={(enabled) => edit({ type: 'entry', identifier: entry.identifier, patch: { enabled } })}
          onMove={(direction) =>
            edit({
              type: 'move',
              identifier: entry.identifier,
              to: prompts.findIndex((item) => item.identifier === entry.identifier) + direction,
            })
          }
          onDragStart={() => setDraggedId(entry.identifier)}
          onDrop={() => dropOn(entry)}
          onDuplicate={() => edit({ type: 'duplicate', identifier: entry.identifier })}
          onRemove={() => edit({ type: 'remove', identifier: entry.identifier })}
        />
      ))}
    </ul>
  );
}
