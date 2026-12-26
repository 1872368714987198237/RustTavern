import type { SamplingKey } from './presetDefaults';
import {
  addEntry,
  duplicateEntry,
  isDepthInjection,
  moveEntryTo,
  patchEntry,
  patchEntryField,
  removeEntry,
} from './presetEntry';
import {
  parseSamplingInputs,
  samplingInputs,
  serializePresetDraft,
  type ChatPresetDraft,
  type PromptDraft,
  type SamplingInputs,
} from './presetDraft';
import { parseExtras, readExtras } from './presetExtras';
import type { PresetData } from '../types';

export type EntryFilter = 'all' | 'enabled' | 'disabled' | 'depth';

export interface StudioState {
  draft: ChatPresetDraft;
  sampling: SamplingInputs;
  extras: Record<string, string>;
  selectedId: string | null;
  query: string;
  filter: EntryFilter;
  /** Phones show one pane at a time; ≥ md both are side by side. */
  pane: 'list' | 'editor';
}

/** Actions that change the preset document and therefore trigger the auto-save. */
export type StudioEdit =
  | { type: 'entry'; identifier: string; patch: Partial<PromptDraft> }
  | { type: 'field'; identifier: string; field: string; value: unknown }
  | { type: 'move'; identifier: string; to: number }
  | { type: 'duplicate'; identifier: string }
  | { type: 'remove'; identifier: string }
  | { type: 'add' }
  | { type: 'sampling'; key: SamplingKey; value: string }
  | { type: 'extra'; key: string; value: string };

/** Actions that only change what the studio shows. */
export type StudioView =
  | { type: 'select'; identifier: string }
  | { type: 'search'; value: string }
  | { type: 'filter'; value: EntryFilter }
  | { type: 'pane'; value: StudioState['pane'] };

export type StudioAction = StudioEdit | StudioView | { type: 'load'; draft: ChatPresetDraft };

export function initialStudioState(draft: ChatPresetDraft): StudioState {
  return {
    draft,
    sampling: samplingInputs(draft.sampling),
    extras: readExtras(draft.raw),
    selectedId: draft.prompts[0]?.identifier ?? null,
    query: '',
    filter: 'all',
    pane: 'list',
  };
}

export function studioReducer(state: StudioState, action: StudioAction): StudioState {
  switch (action.type) {
    case 'load':
      return { ...initialStudioState(action.draft), pane: state.pane };
    case 'select':
      return { ...state, selectedId: action.identifier, pane: 'editor' };
    case 'search':
      return { ...state, query: action.value };
    case 'filter':
      return { ...state, filter: action.value };
    case 'pane':
      return { ...state, pane: action.value };
    case 'entry':
      return { ...state, draft: patchEntry(state.draft, action.identifier, action.patch) };
    case 'field':
      return { ...state, draft: patchEntryField(state.draft, action.identifier, action.field, action.value) };
    case 'move':
      return { ...state, draft: moveEntryTo(state.draft, action.identifier, action.to) };
    case 'duplicate': {
      const draft = duplicateEntry(state.draft, action.identifier);
      const copy = draft.prompts[state.draft.prompts.findIndex((e) => e.identifier === action.identifier) + 1];
      return { ...state, draft, selectedId: copy?.identifier ?? state.selectedId, pane: 'editor' };
    }
    case 'remove': {
      const index = state.draft.prompts.findIndex((entry) => entry.identifier === action.identifier);
      const draft = removeEntry(state.draft, action.identifier);
      const selectedId =
        state.selectedId === action.identifier ? (draft.prompts[Math.min(index, draft.prompts.length - 1)]?.identifier ?? null) : state.selectedId;
      return { ...state, draft, selectedId };
    }
    case 'add': {
      const added = addEntry(state.draft);
      return { ...state, draft: added.draft, selectedId: added.identifier, pane: 'editor' };
    }
    case 'sampling':
      return { ...state, sampling: { ...state.sampling, [action.key]: action.value } };
    case 'extra':
      return { ...state, extras: { ...state.extras, [action.key]: action.value } };
  }
}

export function matchesQuery(entry: PromptDraft, query: string): boolean {
  const needle = query.trim().toLowerCase();
  return needle === '' || entry.name.toLowerCase().includes(needle) || entry.content.toLowerCase().includes(needle);
}

export function visibleEntries(prompts: readonly PromptDraft[], query: string, filter: EntryFilter): PromptDraft[] {
  return prompts.filter((entry) => {
    if (!matchesQuery(entry, query)) return false;
    switch (filter) {
      case 'enabled':
        return entry.enabled;
      case 'disabled':
        return !entry.enabled;
      case 'depth':
        return isDepthInjection(entry);
      default:
        return true;
    }
  });
}

/** `null` when a sampling field holds an invalid number: nothing is saved until it is fixed. */
export function serializeStudio(state: StudioState): PresetData | null {
  const sampling = parseSamplingInputs(state.sampling);
  if (!sampling) return null;
  const extras = parseExtras(state.extras);
  if (!extras) return null;
  return { ...serializePresetDraft(state.draft, sampling), ...extras };
}
