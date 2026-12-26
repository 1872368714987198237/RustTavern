import { useState } from 'react';
import { Pill } from '@/shared/ui/Pill';
import type { InspectorWorldEntry } from '../../model/promptInspect';
import { EntryList } from './EntryList';
import { FilterChip, InspectorPanel } from './InspectorTabs';

export interface PromptWorldInfoTabProps {
  entries: readonly InspectorWorldEntry[];
  query: string;
}

type Group = 'active' | 'inactive';

/** All scanned worldbook entries, split into hits and misses with the exact reason. */
export function PromptWorldInfoTab({ entries, query }: PromptWorldInfoTabProps) {
  const [group, setGroup] = useState<Group>('active');
  const active = entries.filter((entry) => entry.active);
  const inactive = entries.filter((entry) => !entry.active);
  const shown = group === 'active' ? active : inactive;

  return (
    <div className="flex flex-col gap-2">
      <InspectorPanel>
        <div className="flex items-center gap-1.5" role="group" aria-label="世界书条目分组">
          <FilterChip active={group === 'active'} onClick={() => setGroup('active')}>已激活 {active.length}</FilterChip>
          <FilterChip active={group === 'inactive'} onClick={() => setGroup('inactive')}>未激活 {inactive.length}</FilterChip>
        </div>
        <EntryList
          label="世界书条目"
          entries={shown}
          query={query}
          renderTitle={(entry) => (
            <>
              <span className="text-xs text-fg-faint">{entry.book} · </span>
              {entry.title}
            </>
          )}
          badges={(entry) => (
            <>
              {entry.constant ? <Pill size="xs" tone="rose">constant</Pill> : null}
              {entry.position ? <Pill size="xs">{entry.position}</Pill> : null}
              {entry.keys.map((key) => (
                <Pill key={key} size="xs" tone="accent">
                  {key}
                </Pill>
              ))}
            </>
          )}
        />
      </InspectorPanel>
    </div>
  );
}
