import { MessageCircle, Search, Settings, Sparkles, Users } from 'lucide-react';
import { sectionHref, useSection, type Section } from '@/app/router';
import { cn } from '@/shared/lib/cn';
import type { NavItem } from './DesktopNavRail';

const TABS: readonly NavItem[] = [
  { section: 'chat', label: '聊天', Icon: MessageCircle },
  { section: 'characters', label: '角色', Icon: Users },
  { section: 'studio', label: '创作', Icon: Sparkles },
  { section: 'settings', label: '设置', Icon: Settings },
];

export interface MobileTabBarProps {
  onOpenPalette?: () => void;
}

/** Phone tab bar: 聊天 / 角色 / 创作 / 设置 / 命令, above the home indicator. */
export function MobileTabBar({ onOpenPalette }: MobileTabBarProps) {
  const section = useSection();
  // Connections is reached from Settings, so it lights the 设置 tab.
  const active: Section = section === 'connections' ? 'settings' : section;
  return (
    <nav
      aria-label="主导航"
      className="glass-strong fixed inset-x-0 bottom-0 z-(--z-sticky) grid grid-cols-5 pb-safe lg:hidden"
    >
      {TABS.map(({ section: target, label, Icon }) => {
        const current = target === active;
        return (
          <a
            key={target}
            href={sectionHref(target)}
            aria-current={current ? 'page' : undefined}
            className={cn(
              'flex min-h-14 min-w-0 flex-col items-center justify-center gap-0.5 text-[0.6875rem] font-medium transition-colors duration-150',
              current ? 'text-accent-hover' : 'text-fg-muted hover:text-fg',
            )}
          >
            <span
              aria-hidden="true"
              className={cn(
                'grid h-7 min-w-10 place-items-center rounded-full px-2 transition-colors duration-150',
                current && 'bg-accent-soft',
              )}
            >
              <Icon size={20} strokeWidth={1.75} />
            </span>
            {label}
          </a>
        );
      })}
      <button
        type="button"
        aria-label="打开命令面板 (⌘K)"
        onClick={onOpenPalette}
        className="flex min-h-14 min-w-0 flex-col items-center justify-center gap-0.5 text-[0.6875rem] font-medium text-fg-muted transition-colors duration-150 hover:text-fg"
      >
        <span aria-hidden="true" className="grid h-7 min-w-10 place-items-center rounded-full px-2">
          <Search size={20} strokeWidth={1.75} />
        </span>
        命令
      </button>
    </nav>
  );
}
