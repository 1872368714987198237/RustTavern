import type { ReactNode } from 'react';
import { MessageCircle, Moon, Plug, Search, Settings, Sparkles, Sun, Users, type LucideIcon } from 'lucide-react';
import { sectionHref, useSection, type Section } from '@/app/router';
import { cn } from '@/shared/lib/cn';
import { usePrefsStore } from '@/shared/model/uiStore';

export interface NavItem {
  section: Section;
  label: string;
  Icon: LucideIcon;
}

const NAV: readonly NavItem[] = [
  { section: 'chat', label: '聊天', Icon: MessageCircle },
  { section: 'characters', label: '角色', Icon: Users },
  { section: 'studio', label: '创作', Icon: Sparkles },
  { section: 'connections', label: 'API 连接', Icon: Plug },
];

function NavAnchor({
  href,
  current,
  label,
  className,
  children,
}: {
  href: string;
  current: boolean;
  label: string;
  className?: string;
  children: ReactNode;
}) {
  return (
    <a
      href={href}
      title={label}
      aria-label={label}
      aria-current={current ? 'page' : undefined}
      className={cn(
        'relative grid size-10 place-items-center rounded-xl transition-colors duration-150',
        current
          ? 'bg-accent-soft text-accent-hover ring-1 ring-accent/20'
          : 'text-fg-muted hover:bg-surface-hover hover:text-fg active:bg-surface-active',
        className,
      )}
    >
      {current ? (
        <span aria-hidden="true" className="absolute top-1/2 -left-2 h-5 w-0.5 -translate-y-1/2 rounded-full bg-accent" />
      ) : null}
      <span aria-hidden="true">{children}</span>
    </a>
  );
}

export interface DesktopNavRailProps {
  onOpenPalette?: () => void;
}

/** Slim desktop rail: restrained brand mark, sections, palette, theme switch, settings. */
export function DesktopNavRail({ onOpenPalette }: DesktopNavRailProps) {
  const section = useSection();
  const theme = usePrefsStore((state) => state.theme);
  const toggleTheme = usePrefsStore((state) => state.toggleTheme);
  const nextThemeLabel = theme === 'dark' ? '切换浅色外观' : '切换深色外观';

  return (
    <nav aria-label="主导航" className="hidden min-h-0 flex-col items-center gap-1.5 border-r border-line bg-panel py-3.5 lg:flex">
      <a
        href={sectionHref('chat')}
        aria-label="RustTavern 首页"
        translate="no"
        className="mb-3 grid size-9 place-items-center rounded-xl border border-accent/35 bg-accent-soft text-sm font-bold text-accent-hover transition-colors hover:bg-accent hover:text-white"
      >
        R
      </a>
      {NAV.map(({ section: target, label, Icon }) => (
        <NavAnchor key={target} href={sectionHref(target)} current={target === section} label={label}>
          <Icon size={20} strokeWidth={1.75} />
        </NavAnchor>
      ))}
      {onOpenPalette ? (
        <button
          type="button"
          aria-label="打开命令面板"
          title="命令面板 (⌘K)"
          onClick={onOpenPalette}
          className="mt-1 flex h-9 w-12 items-center justify-center gap-0.5 rounded-xl border border-line bg-surface text-[0.6875rem] font-medium text-fg-muted transition-colors hover:bg-surface-hover hover:text-fg"
        >
          <Search size={13} aria-hidden="true" />
          ⌘K
        </button>
      ) : null}
      <div className="flex-1" />
      <button
        type="button"
        aria-label={nextThemeLabel}
        title={nextThemeLabel}
        onClick={toggleTheme}
        className="grid size-10 place-items-center rounded-xl text-fg-muted transition-colors hover:bg-surface-hover hover:text-fg active:bg-surface-active"
      >
        {theme === 'dark' ? <Sun size={19} strokeWidth={1.75} aria-hidden="true" /> : <Moon size={19} strokeWidth={1.75} aria-hidden="true" />}
      </button>
      <NavAnchor href={sectionHref('settings')} current={section === 'settings'} label="设置">
        <Settings size={20} strokeWidth={1.75} />
      </NavAnchor>
    </nav>
  );
}
