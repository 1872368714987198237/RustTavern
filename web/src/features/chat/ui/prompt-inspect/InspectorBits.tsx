import type { ReactNode } from 'react';
import { cn } from '@/shared/lib/cn';
import { Pill, type PillTone } from '@/shared/ui/Pill';

const ROLE_TONE: Record<string, PillTone> = { system: 'warning', user: 'accent', assistant: 'success' };

export function RoleBadge({ role }: { role: string }) {
  return (
    <Pill size="xs" tone={ROLE_TONE[role] ?? 'neutral'}>
      {role}
    </Pill>
  );
}

/** `已激活` in green; `未激活` plus its exact reason, muted. */
export function StateBadge({ active, reason }: { active: boolean; reason: string }) {
  return (
    <Pill size="xs" tone={active ? 'success' : 'neutral'} dot={active}>
      {reason}
    </Pill>
  );
}

export const MONO =
  'overflow-y-auto rounded-xl bg-black/20 p-2.5 font-mono text-xs leading-relaxed whitespace-pre-wrap break-words text-fg';

export function SnippetBlock({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0 flex-1">
      <p className="mb-1 text-[0.6875rem] font-medium tracking-wide text-fg-faint uppercase">{label}</p>
      <pre className={`${MONO} max-h-72`}>{value === '' ? '（空）' : value}</pre>
    </div>
  );
}

export function InspectorCard({
  title,
  badges,
  meta,
  children,
  expanded = true,
  onToggle,
}: {
  title: ReactNode;
  badges?: ReactNode;
  meta?: ReactNode;
  children?: ReactNode;
  /** With `onToggle` the title becomes a fold button and `expanded` is its state. */
  expanded?: boolean;
  onToggle?: () => void;
}) {
  return (
    <li className="rounded-2xl border border-line bg-white/3 p-3">
      <div className="flex flex-wrap items-center gap-1.5">
        {onToggle ? (
          <button
            type="button"
            aria-expanded={expanded}
            onClick={onToggle}
            className="min-h-8 rounded-md text-left text-sm font-medium text-fg hover:underline"
          >
            <span aria-hidden="true">{expanded ? '▾ ' : '▸ '}</span>
            {title}
          </button>
        ) : (
          <span className="text-sm font-medium text-fg">{title}</span>
        )}
        {badges}
        {meta ? <span className="ml-auto flex items-center gap-2">{meta}</span> : null}
      </div>
      {children && expanded ? <div className={cn('mt-2', onToggle && 'pl-3')}>{children}</div> : null}
    </li>
  );
}
