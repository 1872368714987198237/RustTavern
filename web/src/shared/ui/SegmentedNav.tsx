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
    <nav aria-label={label} className={cn('glass inline-flex max-w-full gap-1 overflow-x-auto rounded-full p-1', className)}>
      {items.map((item) => (
        <a
          key={item.href}
          href={item.href}
          aria-current={item.active ? 'page' : undefined}
          className={cn(
            'inline-flex min-h-9 items-center rounded-full px-3.5 text-sm font-medium whitespace-nowrap transition-colors duration-150',
            item.active ? 'bg-accent-soft text-fg' : 'text-fg-muted hover:text-fg',
          )}
        >
          {item.label}
        </a>
      ))}
    </nav>
  );
}
