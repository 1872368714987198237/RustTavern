import type { ReactNode } from 'react';

export interface PageFrameProps {
  title: string;
  description?: string;
  /** Header actions, right-aligned. */
  actions?: ReactNode;
  /** Pinned under the header (e.g. a section nav). */
  bar?: ReactNode;
  children: ReactNode;
}

/** Standard page slot: gradient headline, optional actions, scrollable body. */
export function PageFrame({ title, description, actions, bar, children }: PageFrameProps) {
  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="flex flex-wrap items-end justify-between gap-3 px-4 pt-[calc(1rem+var(--safe-top))] pb-3 lg:px-6 lg:pt-5">
        <div className="min-w-0">
          <h1 className="text-2xl font-bold tracking-tight text-brand-gradient lg:text-brand">{title}</h1>
          {description ? <p className="mt-1 text-sm text-fg-muted">{description}</p> : null}
        </div>
        {actions ? <div className="flex items-center gap-2">{actions}</div> : null}
      </header>
      {bar ? <div className="px-4 pb-3 lg:px-6">{bar}</div> : null}
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 pb-6 lg:px-6">{children}</div>
    </div>
  );
}
