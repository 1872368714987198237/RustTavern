import type { ReactNode } from 'react';
import { cn } from '@/shared/lib/cn';

export interface RowContentProps {
  leading?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  /** Right-aligned slot: pill, value, chevron, switch… */
  trailing?: ReactNode;
  titleId?: string;
  descriptionId?: string;
}

const ROW =
  'flex w-full min-h-11 min-w-0 items-center gap-3 px-4 py-3 text-left transition-colors duration-150 hover:bg-surface-hover active:bg-surface-active';

export function RowContent({ leading, title, description, trailing, titleId, descriptionId }: RowContentProps) {
  return (
    <>
      {leading}
      <span className="min-w-0 flex-1">
        <span id={titleId} className="block truncate text-sm font-medium text-fg">
          {title}
        </span>
        {description ? (
          <span id={descriptionId} className="mt-0.5 block truncate text-xs text-fg-muted">
            {description}
          </span>
        ) : null}
      </span>
      {trailing}
    </>
  );
}

export interface ListRowProps extends RowContentProps {
  /** Renders a `button`. */
  onClick?: () => void;
  /** Renders an `a` (preferred for navigation). */
  href?: string;
  className?: string;
}

export function ListRow({ onClick, href, className, ...content }: ListRowProps) {
  const classes = cn(ROW, className);
  if (href) {
    return (
      <a href={href} className={classes}>
        <RowContent {...content} />
      </a>
    );
  }
  if (onClick) {
    return (
      <button type="button" onClick={onClick} className={classes}>
        <RowContent {...content} />
      </button>
    );
  }
  return (
    <div className={cn(ROW, 'hover:bg-transparent', className)}>
      <RowContent {...content} />
    </div>
  );
}
