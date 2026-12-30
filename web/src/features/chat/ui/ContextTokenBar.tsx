import { useEffect, useState } from 'react';
import { cn } from '@/shared/lib/cn';

export interface ContextTokenBreakdown {
  /** 系统提示 */
  system: number;
  /** 角色设定 */
  character: number;
  /** 世界书 */
  worldInfo: number;
  /** 对话历史 */
  conversation: number;
  /** 其他（工具、示例、偏置等） */
  other: number;
}

export interface ContextTokenBarProps {
  total: number;
  maxContext: number;
  /** Per-section counts; omitted sections count as 0 and the remainder lands in 其他. */
  breakdown?: Partial<ContextTokenBreakdown>;
  /** Time to first token in milliseconds. */
  ttftMs?: number | null;
  /** Generation speed in tokens per second. */
  tokensPerSec?: number | null;
  className?: string;
}

type Tone = 'success' | 'warning' | 'danger';

const TONE: Record<Tone, { bar: string; text: string }> = {
  success: { bar: 'bg-success', text: 'text-success' },
  warning: { bar: 'bg-warning', text: 'text-warning' },
  danger: { bar: 'bg-danger', text: 'text-danger' },
};

const ROWS = [
  { key: 'system', label: '系统提示', dot: 'bg-accent' },
  { key: 'character', label: '角色设定', dot: 'bg-rose' },
  { key: 'worldInfo', label: '世界书', dot: 'bg-warning' },
  { key: 'conversation', label: '对话历史', dot: 'bg-success' },
  { key: 'other', label: '其他', dot: 'bg-fg-faint' },
] as const;

function formatTokens(value: number): string {
  const safe = Number.isFinite(value) && value > 0 ? value : 0;
  if (safe < 1000) return String(Math.round(safe));
  const thousands = safe / 1000;
  return `${thousands >= 100 ? Math.round(thousands) : Number(thousands.toFixed(1))}k`;
}

function toneFor(ratio: number): Tone {
  if (ratio < 0.7) return 'success';
  if (ratio <= 0.9) return 'warning';
  return 'danger';
}

function speedSummary(ttftMs?: number | null, tokensPerSec?: number | null): string | null {
  const parts: string[] = [];
  if (typeof ttftMs === 'number' && Number.isFinite(ttftMs) && ttftMs >= 0) parts.push(`首字 ${Math.round(ttftMs)}ms`);
  if (typeof tokensPerSec === 'number' && Number.isFinite(tokensPerSec) && tokensPerSec >= 0) parts.push(`${Math.round(tokensPerSec * 10) / 10} tok/s`);
  return parts.length > 0 ? parts.join(' · ') : null;
}

/** Compact glass context-window meter with hover/click breakdown and live speed badge. */
export function ContextTokenBar({
  total,
  maxContext,
  breakdown,
  ttftMs,
  tokensPerSec,
  className,
}: ContextTokenBarProps) {
  const [open, setOpen] = useState(false);

  useEffect(() => {
    if (!open) return;
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === 'Escape') setOpen(false);
    }
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open]);

  const safeTotal = Number.isFinite(total) && total > 0 ? total : 0;
  const safeMax = Number.isFinite(maxContext) && maxContext > 0 ? maxContext : 0;
  const ratio = safeMax > 0 ? safeTotal / safeMax : 0;
  const percent = Math.round(ratio * 100);
  const tone = toneFor(ratio);
  const widthPercent = Math.min(100, Math.max(0, ratio * 100));
  const counts: ContextTokenBreakdown = {
    system: Math.max(0, breakdown?.system ?? 0),
    character: Math.max(0, breakdown?.character ?? 0),
    worldInfo: Math.max(0, breakdown?.worldInfo ?? 0),
    conversation: Math.max(0, breakdown?.conversation ?? 0),
    other: 0,
  };
  const knownSum = counts.system + counts.character + counts.worldInfo + counts.conversation;
  counts.other =
    breakdown?.other !== undefined ? Math.max(0, breakdown.other) : Math.max(0, safeTotal - knownSum);
  const speed = speedSummary(ttftMs, tokensPerSec);

  return (
    <div
      className={cn('relative inline-flex shrink-0 items-center whitespace-nowrap', className)}
      onMouseEnter={() => setOpen(true)}
      onMouseLeave={() => setOpen(false)}
    >
      <button
        type="button"
        aria-label="上下文用量"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((previous) => !previous)}
        className="glass flex min-h-9 items-center gap-2 whitespace-nowrap rounded-full border border-line px-3 text-xs text-fg transition-colors hover:bg-surface-hover"
      >
        <span className="font-medium">{formatTokens(safeTotal)} / {formatTokens(safeMax)}</span>
        <span className={cn('font-medium', TONE[tone].text)}>{percent}%</span>
        <span
          role="progressbar"
          aria-label="上下文占用"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.min(percent, 100)}
          aria-valuetext={`${percent}%`}
          data-tone={tone}
          className="h-1.5 w-12 overflow-hidden rounded-full bg-surface-active"
        >
          <span
            className={cn('block h-full rounded-full transition-[width] duration-300', TONE[tone].bar)}
            style={{ width: `${widthPercent}%` }}
          />
        </span>
      </button>
      {speed ? (
        <span className="glass ml-1.5 inline-flex h-9 shrink-0 items-center whitespace-nowrap rounded-full px-2.5 text-[0.6875rem] text-fg-muted">
          {speed}
        </span>
      ) : null}
      {open ? (
        <div
          role="dialog"
          aria-label="上下文用量明细"
          className="glass-strong shadow-float absolute top-full left-0 z-50 mt-2 w-64 rounded-2xl p-3"
        >
          <div className="flex items-baseline justify-between">
            <span className="text-xs font-semibold text-fg">上下文用量</span>
            <span className={cn('text-xs font-medium', TONE[tone].text)}>{percent}%</span>
          </div>
          <ul className="mt-2 flex flex-col gap-1.5">
            {ROWS.map((row) => (
              <li key={row.key} className="flex items-center gap-2 text-xs">
                <span aria-hidden="true" className={cn('size-2 shrink-0 rounded-full', row.dot)} />
                <span className="text-fg-muted">{row.label}</span>
                <span className="ml-auto font-medium text-fg">{formatTokens(counts[row.key])}</span>
                <span className="w-10 text-right text-[0.6875rem] text-fg-faint">
                  {safeTotal > 0 ? `${Math.round((counts[row.key] / safeTotal) * 100)}%` : '0%'}
                </span>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </div>
  );
}
