import { cn } from '@/shared/lib/cn';

export interface ReasoningPanelProps {
  reasoning: string;
  open?: boolean;
  className?: string;
}

/** Collapsible reasoning (`message.extra.reasoning`) panel above assistant messages. */
export function ReasoningPanel({ reasoning, open = false, className }: ReasoningPanelProps) {
  return (
    <details
      className={cn(
        'rounded-xl border border-line bg-white/4 px-2.5 py-1.5 text-xs',
        className,
      )}
      open={open}
    >
      <summary className="cursor-pointer list-none font-medium text-fg-muted select-none">
        思考过程
      </summary>
      <div className="mt-1.5 max-h-48 overflow-y-auto whitespace-pre-wrap text-fg-muted">
        {reasoning}
      </div>
    </details>
  );
}
