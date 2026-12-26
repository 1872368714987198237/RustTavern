import { X } from 'lucide-react';
import { useToastStore, type Toast, type ToastKind } from '@/shared/model/uiStore';
import { cn } from '@/shared/lib/cn';
import { IconButton } from './IconButton';
import './overlay.css';

const ICON: Record<ToastKind, { className: string; path: string }> = {
  success: { className: 'text-success', path: 'M20 6 9 17l-5-5' },
  error: { className: 'text-danger', path: 'M18 6 6 18M6 6l12 12' },
  warning: { className: 'text-warning', path: 'M12 9v4M12 17h.01M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z' },
  info: { className: 'text-accent-hover', path: 'M12 16v-4M12 8h.01M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0Z' },
};

function ToastItem({ toast, onDismiss }: { toast: Toast; onDismiss: (id: number) => void }) {
  const icon = ICON[toast.kind];
  return (
    <div role="status" className="toast-item pointer-events-auto flex w-full items-start gap-3 rounded-2xl glass-strong px-4 py-3 shadow-float">
      <svg viewBox="0 0 24 24" className={cn('mt-0.5 size-5 shrink-0', icon.className)} aria-hidden="true" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
        <path d={icon.path} />
      </svg>
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium text-fg">{toast.title}</p>
        {toast.description ? <p className="mt-0.5 text-xs break-words text-fg-muted">{toast.description}</p> : null}
      </div>
      <IconButton label="关闭提示" size="sm" className="-mr-2 -mt-1.5 size-8" onClick={() => onDismiss(toast.id)}>
        <X size={16} aria-hidden="true" />
      </IconButton>
    </div>
  );
}

/** Renders the toast store. Announced politely; sits above the mobile tab bar. */
export function ToastHost() {
  const toasts = useToastStore((state) => state.toasts);
  const dismiss = useToastStore((state) => state.dismiss);
  return (
    <div
      aria-label="通知"
      className="pointer-events-none fixed inset-x-0 bottom-[calc(var(--tabbar-h)+var(--safe-bottom)+0.75rem)] z-(--z-toast) flex flex-col items-center gap-2 px-4 lg:bottom-5"
    >
      <div className="flex w-full max-w-sm flex-col gap-2">
        {toasts.map((item) => (
          <ToastItem key={item.id} toast={item} onDismiss={dismiss} />
        ))}
      </div>
    </div>
  );
}
