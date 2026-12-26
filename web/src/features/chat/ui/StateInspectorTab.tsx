import { useState } from 'react';
import { History, RotateCcw } from 'lucide-react';
import { Button, Pill } from '@/shared/ui';
import { isRecord, type InteractiveStateView, type StateSnapshotView } from '../lib/interactiveTypes';

export interface StateInspectorTabProps {
  state: InteractiveStateView;
  onApplyPatch: (patch: Record<string, unknown>) => Promise<void> | void;
  onRollback: (version: number) => Promise<void> | void;
}

function formatValue(value: unknown): string {
  if (typeof value === 'string') return value;
  return JSON.stringify(value) ?? String(value);
}

function KeyValueGrid({ state }: { state: Record<string, unknown> }) {
  const entries = Object.entries(state);
  if (entries.length === 0) {
    return (
      <p className="rounded-xl border border-dashed border-line px-3 py-6 text-center text-xs text-fg-faint">
        当前状态为空。
      </p>
    );
  }
  return (
    <dl className="grid gap-2 sm:grid-cols-2">
      {entries.map(([key, value]) => (
        <div key={key} className="min-w-0 rounded-xl border border-line bg-white/4 px-3 py-2">
          <dt className="truncate font-mono text-[0.6875rem] text-accent-hover">{key}</dt>
          <dd className="mt-1 font-mono text-xs break-words text-fg">{formatValue(value)}</dd>
        </div>
      ))}
    </dl>
  );
}

function PatchEditor({ onApplyPatch }: Pick<StateInspectorTabProps, 'onApplyPatch'>) {
  const [draft, setDraft] = useState('{}');
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);

  async function apply() {
    let parsed: unknown;
    try {
      parsed = JSON.parse(draft);
    } catch {
      setError('请输入合法的 JSON 对象');
      return;
    }
    if (!isRecord(parsed)) {
      setError('状态补丁必须是 JSON 对象');
      return;
    }
    setPending(true);
    setError(null);
    try {
      await onApplyPatch(parsed);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : '应用变更失败');
    } finally {
      setPending(false);
    }
  }

  return (
    <section aria-label="状态补丁" className="space-y-2">
      <div>
        <h3 className="text-xs font-semibold text-fg">JSON 补丁</h3>
        <p className="mt-0.5 text-[0.6875rem] text-fg-faint">
          按 RFC 7396 合并：对象递归合并，<code className="font-mono">null</code> 删除键。
        </p>
      </div>
      <textarea
        aria-label="状态 JSON 补丁"
        value={draft}
        onChange={(event) => setDraft(event.target.value)}
        rows={5}
        spellCheck={false}
        className="w-full resize-y rounded-xl border border-line bg-black/30 p-2.5 font-mono text-xs leading-relaxed text-fg outline-none placeholder:text-fg-faint focus:border-accent"
      />
      {error ? (
        <p role="alert" className="text-xs text-danger">
          {error}
        </p>
      ) : null}
      <Button size="sm" pending={pending} onClick={() => void apply()} className="w-full">
        应用变更
      </Button>
    </section>
  );
}

function HistoryList({
  history,
  onRollback,
}: {
  history: readonly StateSnapshotView[];
  onRollback: StateInspectorTabProps['onRollback'];
}) {
  const [pendingVersion, setPendingVersion] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const ordered = [...history].reverse();

  async function rollback(version: number) {
    setPendingVersion(version);
    setError(null);
    try {
      await onRollback(version);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : '回滚失败');
    } finally {
      setPendingVersion(null);
    }
  }

  return (
    <section aria-label="版本历史" className="space-y-2">
      <div className="flex items-center gap-1.5">
        <History size={14} className="text-fg-muted" aria-hidden="true" />
        <h3 className="text-xs font-semibold text-fg">版本历史</h3>
        <Pill size="xs">{history.length} 个快照</Pill>
      </div>
      {error ? (
        <p role="alert" className="text-xs text-danger">
          {error}
        </p>
      ) : null}
      {ordered.length === 0 ? (
        <p className="rounded-xl border border-dashed border-line px-3 py-4 text-center text-xs text-fg-faint">
          暂无历史版本。
        </p>
      ) : (
        <ol className="space-y-1.5">
          {ordered.map((snapshot) => {
            const busy = pendingVersion === snapshot.version;
            return (
              <li
                key={`${snapshot.version}-${snapshot.timestamp}`}
                className="flex min-w-0 items-center gap-2 rounded-xl border border-line bg-white/4 px-2.5 py-2"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Pill size="xs" tone="accent">
                      v{snapshot.version}
                    </Pill>
                    <span className="truncate text-xs text-fg">{snapshot.reason || '未命名变更'}</span>
                  </div>
                  <p className="mt-0.5 truncate text-[0.6875rem] text-fg-faint">
                    {snapshot.source || '未知来源'}
                    {snapshot.timestamp ? ` · ${snapshot.timestamp}` : ''}
                  </p>
                </div>
                <Button
                  size="sm"
                  variant="secondary"
                  pending={busy}
                  onClick={() => void rollback(snapshot.version)}
                >
                  <RotateCcw size={13} aria-hidden="true" />
                  回滚到此版本
                </Button>
              </li>
            );
          })}
        </ol>
      )}
    </section>
  );
}

/** 实时状态 tab: key-value state cards, JSON merge-patch editor and version rollback. */
export function StateInspectorTab({ state, onApplyPatch, onRollback }: StateInspectorTabProps) {
  return (
    <div className="space-y-4">
      <section aria-label="当前状态" className="space-y-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <h3 className="text-xs font-semibold text-fg">当前状态</h3>
          <Pill size="xs" tone="accent">
            v{state.version}
          </Pill>
          <span className="text-[0.6875rem] text-fg-faint">{Object.keys(state.state).length} 个字段</span>
        </div>
        <KeyValueGrid state={state.state} />
      </section>
      <PatchEditor onApplyPatch={onApplyPatch} />
      <HistoryList history={state.history} onRollback={onRollback} />
    </div>
  );
}
