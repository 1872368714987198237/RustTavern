import { MessageCircle, Plug, Settings, Sparkles, Users } from 'lucide-react';
import { sectionHref, useSection, type Section } from '@/app/router';
import { cn } from '@/shared/lib/cn';
import type { NavItem } from './DesktopNavRail';

const TABS: readonly NavItem[] = [
  { section: 'chat', label: '聊天', Icon: MessageCircle },
  { section: 'characters', label: '角色', Icon: Users },
  { section: 'studio', label: '创作', Icon: Sparkles },
  { section: 'connections', label: '连接', Icon: Plug },
  { section: 'settings', label: '设置', Icon: Settings },
];

export interface MobileTabBarProps {
  onOpenPalette?: () => void;
}

/** Phone tab bar: 5 primary destinations with >=44px touch targets above safe-area. */
export function MobileTabBar({ onOpenPalette: _onOpenPalette }: MobileTabBarProps) {
  const section = useSection();
  const active: Section = section;
  return (
    <nav
      aria-label="主导航"
      className="glass-strong fixed inset-x-0 bottom-0 z-(--z-sticky) grid grid-cols-5 border-t border-line pb-safe lg:hidden"
    >
      {TABS.map(({ section: target, label, Icon }) => {
        const current = target === active;
        return (
          <a
            key={target}
            href={sectionHref(target)}
            aria-current={current ? 'page' : undefined}
            className={cn(
              'flex min-h-15 min-w-0 flex-col items-center justify-center gap-0.5 text-[0.6875rem] font-medium transition-colors duration-150 active:scale-95',
              current ? 'text-accent-hover' : 'text-fg-muted hover:text-fg',
            )}
          >
            <span
              aria-hidden="true"
              className={cn(
                'grid h-7 min-w-11 place-items-center rounded-full px-2 transition-colors duration-150',
                current && 'bg-accent-soft ring-1 ring-accent/20',
              )}
            >
              <Icon size={20} strokeWidth={current ? 2 : 1.75} />
            </span>
            <span className="truncate">{label}</span>
          </a>
        );
      })}
    </nav>
  );
}
