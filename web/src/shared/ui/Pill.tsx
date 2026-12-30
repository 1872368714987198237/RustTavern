import type { ReactNode } from 'react';
import { cn } from '@/shared/lib/cn';

export type PillTone = 'neutral' | 'accent' | 'rose' | 'success' | 'warning' | 'danger';
export type PillSize = 'xs' | 'sm';

const TONE: Record<PillTone, string> = {
  neutral: 'bg-surface text-fg-muted border border-line',
  accent: 'bg-accent-soft text-accent-hover border border-accent/20',
  rose: 'bg-rose-soft text-rose border border-rose/20',
  success: 'bg-success-soft text-success border border-success/20',
  warning: 'bg-warning-soft text-warning border border-warning/20',
  danger: 'bg-danger-soft text-danger border border-danger/20',
};

const SIZE: Record<PillSize, string> = {
  xs: 'h-5 px-2 text-[0.6875rem]',
  sm: 'h-6 px-2.5 text-xs',
};

export interface PillProps {
  tone?: PillTone;
  size?: PillSize;
  /** Leading status dot (Tavo's “Ready” pill). */
  dot?: boolean;
  className?: string;
  children: ReactNode;
}

export function Pill({ tone = 'neutral', size = 'sm', dot = false, className, children }: PillProps) {
  return (
    <span className={cn('inline-flex shrink-0 items-center gap-1.5 rounded-full font-medium whitespace-nowrap', TONE[tone], SIZE[size], className)}>
      {dot ? (
        <span aria-hidden="true" className="size-1.5 rounded-full bg-current shadow-[0_0_6px_currentColor]" />
      ) : null}
      {children}
    </span>
  );
}
