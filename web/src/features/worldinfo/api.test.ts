import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  activateWorldInfo,
  deleteWorldInfo,
  getWorldInfo,
  listWorldInfo,
  saveWorldInfo,
} from './api';
import type { WorldInfoEntry } from './types';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => vi.unstubAllGlobals());

describe('worldinfo api', () => {
  it('parses bare names and summary objects from the list endpoint', async () => {
    fetchMock.mockResolvedValue(
      jsonResponse([
        'Lore',
        { name: 'Town', entry_count: 3 },
        { name: 'Empty', entryCount: 0 },
      ]),
    );

    await expect(listWorldInfo()).resolves.toEqual([
      { name: 'Lore' },
      { name: 'Town', entryCount: 3 },
      { name: 'Empty', entryCount: 0 },
    ]);
    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/worldinfo');
  });

  it('normalizes entries, defaults missing fields and sorts by uid', async () => {
    fetchMock.mockResolvedValue(
      jsonResponse({
        entries: {
          '2': {
            comment: 'Second',
            key: ['tea', 'rain'],
            content: 'C2',
            constant: true,
            order: 120,
            position: 'at_depth',
            depth: 3,
            selective: true,
          },
          '0': { content: 'C0' },
        },
      }),
    );

    const book = await getWorldInfo('Lore');
    expect(book.name).toBe('Lore');
    expect(book.entries.map((entry) => entry.uid)).toEqual([0, 2]);
    expect(book.entries[0]).toMatchObject({
      comment: '',
      key: [],
      content: 'C0',
      constant: false,
      disable: false,
      order: 100,
      position: 0,
      depth: 4,
    });
    expect(book.entries[1]).toMatchObject({
      comment: 'Second',
      key: ['tea', 'rain'],
      content: 'C2',
      constant: true,
      order: 120,
      position: 4,
      depth: 3,
    });
    expect(book.entries[1]?.raw).toMatchObject({ selective: true });
  });

  it('saves entries as a keyed record while preserving unknown fields', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ saved: true, name: 'My Lore' }));
    const entry: WorldInfoEntry = {
      uid: 7,
      comment: 'Updated',
      key: ['k1', 'k2'],
      content: 'New content',
      constant: true,
      disable: false,
      order: 120,
      position: 4,
      depth: 2,
      raw: { selective: true, probability: 90 },
    };

    await expect(saveWorldInfo('My Lore', [entry])).resolves.toEqual({ saved: true, name: 'My Lore' });

    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe('/api/v1/worldinfo/My%20Lore');
    expect(init?.method).toBe('PUT');
    expect(new Headers(init?.headers).get('x-tt-invoke')).toBe('1');
    expect(JSON.parse(String(init?.body))).toEqual({
      entries: {
        '7': {
          selective: true,
          probability: 90,
          comment: 'Updated',
          key: ['k1', 'k2'],
          content: 'New content',
          constant: true,
          disable: false,
          order: 120,
          position: 4,
          depth: 2,
        },
      },
    });
  });

  it('deletes a book by its encoded name', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ deleted: true }));

    await expect(deleteWorldInfo('A/B')).resolves.toEqual({ deleted: true });

    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe('/api/v1/worldinfo/A%2FB');
    expect(init?.method).toBe('DELETE');
  });

  it('posts dry-run activation with sample messages and parses the report', async () => {
    fetchMock.mockResolvedValue(
      jsonResponse({
        before: ['before'],
        after: ['after'],
        examples: [[true, 'example']],
        depth_entries: [{ depth: 2, role: 'system', entries: ['deep'] }],
        author_note_before: [],
        author_note_after: [],
        outlets: { stats: ['outlet'] },
        activated: [
          { world: 'Lore', uid: 2, comment: 'Tea', content: 'Tea house lore', order: 100, position: 'before' },
        ],
        loops: 1,
        budget_overflowed: false,
        entries_in_scope: 5,
        settings: { depth: 2, budget_percent: 25, recursive: false },
      }),
    );

    const result = await activateWorldInfo({
      messages: ['茶馆里传来琴声'],
      dry_run: true,
      max_context: 4096,
    });

    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe('/api/v1/worldinfo/activate');
    expect(init?.method).toBe('POST');
    expect(JSON.parse(String(init?.body))).toEqual({
      messages: ['茶馆里传来琴声'],
      dry_run: true,
      max_context: 4096,
    });
    expect(result.activated).toHaveLength(1);
    expect(result.activated[0]).toMatchObject({ world: 'Lore', comment: 'Tea', position: 'before' });
    expect(result.depth_entries).toEqual([{ depth: 2, role: 'system', entries: ['deep'] }]);
    expect(result.settings.budget_percent).toBe(25);
  });

  it('rejects a malformed response instead of guessing', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ entries: [] }));
    await expect(getWorldInfo('Broken')).rejects.toThrow();
  });
});
