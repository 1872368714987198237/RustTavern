import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  ApiError,
  CLIENT_ID_HEADER,
  buildUrl,
  del,
  get,
  getClientId,
  isApiError,
  patch,
  pathSegment,
  post,
  put,
} from './client';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

afterEach(() => vi.unstubAllGlobals());

describe('buildUrl', () => {
  it('keeps everything under /api/v1 and drops nullish query values', () => {
    expect(buildUrl('/chats', { character: 'A', n: 0, on: false, nil: null, absent: undefined })).toBe(
      '/api/v1/chats?character=A&n=0&on=false',
    );
  });

  it('percent-encodes path segments', () => {
    expect(buildUrl(`/characters/${pathSegment('A B')}/chats`)).toBe('/api/v1/characters/A%20B/chats');
  });
});

describe('request', () => {
  it('GET reads JSON and sends no CSRF header', async () => {
    fetchMock.mockResolvedValue(jsonResponse([{ name: 'Alice' }]));
    vi.stubGlobal('fetch', fetchMock);

    await expect(get<{ name: string }[]>('/characters')).resolves.toEqual([{ name: 'Alice' }]);

    const init = fetchMock.mock.calls[0]?.[1];
    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/characters');
    expect(new Headers(init?.headers).has('x-tt-invoke')).toBe(false);
    expect(new Headers(init?.headers).has(CLIENT_ID_HEADER)).toBe(false);
  });

  it('writes carry x-tt-invoke and a JSON body', async () => {
    // One fresh body per call: a `Response` can only be read once.
    fetchMock.mockImplementation(async () => jsonResponse({ html: '<p>x</p>' }));
    vi.stubGlobal('fetch', fetchMock);

    await post('/render', { text: 'x' });
    await put('/settings', { a: 1 });
    await patch('/settings', { a: 1 });
    await del('/chats/x');

    expect(fetchMock).toHaveBeenCalledTimes(4);
    for (const [url, init] of fetchMock.mock.calls) {
      const headers = new Headers(init?.headers);
      expect(url).toMatch(/^\/api\/v1\//);
      expect(headers.get('x-tt-invoke')).toBe('1');
      expect(headers.get(CLIENT_ID_HEADER)).toBe(getClientId());
      expect(headers.get('Content-Type')).toBe(init?.body ? 'application/json' : null);
    }
    expect(JSON.parse(String(fetchMock.mock.calls[0]?.[1]?.body))).toEqual({ text: 'x' });
    expect(fetchMock.mock.calls.map(([, init]) => init?.method)).toEqual(['POST', 'PUT', 'PATCH', 'DELETE']);
  });

  it('GET with invoke sends the header (stream subscriptions need it)', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ ok: true }));
    vi.stubGlobal('fetch', fetchMock);

    await get('/stream/abc', { invoke: true });

    const init = fetchMock.mock.calls[0]?.[1];
    expect(new Headers(init?.headers).get('x-tt-invoke')).toBe('1');
    expect(new Headers(init?.headers).has(CLIENT_ID_HEADER)).toBe(false);
    expect(init?.method).toBe('GET');
  });

  it('keeps one stable per-tab client id in sessionStorage', () => {
    const first = getClientId();
    expect(first.length).toBeGreaterThan(8);
    expect(getClientId()).toBe(first);
    expect(sessionStorage.getItem('rusttavern.clientId')).toBe(first);
  });

  it('turns the error envelope into an ApiError', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ error: { code: 'not_found', message: 'character not found' } }, 404));
    vi.stubGlobal('fetch', fetchMock);

    const failure = await get('/characters/Alice').catch((error: unknown) => error);
    expect(isApiError(failure)).toBe(true);
    expect(failure).toMatchObject({ status: 404, code: 'not_found', message: 'character not found' });
  });

  it('uses http_error when the body is not the envelope', async () => {
    fetchMock.mockResolvedValue(new Response('<html>Bad Gateway</html>', { status: 502 }));
    vi.stubGlobal('fetch', fetchMock);

    const failure = await get('/chats').catch((error: unknown) => error);
    expect(failure).toBeInstanceOf(ApiError);
    expect(failure).toMatchObject({ status: 502, code: 'http_error', message: '<html>Bad Gateway</html>' });
  });

  it('wraps network failures but lets aborts through', async () => {
    fetchMock.mockImplementation((_url, init) =>
      init?.signal?.aborted
        ? Promise.reject(new DOMException('aborted', 'AbortError'))
        : Promise.reject(new TypeError('Failed to fetch')),
    );
    vi.stubGlobal('fetch', fetchMock);

    const failure = await get('/chats').catch((error: unknown) => error);
    expect(failure).toMatchObject({ name: 'ApiError', status: 0, code: 'network_error' });

    const controller = new AbortController();
    controller.abort();
    const aborted = await get('/chats', { signal: controller.signal }).catch((error: unknown) => error);
    expect(aborted).toBeInstanceOf(DOMException);
    expect((aborted as DOMException).name).toBe('AbortError');
  });

  it('returns undefined for an empty 204', async () => {
    fetchMock.mockResolvedValue(new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);

    await expect(del('/chats/x')).resolves.toBeUndefined();
  });
});
