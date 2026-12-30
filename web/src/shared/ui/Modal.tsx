import { useRef, type ReactNode } from 'react';
import { cn } from '@/shared/lib/cn';
import { IconButton } from './IconButton';
import { overlayStyle, useOverlay } from './useOverlay';
import './overlay.css';

export interface ModalProps {
  open: boolean;
  onClose: () => void;
  title: string;
  description?: string;
  children: ReactNode;
  /** Action buttons, right-aligned. */
  footer?: ReactNode;
  className?: string;
}

/** Centred dialog for confirmations and short forms. */
export function Modal({ open, onClose, title, description, children, footer, className }: ModalProps) {
  const panelRef = useRef<HTMLDivElement>(null);
  const { mounted, state } = useOverlay(open, onClose, panelRef);
  if (!mounted) return null;

  return (
    <div className="fixed inset-0 z-(--z-modal) grid place-items-center p-4" style={overlayStyle}>
      <div data-state={state} aria-hidden="true" onClick={onClose} className="overlay-scrim absolute inset-0 bg-scrim backdrop-blur-[2px]" />
      <div
        ref={panelRef}
        tabIndex={-1}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        data-state={state}
        className={cn(
          'modal-panel relative flex max-h-[85dvh] w-full max-w-md flex-col overscroll-contain rounded-3xl glass-strong shadow-float outline-none',
          className,
        )}
      >
        <header className="flex items-start gap-2 px-5 pt-5">
          <div className="min-w-0 flex-1">
            <h2 className="text-lg font-semibold text-fg">{title}</h2>
            {description ? <p className="mt-1 text-sm text-fg-muted">{description}</p> : null}
          </div>
          <IconButton label="关闭" size="sm" onClick={onClose}>
            <svg viewBox="0 0 24 24" className="size-4.5" aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
              <path d="M18 6 6 18M6 6l12 12" />
            </svg>
          </IconButton>
        </header>
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4 text-sm text-fg-muted">{children}</div>
        {footer ? <div className="flex justify-end gap-2 px-5 pt-1 pb-[calc(1.25rem+var(--safe-bottom))]">{footer}</div> : null}
      </div>
    </div>
  );
}
