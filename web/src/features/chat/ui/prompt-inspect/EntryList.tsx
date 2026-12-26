import type { ReactNode } from 'react';
import type { InspectorEntry } from '../../model/promptInspect';
import { matchesInspectorQuery } from '../../model/promptInspect';
import { SnippetBlock, StateBadge } from './InspectorBits';
import { InspectorPanel } from './InspectorTabs';

export interface EntryListProps<T extends InspectorEntry> {
  /** `aria-label` of the list. */
  label: string;
  entries: readonly T[];
  query: string;
  renderTitle: (entry: T) => ReactNode;
  badges?: (entry: T) => ReactNode;
}

/** Shared list of preset / world entries: state badge with reason, tokens, before → after. */
export function EntryList<T extends InspectorEntry>({ label, entries, query, renderTitle, badges }: EntryListProps<T>) {
  const activeCount = entries.filter((entry) => entry.active).length;
  const visible = entries.filter((entry) =>
    matchesInspectorQuery(query, entry.name, entry.identifier, entry.before, entry.after, entry.reason),
  );

  return (
    <InspectorPanel>
      <p className="text-xs text-fg-muted">
        {activeCount} 条已激活 · {entries.length - activeCount} 条未激活
      </p>
      {visible.length === 0 ? (
        <p className="px-2 py-8 text-center text-xs text-fg-muted">
          {entries.length === 0 ? '后端尚未返回条目明细。' : '没有匹配的条目。'}
        </p>
      ) : null}
      <ol className="flex flex-col gap-2" aria-label={label}>
        {visible.map((entry) => (
          <li key={`${entry.identifier}-${entry.name}`} className="rounded-2xl border border-line bg-white/3 p-3">
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="text-sm font-medium text-fg">{renderTitle(entry)}</span>
              <code className="max-w-40 truncate text-[0.6875rem] text-fg-faint">{entry.identifier}</code>
              {badges?.(entry)}
              <span className="ml-auto flex items-center gap-2">
                {entry.tokens > 0 ? <span className="text-[0.6875rem] tabular-nums text-fg-faint">{entry.tokens} tok</span> : null}
                <StateBadge active={entry.active} reason={entry.reason} />
              </span>
            </div>
            {entry.active ? (
              <div className="mt-2 flex flex-col gap-2 md:flex-row">
                {entry.before !== entry.after ? <SnippetBlock label="Before" value={entry.before} /> : null}
                <SnippetBlock label="After" value={entry.after} />
              </div>
            ) : null}
          </li>
        ))}
      </ol>
    </InspectorPanel>
  );
}
