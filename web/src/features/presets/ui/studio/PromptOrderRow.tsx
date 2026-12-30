import type { DragEvent } from 'react';
import { ChevronDown, ChevronUp, Copy, GripVertical, Trash2 } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { IconButton } from '@/shared/ui/IconButton';
import { Pill } from '@/shared/ui/Pill';
import { SwitchKnob } from '@/shared/ui/ToggleRow';
import {
  contentPreview,
  entryDepth,
  entryOrder,
  entryTokenEstimate,
  entryRole,
  isDepthInjection,
  ROLE_SHORT,
} from '../../model/presetEntry';
import type { PromptDraft } from '../../model/presetDraft';

export interface PromptOrderRowProps {
  entry: PromptDraft;
  index: number;
  total: number;
  selected: boolean;
  dragging: boolean;
  onSelect: () => void;
  onToggle: (enabled: boolean) => void;
  onMove: (direction: -1 | 1) => void;
  onDragStart: () => void;
  onDrop: () => void;
  onDuplicate: () => void;
  onRemove: () => void;
}

const ROLE_TONE = { system: 'rose', user: 'accent', assistant: 'success' } as const;

function stopDrag(event: DragEvent) {
  event.preventDefault();
  event.stopPropagation();
}

/** One entry of the prompt order: drag handle, switch, badges, preview and quick actions. */
export function PromptOrderRow({
  entry,
  index,
  total,
  selected,
  dragging,
  onSelect,
  onToggle,
  onMove,
  onDragStart,
  onDrop,
  onDuplicate,
  onRemove,
}: PromptOrderRowProps) {
  const depth = isDepthInjection(entry);
  const tokens = entryTokenEstimate(entry);
  return (
    <li
      draggable
      onDragStart={(event) => {
        event.dataTransfer.setData('text/plain', entry.identifier);
        event.dataTransfer.effectAllowed = 'move';
        onDragStart();
      }}
      onDragOver={stopDrag}
      onDrop={(event) => {
        event.preventDefault();
        onDrop();
      }}
      className={cn(
        'rounded-2xl border p-2.5 transition-colors',
        selected ? 'border-accent/50 bg-accent-soft/40' : 'border-line bg-surface',
        dragging && 'opacity-50',
        !entry.enabled && 'opacity-60',
      )}
    >
      <div className="flex items-center gap-1.5">
        <span className="cursor-grab text-fg-faint" aria-hidden="true">
          <GripVertical size={16} />
        </span>
        <IconButton label="上移" size="sm" tone="ghost" className="size-7" disabled={index === 0} onClick={() => onMove(-1)}>
          <ChevronUp size={15} aria-hidden="true" />
        </IconButton>
        <IconButton
          label="下移"
          size="sm"
          tone="ghost"
          className="size-7"
          disabled={index === total - 1}
          onClick={() => onMove(1)}
        >
          <ChevronDown size={15} aria-hidden="true" />
        </IconButton>
        <button
          type="button"
          role="switch"
          aria-checked={entry.enabled}
          aria-label={`启用 ${entry.name}`}
          onClick={() => onToggle(!entry.enabled)}
          className="shrink-0 rounded-full p-1"
        >
          <SwitchKnob checked={entry.enabled} />
        </button>
        <Pill size="xs" tone={ROLE_TONE[entryRole(entry)]}>
          {ROLE_SHORT[entryRole(entry)]}
        </Pill>
        {entry.marker ? (
          <Pill size="xs">MARKER</Pill>
        ) : depth ? (
          <Pill size="xs" tone="warning">
            @D{entryDepth(entry)} · #{entryOrder(entry)}
          </Pill>
        ) : null}
      </div>

      <button type="button" onClick={onSelect} className="mt-1.5 block w-full min-w-0 text-left" aria-pressed={selected}>
        <span className="block truncate text-sm font-medium text-fg">{entry.name}</span>
        <span className="block truncate text-xs text-fg-muted">
          {entry.marker ? '占位符：由其它内容在此处填充' : contentPreview(entry.content) || '（空）'}
        </span>
      </button>

      <div className="mt-1 flex items-center gap-1">
        <span className="ml-auto text-[0.6875rem] tabular-nums text-fg-faint">~{tokens} tok</span>
        <IconButton label="复制条目" size="sm" tone="ghost" className="size-7" onClick={onDuplicate}>
          <Copy size={14} aria-hidden="true" />
        </IconButton>
        <IconButton label="删除条目" size="sm" tone="ghost" className="size-7" onClick={onRemove}>
          <Trash2 size={14} aria-hidden="true" />
        </IconButton>
      </div>
    </li>
  );
}
