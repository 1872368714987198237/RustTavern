import { useState } from 'react';
import { ChevronDown, ChevronUp, Wrench } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { Spinner } from '@/shared/ui';
import { isRecord, type DiceRollView, type ToolRunView } from '../lib/interactiveTypes';
import { DiceRollCard } from './DiceRollCard';
import { JsonTree } from './JsonTree';
import { CalcRunCard, RecallRunCard, StateRunCard } from './ToolRunSpecialCards';
import { OriginBadge, parseArgs, RunHeader, StatusBadge, truncate } from './ToolRunParts';

export interface ToolRunCardProps {
  run: ToolRunView;
  defaultOpen?: boolean;
  className?: string;
}

export function isDiceRollData(data: unknown): data is DiceRollView {
  return (
    isRecord(data) &&
    Array.isArray(data.terms) &&
    typeof data.total === 'number' &&
    typeof data.formula === 'string'
  );
}

function PendingRunCard({ run, className }: { run: ToolRunView; className?: string }) {
  return (
    <article
      data-testid="tool-run-card"
      data-pending="true"
      aria-label={`工具 ${run.name}`}
      aria-busy="true"
      className={cn('glass rounded-2xl px-3 py-2.5', className)}
    >
      <RunHeader
        run={run}
        status={
          <span className="inline-flex items-center gap-1.5 text-xs text-accent-hover">
            <Spinner className="size-3.5" />
            运行中…
          </span>
        }
      />
      {run.arguments ? (
        <p className="mt-1.5 truncate font-mono text-[0.6875rem] text-fg-faint">
          {truncate(run.arguments, 120)}
        </p>
      ) : null}
    </article>
  );
}

function GenericRunCard({
  run,
  defaultOpen,
  className,
}: {
  run: ToolRunView;
  defaultOpen: boolean;
  className?: string;
}) {
  const [open, setOpen] = useState(defaultOpen);
  const args = parseArgs(run.arguments);
  const content = run.content.trim();

  return (
    <article
      data-testid="tool-run-card"
      data-card-kind={run.card_kind ?? 'custom'}
      aria-label={`工具 ${run.name}`}
      className={cn('glass rounded-2xl px-3 py-2.5', className)}
    >
      <button
        type="button"
        aria-expanded={open}
        aria-label={`${open ? '收起' : '展开'} ${run.name} 详情`}
        onClick={() => setOpen((current) => !current)}
        className="flex w-full min-w-0 items-center gap-2 text-left"
      >
        <Wrench size={14} className="shrink-0 text-accent-hover" aria-hidden="true" />
        <span className="min-w-0 flex-1 truncate font-mono text-xs font-semibold text-fg">{run.name}</span>
        <OriginBadge delegated={run.delegated} />
        <StatusBadge ok={run.ok} />
        {open ? (
          <ChevronUp size={14} className="shrink-0 text-fg-faint" aria-hidden="true" />
        ) : (
          <ChevronDown size={14} className="shrink-0 text-fg-faint" aria-hidden="true" />
        )}
      </button>
      {content ? (
        <p
          className={cn(
            'mt-1.5 text-xs leading-relaxed break-words whitespace-pre-wrap',
            run.ok ? 'text-fg-muted' : 'text-danger',
            open ? 'max-h-72 overflow-y-auto' : 'line-clamp-2',
          )}
        >
          {open ? content : truncate(content)}
        </p>
      ) : null}
      {open ? (
        <div className="mt-2 space-y-2 border-t border-line pt-2">
          <section>
            <h4 className="mb-1 text-[0.6875rem] font-medium text-fg-faint">参数</h4>
            {args ? (
              <div className="max-h-40 overflow-y-auto rounded-xl border border-line bg-black/25 p-2">
                <JsonTree value={args} defaultOpen />
              </div>
            ) : (
              <pre className="max-h-40 overflow-auto rounded-xl border border-line bg-black/25 p-2 font-mono text-[0.6875rem] text-fg-muted">
                {run.arguments || '{}'}
              </pre>
            )}
          </section>
          {run.data !== null && run.data !== undefined ? (
            <section>
              <h4 className="mb-1 text-[0.6875rem] font-medium text-fg-faint">返回数据</h4>
              <div className="max-h-48 overflow-y-auto rounded-xl border border-line bg-black/25 p-2">
                <JsonTree value={run.data} defaultOpen />
              </div>
            </section>
          ) : null}
        </div>
      ) : null}
    </article>
  );
}

/** Inline Pi-style collapsible tool call / result card. */
export function ToolRunCard({ run, defaultOpen = false, className }: ToolRunCardProps) {
  if (run.pending) return <PendingRunCard run={run} className={className} />;
  if (run.card_kind === 'dice' && isDiceRollData(run.data)) {
    return <DiceRollCard roll={run.data} className={className} />;
  }
  if (run.card_kind === 'state') return <StateRunCard run={run} className={className} />;
  if (run.card_kind === 'recall') return <RecallRunCard run={run} className={className} />;
  if (run.card_kind === 'calc') return <CalcRunCard run={run} className={className} />;
  return <GenericRunCard run={run} defaultOpen={defaultOpen} className={className} />;
}
