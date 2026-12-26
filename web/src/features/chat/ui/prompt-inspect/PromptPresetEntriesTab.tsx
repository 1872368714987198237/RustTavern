import type { InspectorEntry } from '../../model/promptInspect';
import { EntryList } from './EntryList';

/** Every entry of the preset, in order: activated, or why not. */
export function PromptPresetEntriesTab({ entries, query }: { entries: readonly InspectorEntry[]; query: string }) {
  return <EntryList label="预设条目" entries={entries} query={query} renderTitle={(entry) => entry.name} />;
}
