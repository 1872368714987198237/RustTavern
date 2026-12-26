import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  deleteCharacter,
  getCharacter,
  importCharacter,
  listCharacters,
  updateCharacter,
} from './api';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });

afterEach(() => {
  fetchMock.mockReset();
  vi.unstubAllGlobals();
});

describe('characters api', () => {
  it('lists characters with a plain GET', async () => {
    fetchMock.mockResolvedValue(jsonResponse([{ name: 'Alice', avatar: '', tags: [] }]));
    vi.stubGlobal('fetch', fetchMock);

    const result = await listCharacters();

    expect(result).toEqual([{ name: 'Alice', avatar: '', tags: [] }]);
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe('/api/v1/characters');
    expect(init?.method).toBe('GET');
    expect(new Headers(init?.headers).has('x-tt-invoke')).toBe(false);
  });

  it('fetches and encodes one character name', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ name: '黑杰克', tags: [] }));
    vi.stubGlobal('fetch', fetchMock);

    await getCharacter('黑杰克 2');

    expect(fetchMock.mock.calls[0]?.[0]).toBe(
      `/api/v1/characters/${encodeURIComponent('黑杰克 2')}`,
    );
  });

  it('posts JSON cards to /characters/import as a CSRF-protected write', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ name: '黑杰克', tags: [] }));
    vi.stubGlobal('fetch', fetchMock);
    const card = { spec: 'chara_card_v2', data: { name: '黑杰克' } };

    await importCharacter({ format: 'json', file_name: '黑杰克.json', card });

    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe('/api/v1/characters/import');
    expect(init?.method).toBe('POST');
    const headers = new Headers(init?.headers);
    expect(headers.get('x-tt-invoke')).toBe('1');
    expect(headers.get('Content-Type')).toBe('application/json');
    expect(JSON.parse(String(init?.body))).toEqual({
      format: 'json',
      file_name: '黑杰克.json',
      card,
    });
  });

  it('posts PNG base64 payloads to /characters/import without a card', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ name: '黑杰克', tags: [] }));
    vi.stubGlobal('fetch', fetchMock);

    await importCharacter({ format: 'png', file_name: 'card.png', data_base64: 'iVBORw==' });

    const body = JSON.parse(String(fetchMock.mock.calls[0]?.[1]?.body)) as Record<string, unknown>;
    expect(body).toEqual({ format: 'png', file_name: 'card.png', data_base64: 'iVBORw==' });
    expect(body).not.toHaveProperty('card');
  });

  it('updates a character in place with PUT and an encoded name', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ name: '黑杰克', tags: ['新'] }));
    vi.stubGlobal('fetch', fetchMock);

    await updateCharacter('黑杰克', { description: '新描述', tags: ['新'] });

    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe(`/api/v1/characters/${encodeURIComponent('黑杰克')}`);
    expect(init?.method).toBe('PUT');
    expect(new Headers(init?.headers).get('x-tt-invoke')).toBe('1');
    expect(JSON.parse(String(init?.body))).toEqual({ description: '新描述', tags: ['新'] });
  });

  it('deletes a character with an explicit delete_chats query flag', async () => {
    fetchMock.mockImplementation(async () => jsonResponse({ deleted: true }));
    vi.stubGlobal('fetch', fetchMock);

    await expect(deleteCharacter('黑杰克', true)).resolves.toEqual({ deleted: true });
    await deleteCharacter('黑杰克');

    const [urlTrue, initTrue] = fetchMock.mock.calls[0]!;
    expect(urlTrue).toBe(`/api/v1/characters/${encodeURIComponent('黑杰克')}?delete_chats=true`);
    expect(initTrue?.method).toBe('DELETE');
    expect(new Headers(initTrue?.headers).get('x-tt-invoke')).toBe('1');
    expect(fetchMock.mock.calls[1]?.[0]).toBe(
      `/api/v1/characters/${encodeURIComponent('黑杰克')}?delete_chats=false`,
    );
  });
});
