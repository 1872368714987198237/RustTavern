import { GlassCard, Pill } from '@/shared/ui';
import {
  activeConnectionKey,
  formatRatio,
  type CalibrationEntry,
  type ConnectionSnapshot,
} from '../types';

export interface CalibrationCardProps {
  entries: CalibrationEntry[];
  snapshot: ConnectionSnapshot;
}

/** Shows the active connection's token calibration ratio stored under `xTauritavern.tokenCalibration`. */
export function CalibrationCard({ entries, snapshot }: CalibrationCardProps) {
  const activeEntry = entries.find((entry) => entry.active);
  const others = entries.filter((entry) => !entry.active);

  return (
    <GlassCard className="space-y-3 p-4" aria-label="Token 校准">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="text-sm font-semibold text-fg">Token 校准</h2>
          <p className="mt-0.5 text-xs text-fg-muted">
            来自 <code className="font-mono">xTauritavern.tokenCalibration</code>；按连接记录 API 实际 token ÷ 估算值。
          </p>
        </div>
        {activeEntry ? (
          <Pill tone="accent" size="sm">
            {formatRatio(activeEntry.ratio)} · {activeEntry.samples} 次采样
          </Pill>
        ) : (
          <Pill tone="neutral" size="sm">
            暂无校准
          </Pill>
        )}
      </div>
      {activeEntry ? (
        <p className="text-xs text-fg-muted">
          当前连接：<code className="font-mono break-all text-fg">{activeEntry.key}</code>
        </p>
      ) : (
        <p className="text-xs text-fg-muted">
          当前连接 <code className="font-mono break-all">{activeConnectionKey(snapshot)}</code> 还没有校准数据。
        </p>
      )}
      {others.length > 0 ? (
        <ul className="space-y-1 border-t border-line pt-2 text-xs text-fg-muted">
          {others.map((entry) => (
            <li key={entry.key} className="flex flex-wrap justify-between gap-2">
              <span className="min-w-0 truncate font-mono">{entry.key}</span>
              <span>
                {formatRatio(entry.ratio)} · {entry.samples} 次
              </span>
            </li>
          ))}
        </ul>
      ) : null}
    </GlassCard>
  );
}
