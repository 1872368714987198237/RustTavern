import { DEFAULT_SAMPLING, SAMPLING_KEYS, type SamplingInputs, type SamplingValues } from './presetDefaults';

export type { SamplingInputs, SamplingKey, SamplingValues } from './presetDefaults';
export { DEFAULT_SAMPLING, SAMPLING_KEYS } from './presetDefaults';

export interface PromptDraft {
  identifier: string;
  name: string;
  enabled: boolean;
  content: string;
  marker: boolean;
  raw: Record<string, unknown>;
}

export interface ChatPresetDraft {
  raw: Record<string, unknown>;
  prompts: PromptDraft[];
  sampling: SamplingValues;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}
function numeric(value: unknown, fallback: number): number {
  if (typeof value === 'number' && Number.isFinite(value)) return value;
  if (typeof value === 'string' && value.trim() !== '') {
    const parsed = Number(value);
    if (Number.isFinite(parsed)) return parsed;
  }
  return fallback;
}

function readSampling(data: Record<string, unknown>): SamplingValues {
  return {
    temperature: numeric(data.temperature, DEFAULT_SAMPLING.temperature),
    openai_max_context: numeric(data.openai_max_context, DEFAULT_SAMPLING.openai_max_context),
    openai_max_tokens: numeric(data.openai_max_tokens, DEFAULT_SAMPLING.openai_max_tokens),
    top_p: numeric(data.top_p, DEFAULT_SAMPLING.top_p),
    frequency_penalty: numeric(data.frequency_penalty, DEFAULT_SAMPLING.frequency_penalty),
    presence_penalty: numeric(data.presence_penalty, DEFAULT_SAMPLING.presence_penalty),
  };
}

export function parsePresetDraft(data: Record<string, unknown>): ChatPresetDraft {
  const sampling = readSampling(data);
  const definitions = new Map<string, PromptDraft>();
  const definitionOrder: PromptDraft[] = [];
  const rawPrompts = Array.isArray(data.prompts) ? data.prompts : [];

  rawPrompts.forEach((item, index) => {
    if (typeof item !== 'object' || item === null || Array.isArray(item)) return;
    const record = item as Record<string, unknown>;
    const identifier =
      typeof record.identifier === 'string' && record.identifier.length > 0
        ? record.identifier
        : `prompt-${index}`;
    if (definitions.has(identifier)) return;
    const definition: PromptDraft = {
      identifier,
      name: typeof record.name === 'string' && record.name.length > 0 ? record.name : identifier,
      enabled: true,
      content: typeof record.content === 'string' ? record.content : '',
      marker: record.marker === true,
      raw: { ...record },
    };
    definitions.set(identifier, definition);
    definitionOrder.push(definition);
  });

  const rawGroups = Array.isArray(data.prompt_order) ? data.prompt_order : [];
  const groups = rawGroups.filter(
    (group): group is Record<string, unknown> =>
      typeof group === 'object' && group !== null && !Array.isArray(group),
  );
  const preferred =
    groups.find((group) => group.character_id === 100001 && Array.isArray(group.order)) ??
    groups.find((group) => Array.isArray(group.order));

  if (preferred !== undefined && Array.isArray(preferred.order)) {
    const prompts: PromptDraft[] = [];
    for (const item of preferred.order) {
      if (typeof item !== 'object' || item === null || Array.isArray(item)) continue;
      const record = item as Record<string, unknown>;
      if (typeof record.identifier !== 'string') continue;
      const identifier = record.identifier;
      const definition = definitions.get(identifier);
      prompts.push({
        identifier,
        name: definition?.name ?? identifier,
        enabled: record.enabled !== false,
        content: definition?.content ?? '',
        marker: definition?.marker ?? false,
        raw: definition ? { ...definition.raw } : { identifier },
      });
    }
    return { raw: data, prompts, sampling };
  }

  return {
    raw: data,
    prompts: definitionOrder.map((definition) => ({
      ...definition,
      raw: { ...definition.raw },
    })),
    sampling,
  };
}

export function samplingInputs(sampling: SamplingValues): SamplingInputs {
  return {
    temperature: String(sampling.temperature),
    openai_max_context: String(sampling.openai_max_context),
    openai_max_tokens: String(sampling.openai_max_tokens),
    top_p: String(sampling.top_p),
    frequency_penalty: String(sampling.frequency_penalty),
    presence_penalty: String(sampling.presence_penalty),
  };
}

function parseNumericText(text: string): number | null {
  const trimmed = text.trim();
  if (trimmed === '') return null;
  const value = Number(trimmed);
  return Number.isFinite(value) ? value : null;
}

export function parseSamplingInputs(inputs: SamplingInputs): SamplingValues | null {
  const temperature = parseNumericText(inputs.temperature);
  const openaiMaxContext = parseNumericText(inputs.openai_max_context);
  const openaiMaxTokens = parseNumericText(inputs.openai_max_tokens);
  const topP = parseNumericText(inputs.top_p);
  const frequencyPenalty = parseNumericText(inputs.frequency_penalty);
  const presencePenalty = parseNumericText(inputs.presence_penalty);
  if (
    temperature === null ||
    openaiMaxContext === null ||
    openaiMaxTokens === null ||
    topP === null ||
    frequencyPenalty === null ||
    presencePenalty === null
  ) {
    return null;
  }
  return {
    temperature,
    openai_max_context: openaiMaxContext,
    openai_max_tokens: openaiMaxTokens,
    top_p: topP,
    frequency_penalty: frequencyPenalty,
    presence_penalty: presencePenalty,
  };
}

export function serializePresetDraft(draft: ChatPresetDraft, sampling: SamplingValues): Record<string, unknown> {
  const next: Record<string, unknown> = { ...draft.raw };
  for (const key of SAMPLING_KEYS) next[key] = sampling[key];

  const rowById = new Map(draft.prompts.map((row) => [row.identifier, row]));
  const written = new Set<string>();
  const rawPrompts = Array.isArray(draft.raw.prompts) ? draft.raw.prompts : [];
  const groups: unknown[] = Array.isArray(draft.raw.prompt_order) ? [...draft.raw.prompt_order] : [];
  const previousById = new Map<string, Record<string, unknown>>();
  // The user's order lives in the 100001 group; older presets only have the 100000 one.
  const selectedGroup =
    groups.find((group) => isRecord(group) && group.character_id === 100001 && Array.isArray(group.order)) ??
    groups.find((group) => isRecord(group) && Array.isArray(group.order));
  const selected = isRecord(selectedGroup) ? selectedGroup : null;
  const groupIndex = selectedGroup === undefined ? -1 : groups.indexOf(selectedGroup);
  const previousOrder = selected && Array.isArray(selected.order) ? selected.order : [];
  for (const item of Array.isArray(previousOrder) ? previousOrder : []) {
    if (isRecord(item) && typeof item.identifier === 'string') previousById.set(item.identifier, item);
  }
  const prompts: unknown[] = rawPrompts.map((item) => {
    if (typeof item !== 'object' || item === null || Array.isArray(item)) return item;
    const record = item as Record<string, unknown>;
    if (typeof record.identifier !== 'string') return item;
    const row = rowById.get(record.identifier);
    // A definition that was in the order but has no row any more was deleted by the user.
    if (!row) return previousById.has(record.identifier) ? null : item;
    written.add(row.identifier);
    // Marker definitions carry no content key; keep them key-for-key as they were.
    return row.content === '' && !('content' in record) && !('content' in row.raw)
      ? { ...record, ...row.raw, name: row.name }
      : { ...record, ...row.raw, name: row.name, content: row.content };
  }).filter((item) => item !== null);
  for (const row of draft.prompts) {
    if (written.has(row.identifier)) continue;
    prompts.push({ ...row.raw, identifier: row.identifier, name: row.name, content: row.content });
  }
  next.prompts = prompts;

  const order = draft.prompts.map((row) => ({
    ...(previousById.get(row.identifier) ?? {}),
    identifier: row.identifier,
    enabled: row.enabled,
  }));

  if (groupIndex >= 0) {
    const group = groups[groupIndex];
    if (isRecord(group)) groups[groupIndex] = { ...group, order };
  } else if (groupIndex < 0) {
    groups.push({ character_id: 100001, order });
  }
  next.prompt_order = groups;
  return next;
}
