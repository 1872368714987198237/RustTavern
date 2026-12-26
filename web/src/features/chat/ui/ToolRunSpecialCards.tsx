import { cn } from '@/shared/lib/cn';
import { Pill } from '@/shared/ui';
import { isRecord, type ToolRunView } from '../lib/interactiveTypes';
import { JsonTree } from './JsonTree';
import { parseArgs, RunHeader, StatusBadge, truncate } from './ToolRunParts';

export function StateRunCard({ run, className }: { run: ToolRunView; className?: string }) {
  const data = isRecord(run.data) ? run.data : null;
  const args = parseArgs(run.arguments);
  const patch = isRecord(args?.patch) ? args.patch : null;
  const reason = typeof args?.reason === 'string' && args.reason.trim() ? args.reason.trim() : null;
  const version = typeof data?.version === 'number' ? data.version : null;
  return (
    <article
      data-testid="tool-run-card"
      data-card-kind="state"
      aria-label={`工具 ${run.name}`}
      className={cn('glass rounded-2xl px-3 py-2.5', className)}
    >
      <RunHeader run={run} status={<StatusBadge ok={run.ok} />} />
      <div className="mt-2 flex flex-wrap items-center gap-1.5">
        {version != null ? (
          <Pill size="xs" tone="accent">
            v{version}
          </Pill>
        ) : null}
        {reason ? <Pill size="xs">{reason}</Pill> : null}
        {patch ? (
          <span className="min-w-0 truncate font-mono text-[0.6875rem] text-fg-muted">
            补丁 {truncate(JSON.stringify(patch), 96)}
          </span>
        ) : null}
      </div>
      {!run.ok ? (
        <p className="mt-1.5 text-xs text-danger">{run.content || '状态工具调用失败'}</p>
      ) : null}
      <details className="mt-2">
        <summary className="cursor-pointer text-xs text-fg-muted select-none">查看 JSON</summary>
        <div className="mt-1.5 max-h-56 overflow-y-auto rounded-xl border border-line bg-black/25 p-2">
          <JsonTree value={data?.state ?? run.data} defaultOpen />
        </div>
      </details>
    </article>
  );
}

interface RecallHit {
  index: number;
  author: string;
  excerpt: string;
}

function recallHits(data: unknown): RecallHit[] {
  if (!Array.isArray(data)) return [];
  return data.flatMap((item, position) => {
    if (!isRecord(item)) return [];
    return [
      {
        index: typeof item.index === 'number' ? item.index : position,
        author: typeof item.author === 'string' ? item.author : '',
        excerpt: typeof item.excerpt === 'string' ? item.excerpt : '',
      },
    ];
  });
}

export function RecallRunCard({ run, className }: { run: ToolRunView; className?: string }) {
  const hits = recallHits(run.data);
  return (
    <article
      data-testid="tool-run-card"
      data-card-kind="recall"
      aria-label={`工具 ${run.name}`}
      className={cn('glass rounded-2xl px-3 py-2.5', className)}
    >
      <RunHeader run={run} status={<StatusBadge ok={run.ok} />} />
      {hits.length === 0 ? (
        <p className="mt-1.5 text-xs text-fg-muted">{run.content || '未找到匹配的历史消息。'}</p>
      ) : (
        <ul className="mt-2 space-y-1.5">
          {hits.map((hit) => (
            <li key={hit.index} className="rounded-xl border border-line bg-black/25 px-2.5 py-1.5">
              <div className="flex items-center gap-1.5">
                <Pill size="xs" tone="accent">
                  楼层 #{hit.index + 1}
                </Pill>
                {hit.author ? (
                  <span className="truncate text-[0.6875rem] text-fg-faint">{hit.author}</span>
                ) : null}
              </div>
              <p className="mt-1 text-xs leading-relaxed text-fg-muted">{hit.excerpt || '（无摘录）'}</p>
            </li>
          ))}
        </ul>
      )}
    </article>
  );
}

export function CalcRunCard({ run, className }: { run: ToolRunView; className?: string }) {
  const data = isRecord(run.data) ? run.data : null;
  const args = parseArgs(run.arguments);
  const expression =
    typeof data?.expression === 'string'
      ? data.expression
      : typeof args?.expression === 'string'
        ? args.expression
        : run.arguments;
  const result = run.ok && typeof data?.value === 'number' ? String(data.value) : run.content || '计算失败';
  return (
    <article
      data-testid="tool-run-card"
      data-card-kind="calc"
      aria-label={`工具 ${run.name}`}
      className={cn('glass rounded-2xl px-3 py-2.5', className)}
    >
      <RunHeader run={run} status={<StatusBadge ok={run.ok} />} />
      <div className="mt-2 flex flex-wrap items-center gap-2">
        <code className="rounded-lg border border-line bg-black/25 px-2 py-1 font-mono text-xs text-fg-muted">
          {expression}
        </code>
        <span className="text-fg-faint">=</span>
        <span
          className={cn(
            'rounded-lg px-2.5 py-1 font-mono text-sm font-semibold',
            run.ok ? 'bg-accent-soft text-accent-hover' : 'bg-danger-soft text-danger',
          )}
        >
          {result}
        </span>
      </div>
    </article>
  );
}
