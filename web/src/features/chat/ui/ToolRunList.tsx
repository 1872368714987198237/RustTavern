import { cn } from '@/shared/lib/cn';
import type { ToolRunView } from '../lib/interactiveTypes';
import { ToolRunCard } from './ToolRunCard';

export interface ToolRunListProps {
  runs: readonly ToolRunView[];
  className?: string;
}

/** Stack of inline tool-call cards for live streaming runs or persisted replies. */
export function ToolRunList({ runs, className }: ToolRunListProps) {
  if (runs.length === 0) return null;
  return (
    <div data-testid="tool-run-list" className={cn('flex flex-col gap-2', className)}>
      {runs.map((run, index) => (
        <ToolRunCard key={`${run.call_id}-${index}`} run={run} />
      ))}
    </div>
  );
}
