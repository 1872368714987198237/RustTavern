import { useState } from 'react';
import { Pencil, Plus } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { IconButton } from '@/shared/ui';

export interface QuickReplyItem {
  id?: number;
  label: string;
  message: string;
  title?: string;
  /** Emoji or short text; FontAwesome class names are ignored. */
  icon?: string;
  isHidden?: boolean;
}

export interface QuickReplySetData {
  name: string;
  qrList: readonly QuickReplyItem[];
}

export interface QuickRepliesBarProps {
  sets: readonly QuickReplySetData[];
  activeSetName?: string | null;
  onSelectSet?: (setName: string) => void;
  onRunQuickReply: (message: string) => void;
  onAdd?: () => void;
  onEdit?: (setName: string) => void;
  className?: string;
}

function displayIcon(icon: string | undefined): string | null {
  return icon && !icon.includes('fa-') ? icon : null;
}

/** Compact scrollable quick-reply pill strip above the composer. */
export function QuickRepliesBar({
  sets,
  activeSetName,
  onSelectSet,
  onRunQuickReply,
  onAdd,
  onEdit,
  className,
}: QuickRepliesBarProps) {
  const [selectedName, setSelectedName] = useState(() => activeSetName ?? sets[0]?.name ?? '');
  const currentName = activeSetName ?? selectedName;
  const currentSet = sets.find((set) => set.name === currentName) ?? sets[0] ?? null;
  const items = (currentSet?.qrList ?? []).filter((item) => !item.isHidden);

  // Nothing to click and nothing to manage: skip the empty strip entirely.
  if (!sets.some((set) => set.qrList.some((item) => !item.isHidden)) && !onAdd && !onEdit) return null;

  function handleSetChange(name: string) {
    setSelectedName(name);
    onSelectSet?.(name);
  }

  return (
    <section
      aria-label="快捷回复"
      className={cn(
        'glass-strong flex min-h-11 shrink-0 items-center gap-1.5 overflow-x-auto rounded-full px-2 py-1',
        className,
      )}
    >
      {sets.length > 0 ? (
        <select
          aria-label="快捷回复集"
          value={currentSet?.name ?? ''}
          onChange={(event) => handleSetChange(event.target.value)}
          className="h-8 max-w-28 shrink-0 rounded-full border border-line bg-black/30 px-2 text-xs text-fg outline-none focus:border-accent"
        >
          {sets.map((set) => (
            <option key={set.name} value={set.name}>
              {set.name}
            </option>
          ))}
        </select>
      ) : null}
      {items.map((item, index) => {
        const icon = displayIcon(item.icon);
        const label = item.label.trim() || item.message.trim() || '快捷回复';
        return (
          <button
            key={item.id ?? `${label}-${index}`}
            type="button"
            title={item.title || item.message}
            onClick={() => onRunQuickReply(item.message)}
            className="inline-flex h-8 shrink-0 items-center gap-1 rounded-full border border-line bg-white/5 px-3 text-xs font-medium text-fg transition-colors hover:border-accent/50 hover:bg-accent-soft"
          >
            {icon ? <span aria-hidden="true">{icon}</span> : null}
            <span className="max-w-40 truncate">{label}</span>
          </button>
        );
      })}
      {onAdd ? (
        <IconButton
          label="新建快捷回复"
          size="sm"
          tone="ghost"
          onClick={onAdd}
          className="shrink-0"
        >
          <Plus size={15} aria-hidden="true" />
        </IconButton>
      ) : null}
      {onEdit ? (
        <IconButton
          label="编辑快捷回复"
          size="sm"
          tone="ghost"
          disabled={!currentSet}
          onClick={() => {
            if (currentSet) onEdit(currentSet.name);
          }}
          className="shrink-0"
        >
          <Pencil size={14} aria-hidden="true" />
        </IconButton>
      ) : null}
    </section>
  );
}
