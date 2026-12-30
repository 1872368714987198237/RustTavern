import type { ReactNode } from 'react';
import { cn } from '@/shared/lib/cn';

export interface MasterDetailLayoutProps {
  /** Left list column (always visible on desktop; full-width on mobile). */
  list: ReactNode;
  /** Right inline detail pane on desktop (`>= lg`). Mobile uses a drawer/sheet. */
  detail: ReactNode;
  /** Empty placeholder shown in desktop right pane when nothing is selected. */
  emptyDetail?: ReactNode;
  hasSelection: boolean;
  className?: string;
}

/**
 * Responsive Studio split workspace: side-by-side master/detail on desktop
 * (`>= 1024px`), clean single-column list on mobile/tablet where selection
 * opens in a touch-friendly drawer.
 */
export function MasterDetailLayout({
  list,
  detail,
  emptyDetail,
  hasSelection,
  className,
}: MasterDetailLayoutProps) {
  return (
    <div className={cn('grid gap-4 lg:grid-cols-[minmax(17.5rem,21rem)_minmax(0,1fr)] lg:items-start lg:gap-5', className)}>
      <div className="min-w-0">{list}</div>
      <div className="hidden min-w-0 lg:block">
        {hasSelection ? detail : emptyDetail ?? null}
      </div>
    </div>
  );
}
