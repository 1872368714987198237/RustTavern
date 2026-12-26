import { cn } from '@/shared/lib/cn';
import { Button, Pill } from '@/shared/ui';
import type { ReactionMode, WidgetEventView } from '../lib/interactiveTypes';

export interface WidgetEventQueueBarProps {
  events: readonly WidgetEventView[];
  mode: ReactionMode;
  onTriggerReaction: () => void;
  onClearEvents: () => void;
  onChangeMode: (mode: ReactionMode) => void;
  busy?: boolean;
  className?: string;
}

const MODES: readonly { value: ReactionMode; label: string }[] = [
  { value: 'queue', label: '队列回应' },
  { value: 'auto', label: '自动接话' },
  { value: 'silent', label: '静默' },
];

function eventIcon(item: WidgetEventView): string {
  const text = `${item.source} ${item.event} ${item.summary}`.toLowerCase();
  if (/blackjack|21点|poker|牌|筹码|荷官/.test(text)) return '🃏';
  if (/dice|骰|roll/.test(text)) return '🎲';
  return '⚡';
}

/** Compact glass bar above the composer for pending widget events and reaction mode. */
export function WidgetEventQueueBar({
  events,
  mode,
  onTriggerReaction,
  onClearEvents,
  onChangeMode,
  busy = false,
  className,
}: WidgetEventQueueBarProps) {
  const pending = events.filter((item) => !item.consumed);
  if (pending.length === 0 && mode === 'queue') return null;
  const modeLabel = MODES.find((item) => item.value === mode)?.label ?? mode;

  return (
    <section
      aria-label="待回应互动事件"
      className={cn('glass-strong flex flex-col gap-2 rounded-2xl px-3 py-2 shadow-float', className)}
    >
      <div className="flex flex-wrap items-center gap-2">
        {pending.length > 0 ? (
          <div className="flex min-w-0 flex-1 items-center gap-1.5">
            <div className="flex min-w-0 items-center gap-1.5 overflow-x-auto pb-0.5">
              {pending.map((item) => (
                <span
                  key={item.id}
                  title={`${item.source}/${item.event}`}
                  className="inline-flex shrink-0 items-center rounded-full border border-line bg-white/5 px-2.5 py-1 text-xs text-fg"
                >
                  {eventIcon(item)} {item.summary.trim() || item.event}
                </span>
              ))}
            </div>
            {pending.length > 1 ? (
              <Pill size="xs" tone="accent" className="shrink-0">
                {pending.length} 条
              </Pill>
            ) : null}
          </div>
        ) : (
          <p className="min-w-0 flex-1 text-xs text-fg-muted">当前回应模式：{modeLabel}</p>
        )}
        {pending.length > 0 ? (
          <div className="flex shrink-0 items-center gap-1.5">
            <Button size="sm" onClick={onTriggerReaction} disabled={busy} pending={busy}>
              让 TA 回应
            </Button>
            <Button size="sm" variant="ghost" onClick={onClearEvents} disabled={busy}>
              清空
            </Button>
          </div>
        ) : null}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-[0.6875rem] text-fg-faint">回应模式</span>
        <div
          role="group"
          aria-label="回应模式"
          className="inline-flex rounded-full border border-line bg-black/25 p-0.5"
        >
          {MODES.map((item) => (
            <button
              key={item.value}
              type="button"
              aria-pressed={mode === item.value}
              onClick={() => onChangeMode(item.value)}
              className={cn(
                'rounded-full px-2.5 py-1 text-[0.6875rem] font-medium transition-colors duration-150',
                mode === item.value
                  ? 'bg-accent text-white shadow-glow'
                  : 'text-fg-muted hover:text-fg',
              )}
            >
              {item.label}
            </button>
          ))}
        </div>
      </div>
    </section>
  );
}
