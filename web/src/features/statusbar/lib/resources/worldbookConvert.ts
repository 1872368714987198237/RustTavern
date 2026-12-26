import type { DeepPartial, JsonObject, WorldbookEntry } from "../types";

const POSITION_TYPES: WorldbookEntry['position']['type'][] = [
  'before_character_definition', 'after_character_definition', 'before_example_messages',
  'after_example_messages', 'before_author_note', 'after_author_note', 'at_depth', 'outlet',
];
const POSITION_NAMES: Record<number, WorldbookEntry['position']['type']> = {
  0: 'before_character_definition',
  1: 'after_character_definition',
  2: 'before_author_note',
  3: 'after_author_note',
  4: 'at_depth',
  5: 'before_example_messages',
  6: 'after_example_messages',
  7: 'outlet',
};

function str(record: JsonObject, ...keys: string[]): string {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === 'string') return value;
  }
  return '';
}

function bool(record: JsonObject, fallback: boolean, ...keys: string[]): boolean {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === 'boolean') return value;
    if (typeof value === 'string') return value === 'true' || value === '1';
  }
  return fallback;
}

function num(record: JsonObject, fallback: number, ...keys: string[]): number {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === 'number' && Number.isFinite(value)) return value;
  }
  return fallback;
}

export function toWorldbookEntry(raw: JsonObject, index: number): WorldbookEntry {
  const keys = Array.isArray(raw.key) ? raw.key : Array.isArray(raw.keys) ? raw.keys : [];
  const secondary = Array.isArray(raw.keysecondary) ? raw.keysecondary : [];
  const logicRaw = typeof raw.selectiveLogic === 'number' ? raw.selectiveLogic : 0;
  const logic = (['and_any', 'and_all', 'not_all', 'not_any'] as const)[logicRaw] ?? 'and_any';
  const positionRaw = raw.position;
  const positionType = typeof positionRaw === 'number'
    ? POSITION_NAMES[positionRaw] ?? 'before_character_definition'
    : POSITION_TYPES.includes(positionRaw as WorldbookEntry['position']['type'])
      ? (positionRaw as WorldbookEntry['position']['type'])
      : 'before_character_definition';
  const role = raw.role === 1 ? 'user' : raw.role === 2 ? 'assistant' : 'system';
  const typeRaw = raw.type ?? (bool(raw, false, 'constant') ? 'constant' : bool(raw, false, 'vectorized') ? 'vectorized' : 'selective');
  const strategyType = typeRaw === 'constant' || typeRaw === 'vectorized' ? typeRaw : 'selective';
  const scanDepth = typeof raw.scanDepth === 'number' ? raw.scanDepth : 'same_as_global';
  return {
    uid: num(raw, index, 'uid'),
    name: str(raw, 'name', 'comment'),
    enabled: bool(raw, !bool(raw, false, 'disable'), 'enabled'),
    strategy: {
      type: strategyType,
      keys: keys.filter((key): key is string => typeof key === 'string'),
      keys_secondary: { logic, keys: secondary.filter((key): key is string => typeof key === 'string') },
      scan_depth: scanDepth,
    },
    position: {
      type: positionType,
      role,
      depth: num(raw, 0, 'depth'),
      order: num(raw, 100, 'order', 'insertion_order'),
    },
    content: str(raw, 'content'),
    probability: num(raw, 100, 'probability'),
    recursion: {
      prevent_incoming: bool(raw, false, 'excludeRecursion', 'prevent_incoming'),
      prevent_outgoing: bool(raw, false, 'preventRecursion', 'prevent_outgoing'),
      delay_until: typeof raw.delayUntilRecursion === 'number' ? raw.delayUntilRecursion : null,
    },
    effect: {
      sticky: typeof raw.sticky === 'number' ? raw.sticky : null,
      cooldown: typeof raw.cooldown === 'number' ? raw.cooldown : null,
      delay: typeof raw.delay === 'number' ? raw.delay : null,
    },
    extra: raw,
  };
}

export function fromWorldbookEntry(entry: DeepPartial<WorldbookEntry>, uid: number): JsonObject {
  const extra = entry.extra && typeof entry.extra === 'object' ? entry.extra : {};
  return {
    ...extra,
    uid,
    comment: entry.name ?? str(extra, 'comment'),
    content: entry.content ?? str(extra, 'content'),
    key: entry.strategy?.keys?.map(String) ?? (Array.isArray(extra.key) ? extra.key : []),
    keysecondary: entry.strategy?.keys_secondary?.keys?.map(String) ?? [],
    selectiveLogic: ['and_any', 'and_all', 'not_all', 'not_any'].indexOf(entry.strategy?.keys_secondary?.logic ?? 'and_any'),
    constant: entry.strategy?.type === 'constant',
    vectorized: entry.strategy?.type === 'vectorized',
    selective: entry.strategy?.type === 'selective',
    disable: entry.enabled === undefined ? false : !entry.enabled,
    enabled: entry.enabled ?? true,
    position: entry.position?.type ? POSITION_TYPES.indexOf(entry.position.type) : 0,
    role: entry.position?.role === 'user' ? 1 : entry.position?.role === 'assistant' ? 2 : 0,
    depth: entry.position?.depth ?? 4,
    order: entry.position?.order ?? 100,
    probability: entry.probability ?? 100,
    excludeRecursion: entry.recursion?.prevent_incoming ?? false,
    preventRecursion: entry.recursion?.prevent_outgoing ?? false,
    delayUntilRecursion: entry.recursion?.delay_until ?? false,
    sticky: entry.effect?.sticky ?? null,
    cooldown: entry.effect?.cooldown ?? null,
    delay: entry.effect?.delay ?? null,
    scanDepth: entry.strategy?.scan_depth ?? 'same_as_global',
  };
}

export function parseWorldbookPayload(name: string, payload: JsonObject): WorldbookEntry[] {
  if (Array.isArray(payload)) return (payload as JsonObject[]).map(toWorldbookEntry);
  const entries = payload.entries;
  if (Array.isArray(entries)) return entries.map((item, index) => toWorldbookEntry(item as JsonObject, index));
  if (entries && typeof entries === 'object') {
    return Object.entries(entries as Record<string, JsonObject>).map(([key, value]) => {
      const uid = typeof value.uid === 'number' ? value.uid : Number(key);
      return toWorldbookEntry(value, Number.isFinite(uid) ? uid : 0);
    });
  }
  if (typeof payload.items === 'object') return parseWorldbookPayload(name, payload.items as JsonObject);
  return [];
}

export function entriesToRaw(entries: DeepPartial<WorldbookEntry>[]): JsonObject {
  const map: Record<string, JsonObject> = {};
  entries.forEach((entry, index) => {
    const uid = entry.uid ?? index;
    map[String(uid)] = fromWorldbookEntry(entry, uid);
  });
  return { entries: map };
}
