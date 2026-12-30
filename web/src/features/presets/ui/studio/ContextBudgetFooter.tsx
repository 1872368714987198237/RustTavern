import { cn } from '@/shared/lib/cn';
import { Pill, type PillTone } from '@/shared/ui/Pill';
import { contextBudget, positiveInput, type BudgetTone } from '../../model/contextBudget';
import type { SamplingInputs } from '../../model/presetDefaults';
import type { PromptDraft } from '../../model/presetDraft';

export interface ContextBudgetFooterProps {
  prompts: readonly PromptDraft[];
  /** Live sampling inputs: `openai_max_context` and `openai_max_tokens` drive the budget. */
  sampling: SamplingInputs;
}

const READOUT: Record<BudgetTone, string> = { ok: 'text-success', warn: 'text-warning', danger: 'text-danger' };
const PILL: Record<BudgetTone, PillTone> = { ok: 'success', warn: 'warning', danger: 'danger' };
const SEGMENT = 'h-full transition-[width] duration-300 ease-out';

const formatCount = (value: number) => value.toLocaleString('en-US');
const share = (value: number, total: number) => `${total > 0 ? (value / total) * 100 : 0}%`;

/** Sticky bottom bar of the prompt order pane: what the preset and the reply leave to the chat history. */
export function ContextBudgetFooter({ prompts, sampling }: ContextBudgetFooterProps) {
  const budget = contextBudget(
    prompts,
    positiveInput(sampling.openai_max_context),
    positiveInput(sampling.openai_max_tokens),
  );
  // Segments are shares of the larger of the limit and what is taken, so an over-full bar stays readable.
  const scale = Math.max(budget.maxContext, budget.prompts + budget.reply);
  return (
    <div
      role="group"
      aria-label="上下文预算"
      className="sticky bottom-0 -mx-1 shrink-0 space-y-2 border-t border-line bg-canvas/95 px-1 pt-2 backdrop-blur-sm"
    >
      <div aria-hidden="true" className="flex h-1.5 gap-px overflow-hidden rounded-full bg-surface-active">
        <span
          className={cn(SEGMENT, budget.tone === 'danger' ? 'bg-danger' : 'bg-accent')}
          style={{ width: share(budget.prompts, scale) }}
        />
        <span className={cn(SEGMENT, 'bg-warning/70')} style={{ width: share(budget.reply, scale) }} />
        <span className={cn(SEGMENT, 'bg-success/45')} style={{ width: share(budget.history, scale) }} />
      </div>
      <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 text-xs text-fg-muted">
        <p>
          预设条目 ~{formatCount(budget.prompts)} tok · 回复预留 {formatCount(budget.reply)} tok · 对话历史可用{' '}
          <span className={cn('font-medium tabular-nums', READOUT[budget.tone])}>
            {formatCount(budget.history)} / {formatCount(budget.maxContext)}
          </span>{' '}
          tok
        </p>
        <Pill tone={PILL[budget.tone]} className="tabular-nums">
          {budget.overflow > 0 ? `超出 ${formatCount(budget.overflow)} tok` : `${Math.round(budget.used * 100)}%`}
        </Pill>
      </div>
    </div>
  );
}
