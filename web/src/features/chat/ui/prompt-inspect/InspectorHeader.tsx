import { Search } from 'lucide-react';
import { Pill } from '@/shared/ui/Pill';

export interface InspectorHeaderProps {
  totalTokens: number;
  budgetLeft: number;
  maxContext: number;
  progress: number;
  counting: string;
  calibration: { ratio: number; samples: number };
  query: string;
  onQuery: (value: string) => void;
}

/** Token summary, context progress bar and the search box shared by every tab. */
export function InspectorHeader({
  totalTokens,
  budgetLeft,
  maxContext,
  progress,
  counting,
  calibration,
  query,
  onQuery,
}: InspectorHeaderProps) {
  const percent = Math.round(progress * 100);
  const calibrated = calibration.samples > 0 && Math.abs(calibration.ratio - 1) > 0.001;
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-1.5">
        <Pill tone="accent">{totalTokens} tokens</Pill>
        <Pill>预算剩余 {budgetLeft}</Pill>
        <Pill tone={counting === 'tokenizer' ? 'success' : 'warning'}>
          {counting === 'tokenizer' ? '精确计数：tokenizer' : '估算：estimate'}
        </Pill>
        <Pill tone={calibrated ? 'warning' : 'neutral'}>校准 ×{calibration.ratio.toFixed(2)}（{calibration.samples} 次）</Pill>
      </div>
      {maxContext > 0 ? (
        <div
          role="progressbar"
          aria-label="上下文用量"
          aria-valuemin={0}
          aria-valuemax={maxContext}
          aria-valuenow={totalTokens}
          className="h-2 w-full overflow-hidden rounded-full bg-white/8"
        >
          <div
            className={progress > 0.9 ? 'h-full bg-danger' : progress > 0.7 ? 'h-full bg-warning' : 'h-full bg-success'}
            style={{ width: `${percent}%` }}
          />
        </div>
      ) : null}
      {maxContext > 0 ? (
        <p className="text-xs tabular-nums text-fg-faint">
          {totalTokens} / {maxContext} tokens（{percent}%）
        </p>
      ) : null}
      <label className="relative block">
        <Search size={15} className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-fg-faint" aria-hidden="true" />
        <input
          type="search"
          aria-label="搜索检查器"
          placeholder="搜索消息、条目、世界书、宏或正则…"
          value={query}
          onChange={(event) => onQuery(event.target.value)}
          className="h-9 w-full rounded-full border border-line bg-white/5 pr-3 pl-9 text-sm text-fg outline-none placeholder:text-fg-faint focus:border-accent/60"
        />
      </label>
    </div>
  );
}
