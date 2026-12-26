import type { EntryPosition } from '@/generated/EntryPosition';
import { cn } from '@/shared/lib/cn';
import { Pill } from '@/shared/ui/Pill';
import { contentPreview } from '../../model/presetEntry';
import type { WorldInfoEntryReport } from '../../types';

const POSITION_LABELS: Record<EntryPosition, string> = {
  before: '角色定义之前',
  after: '角色定义之后',
  author_note_top: '作者注之前',
  author_note_bottom: '作者注之后',
  at_depth: '深度注入',
  example_messages_top: '示例消息之前',
  example_messages_bottom: '示例消息之后',
  outlet: '指定出口',
};

function placement(report: WorldInfoEntryReport): string {
  const label = POSITION_LABELS[report.position];
  return report.position === 'at_depth' ? `${label} @D${report.depth}` : label;
}

const CHIP = 'rounded-full px-2 py-0.5';

function EntryRow({ report }: { report: WorldInfoEntryReport }) {
  return (
    <li className={cn('rounded-2xl border border-line bg-white/3 p-3', !report.activated && 'border-dashed')}>
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
        <span className="min-w-0 truncate text-sm font-medium text-fg">{report.comment === '' ? report.world : report.comment}</span>
        <span className="truncate text-xs text-fg-faint">{report.world}</span>
        <span className="ml-auto text-xs tabular-nums text-fg-muted">~{report.tokens} tok</span>
      </div>
      <div className="mt-1.5 flex flex-wrap items-center gap-1.5 text-xs text-fg-muted">
        {report.matchedKeys.map((key) => (
          <mark key={key} className={cn(CHIP, 'bg-success-soft text-success')}>
            {key}
          </mark>
        ))}
        <span>{placement(report)}</span>
        {report.constant ? <span className={cn(CHIP, 'bg-accent-soft text-accent-hover')}>常驻</span> : null}
        {!report.activated && report.skipReason !== null ? (
          <span className="text-fg-faint">跳过：{report.skipReason}</span>
        ) : null}
      </div>
      <p className="mt-2 line-clamp-2 text-xs text-fg-faint">{contentPreview(report.content, 140)}</p>
    </li>
  );
}

function ReportGroup({ title, reports }: { title: string; reports: WorldInfoEntryReport[] }) {
  return (
    <div className="space-y-2">
      <h4 className="flex items-center gap-2 text-sm font-semibold text-fg">
        {title}
        <Pill size="xs" tone={reports.length > 0 ? 'neutral' : undefined}>
          {reports.length} 条
        </Pill>
      </h4>
      {reports.length === 0 ? (
        <p className="px-2 text-xs text-fg-faint">没有{title}的条目。</p>
      ) : (
        <ul className="space-y-2">
          {reports.map((report) => (
            <EntryRow key={`${report.world}:${report.uid}`} report={report} />
          ))}
        </ul>
      )}
    </div>
  );
}

/** Activated entries first, then the ones the scan passed over, each with its reason. */
export function WorldInfoReportList({ reports }: { reports: WorldInfoEntryReport[] }) {
  return (
    <div className="space-y-4">
      <ReportGroup title="已激活" reports={reports.filter((report) => report.activated)} />
      <ReportGroup title="未激活" reports={reports.filter((report) => !report.activated)} />
    </div>
  );
}
