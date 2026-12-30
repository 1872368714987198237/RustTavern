import { Pill } from '@/shared/ui';
import type { PillTone } from '@/shared/ui';
import { summarizeRun, type RunTone, type ScriptRun } from '../types';

const TONE: Record<RunTone, PillTone> = {
  success: 'success',
  neutral: 'neutral',
  warning: 'warning',
  danger: 'danger',
};

export function RegexRuns({ runs }: { runs: ScriptRun[] }) {
  if (runs.length === 0) {
    return <p className="text-xs text-fg-muted">这次请求没有适用的规则。</p>;
  }
  return (
    <ul
      aria-label="规则运行结果"
      className="divide-y divide-line overflow-hidden rounded-xl border border-line bg-surface"
    >
      {runs.map((run, index) => {
        const summary = summarizeRun(run);
        return (
          <li key={`${run.id ?? run.name}-${index}`} className="flex flex-wrap items-center gap-2 px-3 py-2 text-xs">
            <span className="min-w-0 flex-1 truncate font-medium text-fg">
              {run.name || `规则 #${index + 1}`}
            </span>
            <Pill tone={TONE[summary.tone]} size="xs">
              {summary.label}
            </Pill>
            {summary.detail ? <span className="w-full text-fg-muted">{summary.detail}</span> : null}
          </li>
        );
      })}
    </ul>
  );
}
