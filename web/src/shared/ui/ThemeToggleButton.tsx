import { Moon, Sun } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { usePrefsStore } from '@/shared/model/uiStore';

export interface ThemeToggleButtonProps {
  compact?: boolean;
  className?: string;
}

/** One-tap light/dark appearance toggle with >= 40px touch target. */
export function ThemeToggleButton({ compact = false, className }: ThemeToggleButtonProps) {
  const theme = usePrefsStore((state) => state.theme);
  const toggleTheme = usePrefsStore((state) => state.toggleTheme);
  const isDark = theme === 'dark';
  const label = isDark ? '切换浅色外观' : '切换深色外观';

  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={toggleTheme}
      className={cn(
        'inline-flex min-h-10 shrink-0 items-center justify-center gap-1.5 rounded-full border border-line bg-surface px-3 text-xs font-medium text-fg-muted transition-colors hover:bg-surface-hover hover:text-fg active:bg-surface-active',
        compact && 'size-10 px-0',
        className,
      )}
    >
      {isDark ? <Sun size={16} aria-hidden="true" /> : <Moon size={16} aria-hidden="true" />}
      {!compact ? <span>{isDark ? '浅色' : '深色'}</span> : null}
    </button>
  );
}
