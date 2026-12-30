import { Sparkles } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { Pill } from '@/shared/ui';
import type { DiceRollView } from '../lib/interactiveTypes';

export interface DiceRollCardProps {
  roll: DiceRollView;
  compact?: boolean;
  className?: string;
}

function hasD20(roll: DiceRollView): boolean {
  return /d20/i.test(roll.normalized) || roll.terms.some((term) => /d20/i.test(term.expression));
}

function resultTone(roll: DiceRollView): string {
  if (roll.is_critical_success) return 'bg-warning-soft text-warning';
  if (roll.is_critical_failure) return 'bg-danger-soft text-danger';
  if (roll.success === true) return 'bg-success-soft text-success';
  if (roll.success === false) return 'bg-danger-soft text-danger';
  return 'bg-surface-active text-fg-muted';
}

function resultPillText(roll: DiceRollView): string | null {
  const tier = roll.tier ?? (roll.success === true ? '成功' : roll.success === false ? '失败' : null);
  if (roll.target_under != null) {
    return tier ? `目标 ${roll.target_under} ${tier}` : `目标 ${roll.target_under}`;
  }
  if (roll.dc != null) {
    return tier ? `DC ${roll.dc} ${tier}` : `DC ${roll.dc}`;
  }
  return tier;
}

/** Tactile TRPG / D&D / COC dice roll card with kept/dropped dice chips. */
export function DiceRollCard({ roll, compact = false, className }: DiceRollCardProps) {
  const crit = roll.is_critical_success;
  const fumble = roll.is_critical_failure;
  const d20 = hasD20(roll);
  const title = roll.label?.trim() || roll.formula || roll.normalized;
  const pillText = resultPillText(roll);

  return (
    <article
      data-testid="dice-roll-card"
      data-critical={crit ? 'success' : fumble ? 'fumble' : undefined}
      aria-label={title}
      className={cn(
        'glass relative overflow-hidden rounded-2xl bg-gradient-to-br from-white/[0.07] via-white/[0.02] to-accent/10 backdrop-blur-md',
        compact ? 'p-2.5' : 'p-3.5',
        crit && 'border-warning/50 shadow-[0_0_28px_rgba(255,182,72,0.28)]',
        fumble && 'border-danger/50 shadow-[0_0_28px_rgba(255,92,122,0.25)]',
        className,
      )}
    >
      <header className="flex flex-wrap items-center gap-1.5">
        <span aria-hidden="true" className="text-base leading-none">
          🎲
        </span>
        <h3 className="min-w-0 flex-1 truncate text-sm font-semibold text-fg">{title}</h3>
        <span className="rounded-md border border-line bg-input px-1.5 py-0.5 font-mono text-[0.6875rem] text-fg-muted">
          {roll.normalized}
        </span>
        {roll.secret ? (
          <Pill size="xs" tone="neutral">
            秘密
          </Pill>
        ) : null}
        {crit ? (
          <span
            data-crit="success"
            className="inline-flex items-center gap-1 rounded-full bg-warning-soft px-2 py-0.5 text-xs font-semibold text-warning ring-1 ring-warning/50"
          >
            <Sparkles size={12} aria-hidden="true" />
            <span>大成功</span>
            {d20 ? <span className="font-mono text-[0.6875rem]">NAT 20</span> : null}
          </span>
        ) : null}
        {fumble ? (
          <span
            data-crit="fumble"
            className="inline-flex items-center gap-1 rounded-full bg-danger-soft px-2 py-0.5 text-xs font-semibold text-danger ring-1 ring-danger/50"
          >
            <span>大失败</span>
            {d20 ? <span className="font-mono text-[0.6875rem]">NAT 1</span> : null}
          </span>
        ) : null}
      </header>

      <div className="mt-2.5 flex flex-wrap items-center gap-1.5" aria-label="骰子明细">
        {roll.terms.map((term, termIndex) => {
          if (term.kind !== 'dice') {
            return (
              <span
                key={`const-${termIndex}`}
                className={cn(
                  'rounded-lg border border-line bg-surface px-2 py-0.5 font-mono text-xs',
                  term.negative ? 'text-danger' : 'text-fg-muted',
                )}
              >
                {term.negative ? '-' : '+'}
                {term.expression}
              </span>
            );
          }
          const kept = new Set(term.kept_indices);
          return (
            <div
              key={`dice-${termIndex}`}
              className="flex flex-wrap items-center gap-1 rounded-xl border border-line/80 bg-input px-1.5 py-1"
            >
              <span className="px-1 font-mono text-[0.6875rem] text-fg-faint">
                {term.negative ? '-' : ''}
                {term.expression}
              </span>
              {term.rolls.map((value, dieIndex) => {
                const isKept = kept.size === 0 || kept.has(dieIndex);
                return (
                  <span
                    key={`${termIndex}-${dieIndex}`}
                    data-kept={isKept ? 'true' : 'false'}
                    title={isKept ? '保留' : '已弃'}
                    className={cn(
                      'inline-flex min-w-7 items-center justify-center rounded-lg border px-1.5 py-0.5 font-mono text-xs tabular-nums',
                      isKept
                        ? 'border-accent/50 bg-accent-soft font-semibold text-fg shadow-[0_0_12px_rgba(124,92,255,0.25)]'
                        : 'border-transparent bg-surface text-fg-faint line-through opacity-70',
                    )}
                  >
                    [{value}]
                  </span>
                );
              })}
            </div>
          );
        })}
      </div>

      <div className="mt-3 flex flex-wrap items-end justify-between gap-2">
        <div className="flex items-baseline gap-2">
          <span className="text-[0.6875rem] text-fg-faint">合计</span>
          <span
            className={cn(
              'font-mono leading-none font-bold tabular-nums',
              compact ? 'text-2xl' : 'text-4xl',
              crit ? 'text-warning' : fumble ? 'text-danger' : 'text-fg',
            )}
          >
            {roll.total}
          </span>
        </div>
        {pillText ? (
          <span
            className={cn(
              'inline-flex items-center rounded-full px-2.5 py-1 text-xs font-semibold',
              resultTone(roll),
            )}
          >
            {pillText}
          </span>
        ) : null}
      </div>

      {roll.summary ? (
        <p className="mt-2 text-xs leading-relaxed text-fg-muted">{roll.summary}</p>
      ) : null}
    </article>
  );
}
