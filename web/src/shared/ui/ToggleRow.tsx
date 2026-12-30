import { useId } from 'react';
import { cn } from '@/shared/lib/cn';
import { RowContent, type RowContentProps } from './ListRow';

/** Track + thumb of a switch; purely visual, the owner supplies the ARIA. */
export function SwitchKnob({ checked, className }: { checked: boolean; className?: string }) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        'relative inline-flex h-6 w-10.5 shrink-0 rounded-full border border-line-strong transition-colors duration-200',
        checked ? 'bg-accent border-accent/40' : 'bg-surface-active',
        className,
      )}
    >
      <span
        className={cn(
          'absolute top-0.5 left-0.5 size-4.5 rounded-full bg-white shadow-sm transition-transform duration-200 ease-out-soft',
          checked && 'translate-x-4.5',
        )}
      />
    </span>
  );
}

/** The whole row is the switch: label and control share one hit target. */
export interface ToggleRowProps extends Omit<RowContentProps, 'trailing'> {
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
  /** Defaults to the row title. */
  label?: string;
}

export function ToggleRow({ checked, onCheckedChange, label, ...content }: ToggleRowProps) {
  const titleId = useId();
  const descriptionId = useId();
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      aria-labelledby={label ? undefined : titleId}
      aria-describedby={content.description ? descriptionId : undefined}
      onClick={() => onCheckedChange(!checked)}
      className="flex w-full min-h-12 min-w-0 items-center gap-3 px-4 py-3 text-left transition-colors duration-150 hover:bg-surface-hover active:bg-surface-active"
    >
      <RowContent {...content} titleId={titleId} descriptionId={descriptionId} trailing={<SwitchKnob checked={checked} />} />
    </button>
  );
}
