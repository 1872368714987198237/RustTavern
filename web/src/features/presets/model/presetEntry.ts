import type { ChatPresetDraft, PromptDraft } from './presetDraft';

export type EntryRole = 'system' | 'user' | 'assistant';

/** Backend `PromptDefinition::default_order`. */
const DEFAULT_INJECTION_ORDER = 100;
const DEFAULT_INJECTION_DEPTH = 4;

export const ROLE_SHORT: Record<EntryRole, string> = { system: 'SYS', user: 'USER', assistant: 'AST' };

function numeric(value: unknown, fallback: number): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

export function entryRole(entry: PromptDraft): EntryRole {
  const role = entry.raw.role;
  if (role === 'user' || role === 'assistant') return role;
  return 'system';
}

/** `injection_position`: 0 = relative (in the prompt order), 1 = at a depth in the chat, 2 = attached. */
export function isDepthInjection(entry: PromptDraft): boolean {
  return entry.raw.injection_position === 1 || entry.raw.injection_position === 2;
}

export function entryDepth(entry: PromptDraft): number {
  return numeric(entry.raw.injection_depth, DEFAULT_INJECTION_DEPTH);
}

export function entryOrder(entry: PromptDraft): number {
  return numeric(entry.raw.injection_order, DEFAULT_INJECTION_ORDER);
}

/** Rough token estimate: ~4 ASCII chars per token, non-ASCII scripts are denser. */
export function estimateTokens(text: string): number {
  if (text === '') return 0;
  let narrow = 0;
  let wide = 0;
  for (const char of text) {
    if (char.charCodeAt(0) > 0x2e7f) wide += 1;
    else narrow += 1;
  }
  return Math.max(1, Math.ceil(narrow / 4 + wide * 0.7));
}

export function entryTokenEstimate(entry: PromptDraft): number {
  return entry.marker ? 0 : estimateTokens(entry.content);
}

/** First non-empty line of the content, flattened, for the order list. */
export function contentPreview(content: string, maxLength = 90): string {
  const line = content.split('\n').map((part) => part.trim()).find((part) => part !== '') ?? '';
  return line.length > maxLength ? `${line.slice(0, maxLength - 1)}…` : line;
}

export function newEntryIdentifier(): string {
  const random = Math.random().toString(36).slice(2, 8);
  return `prompt-${Date.now().toString(36)}-${random}`;
}

function mapEntry(draft: ChatPresetDraft, identifier: string, patch: (entry: PromptDraft) => PromptDraft) {
  return {
    ...draft,
    prompts: draft.prompts.map((entry) => (entry.identifier === identifier ? patch(entry) : entry)),
  };
}

export function patchEntry(draft: ChatPresetDraft, identifier: string, patch: Partial<PromptDraft>): ChatPresetDraft {
  return mapEntry(draft, identifier, (entry) => ({ ...entry, ...patch }));
}

/** Edits one definition field (`role`, `injection_depth`, `injection_order`, …); unknown fields stay. */
export function patchEntryField(draft: ChatPresetDraft, identifier: string, field: string, value: unknown): ChatPresetDraft {
  return mapEntry(draft, identifier, (entry) => ({ ...entry, raw: { ...entry.raw, [field]: value } }));
}

/** Moves an entry so it lands at `to` (clamped); other entries keep their relative order. */
export function moveEntryTo(draft: ChatPresetDraft, identifier: string, to: number): ChatPresetDraft {
  const from = draft.prompts.findIndex((entry) => entry.identifier === identifier);
  if (from < 0 || draft.prompts.length === 0) return draft;
  const target = Math.max(0, Math.min(to, draft.prompts.length - 1));
  if (target === from) return draft;
  const prompts = [...draft.prompts];
  const [moved] = prompts.splice(from, 1);
  if (!moved) return draft;
  prompts.splice(target, 0, moved);
  return { ...draft, prompts };
}

export function moveEntryBy(draft: ChatPresetDraft, identifier: string, direction: -1 | 1): ChatPresetDraft {
  const index = draft.prompts.findIndex((entry) => entry.identifier === identifier);
  return index < 0 ? draft : moveEntryTo(draft, identifier, index + direction);
}

export function duplicateEntry(draft: ChatPresetDraft, identifier: string): ChatPresetDraft {
  const index = draft.prompts.findIndex((entry) => entry.identifier === identifier);
  const source = draft.prompts[index];
  if (!source) return draft;
  const copy: PromptDraft = {
    ...source,
    identifier: newEntryIdentifier(),
    name: `${source.name} 副本`,
    raw: { ...source.raw, name: `${source.name} 副本` },
  };
  const prompts = [...draft.prompts];
  prompts.splice(index + 1, 0, copy);
  return { ...draft, prompts };
}

export function removeEntry(draft: ChatPresetDraft, identifier: string): ChatPresetDraft {
  return { ...draft, prompts: draft.prompts.filter((entry) => entry.identifier !== identifier) };
}

export function addEntry(draft: ChatPresetDraft): { draft: ChatPresetDraft; identifier: string } {
  const identifier = newEntryIdentifier();
  const entry: PromptDraft = {
    identifier,
    name: `新条目 ${draft.prompts.length + 1}`,
    enabled: true,
    content: '',
    marker: false,
    raw: { identifier, role: 'system', injection_position: 0 },
  };
  return { draft: { ...draft, prompts: [...draft.prompts, entry] }, identifier };
}
