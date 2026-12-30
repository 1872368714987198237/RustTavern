import { X } from 'lucide-react';
import { useRef, type ReactNode } from 'react';
import { cn } from '@/shared/lib/cn';
import { Button } from './Button';
import { IconButton } from './IconButton';
import { overlayStyle, useOverlay } from './useOverlay';
import './overlay.css';

export type DrawerVariant = 'sheet' | 'side';

const PANEL = {
  sheet:
    'sheet-panel inset-x-0 bottom-0 max-h-[86dvh] rounded-t-3xl shadow-sheet',
  side: cn(
    'side-panel inset-x-0 bottom-0 max-h-[86dvh] rounded-t-3xl shadow-sheet',
    'md:inset-y-0 md:right-0 md:left-auto md:h-full md:max-h-none md:w-[26rem] md:rounded-tr-none md:rounded-l-3xl',
  ),
} as const;

export interface DrawerProps {
  open: boolean;
  onClose: () => void;
  title: string;
  description?: string;
  children: ReactNode;
  /** Editor drawers: the header Save button. */
  onSave?: () => void;
  saveLabel?: string;
  /** Sticky area under the body (e.g. “+ 新建预设”). */
  footer?: ReactNode;
  /** `sheet` = bottom sheet; `side` = slide-over on ≥ md, sheet on phones. */
  variant?: DrawerVariant;
  /** Extra panel classes, e.g. a wider `md:w-…` for developer drawers. */
  className?: string;
}

/** Tavo-style editor drawer: header with title + Save, scrollable body, footer slot. */
export function Drawer({
  open,
  onClose,
  title,
  description,
  onSave,
  saveLabel = '保存',
  footer,
  variant = 'sheet',
  className,
  children,
}: DrawerProps) {
  const panelRef = useRef<HTMLDivElement>(null);
  const { mounted, state } = useOverlay(open, onClose, panelRef);
  if (!mounted) return null;

  return (
    <div className="fixed inset-0 z-(--z-drawer)" style={overlayStyle}>
      <div data-state={state} aria-hidden="true" onClick={onClose} className="overlay-scrim absolute inset-0 bg-scrim backdrop-blur-[2px]" />
      <div
        ref={panelRef}
        tabIndex={-1}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        data-state={state}
        className={cn(
          'absolute flex flex-col overscroll-contain glass-strong shadow-float outline-none',
          PANEL[variant],
          className,
        )}
      >
        <div aria-hidden="true" className="mx-auto mt-2.5 mb-0.5 h-1 w-10 shrink-0 rounded-full bg-handle md:hidden" />
        <header className="grid shrink-0 grid-cols-[2.5rem_1fr_auto] items-center gap-2 border-b border-line/70 px-3 pt-1.5 pb-2.5">
          <IconButton label="关闭" size="sm" onClick={onClose}>
            <X size={18} aria-hidden="true" />
          </IconButton>
          <div className="min-w-0 text-center">
            <h2 className="truncate text-base font-semibold text-fg">{title}</h2>
            {description ? <p className="truncate text-xs text-fg-muted">{description}</p> : null}
          </div>
          {onSave ? (
            <Button size="sm" onClick={onSave}>
              {saveLabel}
            </Button>
          ) : (
            <span className="w-10" />
          )}
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-3 py-2">
          {children}
        </div>
        {footer ? <div className="shrink-0 border-t border-line/70 px-3 pt-2.5 pb-[calc(0.875rem+var(--safe-bottom))]">{footer}</div> : null}
      </div>
    </div>
  );
}
