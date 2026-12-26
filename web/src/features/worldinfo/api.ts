import { z } from 'zod';
import { del, get, pathSegment, post, put } from '@/shared/api';
import type {
  WorldInfoActivateRequest,
  WorldInfoActivation,
  WorldInfoBook,
  WorldInfoDeleteResponse,
  WorldInfoEntry,
  WorldInfoSaveResponse,
  WorldInfoSummary,
} from './types';

const POSITION_BY_NAME: Record<string, number> = {
  before: 0,
  after: 1,
  author_note_top: 2,
  author_note_bottom: 3,
  at_depth: 4,
  example_messages_top: 5,
  example_messages_bottom: 6,
  outlet: 7,
};

const looseNumber = (fallback: number) =>
  z
    .preprocess(
      (value) => (typeof value === 'string' && value.trim() === '' ? undefined : value),
      z.coerce.number().refine(Number.isFinite, 'expected a finite number'),
    )
    .catch(fallback);

const looseBoolean = (fallback: boolean) =>
  z
    .preprocess((value) => {
      if (typeof value === 'boolean') return value;
      if (typeof value === 'number') return value !== 0;
      if (typeof value === 'string') {
        const normalized = value.trim().toLowerCase();
        if (['true', '1', 'on'].includes(normalized)) return true;
        if (['false', '0', 'off'].includes(normalized)) return false;
      }
      return undefined;
    }, z.boolean())
    .catch(fallback);

const keyListSchema = z
  .preprocess((value) => {
    if (Array.isArray(value)) return value.filter((item): item is string => typeof item === 'string');
    if (typeof value === 'string') {
      return value
        .split(/[,，]/)
        .map((item) => item.trim())
        .filter(Boolean);
    }
    return [];
  }, z.array(z.string()))
  .catch([]);

const positionSchema = z
  .preprocess((value) => {
    if (typeof value === 'number' && Number.isFinite(value)) {
      const code = Math.trunc(value);
      return code >= 0 && code <= 7 ? code : 0;
    }
    if (typeof value === 'string') {
      const trimmed = value.trim();
      if (trimmed !== '' && Number.isFinite(Number(trimmed))) {
        const code = Math.trunc(Number(trimmed));
        return code >= 0 && code <= 7 ? code : 0;
      }
      return POSITION_BY_NAME[trimmed.toLowerCase()] ?? 0;
    }
    return 0;
  }, z.number().int().min(0).max(7))
  .catch(0);

const storedEntrySchema = z
  .object({
    comment: z.string().catch(''),
    key: keyListSchema,
    content: z.string().catch(''),
    constant: looseBoolean(false),
    disable: looseBoolean(false),
    order: looseNumber(100),
    position: positionSchema,
    depth: looseNumber(4),
  })
  .catchall(z.unknown());

const summaryItemSchema = z.union([
  z.string(),
  z.object({
    name: z.string(),
    entry_count: z.number().optional(),
    entryCount: z.number().optional(),
  }),
]);

const bookSchema = z.object({
  name: z.string().optional(),
  entries: z.record(z.string(), storedEntrySchema),
});

const saveResponseSchema = z.object({
  saved: z.boolean(),
  name: z.string().optional(),
});

const deleteResponseSchema = z.object({ deleted: z.literal(true) });

const activationEntrySchema = z.object({
  world: z.string().catch(''),
  uid: looseNumber(0),
  comment: z.string().catch(''),
  content: z.string().catch(''),
  order: looseNumber(100),
  position: z.string().catch('before'),
});

const depthEntriesSchema = z
  .array(
    z.object({
      depth: looseNumber(0),
      role: z.string().catch('system'),
      entries: z.array(z.string()).catch([]),
    }),
  )
  .catch([]);

const activationSchema = z.object({
  before: z.array(z.string()).catch([]),
  after: z.array(z.string()).catch([]),
  examples: z.array(z.tuple([z.boolean(), z.string()])).catch([]),
  depth_entries: depthEntriesSchema,
  author_note_before: z.array(z.string()).catch([]),
  author_note_after: z.array(z.string()).catch([]),
  outlets: z.record(z.string(), z.array(z.string())).catch({}),
  activated: z.array(activationEntrySchema),
  loops: looseNumber(0),
  budget_overflowed: looseBoolean(false),
  entries_in_scope: looseNumber(0),
  settings: z
    .object({
      depth: looseNumber(2),
      budget_percent: looseNumber(25),
      recursive: looseBoolean(false),
    })
    .catch({ depth: 2, budget_percent: 25, recursive: false }),
});

function toEntry(uid: number, stored: z.infer<typeof storedEntrySchema>): WorldInfoEntry {
  const { comment, key, content, constant, disable, order, position, depth, ...raw } = stored;
  return { uid, comment, key, content, constant, disable, order, position, depth, raw };
}

/** The list endpoint may return bare names or `{ name, entry_count? }` objects. */
export function parseWorldInfoSummaries(payload: unknown): WorldInfoSummary[] {
  return z.array(summaryItemSchema).parse(payload).map((item) => {
    if (typeof item === 'string') return { name: item };
    const count = item.entry_count ?? item.entryCount;
    return count === undefined ? { name: item.name } : { name: item.name, entryCount: count };
  });
}

/** `GET /api/v1/worldinfo/{name}` — accepts `{ name, entries }` or `{ entries }`. */
export function parseWorldInfoBook(requestedName: string, payload: unknown): WorldInfoBook {
  const book = bookSchema.parse(payload);
  const items = Object.entries(book.entries);
  const maxNumericKey = items.reduce((max, [key]) => {
    const parsed = Number(key);
    return Number.isInteger(parsed) && parsed >= 0 ? Math.max(max, parsed) : max;
  }, -1);
  let nextUid = maxNumericKey + 1;

  const entries = items.map(([key, stored]) => {
    const parsedKey = Number(key);
    const uid = Number.isInteger(parsedKey) && parsedKey >= 0 ? parsedKey : nextUid++;
    return toEntry(uid, stored);
  });
  entries.sort((left, right) => left.uid - right.uid || left.content.localeCompare(right.content));

  return {
    name: book.name !== undefined && book.name.length > 0 ? book.name : requestedName,
    entries,
  };
}

/** Merges edited fields onto the stored objects so unknown fields survive. */
export function toStoredEntries(entries: readonly WorldInfoEntry[]): Record<string, Record<string, unknown>> {
  const stored: Record<string, Record<string, unknown>> = {};
  for (const entry of entries) {
    stored[String(entry.uid)] = {
      ...entry.raw,
      comment: entry.comment,
      key: [...entry.key],
      content: entry.content,
      constant: entry.constant,
      disable: entry.disable,
      order: entry.order,
      position: entry.position,
      depth: entry.depth,
    };
  }
  return stored;
}

export function parseWorldInfoActivation(payload: unknown): WorldInfoActivation {
  return activationSchema.parse(payload);
}

export async function listWorldInfo(signal?: AbortSignal): Promise<WorldInfoSummary[]> {
  const payload = await get<unknown>('/worldinfo', signal ? { signal } : undefined);
  return parseWorldInfoSummaries(payload);
}

export async function getWorldInfo(name: string, signal?: AbortSignal): Promise<WorldInfoBook> {
  const payload = await get<unknown>(`/worldinfo/${pathSegment(name)}`, signal ? { signal } : undefined);
  return parseWorldInfoBook(name, payload);
}

export async function saveWorldInfo(
  name: string,
  entries: readonly WorldInfoEntry[],
): Promise<WorldInfoSaveResponse> {
  const payload = await put<unknown>(`/worldinfo/${pathSegment(name)}`, { entries: toStoredEntries(entries) });
  const response = saveResponseSchema.parse(payload);
  return { saved: response.saved, name: response.name ?? name };
}

export async function deleteWorldInfo(name: string): Promise<WorldInfoDeleteResponse> {
  const payload = await del<unknown>(`/worldinfo/${pathSegment(name)}`);
  deleteResponseSchema.parse(payload);
  return { deleted: true };
}

export async function activateWorldInfo(request: WorldInfoActivateRequest): Promise<WorldInfoActivation> {
  const payload = await post<unknown>('/worldinfo/activate', request);
  return parseWorldInfoActivation(payload);
}
