import { cn } from '@/shared/lib/cn';

export interface SegmentedItem {
  href: string;
  label: string;
  active: boolean;
}

/** Inline tab strip of real links, for sub-routes that live in the hash. */
export function SegmentedNav({
  items,
  label,
  className,
}: {
  items: readonly SegmentedItem[];
  label: string;
  className?: string;
}) {
  return (
    <nav
      aria-label={label}
      className={cn(
        'inline-flex max-w-full gap-1 overflow-x-auto rounded-full border border-line bg-surface p-1 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden',
        className,
      )}
    >
      {items.map((item) => (
        <a
          key={item.href}
          href={item.href}
          aria-current={item.active ? 'page' : undefined}
          className={cn(
            'inline-flex min-h-10 sm:min-h-9 items-center rounded-full px-3.5 text-sm font-medium whitespace-nowrap transition-colors duration-150',
            item.active
              ? 'bg-card text-fg shadow-card ring-1 ring-line'
              : 'text-fg-muted hover:text-fg active:bg-surface-hover',
          )}
        >
          {item.label}
        </a>
      ))}
    </nav>
  );
}
