import type { ReactNode } from 'react';
import { Drawer } from '@/shared/ui/Drawer';
import { useUiStore } from '@/shared/model/uiStore';
import { cn } from '@/shared/lib/cn';
import { OPEN_COMMAND_PALETTE_EVENT } from './CommandPalette';
import { DesktopNavRail } from './DesktopNavRail';
import { MobileTabBar } from './MobileTabBar';

export interface ShellList {
  title: string;
  content: ReactNode;
}

export interface AppShellProps {
  /** Middle column on desktop; a bottom-sheet drawer on phones. Omit for full-width pages. */
  list?: ShellList;
  children: ReactNode;
}

function SkipLink() {
  return (
    <button
      type="button"
      onClick={() => document.getElementById('main')?.focus()}
      className="sr-only focus:not-sr-only focus:fixed focus:top-4 focus:left-4 focus:z-(--z-toast) focus:rounded-full focus:bg-accent focus:px-4 focus:py-2 focus:text-sm focus:text-white"
    >
      跳到主要内容
    </button>
  );
}

/**
 * Responsive application frame. Phones: the stage fills the screen above the
 * bottom tab bar. ≥ lg: slim nav rail + list panel + main stage.
 */
export function AppShell({ list, children }: AppShellProps) {
  const drawerOpen = useUiStore((state) => state.mobileDrawerOpen);
  const closeDrawer = useUiStore((state) => state.closeMobileDrawer);
  const openPalette = () => {
    window.dispatchEvent(new CustomEvent(OPEN_COMMAND_PALETTE_EVENT));
  };
  return (
    <div
      className={cn(
        'grid h-dvh bg-canvas text-fg',
        list
          ? 'lg:grid-cols-[4rem_18rem_minmax(0,1fr)] xl:grid-cols-[4.5rem_20rem_minmax(0,1fr)]'
          : 'lg:grid-cols-[4rem_minmax(0,1fr)] xl:grid-cols-[4.5rem_minmax(0,1fr)]',
      )}
    >
      <SkipLink />
      <DesktopNavRail onOpenPalette={openPalette} />
      {list ? (
        <aside aria-label={list.title} className="hidden min-h-0 flex-col border-r border-line bg-panel lg:flex">
          {list.content}
        </aside>
      ) : null}
      {/* `outline-none`: only ever focused programmatically by the skip link. */}
      <main
        id="main"
        tabIndex={-1}
        className={cn(
          'relative min-h-0 min-w-0 pb-[calc(var(--tabbar-h)+var(--safe-bottom))] outline-none lg:pb-0',
          list ? 'lg:col-start-3' : 'lg:col-start-2',
        )}
      >
        {children}
      </main>
      {list ? (
        <Drawer open={drawerOpen} onClose={closeDrawer} title={list.title}>
          {list.content}
        </Drawer>
      ) : null}
      <MobileTabBar onOpenPalette={openPalette} />
    </div>
  );
}
