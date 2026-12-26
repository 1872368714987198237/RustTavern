import { Pencil } from 'lucide-react';
import { Pill } from '@/shared/ui';
import type { PillTone } from '@/shared/ui';
import { cn } from '@/shared/lib/cn';
import {
  connectionStatus,
  endpointPreview,
  FORMAT_META,
  isActiveFormat,
  type ApiFormat,
  type ConnectionSnapshot,
  type ConnectionStatus,
} from '../types';

const STATUS_TONE: Record<ConnectionStatus, PillTone> = {
  ready: 'success',
  incomplete: 'warning',
  inactive: 'neutral',
};

const STATUS_LABEL: Record<ConnectionStatus, string> = {
  ready: '已连接',
  incomplete: '待配置',
  inactive: '未启用',
};

export interface ConnectionFormatCardProps {
  format: ApiFormat;
  snapshot: ConnectionSnapshot;
  onEdit: (format: ApiFormat) => void;
}

function FormatBadge({ format }: { format: ApiFormat }) {
  const meta = FORMAT_META[format];
  return (
    <span
      aria-hidden="true"
      className="grid size-10 shrink-0 place-items-center rounded-xl text-xs font-semibold text-white"
      style={{ backgroundColor: meta.accent }}
    >
      {meta.short}
    </span>
  );
}

/** Tavo-style connection card for one of the four locked Custom wire formats. */
export function ConnectionFormatCard({ format, snapshot, onEdit }: ConnectionFormatCardProps) {
  const meta = FORMAT_META[format];
  const status = connectionStatus(snapshot, format);
  const active = isActiveFormat(snapshot, format);
  const endpoint = endpointPreview(snapshot.customUrl.trim() || snapshot.reverseProxy.trim(), format);
  const model = snapshot.customModel.trim() || '未指定模型';

  return (
    <button
      type="button"
      onClick={() => onEdit(format)}
      aria-label={`编辑 ${meta.label} 连接`}
      className={cn(
        'flex w-full min-w-0 items-start gap-3 rounded-2xl border p-3 text-left transition-colors duration-150 hover:bg-white/6',
        active ? 'border-accent/60 bg-accent-soft/40' : 'border-line bg-white/3',
      )}
    >
      <FormatBadge format={format} />
      <span className="min-w-0 flex-1 space-y-1">
        <span className="flex flex-wrap items-center gap-2">
          <span className="text-sm font-medium text-fg">{meta.label}</span>
          {active ? (
            <Pill tone="accent" size="xs">
              当前使用
            </Pill>
          ) : null}
        </span>
        <span className="block truncate font-mono text-xs text-fg-muted">{endpoint}</span>
        <span className="block truncate text-xs text-fg-muted">模型：{model}</span>
      </span>
      <span className="flex shrink-0 flex-col items-end gap-2">
        <Pill tone={STATUS_TONE[status]} size="xs" dot>
          {STATUS_LABEL[status]}
        </Pill>
        <Pencil size={14} aria-hidden="true" className="text-fg-faint" />
      </span>
    </button>
  );
}
