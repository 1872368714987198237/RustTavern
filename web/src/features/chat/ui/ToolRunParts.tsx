import type { ReactNode } from 'react';
import { Wrench } from 'lucide-react';
import { Pill } from '@/shared/ui';
import { isRecord, type ToolRunView } from '../lib/interactiveTypes';

export function parseArgs(raw: string): Record<string, unknown> | null {
  try {
    const parsed: unknown = JSON.parse(raw);
    return isRecord(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

export function truncate(text: string, max = 180): string {
  const trimmed = text.trim();
  return trimmed.length > max ? `${trimmed.slice(0, max)}…` : trimmed;
}

export function OriginBadge({ delegated }: { delegated?: boolean }) {
  return (
    <Pill size="xs" tone={delegated ? 'accent' : 'neutral'}>
      {delegated ? '扩展工具' : '内置工具'}
    </Pill>
  );
}

export function StatusBadge({ ok }: { ok: boolean }) {
  return (
    <Pill size="xs" tone={ok ? 'success' : 'danger'}>
      {ok ? '成功' : '失败'}
    </Pill>
  );
}

export function RunHeader({ run, status }: { run: ToolRunView; status: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-wrap items-center gap-2">
      <Wrench size={14} className="shrink-0 text-accent-hover" aria-hidden="true" />
      <span className="min-w-0 flex-1 truncate font-mono text-xs font-semibold text-fg">{run.name}</span>
      <OriginBadge delegated={run.delegated} />
      {status}
    </div>
  );
}
