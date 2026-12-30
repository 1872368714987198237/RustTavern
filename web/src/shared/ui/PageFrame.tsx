import type { ReactNode } from 'react';
import { ThemeToggleButton } from './ThemeToggleButton';

export interface PageFrameProps {
  title: string;
  description?: string;
  /** Header actions, right-aligned. */
  actions?: ReactNode;
  /** Pinned under the header (e.g. a section nav). */
  bar?: ReactNode;
  children: ReactNode;
}

/** Standard page slot: clean high-contrast headline, optional actions, scrollable body. */
export function PageFrame({ title, description, actions, bar, children }: PageFrameProps) {
  return (
    <div className="flex h-full min-h-0 flex-col">
      <header className="flex flex-wrap items-end justify-between gap-3 border-b border-line/70 bg-panel/45 px-4 pt-[calc(0.875rem+var(--safe-top))] pb-3.5 backdrop-blur-md lg:px-7 lg:pt-5">
        <div className="min-w-0 flex-1">
          <h1 className="text-xl font-semibold tracking-tight text-fg lg:text-brand">{title}</h1>
          {description ? <p className="mt-1 text-sm text-fg-muted">{description}</p> : null}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {actions}
          <ThemeToggleButton compact className="lg:hidden" />
        </div>
      </header>
      {bar ? (
        <div className="border-b border-line/50 bg-panel/25 px-4 py-2.5 lg:px-7">
          {bar}
        </div>
      ) : null}
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 py-4 pb-8 lg:px-7 lg:py-5">
        <div className="mx-auto w-full max-w-6xl">{children}</div>
      </div>
    </div>
  );
}
