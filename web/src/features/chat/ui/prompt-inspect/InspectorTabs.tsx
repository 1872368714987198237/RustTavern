import type { ReactNode } from 'react';
import { cn } from '@/shared/lib/cn';

export const INSPECT_TABS = [
  { id: 'timeline', label: '编排时间线' },
  { id: 'preset', label: '预设条目激活' },
  { id: 'world', label: '世界书命中' },
  { id: 'effects', label: '宏与正则效果' },
  { id: 'payload', label: '原始 API Payload' },
] as const;

export type InspectTab = (typeof INSPECT_TABS)[number]['id'];

export function InspectorTabs({ tab, onChange }: { tab: InspectTab; onChange: (tab: InspectTab) => void }) {
  return (
    <div role="tablist" aria-label="检查器视图" className="flex gap-1 overflow-x-auto">
      {INSPECT_TABS.map((item) => (
        <button
          key={item.id}
          type="button"
          role="tab"
          aria-selected={tab === item.id}
          onClick={() => onChange(item.id)}
          className={cn(
            'min-h-9 shrink-0 rounded-full px-3.5 text-sm font-medium transition-colors',
            tab === item.id ? 'bg-accent-soft text-fg' : 'text-fg-muted hover:text-fg',
          )}
        >
          {item.label}
        </button>
      ))}
    </div>
  );
}

export function InspectorPanel({ children }: { children: ReactNode }) {
  return <div role="tabpanel" className="flex flex-col gap-2">{children}</div>;
}

/** Toggle chip (e.g. 已激活 / 未激活 groups of the world tab). */
export function FilterChip({ active, onClick, children }: { active: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-pressed={active}
      onClick={onClick}
      className={cn(
        'min-h-9 rounded-full border px-3 text-xs font-medium transition-colors',
        active ? 'border-accent/50 bg-accent-soft text-fg' : 'border-line text-fg-muted hover:text-fg',
      )}
    >
      {children}
    </button>
  );
}
