import type { ReactNode } from 'react';
import { MessageCircle, Plug, Settings, Sparkles, Users, type LucideIcon } from 'lucide-react';
import { sectionHref, useSection, type Section } from '@/app/router';
import { cn } from '@/shared/lib/cn';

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
        current ? 'bg-accent-soft text-accent-hover' : 'text-fg-muted hover:bg-white/6 hover:text-fg',
        className,
      )}
    >
      {current ? (
        <span aria-hidden="true" className="absolute top-1/2 -left-2 h-5 w-0.5 -translate-y-1/2 rounded-full bg-gradient-brand" />
      ) : null}
      <span aria-hidden="true">{children}</span>
    </a>
  );
}

/** Slim desktop rail: brand mark, sections, settings pinned at the bottom. */
export function DesktopNavRail() {
  const section = useSection();
  return (
    <nav aria-label="主导航" className="hidden min-h-0 flex-col items-center gap-1 border-r border-line bg-panel py-3 lg:flex">
      <a
        href={sectionHref('chat')}
        aria-label="RustTavern 首页"
        translate="no"
        className="mb-3 grid size-9 place-items-center rounded-xl bg-gradient-brand text-sm font-bold text-white shadow-glow"
      >
        R
      </a>
      {NAV.map(({ section: target, label, Icon }) => (
        <NavAnchor key={target} href={sectionHref(target)} current={target === section} label={label}>
          <Icon size={20} strokeWidth={1.75} />
        </NavAnchor>
      ))}
      <div className="flex-1" />
      <NavAnchor href={sectionHref('settings')} current={section === 'settings'} label="设置">
        <Settings size={20} strokeWidth={1.75} />
      </NavAnchor>
    </nav>
  );
}
